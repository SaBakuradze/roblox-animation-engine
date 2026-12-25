//! Mocap (BVH) -> R15 spec. Position-based: hand and foot targets are the mocap's limb vectors scaled to R15
//! limb lengths and hung from the R15 shoulders and hips; poles come from where the mocap elbows and knees point;
//! hips, chest and head take the mocap's rotations. The result is an ordinary spec, so the same solver, checks,
//! renderer and exporter apply, and the AI can edit it.
use crate::bvh::{Bvh, Pose};
use crate::rig::*;
use crate::solve::{from_rbx, spec_euler};
use crate::spec::{Key, Spec};
use glam::{Mat3, Quat, Vec3};
use std::collections::BTreeMap;

/// Body roles and the bone names that fill them (lowercase, with any "prefix:" and '_' removed).
const ROLES: [(&str, &[&str]); 15] = [
    ("hips", &["hips", "pelvis"]),
    ("neck", &["neck", "neck01", "neck1"]),
    ("head", &["head"]),
    ("r_upperarm", &["rightarm", "upperarmr", "rightupperarm", "rupperarm", "rightshoulder"]),
    ("r_forearm", &["rightforearm", "lowerarmr", "rightlowerarm", "rforearm", "rightelbow"]),
    ("r_hand", &["righthand", "handr", "rhand", "rightwrist"]),
    ("l_upperarm", &["leftarm", "upperarml", "leftupperarm", "lupperarm", "leftshoulder"]),
    ("l_forearm", &["leftforearm", "lowerarml", "leftlowerarm", "lforearm", "leftelbow"]),
    ("l_hand", &["lefthand", "handl", "lhand", "leftwrist"]),
    ("r_thigh", &["rightupleg", "thighr", "rightupperleg", "rightthigh", "rthigh", "righthip"]),
    ("r_shin", &["rightleg", "calfr", "rightlowerleg", "rightshin", "rcalf", "rightknee"]),
    ("r_foot", &["rightfoot", "footr", "rfoot", "rightankle"]),
    ("l_thigh", &["leftupleg", "thighl", "leftupperleg", "leftthigh", "lthigh", "lefthip"]),
    ("l_shin", &["leftleg", "calfl", "leftlowerleg", "leftshin", "lcalf", "leftknee"]),
    ("l_foot", &["leftfoot", "footl", "lfoot", "leftankle"]),
];

fn norm(name: &str) -> String {
    let base = name.rsplit(':').next().unwrap_or(name);
    base.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase()
}

pub struct Map { idx: BTreeMap<&'static str, usize>, chest: usize }

pub fn map_bones(b: &Bvh) -> Result<Map, String> {
    let mut idx = BTreeMap::new();
    let mut missing = Vec::new();
    for (role, names) in ROLES {
        // Exact name first; otherwise a name ending in it (prefixes like "Character1_" or "mixamorig").
        // Aliases are tried in list order, so a later one is used only when no earlier one exists in the file.
        let exact = names.iter().find_map(|a| b.joints.iter().position(|j| norm(&j.name) == *a));
        let suffix = || names.iter().find_map(|a| b.joints.iter().position(|j| norm(&j.name).ends_with(a)));
        match exact.or_else(suffix) {
            Some(i) => { idx.insert(role, i); }
            None => missing.push(role),
        }
    }
    if !missing.is_empty() {
        let have: Vec<&str> = b.joints.iter().map(|j| j.name.as_str()).collect();
        return Err(format!("could not find bones for {missing:?}; the file has: {}", have.join(", ")));
    }
    // Chest = the bone the neck hangs from (top of the spine, however many spine bones there are).
    let chest = b.joints[idx["neck"]].parent.ok_or("neck has no parent")?;
    Ok(Map { idx, chest })
}

pub struct Report { pub frames: usize, pub fps: f32, pub scale: f32, pub facing: String, pub bones: String, pub skipped: usize, pub ground_shift: f32 }

pub fn retarget(rig: &Rig, b: &Bvh, name: &str, root_motion: bool) -> Result<(Spec, Report), String> {
    let m = map_bones(b)?;
    let r = |k: &str| m.idx[k];
    let rest = b.rest();

    // Basis: mocap (right, up, forward) -> Roblox (+x, +y, -z). Taken from the rest pose, so any axis convention works.
    let right = (rest.pos[r("r_thigh")] - rest.pos[r("l_thigh")]).normalize();
    let up0 = rest.pos[r("neck")] - rest.pos[r("hips")];
    let up = (up0 - right * up0.dot(right)).normalize();
    let fwd = up.cross(right);
    let c = Quat::from_mat3(&Mat3::from_cols(right, up, -fwd).transpose());
    let conv = |v: Vec3| c * v;
    let conv_q = |q: Quat| (c * q * c.inverse()).normalize();
    let facing = format!("mocap forward axis [{:.2}, {:.2}, {:.2}], up [{:.2}, {:.2}, {:.2}]", fwd.x, fwd.y, fwd.z, up.x, up.y, up.z);

    // Scale: R15 leg (hip pivot -> ankle, straight) over the mocap leg.
    let leg = |p: &Pose, s: &str| (p.pos[r(&format!("{s}_shin"))] - p.pos[r(&format!("{s}_thigh"))]).length() + (p.pos[r(&format!("{s}_foot"))] - p.pos[r(&format!("{s}_shin"))]).length();
    let r15_leg = (rig.c0[RLL] - rig.c1[RUL] + rig.c0[RF] - rig.c1[RLL]).length();
    let leg_s = r15_leg / (0.5 * (leg(&rest, "r") + leg(&rest, "l")));
    // Root rest: the OFFSET, unless the file leaves it at zero (then the first frame stands in for rest).
    let root_rest = if b.joints[0].offset.length() > 1e-4 { rest.pos[r("hips")] } else { b.pose(0).pos[r("hips")] };

    let deg = |q: Quat| { let e = spec_euler(q); serde_json::json!([round(e[0]), round(e[1]), round(e[2])]) };
    let vec = |v: Vec3| serde_json::json!([round(v.x), round(v.y), round(v.z)]);
    // Skip a calibration pose at the start (mocap often opens on a T-pose frame): at most 10 frames.
    let near_rest = |f: usize| { let p = b.pose(f); [r("r_upperarm"), r("l_upperarm")].iter().all(|&j| p.rot[j].angle_between(Quat::IDENTITY) < 5f32.to_radians()) };
    let mut start = (0..b.frames.len().min(10)).find(|&f| !near_rest(f)).unwrap_or(0);
    // Also skip opening frames that jump to the next one far faster than the clip ever moves (a half-blended
    // frame between the calibration pose and the take): more than 5x the median frame-to-frame change.
    let js = [r("r_upperarm"), r("l_upperarm"), r("r_thigh"), r("l_thigh"), m.chest];
    let change = |f: usize| { let (p, q) = (b.pose(f), b.pose(f + 1)); js.iter().map(|&j| p.rot[j].angle_between(q.rot[j])).sum::<f32>() };
    if b.frames.len() > 20 {
        let mut all: Vec<f32> = (0..b.frames.len() - 1).map(change).collect();
        all.sort_by(f32::total_cmp);
        let med = all[all.len() / 2].max(1e-4);
        while start < 10 && change(start) > 5.0 * med { start += 1; }
    }

    // Ground: shift the hips so the lower ankle sits at R15's rest ankle height for most of the clip
    // (10th percentile of the lower ankle), whatever the mocap floor height was.
    let hip_y = rig.rest[LT].y + rig.c0[RUL].y;
    let rest_ankle_y = rig.rest[RLL].y + rig.c0[RF].y;
    let mut lows: Vec<f32> = (start..b.frames.len()).map(|f| {
        let p = b.pose(f);
        let dy = conv(p.pos[r("hips")] - root_rest).y * leg_s;
        ["r", "l"].iter().map(|s| hip_y + dy + conv(p.pos[r(&format!("{s}_foot"))] - p.pos[r(&format!("{s}_thigh"))]).y * leg_s).fold(f32::INFINITY, f32::min)
    }).collect();
    lows.sort_by(f32::total_cmp);
    let ground_shift = rest_ankle_y - lows[lows.len() / 10];

    // Stance: R15 hip joints are 1 stud apart, far wider than a person's, so hanging the mocap hip->ankle vector
    // from them splays the feet into a wide V. Measure how far outward each ankle usually sits (median, hips' own
    // frame) and take that off every frame: the usual stance is straight under the hips, steps and kicks stay.
    let splay = |f: usize, s: &str, sign: f32| {
        let p = b.pose(f);
        sign * (conv_q(p.rot[r("hips")]).inverse() * conv(p.pos[r(&format!("{s}_foot"))] - p.pos[r(&format!("{s}_thigh"))])).x * leg_s
    };
    let stance = [("r", 1.0), ("l", -1.0)].map(|(s, sign)| {
        let mut v: Vec<f32> = (start..b.frames.len()).map(|f| splay(f, s, sign)).collect();
        v.sort_by(f32::total_cmp);
        v[v.len() / 2].max(0.0) * sign
    });

    let mut keys = Vec::with_capacity(b.frames.len());
    for f in start..b.frames.len() {
        let p = b.pose(f);
        let qh = conv_q(p.rot[r("hips")]);
        let qc = conv_q(p.rot[m.chest]);
        let qn = conv_q(p.rot[r("head")]);
        let mut d = conv(p.pos[r("hips")] - root_rest) * leg_s;
        d.y += ground_shift;
        if !root_motion { d.x = 0.0; d.z = 0.0; }
        let hips_rot = qh;
        let chest = (qh.inverse() * qc).normalize();
        let head = (qc.inverse() * qn).normalize();

        // R15 torso for this frame, to hang the limbs from.
        let mut local = [Xf::ID; 16];
        local[LT] = Xf { r: hips_rot, p: d };
        local[UT] = Xf::rot(chest);
        let w = rig.forward(&local);

        let mut ch: BTreeMap<String, serde_json::Value> = BTreeMap::new();
        ch.insert("hips".into(), vec(from_rbx(d)));
        ch.insert("hips_rot".into(), deg(hips_rot));
        ch.insert("chest".into(), deg(chest));
        ch.insert("head".into(), deg(head));
        for (k, (s, side, ua, parent_t, thigh)) in [("r", "right", RUA, UT, RUL), ("l", "left", LUA, UT, LUL)].into_iter().enumerate() {
            // Arm: target = R15 shoulder + scaled mocap shoulder->wrist; pole = where the mocap elbow sticks out.
            let (sh, el, wr) = (p.pos[r(&format!("{s}_upperarm"))], p.pos[r(&format!("{s}_forearm"))], p.pos[r(&format!("{s}_hand"))]);
            // Direction from the mocap, distance from the mocap's own elbow angle on R15's arm lengths. Scaling the
            // mocap distance instead made a nearly straight arm flip its bend (8 to 26 deg in one frame): near full
            // reach a tiny distance change is a large bend change.
            // R15's shoulder, elbow and wrist points are not in line, so measure the distance on the real arm with the
            // elbow hinge (local X, bends forward) turned by the mocap bend.
            let bend = (el - sh).angle_between(wr - el);
            let dist = ((rig.c0[ua + 1] - rig.c1[ua]) + Quat::from_rotation_x(bend) * (rig.c0[ua + 2] - rig.c1[ua + 1])).length();
            let target = rig.pivot(&w[parent_t], ua) + conv(wr - sh).normalize_or_zero() * dist;
            ch.insert(format!("{side}_hand"), vec(from_rbx(target)));
            if let Some(pole) = bend_dir(sh, el, wr) {
                ch.insert(format!("{side}_elbow_pole"), vec(from_rbx(w[UT].r.inverse() * conv(pole))));
            }
            // Hand: the mocap wrist's turn since its rest pose, applied to an R15 hand laid the way R15's own straight
            // arm lies when aimed along the mocap's rest arm. R15's shoulder, elbow and wrist are not in line, so the
            // arm's shoulder-to-wrist line is used, not the hand's own axis (that left a 17 deg bend at a straight
            // wrist). Weapons follow the hand, so this is what aims the blade.
            let rest_dir = conv(rest.pos[r(&format!("{s}_hand"))] - rest.pos[r(&format!("{s}_upperarm"))]).normalize_or_zero();
            let r15_line = (rig.c0[ua + 1] - rig.c1[ua] + rig.c0[ua + 2] - rig.c1[ua + 1]).normalize();
            let laid = Quat::from_rotation_arc(r15_line, rest_dir);
            ch.insert(format!("{side}_hand_world_rot"), deg((conv_q(p.rot[r(&format!("{s}_hand"))]) * laid).normalize()));
            // Leg: target = R15 hip + scaled mocap hip->ankle; foot keeps the mocap foot's orientation.
            let (hp, kn, an) = (p.pos[r(&format!("{s}_thigh"))], p.pos[r(&format!("{s}_shin"))], p.pos[r(&format!("{s}_foot"))]);
            let target = rig.pivot(&w[LT], thigh) + conv(an - hp) * leg_s - w[LT].r * Vec3::new(stance[k], 0.0, 0.0);
            ch.insert(format!("{side}_foot"), vec(from_rbx(target)));
            if let Some(pole) = bend_dir(hp, kn, an) {
                ch.insert(format!("{side}_knee_pole"), vec(from_rbx(w[LT].r.inverse() * conv(pole))));
            }
            ch.insert(format!("{side}_foot_rot"), deg(conv_q(p.rot[r(&format!("{s}_foot"))])));
        }
        keys.push(Key { t: round((f - start) as f32 * b.frame_time), ease: Some("linear".into()), ch });
    }
    let length = round((b.frames.len() - start - 1).max(1) as f32 * b.frame_time);
    let bones = m.idx.iter().map(|(k, &i)| format!("{k}={}", b.joints[i].name)).collect::<Vec<_>>().join(" ") + &format!(" chest={}", b.joints[m.chest].name);
    let spec = Spec { name: name.into(), fps: 30.0, length, looped: false, keys, layers: vec![], prop: None };
    Ok((spec, Report { frames: b.frames.len() - start, fps: 1.0 / b.frame_time, scale: leg_s, facing, bones, skipped: start, ground_shift }))
}

/// Direction the middle joint sticks out from the line between the two ends (None when the limb is straight).
/// Which way the middle joint sticks out, only when the limb is clearly bent (over 15 deg): on a nearly straight
/// limb the direction is noise and flips between frames, which twisted the arm in a single frame. Frames left
/// without a pole key take it from the keys on either side.
fn bend_dir(a: Vec3, mid: Vec3, end: Vec3) -> Option<Vec3> {
    let line = end - a;
    if line.length_squared() < 1e-9 { return None; }
    if (mid - a).angle_between(end - mid) < POLE_MIN_BEND_DEG.to_radians() { return None; }
    let t = (mid - a).dot(line) / line.length_squared();
    let off = mid - (a + line * t);
    (off.length() > 1e-3 * line.length()).then(|| off.normalize())
}

pub const POLE_MIN_BEND_DEG: f32 = 15.0;

/// Channels `calm` shrinks: the body's sway, lean and twist, and how far the hands wander. Feet stay planted.
pub const CALM_CHANNELS: [&str; 6] = ["hips", "hips_rot", "chest", "head", "right_hand", "left_hand"];

/// Shrink movement toward the clip's usual pose (per-component median): 1 = unchanged, 0.4 = 40% of the motion.
/// For idles that sway, lean or gesture too much.
pub fn calm(spec: &mut Spec, f: f32) {
    for name in CALM_CHANNELS {
        let vals: Vec<Vec<f64>> = spec.keys.iter().filter_map(|k| k.ch.get(name)?.as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).collect())).collect();
        if vals.is_empty() { continue; }
        let med: Vec<f64> = (0..vals[0].len()).map(|i| { let mut c: Vec<f64> = vals.iter().map(|v| v[i]).collect(); c.sort_by(f64::total_cmp); c[c.len() / 2] }).collect();
        for k in spec.keys.iter_mut() {
            if let Some(serde_json::Value::Array(a)) = k.ch.get_mut(name) {
                for (i, x) in a.iter_mut().enumerate() {
                    if let Some(v) = x.as_f64() { *x = serde_json::json!(round((med[i] + (v - med[i]) * f as f64) as f32)); }
                }
            }
        }
    }
}

fn round(x: f32) -> f32 { (x * 10000.0).round() / 10000.0 }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solve::bake;

    /// A Mixamo-style skeleton in centimetres, Y up, facing +Z (character's left is +X), T-pose at rest.
    fn fixture(frames: &[&[(&str, &str, f32)]]) -> String {
        let joints: [(&str, Option<&str>, [f32; 3]); 22] = [
            ("Hips", None, [0.0, 100.0, 0.0]), ("Spine", Some("Hips"), [0.0, 10.0, 0.0]), ("Spine1", Some("Spine"), [0.0, 10.0, 0.0]),
            ("Spine2", Some("Spine1"), [0.0, 10.0, 0.0]), ("Neck", Some("Spine2"), [0.0, 15.0, 0.0]), ("Head", Some("Neck"), [0.0, 10.0, 0.0]),
            ("LeftShoulder", Some("Spine2"), [5.0, 10.0, 0.0]), ("LeftArm", Some("LeftShoulder"), [10.0, 0.0, 0.0]),
            ("LeftForeArm", Some("LeftArm"), [28.0, 0.0, 0.0]), ("LeftHand", Some("LeftForeArm"), [25.0, 0.0, 0.0]),
            ("RightShoulder", Some("Spine2"), [-5.0, 10.0, 0.0]), ("RightArm", Some("RightShoulder"), [-10.0, 0.0, 0.0]),
            ("RightForeArm", Some("RightArm"), [-28.0, 0.0, 0.0]), ("RightHand", Some("RightForeArm"), [-25.0, 0.0, 0.0]),
            ("LeftUpLeg", Some("Hips"), [9.0, -5.0, 0.0]), ("LeftLeg", Some("LeftUpLeg"), [0.0, -45.0, 0.0]),
            ("LeftFoot", Some("LeftLeg"), [0.0, -42.0, 0.0]), ("LeftToeBase", Some("LeftFoot"), [0.0, -5.0, 12.0]),
            ("RightUpLeg", Some("Hips"), [-9.0, -5.0, 0.0]), ("RightLeg", Some("RightUpLeg"), [0.0, -45.0, 0.0]),
            ("RightFoot", Some("RightLeg"), [0.0, -42.0, 0.0]), ("RightToeBase", Some("RightFoot"), [0.0, -5.0, 12.0]),
        ];
        let mut s = String::from("HIERARCHY\n");
        fn write(s: &mut String, joints: &[(&str, Option<&str>, [f32; 3])], i: usize, depth: usize) {
            let (n, parent, o) = joints[i];
            let pad = "  ".repeat(depth);
            s.push_str(&format!("{pad}{} {n}\n{pad}{{\n{pad}  OFFSET {} {} {}\n", if parent.is_none() { "ROOT" } else { "JOINT" }, o[0], o[1], o[2]));
            s.push_str(&format!("{pad}  CHANNELS {}\n", if parent.is_none() { "6 Xposition Yposition Zposition Zrotation Xrotation Yrotation" } else { "3 Zrotation Xrotation Yrotation" }));
            let kids: Vec<usize> = (0..joints.len()).filter(|&k| joints[k].1 == Some(n)).collect();
            if kids.is_empty() { s.push_str(&format!("{pad}  End Site\n{pad}  {{\n{pad}    OFFSET 0 5 0\n{pad}  }}\n")); }
            for k in kids { write(s, joints, k, depth + 1); }
            s.push_str(&format!("{pad}}}\n"));
        }
        write(&mut s, &joints, 0, 0);
        s.push_str(&format!("MOTION\nFrames: {}\nFrame Time: 0.0333333\n", frames.len()));
        // Channel order in the file is the depth-first order write() used.
        let mut order = Vec::new();
        fn dfs(joints: &[(&str, Option<&str>, [f32; 3])], i: usize, out: &mut Vec<usize>) {
            out.push(i);
            for k in 0..joints.len() { if joints[k].1 == Some(joints[i].0) { dfs(joints, k, out); } }
        }
        dfs(&joints, 0, &mut order);
        for f in frames {
            let mut row = Vec::new();
            for &i in &order {
                let (n, parent, o) = joints[i];
                let names: &[&str] = if parent.is_none() { &["Xposition", "Yposition", "Zposition", "Zrotation", "Xrotation", "Yrotation"] } else { &["Zrotation", "Xrotation", "Yrotation"] };
                for (ci, cn) in names.iter().enumerate() {
                    let base = if parent.is_none() && ci < 3 { o[ci] } else { 0.0 };
                    row.push(f.iter().find(|(j, c, _)| *j == n && c == cn).map(|x| x.2).unwrap_or(base));
                }
            }
            s.push_str(&row.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(" "));
            s.push('\n');
        }
        s
    }

    /// Retarget one pose and return the solved R15 joint pivots in spec space.
    fn solve(pose: &[(&str, &str, f32)]) -> (crate::solve::Frame, Rig) {
        let rig = Rig::r15();
        let b = Bvh::parse(&fixture(&[pose])).unwrap();
        let (spec, _) = retarget(&rig, &b, "t", false).unwrap();
        let f = bake(&rig, &spec).remove(0);
        (f, rig)
    }
    fn wrist(f: &crate::solve::Frame, rig: &Rig, la: usize, h: usize) -> Vec3 { from_rbx(f.world[la].point(rig.c0[h])) }

    #[test]
    fn t_pose_maps_to_arms_out_sideways_and_standing() {
        let (f, rig) = solve(&[]);
        let (rw, lw) = (wrist(&f, &rig, RLA, RH), wrist(&f, &rig, LLA, LH));
        assert!(rw.x > 2.2 && lw.x < -2.2, "T-pose hands should be far out to the sides: right {rw}, left {lw}");
        assert!((rw.y - 0.85).abs() < 0.3, "at shoulder height: {rw}");
        assert!((f.world[LT].p - rig.rest[LT]).length() < 0.05, "hips stay at R15 standing height");
        assert!(f.reach.iter().all(|&m| m < 0.01), "{:?}", f.reach);
    }
    #[test]
    fn right_arm_forward_stays_right_and_goes_forward() {
        let (f, rig) = solve(&[("RightArm", "Yrotation", 90.0)]);
        let rw = wrist(&f, &rig, RLA, RH);
        assert!(rw.z > 1.2, "right hand should be in front: {rw}");
        assert!(rw.x > 0.4, "and still on the right: {rw}");
        assert!(wrist(&f, &rig, LLA, LH).x < -2.2, "left arm untouched");
    }
    #[test]
    fn left_arm_up_goes_up_on_the_left() {
        let (f, rig) = solve(&[("LeftArm", "Zrotation", 90.0)]);
        let lw = wrist(&f, &rig, LLA, LH);
        // R15's shoulder pivot is at the arm's inner edge, so a straight-up arm would pass through the head box;
        // the solver's clearance opens it into a V, as R15 animations do.
        assert!(lw.y > 1.6 && lw.x < -1.2, "left hand should be high and out on the left: {lw}");
    }
    #[test]
    fn spine_bend_forward_is_chest_pitch_forward() {
        let rig = Rig::r15();
        let b = Bvh::parse(&fixture(&[&[("Spine", "Xrotation", 30.0)]])).unwrap();
        let (spec, _) = retarget(&rig, &b, "t", false).unwrap();
        let chest = spec.track("chest", Vec3::ZERO).at(0.0).unwrap();
        assert!((chest.x - 30.0).abs() < 1.0 && chest.y.abs() < 1.0 && chest.z.abs() < 1.0, "chest {chest}");
    }
    #[test]
    fn head_turned_right_is_head_yaw_right() {
        let rig = Rig::r15();
        let b = Bvh::parse(&fixture(&[&[("Head", "Yrotation", -45.0)]])).unwrap();
        let (spec, _) = retarget(&rig, &b, "t", false).unwrap();
        let head = spec.track("head", Vec3::ZERO).at(0.0).unwrap();
        assert!((head.y - 45.0).abs() < 1.0, "head {head}");
    }
    #[test]
    fn right_leg_raised_forward_lifts_the_right_foot_forward() {
        let (f, rig) = solve(&[("RightUpLeg", "Xrotation", -60.0)]);
        let ra = from_rbx(f.world[RLL].point(rig.c0[RF]));
        let la = from_rbx(f.world[LLL].point(rig.c0[LF]));
        assert!(ra.z > 0.9 && ra.y > -2.5 && ra.x > 0.2, "right ankle forward and up: {ra}");
        assert!((la.y - -2.93).abs() < 0.05 && la.z.abs() < 0.05, "left ankle planted: {la}");
    }
    #[test]
    fn humanik_prefixed_names_are_found() {
        let text = fixture(&[&[]]).replace("Hips", "Character1_Hips").replace("Spine", "Character1_Spine").replace("Neck", "Character1_Neck")
            .replace("Head", "Character1_Head").replace("Left", "Character1_Left").replace("Right", "Character1_Right");
        let b = Bvh::parse(&text).unwrap();
        let m = map_bones(&b).unwrap();
        assert_eq!(b.joints[m.idx["l_forearm"]].name, "Character1_LeftForeArm");
        assert_eq!(b.joints[m.idx["l_upperarm"]].name, "Character1_LeftArm");
        assert_eq!(b.joints[m.idx["r_shin"]].name, "Character1_RightLeg");
        assert_eq!(b.joints[m.chest].name, "Character1_Spine2");
    }
    #[test]
    fn style100_names_are_mapped() {
        // 100STYLE calls the upper arm "RightShoulder" and the thigh "RightHip"; its collarbone is "RightCollar".
        let mut text = fixture(&[&[]]);
        for side in ["Right", "Left"] {
            for (a, b) in [("Shoulder", "Collar"), ("Arm", "Shoulder"), ("ForeArm", "Elbow"), ("Hand", "Wrist"),
                           ("UpLeg", "Hip"), ("Leg", "Knee"), ("Foot", "Ankle")] {
                text = text.replace(&format!(" {side}{a}\n"), &format!(" {side}{b}\n"));
            }
        }
        let b = Bvh::parse(&text).unwrap();
        let m = map_bones(&b).unwrap();
        for (role, name) in [("r_upperarm", "RightShoulder"), ("r_forearm", "RightElbow"), ("r_hand", "RightWrist"),
                             ("l_thigh", "LeftHip"), ("l_shin", "LeftKnee"), ("l_foot", "LeftAnkle")] {
            assert_eq!(b.joints[m.idx[role]].name, name, "{role}");
        }
    }
    #[test]
    fn mixamo_collarbone_is_not_taken_for_the_upper_arm() {
        let b = Bvh::parse(&fixture(&[&[]])).unwrap();
        assert_eq!(b.joints[map_bones(&b).unwrap().idx["r_upperarm"]].name, "RightArm");
    }
    #[test]
    fn opening_t_pose_frame_is_skipped() {
        let rig = Rig::r15();
        let b = Bvh::parse(&fixture(&[&[], &[("RightArm", "Yrotation", 90.0)], &[("RightArm", "Yrotation", 80.0)]])).unwrap();
        let (spec, rep) = retarget(&rig, &b, "t", false).unwrap();
        assert_eq!(rep.skipped, 1);
        assert_eq!(spec.keys.len(), 2);
        let first = spec.track("right_hand", Vec3::ZERO).at(0.0).unwrap();
        assert!(first.z > 1.2, "first key should already be the arm-forward pose: {first}");
    }
    #[test]
    fn splayed_mocap_stance_stands_straight_under_the_hips() {
        // Both legs splayed outward the whole clip: R15 feet should end up under the hips (x = +-0.5), not wider.
        let pose: &[(&str, &str, f32)] = &[("RightUpLeg", "Zrotation", -12.0), ("LeftUpLeg", "Zrotation", 12.0)];
        let (f, rig) = solve(pose);
        let (ra, la) = (from_rbx(f.world[RLL].point(rig.c0[RF])), from_rbx(f.world[LLL].point(rig.c0[LF])));
        assert!((ra.x - 0.5).abs() < 0.05 && (la.x + 0.5).abs() < 0.05, "ankles should be under the hips: {ra} {la}");
    }
    #[test]
    fn elbow_bend_matches_the_mocap_whatever_its_arm_proportions() {
        // Short mocap forearm (28 then 8 units): scaling the shoulder->wrist distance gave R15 a different bend.
        let rig = Rig::r15();
        let text = fixture(&[&[("RightForeArm", "Zrotation", 20.0)]]).replace("OFFSET -25 0 0", "OFFSET -8 0 0");
        assert!(text.contains("OFFSET -8 0 0"));
        let (spec, _) = retarget(&rig, &Bvh::parse(&text).unwrap(), "t", false).unwrap();
        let f = bake(&rig, &spec).remove(0);
        let bend = f.local[RLA].r.angle_between(Quat::IDENTITY).to_degrees();
        assert!((bend - 20.0).abs() < 2.0, "R15 elbow bend {bend:.1} deg, mocap 20");
    }
    #[test]
    fn calm_shrinks_lean_toward_the_usual_pose() {
        let mut spec = Spec::parse(r#"{"name":"t","length":1,"keys":[{"t":0,"chest":[0,0,0]},{"t":0.5,"chest":[10,0,0]},{"t":1,"chest":[30,0,0]}]}"#).unwrap();
        calm(&mut spec, 0.5);
        let p: Vec<f64> = spec.keys.iter().map(|k| k.ch["chest"][0].as_f64().unwrap()).collect();
        assert_eq!(p, vec![5.0, 10.0, 20.0]);
    }
    #[test]
    fn wrist_bend_carries_over_to_the_r15_hand() {
        let (f, _) = solve(&[("RightHand", "Zrotation", 30.0)]);
        let bend = (f.world[RH].r * Vec3::NEG_Y).angle_between(f.world[RLA].r * Vec3::NEG_Y).to_degrees();
        assert!((bend - 30.0).abs() < 2.0, "R15 wrist bend {bend:.1} deg, mocap 30");
        let (f, _) = solve(&[]);
        let straight = (f.world[RH].r * Vec3::NEG_Y).angle_between(f.world[RLA].r * Vec3::NEG_Y).to_degrees();
        assert!(straight < 2.0, "a straight mocap wrist stays straight: {straight:.1}");
    }
    #[test]
    fn half_blended_opening_frame_is_skipped() {
        // Frame 0 halfway to the take, then a slow steady arm raise: frame 0 jumps far more than the clip moves.
        let rig = Rig::r15();
        let mut frames: Vec<Vec<(&str, &str, f32)>> = vec![vec![("RightArm", "Yrotation", 45.0)]];
        for i in 0..30 { frames.push(vec![("RightArm", "Yrotation", 90.0 + i as f32 * 0.5)]); }
        let refs: Vec<&[(&str, &str, f32)]> = frames.iter().map(|v| v.as_slice()).collect();
        let b = Bvh::parse(&fixture(&refs)).unwrap();
        let (_, rep) = retarget(&rig, &b, "t", false).unwrap();
        assert_eq!(rep.skipped, 1);
    }
    #[test]
    fn sunken_mocap_is_lifted_onto_the_ground() {
        // Hips 10 cm lower than rest with straight legs: the mocap feet sit under its own floor the whole clip.
        let rig = Rig::r15();
        let pose: &[(&str, &str, f32)] = &[("Hips", "Yposition", 90.0), ("RightArm", "Yrotation", 30.0)];
        let b = Bvh::parse(&fixture(&[pose, pose, pose])).unwrap();
        let (spec, rep) = retarget(&rig, &b, "t", false).unwrap();
        assert!(rep.ground_shift > 0.15, "should lift by about 10 cm scaled: {}", rep.ground_shift);
        let f = crate::solve::bake(&rig, &spec).remove(0);
        let ankle = from_rbx(f.world[RLL].point(rig.c0[RF]));
        assert!((ankle.y - -2.93).abs() < 0.02, "ankle back at rest height: {ankle}");
    }
    #[test]
    fn missing_bones_are_named() {
        let b = Bvh::parse(&fixture(&[&[]]).replace("RightHand", "RHandX")).unwrap();
        let e = map_bones(&b).err().unwrap();
        assert!(e.contains("r_hand"), "{e}");
    }
}
