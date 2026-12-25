//! Clip editing on specs: cut a stretch out, change speed over chosen stretches, join clips with a crossfade.
//! Every result is an ordinary spec (one key per frame, layers baked in), so it can be checked, rendered, edited
//! again or adjusted with layers.
use crate::spec::blend as mix;
use crate::spec::{Key, Spec, Track, CHANNELS};
use glam::Vec3;
use std::collections::BTreeMap;

type Pose = BTreeMap<&'static str, Vec3>;

/// Every channel the spec uses (keys or layers), sampled at any time.
pub struct Sampler { tracks: Vec<(&'static str, Track)>, length: f32 }

impl Sampler {
    pub fn new(spec: &Spec) -> Sampler {
        let used = |c: &str| spec.keys.iter().any(|k| k.ch.contains_key(c)) || spec.layers.iter().any(|l| l.ch.contains_key(c));
        let tracks = CHANNELS.iter().filter(|&&c| c != "note" && used(c)).map(|&c| (c, spec.track(c, rest(c)))).collect();
        Sampler { tracks, length: spec.length }
    }
    pub fn at(&self, t: f32) -> Pose {
        self.tracks.iter().map(|(c, tr)| (*c, tr.at(t.clamp(0.0, self.length)).unwrap_or(rest(c)))).collect()
    }
}

/// Rest values the solver uses for channels left unkeyed (spec space), from the R15 rig.
fn rest(c: &str) -> Vec3 {
    use crate::rig::*;
    let rig = Rig::r15();
    let at = |a: usize, b: usize| crate::solve::from_rbx(rig.rest[a] + rig.c0[b]);
    match c {
        "right_hand" => at(RLA, RH),
        "left_hand" => at(LLA, LH),
        "right_foot" => at(RLL, RF),
        "left_foot" => at(LLL, LF),
        "right_elbow_pole" | "left_elbow_pole" => Vec3::new(0.0, 0.0, -1.0),
        "right_knee_pole" | "left_knee_pole" => Vec3::new(0.0, 0.0, 1.0),
        _ => Vec3::ZERO,
    }
}

/// Poses (one per frame) back into a spec.
pub fn to_spec(name: &str, fps: f32, frames: &[Pose], template: &Spec) -> Spec {
    let r = |x: f32| (x * 10000.0).round() / 10000.0;
    let keys = frames.iter().enumerate().map(|(i, p)| Key {
        t: r(i as f32 / fps),
        ease: Some("linear".into()),
        ch: p.iter().map(|(&c, v)| (c.to_string(), serde_json::json!([r(v.x), r(v.y), r(v.z)]))).collect(),
    }).collect();
    Spec { name: name.into(), fps, length: r((frames.len().max(2) - 1) as f32 / fps), looped: false, keys, layers: vec![], prop: template.prop.clone() }
}

/// The stretch from `a` to `b` seconds, starting at t=0.
pub fn cut(spec: &Spec, name: &str, a: f32, b: f32) -> Result<Spec, String> {
    if !(0.0 <= a && a < b && b <= spec.length + 1e-4) { return Err(format!("cut {a}:{b} must lie inside 0:{}", spec.length)); }
    let s = Sampler::new(spec);
    let n = ((b - a) * spec.fps).round() as usize;
    let frames: Vec<Pose> = (0..=n).map(|i| s.at(a + i as f32 / spec.fps)).collect();
    Ok(to_spec(name, spec.fps, &frames, spec))
}

/// Play stretches at other speeds: each (from, to, k) runs k times as fast between `from` and `to` (clip time),
/// with a short ease at both ends so the speed change itself does not jerk. Elsewhere speed 1.
pub fn retime(spec: &Spec, name: &str, stretches: &[(f32, f32, f32)]) -> Result<Spec, String> {
    for &(a, b, k) in stretches {
        if !(a < b) || !(k > 0.05 && k < 20.0) { return Err(format!("speed stretch {a}:{b}:{k} needs from < to and a speed of 0.05-20")); }
    }
    let ease = 1.5 / spec.fps;
    let speed = |t: f32| stretches.iter().fold(1.0f32, |acc, &(a, b, k)| {
        let w = crate::spec::layer_weight(t, a - ease, b + ease, ease * 2.0);
        acc * (1.0 + (k - 1.0) * w)
    });
    let s = Sampler::new(spec);
    let mut frames = vec![];
    let mut t = 0.0f32;
    let dt = 1.0 / spec.fps;
    while t < spec.length - 1e-4 && frames.len() < 100_000 {
        frames.push(s.at(t));
        // Midpoint step: the speed is taken halfway through the frame, so a stretch's start is not skipped.
        let half = t + 0.5 * dt * speed(t);
        t += dt * speed(half);
    }
    frames.push(s.at(spec.length));
    Ok(to_spec(name, spec.fps, &frames, spec))
}

/// Clips one after another; each joint is crossfaded over `blend` seconds where they meet (the end of one clip
/// overlaps the start of the next), so the seam has no jump.
pub fn join(specs: &[Spec], name: &str, blend: f32) -> Result<Spec, String> {
    let first = specs.first().ok_or("join needs at least one clip")?;
    let fps = first.fps;
    if let Some(s) = specs.iter().find(|s| (s.fps - fps).abs() > 1e-3) { return Err(format!("{} is {} fps, {} is {fps}: make them match first", s.name, s.fps, first.name)); }
    let mut frames: Vec<Pose> = vec![];
    for (k, spec) in specs.iter().enumerate() {
        let s = Sampler::new(spec);
        let n = (spec.length * fps).round() as usize;
        let mine: Vec<Pose> = (0..=n).map(|i| s.at(i as f32 / fps)).collect();
        if k == 0 { frames = mine; continue; }
        let b = ((blend * fps).round() as usize).min(n).min(frames.len() - 1);
        let base = frames.len() - 1 - b;
        for (i, p) in mine.into_iter().enumerate() {
            if i > b { frames.push(p); continue; }
            let u = if b == 0 { 1.0 } else { i as f32 / b as f32 };
            let w = u * u * (3.0 - 2.0 * u);
            let old = &frames[base + i];
            let mixed: Pose = p.iter().map(|(&c, &v)| (c, mix(c, *old.get(c).unwrap_or(&rest(c)), v, w)))
                .chain(old.iter().filter(|(c, _)| !p.contains_key(*c)).map(|(&c, &o)| (c, mix(c, o, rest(c), w)))).collect();
            frames[base + i] = mixed;
        }
    }
    Ok(to_spec(name, fps, &frames, first))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(len: f32, from: f32, to: f32) -> Spec {
        Spec::parse(&format!(r#"{{"name":"r","length":{len},"keys":[{{"t":0,"ease":"linear","chest":[{from},0,0]}},{{"t":{len},"chest":[{to},0,0]}}]}}"#)).unwrap()
    }
    fn chest(s: &Spec) -> Vec<f32> { s.keys.iter().map(|k| k.ch["chest"][0].as_f64().unwrap() as f32).collect() }

    #[test]
    fn cut_keeps_the_stretch_and_starts_at_zero() {
        let c = cut(&ramp(1.0, 0.0, 100.0), "c", 0.25, 0.75).unwrap();
        assert!((c.length - 0.5).abs() < 1e-3);
        let v = chest(&c);
        assert!((v[0] - 25.0).abs() < 0.5 && (v[v.len() - 1] - 75.0).abs() < 0.5, "{} .. {}", v[0], v[v.len() - 1]);
        assert!(cut(&ramp(1.0, 0.0, 100.0), "c", 0.5, 1.5).is_err());
    }
    #[test]
    fn retime_changes_length_but_not_the_poses_reached() {
        let fast = retime(&ramp(1.0, 0.0, 100.0), "f", &[(0.0, 1.0, 2.0)]).unwrap();
        assert!((fast.length - 0.5).abs() < 0.05, "twice as fast: {}", fast.length);
        // Half speed over the middle half: that half takes twice as long, so 0.25 + 1.0 + 0.25 s.
        let slow = retime(&ramp(1.0, 0.0, 100.0), "s", &[(0.25, 0.75, 0.5)]).unwrap();
        assert!((slow.length - 1.5).abs() < 0.08, "slow middle: {}", slow.length);
        let v = chest(&slow);
        assert!(v[0].abs() < 0.01 && (v[v.len() - 1] - 100.0).abs() < 0.01, "same start and end poses");
        assert!(v.windows(2).all(|w| w[1] >= w[0] - 1e-3), "time never runs backwards");
    }
    #[test]
    fn turns_past_180_deg_blend_the_short_way() {
        // A hand turned 170 deg, then -170 deg: 20 deg apart. Blending the numbers swept 340 deg through the middle.
        let a = Spec::parse(r#"{"name":"a","length":0.5,"keys":[{"t":0,"ease":"linear","right_hand_world_rot":[0,170,0]},{"t":0.5,"right_hand_world_rot":[0,170,0]}]}"#).unwrap();
        let b = Spec::parse(r#"{"name":"b","length":0.5,"keys":[{"t":0,"ease":"linear","right_hand_world_rot":[0,-170,0]},{"t":0.5,"right_hand_world_rot":[0,-170,0]}]}"#).unwrap();
        let j = join(&[a, b], "j", 0.2).unwrap();
        let q: Vec<glam::Quat> = j.keys.iter().map(|k| {
            let v = &k.ch["right_hand_world_rot"];
            crate::solve::euler(Vec3::new(v[0].as_f64().unwrap() as f32, v[1].as_f64().unwrap() as f32, v[2].as_f64().unwrap() as f32))
        }).collect();
        let worst = q.windows(2).map(|w| w[0].angle_between(w[1]).to_degrees()).fold(0.0f32, f32::max);
        assert!(worst < 6.0, "largest turn between frames {worst:.1} deg; the whole change is 20");
        // The same through key interpolation: keys 170 then -170, sampled between.
        let s = Spec::parse(r#"{"name":"s","length":1,"keys":[{"t":0,"ease":"linear","head":[0,170,0]},{"t":1,"head":[0,-170,0]}]}"#).unwrap();
        let mid = crate::solve::euler(s.track("head", Vec3::ZERO).at(0.5).unwrap());
        assert!(mid.angle_between(crate::solve::euler(Vec3::new(0.0, 180.0, 0.0))).to_degrees() < 1.0, "halfway is 180, not 0");
    }
    #[test]
    fn join_crossfades_so_the_seam_has_no_jump() {
        let a = ramp(1.0, 0.0, 30.0);
        let b = ramp(1.0, -30.0, 0.0);
        let j = join(&[a, b], "j", 0.2).unwrap();
        assert!((j.length - 1.8).abs() < 0.04, "1 + 1 - 0.2 s: {}", j.length);
        let v = chest(&j);
        let worst = v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(worst < 16.0, "largest step between frames {worst:.1} deg (a hard cut is 60)");
    }
}
