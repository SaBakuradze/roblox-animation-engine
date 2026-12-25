//! The spec the AI writes, and per-channel interpolation.
//! Spec space: x = character's right, y = up, z = forward (Roblox uses -z forward; we flip on the way in).
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const CHANNELS: [&str; 19] = [
    "hips", "hips_rot", "chest", "head",
    "right_hand", "left_hand", "right_hand_rot", "left_hand_rot", "right_hand_world_rot", "left_hand_world_rot",
    "right_foot", "left_foot", "right_foot_rot", "left_foot_rot",
    "right_elbow_pole", "left_elbow_pole", "right_knee_pole", "left_knee_pole",
    "note",
];
const EASES: [&str; 6] = ["smooth", "linear", "in", "out", "inout", "hold"];

#[derive(Deserialize, Serialize)]
pub struct Spec {
    pub name: String,
    #[serde(default = "fps30")]
    pub fps: f32,
    pub length: f32,
    /// A loop: the last frame equals the first, and clearance smoothing and checks wrap around.
    #[serde(default, rename = "loop", skip_serializing_if = "std::ops::Not::not")]
    pub looped: bool,
    pub keys: Vec<Key>,
    /// Pose adjustments on top of the keys: each adds its channel offsets between `from` and `to`, easing in and
    /// out over `fade` seconds ("raise the right hand 0.5 studs during the wind-up").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<Layer>,
    /// A placeholder weapon for the previews and the weapon check (not exported: the game's own weapon replaces it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prop: Option<PropSpec>,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct Layer {
    pub from: f32,
    pub to: f32,
    #[serde(default = "fade01")]
    pub fade: f32,
    #[serde(flatten)]
    pub ch: BTreeMap<String, serde_json::Value>,
}
fn fade01() -> f32 { 0.1 }

#[derive(Deserialize, Serialize, Clone)]
pub struct PropSpec {
    /// A placeholder kind; not needed when `asset` is given.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// A real model: path to a `mesh.json` written by the 3D asset engine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    /// "right", "left" or "both" (two hands: the left hand is placed on the handle).
    #[serde(default = "right")]
    pub hand: String,
}
fn right() -> String { "right".into() }
fn fps30() -> f32 { 30.0 }

#[derive(Deserialize, Serialize, Clone)]
pub struct Key {
    pub t: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ease: Option<String>,
    #[serde(flatten)]
    pub ch: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone)]
struct Pt { t: f32, v: Vec3, ease: String }

/// Keyed values of one channel plus any layer offsets; channels never mentioned stay at their default.
pub struct Track { pts: Vec<Pt>, rest: Vec3, offs: Vec<(f32, f32, f32, Vec3)>, angle: bool }

/// Channels holding euler angles (degrees).
pub fn is_angle(ch: &str) -> bool {
    matches!(ch, "hips_rot" | "chest" | "head" | "right_hand_rot" | "left_hand_rot" | "right_hand_world_rot" | "left_hand_world_rot" | "right_foot_rot" | "left_foot_rot")
}

/// Blend two values of a channel by w (0 = a, 1 = b). Angles go through rotations (slerp), so a turn past 180 deg
/// or near straight up never spins the long way round (blending the three numbers did, 2400-4700 deg/s).
pub fn blend(ch: &str, a: Vec3, b: Vec3, w: f32) -> Vec3 {
    if !is_angle(ch) { return a.lerp(b, w); }
    let (qa, qb) = (crate::solve::euler(a), crate::solve::euler(b));
    let q = qa.slerp(qb, w);
    // Keep the plain blended numbers when they are the same turn (readable specs); otherwise write the slerp.
    let plain = a.lerp(b, w);
    if crate::solve::euler(plain).angle_between(q).to_degrees() < 0.5 { plain } else { Vec3::from_array(crate::solve::spec_euler(q)) }
}

impl Spec {
    pub fn parse(text: &str) -> Result<Spec, String> {
        let s: Spec = serde_json::from_str(text).map_err(|e| format!("spec is not valid JSON for this format: {e}"))?;
        if !(s.length > 0.0 && s.length <= 120.0) { return Err(format!("length {} s must be in 0-120", s.length)); }
        if !(10.0..=120.0).contains(&s.fps) { return Err(format!("fps {} must be 10-120", s.fps)); }
        let mut last = -1.0;
        for k in &s.keys {
            if k.t < 0.0 || k.t > s.length + 1e-4 { return Err(format!("key t={} is outside 0..length ({})", k.t, s.length)); }
            if k.t <= last { return Err(format!("keys must be in time order with no repeats (t={} after t={last})", k.t)); }
            last = k.t;
            if let Some(e) = &k.ease {
                if !EASES.contains(&e.as_str()) { return Err(format!("key t={}: ease '{e}' unknown; use one of {EASES:?}", k.t)); }
            }
            for (name, val) in &k.ch {
                if !CHANNELS.contains(&name.as_str()) {
                    return Err(format!("key t={}: unknown channel '{name}'; known channels: {}", k.t, CHANNELS.join(", ")));
                }
                if name != "note" && as_vec3(val).is_none() {
                    return Err(format!("key t={}: channel '{name}' must be [x, y, z] numbers", k.t));
                }
            }
        }
        for (i, l) in s.layers.iter().enumerate() {
            if !(l.from < l.to) || l.fade < 0.0 { return Err(format!("layer {i}: needs from < to and fade >= 0 (from {}, to {}, fade {})", l.from, l.to, l.fade)); }
            for (name, val) in &l.ch {
                if name == "note" { continue; }
                if !CHANNELS.contains(&name.as_str()) { return Err(format!("layer {i}: unknown channel '{name}'; known channels: {}", CHANNELS.join(", "))); }
                if as_vec3(val).is_none() { return Err(format!("layer {i}: channel '{name}' must be [x, y, z] numbers")); }
            }
        }
        if let Some(p) = &s.prop {
            crate::prop::load(&p.kind, p.asset.as_deref())?;
            if !["right", "left", "both"].contains(&p.hand.as_str()) { return Err(format!("prop hand '{}' must be right, left or both", p.hand)); }
        }
        Ok(s)
    }

    /// A channel's keys. If it is keyed but not at t=0, it starts from `rest` at t=0 (never holds a later pose early).
    pub fn track(&self, name: &str, rest: Vec3) -> Track {
        let mut pts: Vec<Pt> = self.keys.iter().filter_map(|k| {
            k.ch.get(name).and_then(as_vec3).map(|v| Pt { t: k.t, v, ease: k.ease.clone().unwrap_or_else(|| "smooth".into()) })
        }).collect();
        if pts.first().is_some_and(|p| p.t > 0.0) {
            let ease = self.keys.iter().find(|k| k.t == 0.0).and_then(|k| k.ease.clone()).unwrap_or_else(|| "smooth".into());
            pts.insert(0, Pt { t: 0.0, v: rest, ease });
        }
        let offs = self.layers.iter().filter_map(|l| l.ch.get(name).and_then(as_vec3).map(|v| (l.from, l.to, l.fade, v))).collect();
        Track { pts, rest, offs, angle: is_angle(name) }
    }

    pub fn frames(&self) -> usize { (self.length * self.fps).round() as usize + 1 }
}

fn as_vec3(v: &serde_json::Value) -> Option<Vec3> {
    let a = v.as_array()?;
    if a.len() != 3 { return None; }
    Some(Vec3::new(a[0].as_f64()? as f32, a[1].as_f64()? as f32, a[2].as_f64()? as f32))
}

impl Track {
    /// Keyed value plus layer offsets. A channel with layers but no keys is offset from its rest value.
    pub fn at(&self, t: f32) -> Option<Vec3> {
        if self.pts.is_empty() && self.offs.is_empty() { return None; }
        let base = if self.pts.is_empty() { self.rest } else { self.keyed(t) };
        Some(base + self.offs.iter().map(|&(a, b, fade, v)| v * layer_weight(t, a, b, fade)).sum::<Vec3>())
    }

    fn keyed(&self, t: f32) -> Vec3 {
        let p = &self.pts;
        if t <= p[0].t { return p[0].v; }
        let n = p.len();
        if t >= p[n - 1].t { return p[n - 1].v; }
        let i = p.windows(2).position(|w| t >= w[0].t && t < w[1].t).unwrap();
        let (a, b) = (&p[i], &p[i + 1]);
        let u = (t - a.t) / (b.t - a.t);
        match a.ease.as_str() {
            "hold" => a.v,
            "linear" if self.angle => blend("chest", a.v, b.v, u),
            "linear" => a.v.lerp(b.v, u),
            "in" => a.v.lerp(b.v, u * u * u),
            "out" => a.v.lerp(b.v, 1.0 - (1.0 - u).powi(3)),
            "inout" => a.v.lerp(b.v, u * u * (3.0 - 2.0 * u)),
            _ => {
                // Catmull-Rom through the keys (passes every key with no stop).
                let p0 = if i > 0 { p[i - 1].v } else { a.v };
                let p3 = if i + 2 < n { p[i + 2].v } else { b.v };
                let (u2, u3) = (u * u, u * u * u);
                0.5 * ((2.0 * a.v) + (-p0 + b.v) * u + (2.0 * p0 - 5.0 * a.v + 4.0 * b.v - p3) * u2 + (-p0 + 3.0 * a.v - 3.0 * b.v + p3) * u3)
            }
        }
    }
}

/// 0 outside from..to, 1 inside, smooth ramps of `fade` seconds just inside each end.
pub fn layer_weight(t: f32, from: f32, to: f32, fade: f32) -> f32 {
    if t < from || t > to { return 0.0; }
    let f = fade.min((to - from) * 0.5);
    if f <= 0.0 { return 1.0; }
    let u = ((t - from) / f).min((to - t) / f).min(1.0);
    u * u * (3.0 - 2.0 * u)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_typos_and_bad_order() {
        let e = Spec::parse(r#"{"name":"x","length":1,"keys":[{"t":0,"rigth_hand":[1,2,3]}]}"#).err().unwrap();
        assert!(e.contains("unknown channel 'rigth_hand'"));
        let e = Spec::parse(r#"{"name":"x","length":1,"keys":[{"t":0.5},{"t":0.2}]}"#).err().unwrap();
        assert!(e.contains("time order"));
    }
    #[test]
    fn interpolates_through_keys() {
        let s = Spec::parse(r#"{"name":"x","length":1,"keys":[{"t":0,"chest":[0,0,0]},{"t":0.5,"chest":[10,0,0]},{"t":1,"chest":[0,0,0]}]}"#).unwrap();
        let tr = s.track("chest", Vec3::ZERO);
        assert!((tr.at(0.5).unwrap().x - 10.0).abs() < 1e-4);
        assert!(tr.at(0.25).unwrap().x > 4.0 && tr.at(0.25).unwrap().x < 7.0);
        assert!(s.track("head", Vec3::ZERO).at(0.3).is_none());
    }
    #[test]
    fn layers_add_offsets_and_ease_in_and_out() {
        let s = Spec::parse(r#"{"name":"x","length":1,"keys":[{"t":0,"chest":[0,0,0]},{"t":1,"chest":[0,0,0]}],
            "layers":[{"from":0.2,"to":0.8,"fade":0.2,"chest":[-20,0,0],"right_hand":[0,0.5,0]}]}"#).unwrap();
        let tr = s.track("chest", Vec3::ZERO);
        assert!((tr.at(0.5).unwrap().x + 20.0).abs() < 1e-4, "full offset in the middle");
        assert!(tr.at(0.1).unwrap().x.abs() < 1e-4 && tr.at(0.9).unwrap().x.abs() < 1e-4, "none outside");
        let ramp = tr.at(0.3).unwrap().x;
        assert!(ramp < -2.0 && ramp > -18.0, "easing in at 0.3: {ramp}");
        // A channel with no keys is offset from its rest value.
        let hand = s.track("right_hand", Vec3::new(1.0, -1.0, 0.0)).at(0.5).unwrap();
        assert!((hand.y + 0.5).abs() < 1e-4, "{hand}");
        let e = Spec::parse(r#"{"name":"x","length":1,"keys":[],"layers":[{"from":0.5,"to":0.2,"chest":[1,0,0]}]}"#).err().unwrap();
        assert!(e.contains("from < to"), "{e}");
    }
    #[test]
    fn channel_first_keyed_late_starts_from_rest() {
        let s = Spec::parse(r#"{"name":"x","length":1,"keys":[{"t":0},{"t":0.5,"chest":[30,0,0]}]}"#).unwrap();
        let tr = s.track("chest", Vec3::ZERO);
        assert!(tr.at(0.0).unwrap().x.abs() < 1e-4, "must start at rest, not hold the t=0.5 pose");
        assert!((tr.at(0.5).unwrap().x - 30.0).abs() < 1e-4);
    }
}
