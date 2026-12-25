//! Spec -> joint transforms for every frame. Hands and feet by two-bone IK with fixed hinge axes.
use crate::rig::*;
use crate::spec::{Spec, Track};
use glam::{EulerRot, Quat, Vec3};

pub const ELBOW_MAX_DEG: f32 = 150.0;
pub const KNEE_MAX_DEG: f32 = 150.0;
/// Default bend directions in spec space: elbows point back, knees point forward.
pub const ELBOW_POLE: Vec3 = Vec3::new(0.0, 0.0, -1.0);
pub const KNEE_POLE: Vec3 = Vec3::new(0.0, 0.0, 1.0);
/// Arm clearance: overlap (studs) the solver allows before pushing the hand out, and how many re-solves it may do.
pub const CLEAR_MARGIN: f32 = 0.03;
pub const CLEAR_ITERS: usize = 10;
/// Bend angle at which the pole takes full effect (it fades in from 0 deg).
pub const POLE_FULL_DEG: f32 = 30.0;

/// One baked frame.
pub struct Frame {
    pub t: f32,
    pub local: [Xf; 16],
    pub world: [Xf; 16],
    /// IK miss in studs: right hand, left hand, right foot, left foot.
    pub reach: [f32; 4],
    /// How far clearance moved each target (right hand, left hand, right foot, left foot), Roblox space.
    pub push: [Vec3; 4],
    /// The placeholder weapon's boxes, character space (empty without a prop).
    pub props: Vec<crate::prop::PropBox>,
    /// Body parts allowed to touch the weapon: the holding hands and their forearms.
    pub prop_hold: Vec<usize>,
}

/// Clearance smoothing window, seconds each side: pushes are widened then averaged over it so they ease in and out.
pub const PUSH_SMOOTH_S: f32 = 0.1;
/// Rounds of clearance-then-smooth (each catches what the last smoothed pass still left overlapping).
pub const CLEAR_PASSES: usize = 1;
/// Most a foot is pushed sideways to keep the legs apart, studs.
pub const LEG_PUSH_MAX: f32 = 0.5;

/// Spec-space position (z forward) -> Roblox character space (z backward).
pub fn to_rbx(v: Vec3) -> Vec3 { Vec3::new(v.x, v.y, -v.z) }
pub fn from_rbx(v: Vec3) -> Vec3 { Vec3::new(v.x, v.y, -v.z) }

/// Degrees [pitch, yaw, roll]: pitch>0 bends forward, yaw>0 turns right, roll>0 tilts right.
pub fn euler(d: Vec3) -> Quat {
    Quat::from_euler(EulerRot::YXZ, -d.y.to_radians(), -d.x.to_radians(), -d.z.to_radians())
}
/// Inverse of `euler`: rotation -> spec degrees [pitch, yaw, roll].
pub fn spec_euler(q: Quat) -> [f32; 3] {
    let (y, x, z) = q.to_euler(EulerRot::YXZ);
    [-x.to_degrees(), -y.to_degrees(), -z.to_degrees()]
}

struct Tracks {
    hips: Track, hips_rot: Track, chest: Track, head: Track,
    hand: [Track; 2], hand_rot: [Track; 2], hand_world_rot: [Track; 2], foot: [Track; 2], foot_rot: [Track; 2],
    elbow_pole: [Track; 2], knee_pole: [Track; 2],
    prop: Option<(crate::prop::Kind, String)>,
}

pub fn bake(rig: &Rig, spec: &Spec) -> Vec<Frame> {
    // Every channel starts from its rest value at t=0 unless keyed there.
    let z = Vec3::ZERO;
    let tk = |n: &str, d: Vec3| spec.track(n, d);
    let wrist = |la: usize, h: usize| from_rbx(rig.rest[la] + rig.c0[h]);
    let ankle = |ll: usize, f: usize| from_rbx(rig.rest[ll] + rig.c0[f]);
    let tr = Tracks {
        hips: tk("hips", z), hips_rot: tk("hips_rot", z), chest: tk("chest", z), head: tk("head", z),
        hand: [tk("right_hand", wrist(RLA, RH)), tk("left_hand", wrist(LLA, LH))],
        hand_rot: [tk("right_hand_rot", z), tk("left_hand_rot", z)],
        hand_world_rot: [tk("right_hand_world_rot", z), tk("left_hand_world_rot", z)],
        foot: [tk("right_foot", ankle(RLL, RF)), tk("left_foot", ankle(LLL, LF))],
        foot_rot: [tk("right_foot_rot", z), tk("left_foot_rot", z)],
        elbow_pole: [tk("right_elbow_pole", ELBOW_POLE), tk("left_elbow_pole", ELBOW_POLE)],
        knee_pole: [tk("right_knee_pole", KNEE_POLE), tk("left_knee_pole", KNEE_POLE)],
        prop: spec.prop.as_ref().and_then(|p| crate::prop::load(&p.kind, p.asset.as_deref()).ok().map(|k| (k, p.hand.clone()))),
    };
    let times: Vec<f32> = (0..spec.frames()).map(|i| (i as f32 / spec.fps).min(spec.length)).collect();
    // Clearance runs per frame, so its pushes switch on and off between frames and snap limbs. Instead: solve with
    // clearance, keep only what it added beyond the current offsets, widen that to the largest nearby and average it
    // (eases in and out, full size at its peak), add it to the offsets, repeat. The final pass applies the smoothed
    // offsets with no per-frame clearance of its own.
    let n = times.len() as isize;
    let w = (PUSH_SMOOTH_S * spec.fps).round().max(1.0) as isize;
    let mut add = vec![[Vec3::ZERO; 4]; times.len()];
    for _ in 0..CLEAR_PASSES {
        let fr: Vec<Frame> = times.iter().zip(&add).map(|(&t, &a)| pose(rig, &tr, t, a, true)).collect();
        let extra: Vec<[Vec3; 4]> = fr.iter().zip(&add).map(|(f, a)| [0, 1, 2, 3].map(|k| f.push[k] - a[k])).collect();
        if extra.iter().all(|e| e.iter().all(|p| p.length_squared() < 1e-8)) { break; }
        // In a loop the last frame is the first again, so neighbours wrap around the seam.
        let at = |i: isize| (if spec.looped && n > 1 { i.rem_euclid(n - 1) } else { i.clamp(0, n - 1) }) as usize;
        let pick = |i: isize| &extra[at(i)];
        let widened: Vec<[Vec3; 4]> = (0..n).map(|i| [0, 1, 2, 3].map(|k| {
            (-w..=w).map(|d| pick(i + d)[k]).max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).unwrap()
        })).collect();
        for i in 0..n {
            for k in 0..4 {
                add[i as usize][k] += (-w..=w).map(|d| widened[at(i + d)][k]).sum::<Vec3>() / (2 * w + 1) as f32;
            }
        }
    }
    times.iter().zip(&add).map(|(&t, &a)| pose(rig, &tr, t, a, false)).collect()
}

fn pose(rig: &Rig, tr: &Tracks, t: f32, add: [Vec3; 4], clear: bool) -> Frame {
    let z = Vec3::ZERO;
    let at = |k: &Track| k.at(t);
    let mut local = [Xf::ID; 16];
    let mut world = [Xf::ID; 16];
    let mut reach = [0.0; 4];
    let mut push = [Vec3::ZERO; 4];

    local[LT] = Xf { r: euler(at(&tr.hips_rot).unwrap_or(z)), p: to_rbx(at(&tr.hips).unwrap_or(z)) };
    world[LT] = rig.child(&world[HRP], LT, &local[LT]);
    local[UT] = Xf::rot(euler(at(&tr.chest).unwrap_or(z)));
    world[UT] = rig.child(&world[LT], UT, &local[UT]);
    local[HEAD] = Xf::rot(euler(at(&tr.head).unwrap_or(z)));
    world[HEAD] = rig.child(&world[UT], HEAD, &local[HEAD]);

    // Arms: IK only when a hand target is keyed; otherwise they hang. Clearance: if the solved arm goes into the
    // torso, head or a thigh, push the hand target out along the shortest way out and solve again (R15's torso is
    // wider than a real body, so mocap and hand-written poses both hit it).
    let two_handed = tr.prop.as_ref().is_some_and(|p| p.1 == "both");
    for (s, (ua, la, h)) in [(RUA, RLA, RH), (LUA, LLA, LH)].into_iter().enumerate() {
        local[h] = Xf::rot(euler(at(&tr.hand_rot[s]).unwrap_or(z)));
        // Two-handed weapon: the left hand goes where the weapon's second grip is, turned like the right hand.
        let second = (two_handed && s == 1).then(|| {
            let k = &tr.prop.as_ref().unwrap().0;
            crate::prop::second_grip(k, &world[RH], rig.size[RH], rig.c1[RH], rig.pivot(&world[UT], LUA))
        });
        let target = second.as_ref().map(|g| g.p).or_else(|| at(&tr.hand[s]).map(to_rbx));
        // A second hand on a weapon points its elbow away from the weapon's axis (down for an upright haft): R15
        // forearms cannot twist, so the elbow's direction decides which way the hand can face the handle.
        let pole = match &second {
            Some(g) => world[UT].r.inverse() * (g.r * Vec3::Z),
            None => to_rbx(at(&tr.elbow_pole[s]).unwrap_or(ELBOW_POLE)),
        };
        // Pushes swing the arm about the shoulder and keep the hand's distance from it, so the elbow keeps its bend:
        // near full reach a small change in distance is a large change in bend (that snapped retargeted arms).
        let keep = |tgt: Vec3, world: &[Xf; 16]| {
            let pivot = rig.pivot(&world[UT], ua);
            let max = (rig.c0[la] - rig.c1[ua] + rig.c0[h] - rig.c1[la]).length() * 0.999;
            let d0 = target.map_or(max, |t0| (t0 - pivot).length()).min(max);
            pivot + (tgt - pivot).normalize_or_zero() * d0
        };
        let mut tgt = target.map(|v| v + add[s]).unwrap_or(Vec3::ZERO);
        if second.is_some() { tgt = target.unwrap(); } else if target.is_some() && add[s] != Vec3::ZERO { tgt = keep(tgt, &world); }
        for _ in 0..if clear { CLEAR_ITERS } else { 1 } {
            if target.is_some() {
                let (q, th, miss) = two_bone(rig, &world[UT], ua, la, h, 1.0, ELBOW_MAX_DEG, tgt, pole);
                local[ua] = Xf::rot(q);
                local[la] = Xf::rot(Quat::from_rotation_x(th));
                reach[s] = miss;
            }
            world[ua] = rig.child(&world[UT], ua, &local[ua]);
            world[la] = rig.child(&world[ua], la, &local[la]);
            // A hand turned in character space (retargeted wrists, two-handed grips) overrides the forearm-relative turn.
            if let Some(g) = &second { local[h] = Xf::rot((world[la].r.inverse() * g.r).normalize()); }
            else if let Some(v) = at(&tr.hand_world_rot[s]) { local[h] = Xf::rot((world[la].r.inverse() * euler(v)).normalize()); }
            world[h] = rig.child(&world[la], h, &local[h]);
            // Two-handed holds: both hands must meet in front, so neither arm is pushed off the body (that swung the
            // right hand a stud away from the left); the penetration check still reports any clipping.
            if target.is_none() || !clear || second.is_some() || two_handed { break; }
            let mut worst = (CLEAR_MARGIN, Vec3::ZERO);
            for a in [ua, la, h] {
                for b in [UT, LT, HEAD] {
                    if a == ua && b == UT { continue; }
                    let sep = crate::check::separation(&crate::check::obb_of(rig, &world, a), &crate::check::obb_of(rig, &world, b));
                    if sep.0 > worst.0 { worst = sep; }
                }
            }
            if worst.1 == Vec3::ZERO { break; }
            // Push outward from the torso's centre line, horizontally (sideways for hands at the sides, forward for
            // hands in front). The separating axis is unreliable for deep overlaps (it can point up into the head).
            let mut out = tgt - world[UT].p;
            out.y = 0.0;
            if out.length() < 0.1 { out = world[UT].r * Vec3::new(if s == 0 { 1.0 } else { -1.0 }, 0.0, 0.0); }
            // The push grows smoothly with the overlap (no on/off jump between frames), and never past full reach
            // (a miss it caused itself would be reported as an authoring error).
            tgt = keep(tgt + out.normalize() * (worst.0 - CLEAR_MARGIN), &world);
        }
        if let Some(t0) = target { push[s] = tgt - t0; }
    }

    // Legs: feet are planted at their rest spot unless keyed, so moving the hips bends the knees.
    // Clearance: R15's foot box sits centred under the ankle, so a tilted foot dips one end into the ground (lift
    // the ankle until the foot rests on it), and R15 legs are as wide as the hips, so feet placed inward cross
    // (push both feet apart along the hips' sideways axis). Both pushes grow smoothly with the overlap.
    let legs = [(RUL, RLL, RF), (LUL, LLL, LF)];
    let mut ftgt = [0, 1].map(|s| {
        let (_, ll, f) = legs[s];
        to_rbx(at(&tr.foot[s]).unwrap_or(from_rbx(rig.rest[ll] + rig.c0[f]))) + add[2 + s]
    });
    let foot0 = ftgt;
    let mut want = [0, 1].map(|s| euler(at(&tr.foot_rot[s]).unwrap_or(z)));
    let poles = [0, 1].map(|s| to_rbx(at(&tr.knee_pole[s]).unwrap_or(KNEE_POLE)));
    for _ in 0..CLEAR_ITERS {
        for (s, &(ul, ll, f)) in legs.iter().enumerate() {
            let (q, th, miss) = two_bone(rig, &world[LT], ul, ll, f, -1.0, KNEE_MAX_DEG, ftgt[s], poles[s]);
            local[ul] = Xf::rot(q);
            local[ll] = Xf::rot(Quat::from_rotation_x(th));
            reach[2 + s] = miss;
            world[ul] = rig.child(&world[LT], ul, &local[ul]);
            world[ll] = rig.child(&world[ul], ll, &local[ll]);
            // Foot keeps its own world orientation (level by default), whatever the leg does.
            local[f] = Xf::rot((world[ll].r.inverse() * want[s]).normalize());
            world[f] = rig.child(&world[ll], f, &local[f]);
        }
        // The ground lift stays on in every pass: it follows the foot's own height, so it never switches abruptly.
        // A foot under the ground is first turned toward level about its ankle (smooth, keeps the leg as it is);
        // the ankle is lifted only if even a level foot is under. Lifting a nearly straight leg's ankle snaps the knee.
        let mut moved = false;
        for (s, &(_, ll, f)) in legs.iter().enumerate() {
            let low = |q: Quat, world: &mut [Xf; 16]| {
                world[f] = rig.child(&world[ll], f, &Xf::rot((world[ll].r.inverse() * q).normalize()));
                rig.ground_y - crate::check::lowest(&crate::check::obb_of(rig, world, f))
            };
            if low(want[s], &mut world) <= 0.005 { continue; }
            let level = Quat::from_rotation_arc(want[s] * Vec3::Y, Vec3::Y) * want[s];
            let under = low(level, &mut world);
            if under > 0.005 {
                want[s] = level;
                ftgt[s].y += under;
                moved = true;
            } else {
                let (mut a, mut b) = (0.0f32, 1.0f32);
                for _ in 0..20 { let m = 0.5 * (a + b); if low(want[s].slerp(level, m), &mut world) > 0.002 { a = m } else { b = m } }
                want[s] = want[s].slerp(level, b);
            }
            local[f] = Xf::rot((world[ll].r.inverse() * want[s]).normalize());
            world[f] = rig.child(&world[ll], f, &local[f]);
        }
        if !clear { if moved { continue; } else { break; } }
        // Thighs touching at the hips is left alone: moving the feet cannot fix it, and pushing for it shoved a foot
        // 0.85 studs out (a wide stance, then a knee snap when the push let go). Total push per foot is capped.
        let mut worst = CLEAR_MARGIN;
        for a in [RUL, RLL, RF] {
            for b in [LUL, LLL, LF] {
                if a == RUL && b == LUL { continue; }
                worst = worst.max(crate::check::separation(&crate::check::obb_of(rig, &world, a), &crate::check::obb_of(rig, &world, b)).0);
            }
        }
        let side = world[LT].r * Vec3::X;
        let spread = (ftgt[0] - foot0[0]).dot(side).max(0.0);
        if worst > CLEAR_MARGIN && spread < LEG_PUSH_MAX {
            let push = ((worst - CLEAR_MARGIN) * 0.5 + 0.005).min(LEG_PUSH_MAX - spread);
            ftgt[0] += side * push;
            ftgt[1] -= side * push;
            moved = true;
        }
        if !moved { break; }
    }
    // Keep feet within full leg reach after the pushes (a miss the clearance caused is not an authoring error).
    for (s, &(ul, ll, f)) in legs.iter().enumerate() {
        let pivot = rig.pivot(&world[LT], ul);
        let max = (rig.c0[ll] - rig.c1[ul] + rig.c0[f] - rig.c1[ll]).length() * 0.999;
        if (ftgt[s] - pivot).length() > max && reach[2 + s] > 0.01 {
            ftgt[s] = pivot + (ftgt[s] - pivot).normalize() * max;
            let (q, th, miss) = two_bone(rig, &world[LT], ul, ll, f, -1.0, KNEE_MAX_DEG, ftgt[s], poles[s]);
            local[ul] = Xf::rot(q);
            local[ll] = Xf::rot(Quat::from_rotation_x(th));
            reach[2 + s] = miss;
            world[ul] = rig.child(&world[LT], ul, &local[ul]);
            world[ll] = rig.child(&world[ul], ll, &local[ll]);
            local[f] = Xf::rot((world[ll].r.inverse() * want[s]).normalize());
            world[f] = rig.child(&world[ll], f, &local[f]);
        }
        push[2 + s] = ftgt[s] - (foot0[s] - add[2 + s]);
    }
    let props = tr.prop.as_ref().map_or(Vec::new(), |(k, hand)| {
        let hd = crate::prop::holder(hand);
        crate::prop::boxes(k, &world[hd], rig.size[hd])
    });
    let prop_hold = match tr.prop.as_ref().map(|p| p.1.as_str()) {
        Some("both") => vec![RH, RLA, LH, LLA],
        Some("left") => vec![LH, LLA],
        Some(_) => vec![RH, RLA],
        None => vec![],
    };
    Frame { t, local, world, reach, push, props, prop_hold }
}

/// Two-bone IK. Returns (upper joint rotation in the parent's frame, signed hinge angle in radians, miss in studs).
/// The hinge is the child's local X axis; `sign` +1 bends forward (elbow), -1 backward (knee).
/// `pole` (parent frame) is the direction the bend point (elbow or knee) should point.
#[allow(clippy::too_many_arguments)]
fn two_bone(rig: &Rig, parent: &Xf, upper: usize, lower: usize, end: usize, sign: f32, max_deg: f32, target: Vec3, pole: Vec3) -> (Quat, f32, f32) {
    let s = rig.pivot(parent, upper);
    let w = parent.r.inverse() * (target - s);
    let d = w.length();
    let u = rig.c0[lower] - rig.c1[upper];
    let l = rig.c0[end] - rig.c1[lower];
    let reach_at = |th: f32| (u + Quat::from_rotation_x(sign * th) * l).length();
    let max = max_deg.to_radians();
    let th = if d >= reach_at(0.0) {
        0.0
    } else if d <= reach_at(max) {
        max
    } else {
        let (mut lo, mut hi) = (0.0f32, max);
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if reach_at(mid) > d { lo = mid } else { hi = mid }
        }
        0.5 * (lo + hi)
    };
    let v = u + Quat::from_rotation_x(sign * th) * l;
    let wn = if d > 1e-5 { w / d } else { v.normalize() };
    let q1 = Quat::from_rotation_arc(v.normalize(), wn);
    // Twist about the limb line so the bend point faces the pole. The bend point juts along local +Z (elbow) or -Z (knee).
    let jut = q1 * (Vec3::Z * sign);
    let jp = jut - wn * jut.dot(wn);
    let pp = pole - wn * pole.dot(wn);
    let q = if jp.length() > 1e-4 && pp.length() > 1e-4 {
        let (a, b) = (jp.normalize(), pp.normalize());
        // The pole only matters as the joint bends: a straight limb keeps its natural roll (twisting a straight
        // R15 arm swings its box into the body, because the shoulder pivot sits at the arm's inner edge).
        let bend = (th / POLE_FULL_DEG.to_radians()).clamp(0.0, 1.0);
        let weight = bend * bend * (3.0 - 2.0 * bend);
        Quat::from_axis_angle(wn, weight * wn.dot(a.cross(b)).atan2(a.dot(b))) * q1
    } else {
        q1
    };
    let miss = (s + parent.r * (q * v) - target).length();
    (q.normalize(), sign * th, miss)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::Spec;
    fn spec(keys: &str) -> Spec { Spec::parse(&format!(r#"{{"name":"t","length":1,"keys":[{keys}]}}"#)).unwrap() }

    #[test]
    fn empty_spec_is_rest_pose() {
        let rig = Rig::r15();
        let f = &bake(&rig, &spec(r#"{"t":0}"#))[0];
        for i in 0..16 { assert!((f.world[i].p - rig.rest[i]).length() < 1e-3, "{} moved", PARTS[i]); }
    }
    #[test]
    fn hand_at_rest_wrist_keeps_rest_pose() {
        let rig = Rig::r15();
        let w = from_rbx(rig.rest[RLA] + rig.c0[RH]);
        let f = &bake(&rig, &spec(&format!(r#"{{"t":0,"right_hand":[{},{},{}]}}"#, w.x, w.y, w.z)))[0];
        assert!(f.reach[0] < 1e-3);
        assert!(f.local[RUA].r.angle_between(Quat::IDENTITY).to_degrees() < 0.5);
        assert!(f.local[RLA].r.angle_between(Quat::IDENTITY).to_degrees() < 0.5);
    }
    #[test]
    fn hand_reaches_forward_target_with_elbow_bent_forward() {
        let rig = Rig::r15();
        let f = &bake(&rig, &spec(r#"{"t":0,"right_hand":[1.8,0.2,1.0]}"#))[0];
        assert!(f.reach[0] < 1e-3, "missed by {}", f.reach[0]);
        let wrist = f.world[RLA].point(rig.c0[RH]);
        assert!((wrist - Vec3::new(1.8, 0.2, -1.0)).length() < 1e-3, "a target clear of the body must be reached exactly");
        let (axis, ang) = f.local[RLA].r.to_axis_angle();
        assert!(ang.to_degrees() > 5.0 && axis.x > 0.99, "elbow must bend about +X");
    }
    #[test]
    fn pole_does_not_twist_a_straight_arm() {
        let rig = Rig::r15();
        let w = from_rbx(rig.rest[RLA] + rig.c0[RH]);
        let f = &bake(&rig, &spec(&format!(r#"{{"t":0,"right_hand":[{},{},{}],"right_elbow_pole":[0.6,-1,0]}}"#, w.x, w.y, w.z)))[0];
        assert!(f.local[RUA].r.angle_between(Quat::IDENTITY).to_degrees() < 0.5, "straight arm was twisted by the pole");
    }
    #[test]
    fn hand_aimed_into_the_chest_is_pushed_out() {
        let rig = Rig::r15();
        let f = &bake(&rig, &spec(r#"{"t":0,"right_hand":[0.5,0.3,0.4]}"#))[0];
        let worst = [RUA, RLA, RH].iter().flat_map(|&a| [UT, LT, HEAD].map(|b| (a, b))).filter(|&(a, b)| !(a == RUA && b == UT))
            .map(|(a, b)| crate::check::separation(&crate::check::obb_of(&rig, &f.world, a), &crate::check::obb_of(&rig, &f.world, b)).0)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(worst < crate::check::PEN_TOL, "arm still {worst:.2} studs into the body");
        assert!(f.reach[0] < 0.01, "the pushed-out target should still be reached");
        // The push swings the arm out about the shoulder; the elbow keeps the bend the target asked for.
        let pivot = rig.pivot(&f.world[UT], RUA);
        let asked = (crate::solve::to_rbx(Vec3::new(0.5, 0.3, 0.4)) - pivot).length();
        let got = (f.world[RLA].point(rig.c0[RH]) - pivot).length();
        assert!((asked - got).abs() < 0.02, "shoulder-to-wrist distance {got:.3}, asked {asked:.3}");
    }
    #[test]
    fn tilted_foot_is_levelled_onto_the_ground() {
        let rig = Rig::r15();
        let f = &bake(&rig, &spec(r#"{"t":0,"right_foot_rot":[25,0,0]}"#))[0];
        let low = crate::check::lowest(&crate::check::obb_of(&rig, &f.world, RF));
        assert!((low - rig.ground_y).abs() < 0.01, "toe-down foot should rest on the ground, lowest point {low}");
        // ...by turning the foot toward level, not by lifting the ankle (that bent a straight knee in one frame).
        let ankle = from_rbx(f.world[RLL].point(rig.c0[RF]));
        assert!((ankle.y - -2.93).abs() < 0.01, "ankle should stay at rest height: {ankle}");
    }
    #[test]
    fn feet_placed_inward_are_pushed_apart() {
        let rig = Rig::r15();
        let f = &bake(&rig, &spec(r#"{"t":0,"right_foot":[0.1,-2.93,0],"left_foot":[-0.1,-2.93,0]}"#))[0];
        let worst = [RUL, RLL, RF].iter().flat_map(|&a| [LUL, LLL, LF].map(|b| (a, b)))
            .map(|(a, b)| crate::check::separation(&crate::check::obb_of(&rig, &f.world, a), &crate::check::obb_of(&rig, &f.world, b)).0)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(worst < crate::check::PEN_TOL, "legs still {worst:.2} studs into each other");
    }
    #[test]
    fn lowering_hips_bends_knees_and_keeps_feet() {
        let rig = Rig::r15();
        let f = &bake(&rig, &spec(r#"{"t":0,"hips":[0,-0.6,0]}"#))[0];
        assert!(f.reach[2] < 1e-3 && f.reach[3] < 1e-3);
        assert!((f.world[RF].p - rig.rest[RF]).length() < 1e-3);
        let knee_fwd = f.world[RLL].point(rig.c1[RLL]).z < f.world[RUL].point(rig.c1[RUL]).z;
        assert!(knee_fwd, "knee must point forward (-z in Roblox space)");
    }
}
