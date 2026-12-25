//! Cut a seamless loop out of a long take (walk, run, idle). Search for two moments with the same pose and speed,
//! then crossfade the end of the cut into what led up to its start, so position and speed both carry over.
use crate::solve::{euler, from_rbx, spec_euler, to_rbx};
use crate::spec::{Key, Spec, Track, CHANNELS};
use glam::{Quat, Vec3};
use std::collections::BTreeMap;

pub struct Opts { pub from: f32, pub to: f32, pub min: f32, pub max: f32, pub blend: f32, pub calm: f32 }

pub struct LoopReport { pub start: f32, pub length: f32, pub mismatch: f32, pub turn_deg: f32, pub ground_speed: f32 }

/// Channels holding euler angles (degrees): compared and blended the short way round.
pub use crate::spec::is_angle;

pub fn diff(ch: &str, a: Vec3, b: Vec3) -> Vec3 {
    let d = a - b;
    if is_angle(ch) { Vec3::from_array(d.to_array().map(|x| (x + 180.0).rem_euclid(360.0) - 180.0)) } else { d }
}

/// A heading change of this many degrees inside a cut costs as much as a one-stud pose mismatch.
const TURN_DEG: f32 = 20.0;

type Pose = BTreeMap<&'static str, Vec3>;

/// How different two poses (or pose changes) are, in studs; 45 degrees of rotation counts as one stud.
fn distance(a: &Pose, b: &Pose) -> f32 {
    a.iter().filter(|(c, _)| !c.ends_with("_pole"))
        .map(|(c, &v)| diff(c, v, b[c]).length_squared() / if is_angle(c) { 45.0 * 45.0 } else { 1.0 }).sum::<f32>().sqrt()
}
fn change(a: &Pose, b: &Pose) -> Pose { a.iter().map(|(&c, &v)| (c, diff(c, b[c], v))).collect() }
fn still(p: &Pose) -> Pose { p.keys().map(|&c| (c, Vec3::ZERO)).collect() }

/// Turn every frame to face forward: take off the hips' slowly changing heading (1 s average), keeping the hip
/// sway of a walk cycle. Mocap actors walk in all directions around the stage. Returns each frame's heading, deg.
fn face_forward(frames: &mut [Pose], fps: f32) -> Vec<f32> {
    let mut yaw: Vec<f32> = frames.iter().map(|p| {
        let f = euler(*p.get("hips_rot").unwrap_or(&Vec3::ZERO)) * Vec3::NEG_Z;
        (-f.x).atan2(-f.z)
    }).collect();
    for i in 1..yaw.len() {
        let d = (yaw[i] - yaw[i - 1] + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        yaw[i] = yaw[i - 1] + d;
    }
    let w = (0.5 * fps).round() as usize;
    let smooth: Vec<f32> = (0..yaw.len()).map(|i| {
        let (a, b) = (i.saturating_sub(w), (i + w).min(yaw.len() - 1));
        yaw[a..=b].iter().sum::<f32>() / (b - a + 1) as f32
    }).collect();
    for (p, &y) in frames.iter_mut().zip(&smooth) {
        let r = Quat::from_rotation_y(-y);
        for (&c, v) in p.iter_mut() {
            match c {
                "hips" | "right_hand" | "left_hand" | "right_foot" | "left_foot" => *v = from_rbx(r * to_rbx(*v)),
                "hips_rot" | "right_foot_rot" | "left_foot_rot" | "right_hand_world_rot" | "left_hand_world_rot" => *v = Vec3::from_array(spec_euler(r * euler(*v))),
                _ => {}
            }
        }
    }
    smooth.iter().map(|y| y.to_degrees()).collect()
}

pub fn cut(spec: &Spec, name: &str, o: &Opts) -> Result<(Spec, LoopReport), String> {
    let fps = spec.fps;
    let tracks: Vec<(&'static str, Track)> = CHANNELS.iter().filter(|&&c| c != "note" && spec.keys.iter().any(|k| k.ch.contains_key(c)))
        .map(|&c| (c, spec.track(c, Vec3::ZERO))).collect();
    let mut fr: Vec<Pose> = (0..spec.frames()).map(|i| {
        let t = (i as f32 / fps).min(spec.length);
        tracks.iter().map(|(c, tr)| (*c, tr.at(t).unwrap_or(Vec3::ZERO))).collect()
    }).collect();
    let yaw = face_forward(&mut fr, fps);

    let n = fr.len();
    let blend = (o.blend * fps).round().max(2.0) as usize;
    let (lo, hi) = ((o.min * fps).round() as usize, (o.max * fps).round() as usize);
    let first = ((o.from * fps).round() as usize).max(blend);
    let last = ((o.to * fps).round() as usize).min(n.saturating_sub(2));
    // Motion per frame, summed, so a window's average motion is one subtraction.
    let mut motion = vec![0.0f32; n];
    for i in 1..n {
        let d = change(&fr[i - 1], &fr[i]);
        motion[i] = motion[i - 1] + distance(&d, &still(&d));
    }
    let mut best: Option<(f32, usize, usize, f32)> = None;
    for a in first..=last {
        for b in (a + lo.max(blend))..=(a + hi).min(last) {
            let pose = distance(&fr[a], &fr[b]);
            let speed = distance(&change(&fr[a], &fr[a + 1]), &change(&fr[b], &fr[b + 1])) * fps * 0.15;
            // The lead-in (what the end is crossfaded into) must resemble the end too.
            let lead = distance(&fr[a - blend], &fr[b - blend]);
            let avg = (motion[b] - motion[a]) / (b - a) as f32 * fps;
            // A turn inside the window means the cycle is not straight walking.
            let turn = (yaw[b] - yaw[a]).abs() / TURN_DEG;
            let score = pose + speed + 0.5 * lead + o.calm * avg + turn;
            if best.is_none_or(|x| score < x.0) { best = Some((score, a, b, pose)); }
        }
    }
    let (_, a, b, mismatch) = best.ok_or(format!("no window of {}-{} s fits between {} and {} s (take is {:.1} s)", o.min, o.max, o.from, o.to, spec.length))?;

    let len = b - a;
    let blend = blend.min(len);
    let out: Vec<Pose> = (0..=len).map(|i| {
        if i + blend < len { return fr[a + i].clone(); }
        let u = (i + blend - len) as f32 / blend as f32;
        let w = u * u * (3.0 - 2.0 * u);
        let lead = &fr[a + i - len];
        fr[a + i].iter().map(|(&c, &v)| (c, crate::spec::blend(c, v, lead[c], w))).collect()
    }).collect();

    // Ground speed: how fast a planted foot slides back (the speed the character should move at in game).
    let mut slide = Vec::new();
    for foot in ["right_foot", "left_foot"] {
        if !out[0].contains_key(foot) { continue; }
        let floor = out.iter().map(|p| p[foot].y).fold(f32::INFINITY, f32::min);
        for w in out.windows(2) {
            if w[0][foot].y < floor + 0.08 && w[1][foot].y < floor + 0.08 { slide.push((w[0][foot].z - w[1][foot].z) * fps); }
        }
    }
    slide.sort_by(f32::total_cmp);
    let ground_speed = if slide.is_empty() { 0.0 } else { slide[slide.len() / 2] };

    let r = |x: f32| (x * 10000.0).round() / 10000.0;
    let keys = out.iter().enumerate().map(|(i, p)| Key {
        t: r(i as f32 / fps),
        ease: Some("linear".into()),
        ch: p.iter().map(|(&c, v)| (c.to_string(), serde_json::json!([r(v.x), r(v.y), r(v.z)]))).collect(),
    }).collect();
    let spec = Spec { name: name.into(), fps, length: r(len as f32 / fps), looped: true, keys, layers: vec![], prop: None };
    Ok((spec, LoopReport { start: a as f32 / fps, length: len as f32 / fps, mismatch, turn_deg: (yaw[b] - yaw[a]).abs(), ground_speed }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A take that repeats every 1 s, drifting slowly so no two moments match exactly, facing 40 degrees off.
    fn take() -> Spec {
        let keys = (0..=150).map(|i| {
            let t = i as f32 / 30.0;
            let s = (t * std::f32::consts::TAU).sin();
            let j = serde_json::json!({"t": t, "ease": "linear", "hips_rot": [0.0, 40.0, 0.0], "chest": [10.0 * s + t, 0.0, 0.0], "head": [0.0, 5.0 * s, 0.0]});
            serde_json::from_value::<Key>(j).unwrap()
        }).collect();
        Spec { name: "take".into(), fps: 30.0, length: 5.0, looped: false, keys, layers: vec![], prop: None }
    }
    fn opts() -> Opts { Opts { from: 0.0, to: 5.0, min: 0.7, max: 1.4, blend: 0.2, calm: 0.0 } }
    fn chest(s: &Spec, i: usize) -> f32 { s.keys[i].ch["chest"][0].as_f64().unwrap() as f32 }

    #[test]
    fn finds_one_cycle_and_closes_the_seam() {
        let (s, rep) = cut(&take(), "t", &opts()).unwrap();
        assert!((rep.length - 1.0).abs() < 0.07, "cycle length {}", rep.length);
        let n = s.keys.len();
        assert!((chest(&s, 0) - chest(&s, n - 1)).abs() < 0.001, "end must equal start: {} {}", chest(&s, 0), chest(&s, n - 1));
        let (v_end, v_start) = (chest(&s, n - 1) - chest(&s, n - 2), chest(&s, 1) - chest(&s, 0));
        assert!((v_end - v_start).abs() < 0.5, "speed must carry over the seam: {v_end} -> {v_start}");
        assert!(s.looped);
    }
    #[test]
    fn character_is_turned_to_face_forward() {
        let (s, _) = cut(&take(), "t", &opts()).unwrap();
        let yaw = s.keys[3].ch["hips_rot"][1].as_f64().unwrap();
        assert!(yaw.abs() < 0.5, "heading should be removed, hips yaw {yaw}");
    }
}
