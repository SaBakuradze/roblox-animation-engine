//! Automatic checks on baked frames. Every failure says what, where (time and frames) and how much,
//! in words the spec author can act on.
use crate::rig::*;
use crate::solve::{from_rbx, spec_euler, Frame};
use glam::{Quat, Vec3};

pub struct Fail { pub check: &'static str, pub msg: String }

pub const PEN_TOL: f32 = 0.1; // studs; the boxes are a little bigger than the R15 meshes
pub const GROUND_TOL: f32 = 0.05;
pub const REACH_TOL: f32 = 0.05;
pub const MAX_SPEED: f32 = 2000.0; // degrees per second at any joint
pub const POP_MIN: f32 = 400.0; // a one-frame spike must be at least this fast (deg/s) to count as a pop

pub const SEAM_GAP_DEG: f32 = 2.0;

pub fn all(rig: &Rig, frames: &[Frame], fps: f32) -> Vec<Fail> {
    let mut out = Vec::new();
    penetration(rig, frames, fps, &mut out);
    ground(rig, frames, fps, &mut out);
    limits(frames, fps, &mut out);
    pops(frames, fps, &mut out);
    reach(rig, frames, fps, &mut out);
    weapon(rig, frames, fps, &mut out);
    out
}

/// The placeholder weapon through the body (other than the hands holding it) or under the ground.
fn weapon(rig: &Rig, frames: &[Frame], fps: f32, out: &mut Vec<Fail>) {
    let Some(f0) = frames.first() else { return };
    for (k, piece) in f0.props.iter().enumerate() {
        for part in 1..16 {
            if f0.prop_hold.contains(&part) { continue; }
            let bad: Vec<(usize, f32)> = frames.iter().enumerate().filter_map(|(i, f)| {
                let b = &f.props[k];
                let o = Obb { c: b.xf.p, ax: [b.xf.r * Vec3::X, b.xf.r * Vec3::Y, b.xf.r * Vec3::Z], h: b.half };
                let d = separation(&o, &obb(rig, f, part)).0;
                (d > PEN_TOL).then_some((i, d))
            }).collect();
            if !bad.is_empty() { out.push(Fail { check: "weapon", msg: format!("weapon {} goes into {} at {}", piece.name, PARTS[part], spans(&bad, fps, " studs")) }); }
        }
        let under: Vec<(usize, f32)> = frames.iter().enumerate().filter_map(|(i, f)| {
            let b = &f.props[k];
            let o = Obb { c: b.xf.p, ax: [b.xf.r * Vec3::X, b.xf.r * Vec3::Y, b.xf.r * Vec3::Z], h: b.half };
            let d = rig.ground_y - lowest(&o);
            (d > GROUND_TOL).then_some((i, d))
        }).collect();
        if !under.is_empty() { out.push(Fail { check: "weapon", msg: format!("weapon {} goes under the ground at {} (fine only for a deliberate ground strike)", piece.name, spans(&under, fps, " studs")) }); }
    }
}

/// For loops: the last frame must be the first again, and joints must not change speed sharply going round.
pub fn seam(frames: &[Frame], fps: f32) -> Vec<Fail> {
    let mut out = Vec::new();
    let n = frames.len();
    if n < 3 { return out; }
    let (first, second, before, last) = (&frames[0], &frames[1], &frames[n - 2], &frames[n - 1]);
    for i in 1..16 {
        let joint = if i == LT { "Root (hips)".to_string() } else { format!("{} joint", PARTS[i]) };
        let gap = first.local[i].r.angle_between(last.local[i].r).to_degrees();
        if gap > SEAM_GAP_DEG { out.push(Fail { check: "loop_seam", msg: format!("{joint}: first and last frame differ by {gap:.1} deg") }); }
        let into = before.local[i].r.inverse() * last.local[i].r;
        let from = first.local[i].r.inverse() * second.local[i].r;
        let jolt = into.angle_between(from).to_degrees() * fps;
        if jolt > POP_MIN { out.push(Fail { check: "loop_seam", msg: format!("{joint}: speed changes by {jolt:.0} deg/s where the loop restarts") }); }
    }
    let gap = (first.local[LT].p - last.local[LT].p).length();
    if gap > 0.05 { out.push(Fail { check: "loop_seam", msg: format!("hips are {gap:.2} studs apart in the first and last frame") }); }
    out
}

/// "at t=0.40-0.47 s (frames 12-14), worst 0.21 studs at t=0.43" for one or more runs of bad frames.
fn spans(bad: &[(usize, f32)], fps: f32, unit: &str) -> String {
    let mut runs: Vec<(usize, usize, usize, f32)> = Vec::new(); // start, end, worst frame, worst value
    for &(i, v) in bad {
        match runs.last_mut() {
            Some(r) if r.1 + 1 == i => { r.1 = i; if v.abs() > r.3.abs() { r.2 = i; r.3 = v; } }
            _ => runs.push((i, i, i, v)),
        }
    }
    let t = |i: usize| i as f32 / fps;
    let parts: Vec<String> = runs.iter().take(3).map(|&(a, b, w, v)| {
        let when = if a == b { format!("t={:.2} s (frame {a})", t(a)) } else { format!("t={:.2}-{:.2} s (frames {a}-{b})", t(a), t(b)) };
        format!("{when}, worst {:.2}{unit} at t={:.2}", v, t(w))
    }).collect();
    let more = if runs.len() > 3 { format!(" and {} more spans", runs.len() - 3) } else { String::new() };
    parts.join("; ") + &more
}

pub struct Obb { c: Vec3, ax: [Vec3; 3], h: Vec3 }
pub fn obb_of(rig: &Rig, world: &[Xf; 16], i: usize) -> Obb {
    let r = world[i].r;
    Obb { c: world[i].p, ax: [r * Vec3::X, r * Vec3::Y, r * Vec3::Z], h: rig.size[i] * 0.5 }
}
fn obb(rig: &Rig, f: &Frame, i: usize) -> Obb { obb_of(rig, &f.world, i) }
/// Lowest point of a box (world y).
pub fn lowest(o: &Obb) -> f32 { o.c.y - (0..3).map(|j| o.ax[j].y.abs() * o.h[j]).sum::<f32>() }
/// Separating-axis test. Positive = overlap depth in studs (smallest push that separates them).
fn depth(a: &Obb, b: &Obb) -> f32 { separation(a, b).0 }
/// (overlap depth, unit axis to push `a` along to get out of `b`).
pub fn separation(a: &Obb, b: &Obb) -> (f32, Vec3) {
    let d = b.c - a.c;
    let mut axes: Vec<Vec3> = a.ax.iter().chain(b.ax.iter()).copied().collect();
    for x in a.ax { for y in b.ax { let c = x.cross(y); if c.length_squared() > 1e-6 { axes.push(c.normalize()); } } }
    let mut best = (f32::INFINITY, Vec3::X);
    for n in axes {
        let ra: f32 = (0..3).map(|i| a.ax[i].dot(n).abs() * a.h[i]).sum();
        let rb: f32 = (0..3).map(|i| b.ax[i].dot(n).abs() * b.h[i]).sum();
        let o = ra + rb - d.dot(n).abs();
        if o < best.0 { best = (o, if d.dot(n) > 0.0 { -n } else { n }); }
    }
    best
}

fn pairs() -> Vec<(usize, usize)> {
    let mut p = Vec::new();
    for (ua, la, h) in [(RUA, RLA, RH), (LUA, LLA, LH)] {
        for a in [ua, la, h] { for b in [UT, LT, HEAD] { if !(a == ua && b == UT) { p.push((a, b)); } } }
        for a in [la, h] { for b in [RUL, LUL, RLL, LLL] { p.push((a, b)); } }
    }
    for a in [RLA, RH] { for b in [LLA, LH] { p.push((a, b)); } }
    for a in [RUL, RLL, RF] { for b in [LUL, LLL, LF] { p.push((a, b)); } }
    p
}

fn penetration(rig: &Rig, frames: &[Frame], fps: f32, out: &mut Vec<Fail>) {
    // Both hands on one weapon: hands and forearms touching each other is the grip, not a fault.
    let two = frames.first().is_some_and(|f| f.prop_hold.contains(&RH) && f.prop_hold.contains(&LH));
    for (a, b) in pairs() {
        if two && [RH, RLA].contains(&a) && [LH, LLA].contains(&b) || two && [LH, LLA].contains(&a) && [RH, RLA].contains(&b) { continue; }
        let bad: Vec<(usize, f32)> = frames.iter().enumerate().filter_map(|(i, f)| {
            let d = depth(&obb(rig, f, a), &obb(rig, f, b));
            (d > PEN_TOL).then_some((i, d))
        }).collect();
        if !bad.is_empty() {
            out.push(Fail { check: "penetration", msg: format!("{} goes into {} at {}", PARTS[a], PARTS[b], spans(&bad, fps, " studs")) });
        }
    }
}

/// End parts (feet, hands, head, torso) by their box; knees and elbows by their joint point, because the shin and
/// forearm boxes overlap the foot and hand and would dip under the ground in an ordinary crouch.
fn ground(rig: &Rig, frames: &[Frame], fps: f32, out: &mut Vec<Fail>) {
    let lowest = |f: &Frame, i: usize| -> (f32, String) {
        match i {
            RLL | LLL | RLA | LLA => (f.world[i].point(rig.c1[i]).y, format!("{} joint", rig.joint[i])),
            _ => {
                (lowest(&obb(rig, f, i)), PARTS[i].to_string())
            }
        }
    };
    for i in [RF, LF, RH, LH, HEAD, UT, LT, RLL, LLL, RLA, LLA] {
        let bad: Vec<(usize, f32)> = frames.iter().enumerate().filter_map(|(k, f)| {
            let under = rig.ground_y - lowest(f, i).0;
            (under > GROUND_TOL).then_some((k, under))
        }).collect();
        if !bad.is_empty() {
            let what = lowest(&frames[bad[0].0], i).1;
            out.push(Fail { check: "ground", msg: format!("{what} goes under the ground at {}", spans(&bad, fps, " studs")) });
        }
    }
}

/// Twist about local X (degrees) and how far the rest of the rotation leaves that hinge (degrees).
fn hinge(q: Quat) -> (f32, f32) {
    let tw = Quat::from_xyzw(q.x, 0.0, 0.0, q.w).normalize();
    let ang = 2.0 * tw.x.atan2(tw.w);
    let ang = if ang > std::f32::consts::PI { ang - std::f32::consts::TAU } else if ang < -std::f32::consts::PI { ang + std::f32::consts::TAU } else { ang };
    let off = (q * tw.inverse()).normalize().angle_between(Quat::IDENTITY);
    (ang.to_degrees(), off.to_degrees())
}

fn limits(frames: &[Frame], fps: f32, out: &mut Vec<Fail>) {
    // Hinges: elbows bend forward only, knees backward only, and neither twists off its hinge.
    for (i, name, lo, hi, word) in [(RLA, "RightElbow", -5.0, 155.0, "bends backwards"), (LLA, "LeftElbow", -5.0, 155.0, "bends backwards"),
                                    (RLL, "RightKnee", -155.0, 5.0, "bends the wrong way"), (LLL, "LeftKnee", -155.0, 5.0, "bends the wrong way")] {
        let mut bend = Vec::new();
        let mut off = Vec::new();
        for (k, f) in frames.iter().enumerate() {
            let (a, o) = hinge(f.local[i].r);
            if a < lo || a > hi { bend.push((k, a)); }
            if o > 10.0 { off.push((k, o)); }
        }
        if !bend.is_empty() { out.push(Fail { check: "joint_limit", msg: format!("{name} {word} (allowed {lo}..{hi} deg) at {}", spans(&bend, fps, " deg")) }); }
        if !off.is_empty() { out.push(Fail { check: "joint_limit", msg: format!("{name} twists off its hinge (max 10 deg) at {}", spans(&off, fps, " deg")) }); }
    }
    // Ball joints: [pitch lo, pitch hi], yaw max, roll max, in spec terms.
    let rules: [(usize, &str, &str, f32, f32, f32, f32); 6] = [
        (HEAD, "Neck", "head", -60.0, 60.0, 80.0, 40.0),
        (UT, "Waist", "chest", -45.0, 70.0, 70.0, 40.0),
        (RH, "RightWrist", "right_hand_rot", -80.0, 80.0, 80.0, 80.0),
        (LH, "LeftWrist", "left_hand_rot", -80.0, 80.0, 80.0, 80.0),
        (RF, "RightAnkle", "right_foot_rot / leg angle", -50.0, 50.0, 50.0, 50.0),
        (LF, "LeftAnkle", "left_foot_rot / leg angle", -50.0, 50.0, 50.0, 50.0),
    ];
    for (i, name, ch, plo, phi, ymax, rmax) in rules {
        for (axis, lo, hi, label) in [(0, plo, phi, "pitch"), (1, -ymax, ymax, "yaw"), (2, -rmax, rmax, "roll")] {
            let bad: Vec<(usize, f32)> = frames.iter().enumerate().filter_map(|(k, f)| {
                let v = spec_euler(f.local[i].r)[axis];
                (v < lo || v > hi).then_some((k, v))
            }).collect();
            if !bad.is_empty() {
                out.push(Fail { check: "joint_limit", msg: format!("{name} {label} outside {lo}..{hi} deg (channel {ch}) at {}", spans(&bad, fps, " deg")) });
            }
        }
    }
}

fn pops(frames: &[Frame], fps: f32, out: &mut Vec<Fail>) {
    if frames.len() < 2 { return; }
    for i in 1..16 {
        let speed: Vec<f32> = frames.windows(2).map(|w| w[0].local[i].r.angle_between(w[1].local[i].r).to_degrees() * fps).collect();
        let mut fast = Vec::new();
        let mut spike = Vec::new();
        for (k, &s) in speed.iter().enumerate() {
            if s > MAX_SPEED { fast.push((k + 1, s)); }
            let before = if k > 0 { speed[k - 1] } else { 0.0 };
            let after = speed.get(k + 1).copied().unwrap_or(0.0);
            if s > POP_MIN && s > 3.0 * before.max(after) { spike.push((k + 1, s)); }
        }
        let joint = if i == LT { "Root (hips)".to_string() } else { format!("{} joint", PARTS[i]) };
        if !fast.is_empty() { out.push(Fail { check: "pop", msg: format!("{joint} turns faster than {MAX_SPEED} deg/s at {}", spans(&fast, fps, " deg/s")) }); }
        if !spike.is_empty() { out.push(Fail { check: "pop", msg: format!("{joint} snaps in a single frame (3x faster than the frames around it) at {}", spans(&spike, fps, " deg/s")) }); }
    }
    let jumps: Vec<(usize, f32)> = frames.windows(2).enumerate().filter_map(|(k, w)| {
        let d = (w[1].local[LT].p - w[0].local[LT].p).length();
        (d > 1.0).then_some((k + 1, d))
    }).collect();
    if !jumps.is_empty() { out.push(Fail { check: "pop", msg: format!("hips jump more than 1 stud in one frame at {}", spans(&jumps, fps, " studs")) }); }
}

fn reach(rig: &Rig, frames: &[Frame], fps: f32, out: &mut Vec<Fail>) {
    for (k, (ch, upper, parent)) in [("right_hand", RUA, UT), ("left_hand", LUA, UT), ("right_foot", RUL, LT), ("left_foot", LUL, LT)].into_iter().enumerate() {
        let bad: Vec<(usize, f32)> = frames.iter().enumerate().filter_map(|(i, f)| (f.reach[k] > REACH_TOL).then_some((i, f.reach[k]))).collect();
        if let Some(&(i0, _)) = bad.first() {
            let pivot = from_rbx(rig.pivot(&frames[i0].world[parent], upper));
            out.push(Fail { check: "reach", msg: format!(
                "{ch} target is out of reach at {} (at t={:.2} the joint it hangs from is at [{:.2}, {:.2}, {:.2}]; keep the target closer to it)",
                spans(&bad, fps, " studs"), i0 as f32 / fps, pivot.x, pivot.y, pivot.z) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solve::bake;
    use crate::spec::Spec;
    fn run(keys: &str) -> Vec<Fail> {
        let rig = Rig::r15();
        let s = Spec::parse(&format!(r#"{{"name":"t","length":1,"keys":[{keys}]}}"#)).unwrap();
        all(&rig, &bake(&rig, &s), s.fps)
    }
    fn has(f: &[Fail], check: &str, word: &str) -> bool { f.iter().any(|x| x.check == check && x.msg.contains(word)) }

    fn looped(keys: &str) -> Vec<Fail> {
        let rig = Rig::r15();
        let s = Spec::parse(&format!(r#"{{"name":"t","length":1,"loop":true,"keys":[{keys}]}}"#)).unwrap();
        seam(&bake(&rig, &s), s.fps)
    }
    #[test]
    fn loop_that_does_not_return_to_its_start_fails() {
        assert!(has(&looped(r#"{"t":0},{"t":1,"chest":[30,0,0]}"#), "loop_seam", "first and last frame differ"));
        assert!(looped(r#"{"t":0},{"t":0.5,"chest":[10,0,0]},{"t":1,"chest":[0,0,0]}"#).is_empty());
    }
    #[test]
    fn loop_that_changes_speed_at_the_seam_fails() {
        // Same pose at both ends, but it arrives at 900 deg/s and leaves at rest.
        let f = looped(r#"{"t":0,"ease":"hold","chest":[0,0,0]},{"t":0.9,"ease":"linear","chest":[-90,0,0]},{"t":1,"chest":[0,0,0]}"#);
        assert!(has(&f, "loop_seam", "speed changes"), "{:?}", f.iter().map(|x| &x.msg).collect::<Vec<_>>());
    }
    #[test]
    fn clearance_pushes_wrap_around_the_loop_seam() {
        // The hand goes into the chest only just before the loop restarts: the eased push must carry into the first frames.
        let rig = Rig::r15();
        let push_at_start = |looped: bool| {
            let keys = r#"{"t":0,"ease":"linear","right_hand":[1.8,0.2,1.0]},{"t":0.867,"ease":"linear","right_hand":[1.8,0.2,1.0]},{"t":0.933,"ease":"linear","right_hand":[0.5,0.3,0.4]},{"t":0.967,"ease":"linear","right_hand":[1.8,0.2,1.0]},{"t":1,"right_hand":[1.8,0.2,1.0]}"#;
            let s = Spec::parse(&format!(r#"{{"name":"t","length":1,"loop":{looped},"keys":[{keys}]}}"#)).unwrap();
            bake(&rig, &s)[1].push[0].length()
        };
        assert!(push_at_start(false) < 1e-4, "a one-shot has no reason to push at the start");
        assert!(push_at_start(true) > 0.01, "a loop must ease the push through the restart: {}", push_at_start(true));
    }

    fn with_prop(prop: &str, keys: &str) -> (Vec<Fail>, Vec<Frame>) {
        let rig = Rig::r15();
        let s = Spec::parse(&format!(r#"{{"name":"t","length":1,"prop":{prop},"keys":[{keys}]}}"#)).unwrap();
        let fr = bake(&rig, &s);
        (all(&rig, &fr, s.fps), fr)
    }
    #[test]
    fn sword_in_a_relaxed_hand_points_forward_and_passes() {
        let (f, fr) = with_prop(r#"{"kind":"sword"}"#, r#"{"t":0}"#);
        assert!(f.is_empty(), "{:?}", f.iter().map(|x| &x.msg).collect::<Vec<_>>());
        let blade = fr[0].props.iter().find(|b| b.name == "Blade").unwrap();
        let hand = fr[0].world[RH].p;
        assert!(blade.xf.p.z < hand.z - 1.5, "blade should stick out forward (Roblox -z): blade {} hand {}", blade.xf.p, hand);
    }
    #[test]
    fn blade_through_the_body_fails() {
        // Hand turned 90 deg inward: the blade crosses in front of the legs at hand height, through them.
        let (f, _) = with_prop(r#"{"kind":"sword"}"#, r#"{"t":0,"right_hand_rot":[0,-90,0]}"#);
        assert!(has(&f, "weapon", "Blade goes into"), "{:?}", f.iter().map(|x| &x.msg).collect::<Vec<_>>());
        let (f, _) = with_prop(r#"{"kind":"sword"}"#, r#"{"t":0,"right_hand_rot":[90,0,0]}"#);
        assert!(has(&f, "weapon", "under the ground"), "{:?}", f.iter().map(|x| &x.msg).collect::<Vec<_>>());
    }
    #[test]
    fn a_real_weapon_model_is_held_the_same_way_round() {
        // One part 2 studs toward the tip and one off the edge side: forward, and below the hand, when the arm hangs.
        let cube = |name: &str, c: [f32; 3]| {
            let v: Vec<String> = (0..8).map(|i| format!("[{},{},{}]", c[0] + if i & 1 > 0 { 0.1 } else { -0.1 }, c[1] + if i & 2 > 0 { 0.1 } else { -0.1 }, c[2] + if i & 4 > 0 { 0.1 } else { -0.1 })).collect();
            format!(r#"{{"name":"{name}","finish":"plain","verts":[{}],"tris":[[0,1,3]],"colors":[[200,200,200]]}}"#, v.join(","))
        };
        let path = std::env::temp_dir().join("anim_test_weapon_mesh.json");
        std::fs::write(&path, format!(r#"{{"parts":[{},{}]}}"#, cube("tip", [0.0, 2.0, 0.0]), cube("edge", [1.0, 0.0, 0.0]))).unwrap();
        let (_, fr) = with_prop(&format!(r#"{{"asset":"{}"}}"#, path.display().to_string().replace('\\', "/")), r#"{"t":0}"#);
        let hand = fr[0].world[RH].p;
        let at = |n: &str| fr[0].props.iter().find(|b| b.name == n).unwrap().xf.p;
        assert!(at("tip").z < hand.z - 1.8 && (at("tip").y - hand.y).abs() < 0.3, "tip goes forward: {} from hand {hand}", at("tip"));
        assert!(at("edge").y < hand.y - 0.8, "the edge side faces down the arm: {} from hand {hand}", at("edge"));
        assert!(fr[0].props.iter().all(|b| b.tris.is_some()), "the real triangles are carried for the previews");
    }
    #[test]
    fn two_handed_hammer_puts_the_left_hand_on_the_haft() {
        // Hands together in front of the chest, hammer upright. R15 arms reach only about 1.66 studs from the
        // shoulder, so a two-handed grip has to sit near the middle of the body.
        let (f, fr) = with_prop(r#"{"kind":"hammer","hand":"both"}"#, r#"{"t":0,"right_hand":[0.2,0.6,1.1]}"#);
        let fr0 = &fr[0];
        assert!(fr0.reach[1] < 0.05, "left wrist should reach the second grip, miss {}", fr0.reach[1]);
        let (r, l) = (fr0.world[RH].p, fr0.world[LH].p);
        assert!((r - l).length() > 0.3 && (r - l).length() < 0.8, "hands next to each other on the haft: {}", (r - l).length());
        assert!(!f.iter().any(|x| x.msg.contains("goes into LeftHand") || x.msg.contains("yaw outside")), "{:?}", f.iter().map(|x| &x.msg).collect::<Vec<_>>());
    }

    #[test]
    fn rest_pose_passes_everything() {
        let f = run(r#"{"t":0}"#);
        assert!(f.is_empty(), "{:?}", f.iter().map(|x| &x.msg).collect::<Vec<_>>());
    }
    #[test]
    fn hand_through_chest_fails() {
        // The solver's clearance pushes arms out of the body, so break a baked frame directly (as bad data could).
        let rig = Rig::r15();
        let s = Spec::parse(r#"{"name":"t","length":0.1,"keys":[{"t":0}]}"#).unwrap();
        let mut fr = bake(&rig, &s);
        for f in fr.iter_mut() { f.world[RLA].p = f.world[UT].p + Vec3::new(0.3, 0.0, 0.0); }
        assert!(has(&all(&rig, &fr, s.fps), "penetration", "RightLowerArm goes into UpperTorso"));
    }
    #[test]
    fn foot_under_ground_fails() {
        // The solver lifts feet onto the ground, so break a baked frame directly (as bad data could).
        let rig = Rig::r15();
        let s = Spec::parse(r#"{"name":"t","length":0.1,"keys":[{"t":0}]}"#).unwrap();
        let mut fr = bake(&rig, &s);
        for f in fr.iter_mut() { f.world[RF].p.y -= 0.4; }
        assert!(has(&all(&rig, &fr, s.fps), "ground", "RightFoot"));
    }
    #[test]
    fn deep_crouch_is_not_under_ground_but_knee_through_floor_is() {
        let crouch = run(r#"{"t":0},{"t":0.5,"hips":[0,-0.9,0]}"#);
        assert!(!crouch.iter().any(|x| x.check == "ground"), "{:?}", crouch.iter().map(|x| &x.msg).collect::<Vec<_>>());
        let kneel = run(r#"{"t":0},{"t":0.5,"hips":[0,-1.4,0],"right_foot":[0.5,-2.95,-1.2],"right_knee_pole":[0,-1,0.3]}"#);
        assert!(has(&kneel, "ground", "RightKnee joint"), "{:?}", kneel.iter().map(|x| &x.msg).collect::<Vec<_>>());
    }
    #[test]
    fn unreachable_hand_fails() {
        assert!(has(&run(r#"{"t":0},{"t":0.5,"right_hand":[5,0,0]}"#), "reach", "right_hand"));
    }
    #[test]
    fn one_frame_snap_fails() {
        assert!(has(&run(r#"{"t":0,"ease":"hold","chest":[0,0,0]},{"t":0.5,"ease":"hold","chest":[0,60,0]}"#), "pop", "UpperTorso"));
    }
    #[test]
    fn overturned_neck_fails() {
        assert!(has(&run(r#"{"t":0},{"t":0.5,"head":[0,120,0]}"#), "joint_limit", "Neck yaw"));
    }
    #[test]
    fn backwards_elbow_fails() {
        // The solver never bends an elbow backwards, so break a baked frame directly (as retargeted data could).
        let rig = Rig::r15();
        let s = Spec::parse(r#"{"name":"t","length":0.1,"keys":[{"t":0}]}"#).unwrap();
        let mut fr = bake(&rig, &s);
        for f in fr.iter_mut() { f.local[RLA] = Xf::rot(Quat::from_rotation_x((-40f32).to_radians())); f.world = rig.forward(&f.local); }
        assert!(has(&all(&rig, &fr, s.fps), "joint_limit", "RightElbow bends backwards"));
    }
    #[test]
    fn smooth_swing_does_not_pop() {
        let f = run(r#"{"t":0},{"t":0.5,"chest":[0,40,0]},{"t":1,"chest":[0,-40,0]}"#);
        assert!(!f.iter().any(|x| x.check == "pop"), "{:?}", f.iter().map(|x| &x.msg).collect::<Vec<_>>());
    }
}
