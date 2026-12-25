//! Bone-name based motion recipes. Only the preset builder knows body types.
use super::ik::TwoLink;
use crate::{
    h5::{self, Bone, Frame, Packet},
    Skeleton, Transform,
};
use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    f64::consts::{PI, TAU},
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MotionRecipe {
    pub version: u32,
    pub bones: Vec<Bone>,
    pub expected_rest_hash: Option<String>,
    pub fps: u32,
    pub clips: BTreeMap<String, Clip>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub frames: usize,
    pub fallback_deg: Option<f64>,
    /// False bakes a one-shot (attack, hit, death): the last frame is sampled, not copied.
    #[serde(rename = "loop", default = "yes", skip_serializing_if = "is_yes")]
    pub looped: bool,
    pub blocks: Vec<Block>,
}

#[derive(Deserialize, Serialize, Clone, Copy, Default)]
#[serde(rename_all = "snake_case")]
pub enum Ease {
    #[default]
    Smooth,
    Linear,
    In,
    Out,
    Hold,
}

/// Full offset from the bind at one frame. `ease` shapes the segment leaving the key.
#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Key {
    pub frame: usize,
    /// Degrees about the world bind axes, applied X, then Z, then Y.
    #[serde(default)]
    pub rot: [f64; 3],
    /// Studs along the world bind axes.
    #[serde(default, rename = "move")]
    pub shift: [f64; 3],
    #[serde(default)]
    pub ease: Ease,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Leg {
    pub upper: String,
    pub lower: String,
    pub foot: String,
    pub hock: Option<String>,
    pub pole: Option<[f64; 3]>,
    pub max_degrees: Option<[f64; 2]>,
}

#[derive(Deserialize, Serialize, Clone, Copy, Default)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    #[default]
    Sine,
    Snap,
}

fn yes() -> bool {
    true
}
fn is_yes(v: &bool) -> bool {
    *v
}
fn one() -> u32 {
    1
}
fn forward() -> [f64; 3] {
    [0., 0., 1.]
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "solver", rename_all = "snake_case", deny_unknown_fields)]
pub enum Block {
    /// Hand-timed poses. Adds on top of any loop on the same bone.
    Keys { bone: String, keys: Vec<Key> },
    /// Hand-timed foot or hand target, relative to its rest place.
    Reach { leg: Leg, keys: Vec<Key> },
    Core {
        bone: String,
        axis: [f64; 3],
        amplitude: f64,
        #[serde(default)]
        bias: f64,
        #[serde(default = "one")]
        cycles: u32,
        #[serde(default)]
        phase: f64,
    },
    Stride {
        leg: Leg,
        stride: f64,
        lift: f64,
        duty: f64,
        phase: f64,
        #[serde(default = "forward")]
        axis: [f64; 3],
        #[serde(default = "one")]
        cycles: u32,
    },
    Wave {
        chain: Vec<String>,
        axis: [f64; 3],
        amplitude_deg: f64,
        lag: f64,
        limits_deg: [f64; 2],
        #[serde(default = "one")]
        cycles: u32,
        #[serde(default)]
        phase: f64,
    },
    Hinge {
        bone: String,
        axis: [f64; 3],
        amplitude_deg: f64,
        limits_deg: [f64; 2],
        #[serde(default)]
        bias_deg: f64,
        #[serde(default)]
        shape: Shape,
        #[serde(default = "one")]
        cycles: u32,
        #[serde(default)]
        phase: f64,
    },
}

#[derive(Clone, Copy)]
struct Signal {
    amplitude: f64,
    bias: f64,
    cycles: u32,
    phase: f64,
    shape: Shape,
}

impl Signal {
    fn sample(self, t: f64) -> f64 {
        let s = (TAU * (t * self.cycles as f64 - self.phase)).sin();
        let v = match self.shape {
            Shape::Sine => s,
            Shape::Snap => s.max(0.).powi(8),
        };
        self.bias + self.amplitude * v
    }
}

struct Turn {
    axis: DVec3,
    signal: Signal,
    limits: [f64; 2],
}
struct Pose {
    t: f64,
    rotation: DQuat,
    shift: DVec3,
    ease: Ease,
}
struct Track(Vec<Pose>);

impl Track {
    fn compile(keys: &[Key], clip: &Clip) -> Result<Self, String> {
        let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
            return Err("needs at least one key".into());
        };
        if first.frame != 0 || last.frame > clip.frames {
            return Err(format!("keys must start at 0 and end by {}", clip.frames));
        }
        if clip.looped && (first.rot != last.rot || first.shift != last.shift) {
            return Err(
                "a loop must end on its first key; set \"loop\": false for a one-shot".into(),
            );
        }
        for pair in keys.windows(2) {
            if pair[1].frame <= pair[0].frame {
                return Err(format!("key {} is out of order", pair[1].frame));
            }
            // Blending takes the short way round, so a longer turn needs a key in between.
            if (0..3).any(|i| (pair[1].rot[i] - pair[0].rot[i]).abs() >= 180.) {
                return Err(format!(
                    "turn into key {} needs a key in between",
                    pair[1].frame
                ));
            }
        }
        if keys
            .iter()
            .flat_map(|k| k.rot.iter().chain(&k.shift))
            .any(|v| !v.is_finite())
        {
            return Err("non-finite key".into());
        }
        Ok(Self(
            keys.iter()
                .map(|k| {
                    let [x, y, z] = k.rot.map(f64::to_radians);
                    Pose {
                        t: k.frame as f64 / clip.frames as f64,
                        rotation: DQuat::from_rotation_y(y)
                            * DQuat::from_rotation_z(z)
                            * DQuat::from_rotation_x(x),
                        shift: DVec3::from_array(k.shift),
                        ease: k.ease,
                    }
                })
                .collect(),
        ))
    }
    fn sample(&self, t: f64) -> (DQuat, DVec3) {
        let next = self.0.partition_point(|k| k.t <= t);
        let a = &self.0[next.max(1) - 1];
        let Some(b) = self.0.get(next) else {
            return (a.rotation, a.shift);
        };
        let u = (t - a.t) / (b.t - a.t);
        let u = match a.ease {
            Ease::Smooth => u * u * (3. - 2. * u),
            Ease::Linear => u,
            Ease::In => u * u,
            Ease::Out => u * (2. - u),
            Ease::Hold => 0.,
        };
        (a.rotation.slerp(b.rotation, u), a.shift.lerp(b.shift, u))
    }
}

struct Step {
    keys: Option<Track>,
    links: [usize; 3],
    ik: TwoLink,
    phase: f64,
    cycles: u32,
    stride: f64,
    lift: f64,
    duty: f64,
    axis: DVec3,
}

#[derive(Default)]
struct Channel {
    slides: Vec<(DVec3, Signal)>,
    turn: Option<Turn>,
    keys: Option<Track>,
    step: Option<Step>,
    reserved: bool,
}

fn unit(axis: [f64; 3]) -> Result<DVec3, String> {
    DVec3::from_array(axis)
        .try_normalize()
        .ok_or_else(|| "expected a finite nonzero axis".into())
}

fn timing(frames: usize, cycles: u32, phase: f64) -> Result<(), String> {
    if cycles == 0 || cycles as usize > frames / 4 || !(0.0..1.0).contains(&phase) {
        return Err("need phase in [0,1) and at least four frames per cycle".into());
    }
    Ok(())
}

fn limits([lo, hi]: [f64; 2]) -> Result<(), String> {
    if !(-180. <= lo && lo <= hi && hi <= 180.) {
        return Err("invalid angular bounds".into());
    }
    Ok(())
}

fn index(sk: &Skeleton, name: &str) -> Result<usize, String> {
    sk.indices
        .get(name)
        .copied()
        .ok_or_else(|| format!("missing bone {name}"))
}

impl Clip {
    fn compile(&self, sk: &Skeleton, bind: &[Transform]) -> Result<Vec<Channel>, String> {
        let mut channels: Vec<Channel> = (0..bind.len()).map(|_| Channel::default()).collect();
        let parent = |i: usize| sk.rig().joints[i].parent;
        for block in &self.blocks {
            match block {
                Block::Keys { bone, keys } => {
                    let i = index(sk, bone)?;
                    if channels[i].reserved || channels[i].keys.is_some() {
                        return Err(format!("{bone}: conflicting keys"));
                    }
                    let track = Track::compile(keys, self).map_err(|e| format!("{bone}: {e}"))?;
                    channels[i].keys = Some(track);
                }
                Block::Reach { leg, keys } => {
                    let track =
                        Track::compile(keys, self).map_err(|e| format!("{}: {e}", leg.foot))?;
                    let (links, ik) = leg.bind(sk, bind, &mut channels)?;
                    channels[links[0]].step = Some(Step {
                        keys: Some(track),
                        links,
                        ik,
                        phase: 0.,
                        cycles: 1,
                        stride: 0.,
                        lift: 0.,
                        duty: 0.5,
                        axis: DVec3::Z,
                    });
                }
                Block::Core {
                    bone,
                    axis,
                    amplitude,
                    bias,
                    cycles,
                    phase,
                } => {
                    timing(self.frames, *cycles, *phase)?;
                    let i = index(sk, bone)?;
                    if channels[i].reserved || !amplitude.is_finite() || !bias.is_finite() {
                        return Err(format!("{bone}: invalid or conflicting translation"));
                    }
                    let direction = bind[i].rotation.conjugate() * unit(*axis)?;
                    channels[i].slides.push((
                        direction,
                        Signal {
                            amplitude: *amplitude,
                            bias: *bias,
                            cycles: *cycles,
                            phase: *phase,
                            shape: Shape::Sine,
                        },
                    ));
                }
                Block::Stride {
                    leg,
                    stride,
                    lift,
                    duty,
                    phase,
                    cycles,
                    axis,
                } => {
                    timing(self.frames, *cycles, *phase)?;
                    let axis = unit(*axis)?;
                    if axis.y.abs() > 1e-8
                        || !(0.0..1.).contains(duty)
                        || *duty == 0.
                        || !stride.is_finite()
                        || *stride < 0.
                        || !lift.is_finite()
                        || *lift < 0.
                    {
                        return Err("invalid ground axis, stride, lift or duty".into());
                    }
                    if (*stride > 0. || *lift > 0.)
                        && self.frames as f64 * duty.min(1. - duty) <= *cycles as f64
                    {
                        return Err(format!(
                            "{}: increase frames to sample stance and swing",
                            leg.foot
                        ));
                    }
                    let (links, ik) = leg.bind(sk, bind, &mut channels)?;
                    channels[links[0]].step = Some(Step {
                        keys: None,
                        links,
                        ik,
                        phase: *phase,
                        cycles: *cycles,
                        stride: *stride,
                        lift: *lift,
                        duty: *duty,
                        axis,
                    });
                }
                Block::Wave {
                    chain,
                    axis,
                    amplitude_deg,
                    lag,
                    limits_deg,
                    cycles,
                    phase,
                } => {
                    timing(self.frames, *cycles, *phase)?;
                    limits(*limits_deg)?;
                    let axis = unit(*axis)?;
                    if chain.is_empty() || !(0.0..=1.).contains(lag) || !amplitude_deg.is_finite() {
                        return Err("invalid wave chain, lag or amplitude".into());
                    }
                    let mut previous = None;
                    for (k, name) in chain.iter().enumerate() {
                        let i = index(sk, name)?;
                        if previous.is_some() && parent(i) != previous {
                            return Err(format!("{name}: expected a direct child in wave"));
                        }
                        previous = Some(i);
                        let signal = Signal {
                            amplitude: *amplitude_deg,
                            bias: 0.,
                            cycles: *cycles,
                            phase: *phase + k as f64 * lag,
                            shape: Shape::Sine,
                        };
                        channels[i].rotate(name, bind[i], axis, signal, *limits_deg)?;
                    }
                }
                Block::Hinge {
                    bone,
                    axis,
                    amplitude_deg,
                    bias_deg,
                    shape,
                    cycles,
                    phase,
                    limits_deg,
                } => {
                    timing(self.frames, *cycles, *phase)?;
                    limits(*limits_deg)?;
                    let i = index(sk, bone)?;
                    if !amplitude_deg.is_finite() || !bias_deg.is_finite() {
                        return Err("invalid hinge".into());
                    }
                    let signal = Signal {
                        amplitude: *amplitude_deg,
                        bias: *bias_deg,
                        cycles: *cycles,
                        phase: *phase,
                        shape: *shape,
                    };
                    channels[i].rotate(bone, bind[i], unit(*axis)?, signal, *limits_deg)?;
                }
            }
        }
        let fallback = self.fallback_deg.unwrap_or(0.7);
        if !(0.0..=3.).contains(&fallback) {
            return Err("fallback_deg must be in [0,3]".into());
        }
        // Preserve support paths to explicitly driven bones. Sway free branches
        // with increasing delay, even if the clip contains no explicit blocks.
        let mut tagged: Vec<_> = channels.iter().map(Channel::driven).collect();
        for i in (1..channels.len()).rev() {
            if tagged[i] {
                tagged[parent(i).unwrap()] = true;
            }
        }
        let mut depth = vec![0usize; channels.len()];
        for (i, c) in channels.iter_mut().enumerate() {
            if tagged[i] || fallback == 0. {
                continue;
            }
            depth[i] = parent(i).map_or(1, |p| depth[p] + 1);
            let signal = Signal {
                amplitude: fallback / depth[i] as f64,
                bias: 0.,
                cycles: 1,
                phase: 0.09 * (depth[i] - 1) as f64,
                shape: Shape::Sine,
            };
            let vertical = parent(i).is_some_and(|p| {
                let segment = bind[i].translation - bind[p].translation;
                segment.y.abs() > 0.9 * segment.length()
            });
            c.rotate(
                &sk.rig().joints[i].name,
                bind[i],
                if vertical { DVec3::Z } else { DVec3::Y },
                signal,
                [-3., 3.],
            )?;
        }
        Ok(channels)
    }
}

impl Leg {
    /// Bones between the named joints stay rigid, so legs with extra links work too.
    fn bind(
        &self,
        sk: &Skeleton,
        bind: &[Transform],
        channels: &mut [Channel],
    ) -> Result<([usize; 3], TwoLink), String> {
        let mut chain = vec![index(sk, &self.foot)?];
        let mut marks = vec![];
        let names = [self.hock.as_ref(), Some(&self.lower), Some(&self.upper)];
        for name in names.into_iter().flatten() {
            let goal = index(sk, name)?;
            loop {
                let up = sk.rig().joints[*chain.last().unwrap()].parent;
                let up = up.ok_or_else(|| format!("{}: broken leg hierarchy", self.foot))?;
                chain.push(up);
                if up == goal {
                    break;
                }
            }
            marks.push(goal);
        }
        for &i in &chain {
            if channels[i].driven() {
                return Err(format!("{}: shared IK joint", sk.rig().joints[i].name));
            }
            channels[i].reserved = true;
        }
        let end = if self.hock.is_some() {
            marks.remove(0)
        } else {
            chain[0]
        };
        let [lower, upper] = marks[..] else {
            unreachable!()
        };
        let rest = [
            bind[lower].translation - bind[upper].translation,
            bind[end].translation - bind[lower].translation,
        ];
        let ik = TwoLink::prepare(rest, self.pole, self.max_degrees.unwrap_or([120., 145.]))
            .map_err(|e| format!("{}: {e}", self.foot))?;
        Ok(([upper, lower, end], ik))
    }
}

impl Channel {
    fn driven(&self) -> bool {
        self.reserved || self.turn.is_some() || self.keys.is_some() || !self.slides.is_empty()
    }
    fn rotate(
        &mut self,
        name: &str,
        bind: Transform,
        axis: DVec3,
        signal: Signal,
        limits: [f64; 2],
    ) -> Result<(), String> {
        if self.reserved || self.turn.is_some() {
            return Err(format!("{name}: conflicting rotations"));
        }
        self.turn = Some(Turn {
            axis: bind.rotation.conjugate() * axis,
            signal,
            limits,
        });
        Ok(())
    }
}

impl Step {
    // Stance cancels forward travel. Smoothstep and squared sine give
    // the swing matching velocity at toe-off and touch-down.
    fn travel(&self, t: f64) -> DVec3 {
        let u = (t * self.cycles as f64 - self.phase).rem_euclid(1.);
        let p = ((u - self.duty) / (1. - self.duty)).max(0.);
        let smooth = p * p * (3. - 2. * p);
        self.axis * (self.stride * (0.5 * self.duty - u + smooth))
            + DVec3::Y * (self.lift * (PI * p).sin().powi(2))
    }
    fn apply(
        &self,
        t: f64,
        hip: Transform,
        bind: &[Transform],
        row: &mut [Transform],
    ) -> Result<(), String> {
        // Undo the animated ancestor's transform before IK. Restore the
        // original foot orientation after solving, including any fixed hock.
        let [upper, _, end] = self.links;
        let undo = bind[upper].rotation * hip.rotation.conjugate();
        let (turn, travel) = match &self.keys {
            Some(keys) => keys.sample(t),
            None => (DQuat::IDENTITY, self.travel(t)),
        };
        let target = undo * (bind[end].translation + travel - hip.translation);
        let mut deltas = self.ik.solve(target)?;
        deltas[2] *= undo * turn;
        for (i, q) in self.links.into_iter().zip(deltas) {
            let r = bind[i].rotation;
            row[i].rotation = (r.conjugate() * q * r).normalize();
        }
        Ok(())
    }
}

fn bake(clip: &Clip, sk: &Skeleton, bind: &[Transform]) -> Result<Vec<Frame>, String> {
    let channels = clip.compile(sk, bind)?;
    let mut row = vec![Transform::IDENTITY; bind.len()];
    let mut world = row.clone();
    let mut frames: Vec<Frame> = Vec::with_capacity(clip.frames + 1);
    for f in 0..clip.frames + usize::from(!clip.looped) {
        row.fill(Transform::IDENTITY);
        let t = f as f64 / clip.frames as f64;
        for (i, c) in channels.iter().enumerate() {
            let joint = &sk.rig().joints[i];
            let parent = joint.parent.map_or(Transform::IDENTITY, |p| world[p]);
            let base = parent.compose(sk.links[i].before);
            for (axis, signal) in &c.slides {
                row[i].translation += *axis * signal.sample(t);
            }
            if let Some(r) = &c.turn {
                let angle = r.signal.sample(t).clamp(r.limits[0], r.limits[1]);
                row[i].rotation = DQuat::from_axis_angle(r.axis, angle.to_radians());
            }
            if let Some(keys) = &c.keys {
                let (turn, shift) = keys.sample(t);
                let r = bind[i].rotation;
                row[i].translation += r.conjugate() * shift;
                row[i].rotation = (r.conjugate() * turn * r * row[i].rotation).normalize();
            }
            if let Some(step) = &c.step {
                step.apply(t, base, bind, &mut row)
                    .map_err(|e| format!("frame {f} {}: {e}", joint.name))?;
            }
            world[i] = base.compose(row[i]);
            if !world[i].translation.is_finite() || !world[i].rotation.is_finite() {
                return Err(format!("non-finite pose at {} frame {f}", joint.name));
            }
            if let Some(prev) = frames.last() {
                let v = prev[i];
                if row[i]
                    .rotation
                    .dot(DQuat::from_xyzw(v[4], v[5], v[6], v[3]))
                    < 0.
                {
                    row[i].rotation = -row[i].rotation;
                }
            }
        }
        frames.push(row.iter().copied().map(Transform::as_array).collect());
    }
    if clip.looped {
        frames.push(frames[0].clone());
    }
    Ok(frames)
}

impl MotionRecipe {
    pub fn bake(self) -> Result<Packet, String> {
        if self.version != 1 || !(1..=240).contains(&self.fps) || self.clips.is_empty() {
            return Err("expected v1, fps 1..240 and at least one clip".into());
        }
        let sk = h5::skeleton(&self.bones)?;
        if self
            .expected_rest_hash
            .as_deref()
            .is_some_and(|h| h != sk.rest_hash())
        {
            return Err("rest hash mismatch".into());
        }
        let bind = sk.forward(&[])?;
        let mut clips = BTreeMap::new();
        let mut budget = 2_000_000usize;
        for (name, clip) in self.clips {
            if name.trim().is_empty() || !(4..=16384).contains(&clip.frames) {
                return Err("expected a named clip with 4..16384 intervals".into());
            }
            budget = budget
                .checked_sub((clip.frames + 1).saturating_mul(bind.len()))
                .ok_or("recipe exceeds two million joint samples")?;
            let frames = bake(&clip, &sk, &bind).map_err(|e| format!("{name}: {e}"))?;
            clips.insert(name, frames);
        }
        Ok(Packet {
            version: Some(1),
            bones: self.bones,
            expected_rest_hash: Some(sk.rest_hash().into()),
            fps: Some(self.fps),
            clips,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drifter() -> MotionRecipe {
        serde_json::from_str(include_str!("../../examples/drifter.json")).unwrap()
    }

    #[test]
    fn core_and_wave_resolve_with_a_delayed_free_branch() {
        let r = drifter();
        let sk = h5::skeleton(&r.bones).unwrap();
        let channels = r.clips["Drift"]
            .compile(&sk, &sk.forward(&[]).unwrap())
            .unwrap();
        let (axis, bob) = channels[0].slides[0];
        assert_eq!(axis, DVec3::Y);
        assert!((bob.sample(0.125) - 0.18).abs() < 1e-10);
        let wave = |i: usize| channels[i].turn.as_ref().unwrap().signal;
        assert_eq!(wave(1).sample(0.25), wave(2).sample(0.375));
        assert_eq!(wave(5).amplitude, 0.7);
        assert!(channels[0].turn.is_none());
    }

    #[test]
    fn snap_has_a_closed_half_cycle_and_sine_respects_phase() {
        let mut s = Signal {
            bias: 2.,
            amplitude: 5.,
            cycles: 2,
            phase: 0.25,
            shape: Shape::Snap,
        };
        assert_eq!(s.sample(0.), 2.);
        assert_eq!(s.sample(0.25), 7.);
        s.shape = Shape::Sine;
        assert_eq!(s.sample(0.), -3.);
    }

    #[test]
    fn swing_meets_stance_with_continuous_velocity() {
        let r: MotionRecipe =
            serde_json::from_str(include_str!("../../examples/tripod.json")).unwrap();
        let sk = h5::skeleton(&r.bones).unwrap();
        let channels = r.clips["March"]
            .compile(&sk, &sk.forward(&[]).unwrap())
            .unwrap();
        let step = channels[2].step.as_ref().unwrap();
        let h = 1e-7;
        for u in [0., step.duty] {
            let velocity = (step.travel(u + h) - step.travel(u - h)) / (2. * h);
            assert!(velocity.distance(-step.stride * DVec3::Z) < 1e-5);
            assert_eq!(step.travel(u).y, 0.);
        }
    }
}
