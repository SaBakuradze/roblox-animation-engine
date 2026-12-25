//! Presets only. All motion, including the leg solve, runs through MotionRecipe.
pub use super::recipe::Leg;
use super::recipe::{Block, Clip, MotionRecipe, Shape};
use crate::h5::{self, Bone, Packet};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Archetype {
    Biped,
    Quadruped,
    MultiLegged,
    Flyer,
    Serpentine,
}

impl Archetype {
    fn schedule(self, count: usize) -> Result<Vec<f64>, String> {
        match (self, count) {
            (Self::Biped, 2) => Ok(vec![0., 0.5]),
            (Self::Quadruped, 4) => Ok(vec![0.25, 0.75, 0., 0.5]),
            // Left/right pairs, front to back. Switch the leading side each
            // pair for alternating tripods (six legs) or tetrapods (eight).
            (Self::MultiLegged, 5..) if count.is_multiple_of(2) => {
                Ok((0..count).map(|i| ((i + i / 2) % 2) as f64 * 0.5).collect())
            }
            // Odd legs are ordered around the body, with a traveling wave.
            (Self::MultiLegged, 5..) => Ok((0..count).map(|i| i as f64 / count as f64).collect()),
            _ => Err(format!("wrong leg count {count} for {self:?}")),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub version: u32,
    pub template: Archetype,
    pub expected_rest_hash: Option<String>,
    pub bones: Vec<Bone>,
    pub body: String,
    pub wings: Option<[String; 2]>,
    pub spine: Option<Vec<String>>,
    #[serde(default)]
    pub legs: Vec<Leg>,
    pub arms: Option<[String; 2]>,
    pub walk_frames: Option<usize>,
    pub stride: Option<f64>,
    pub lift: Option<f64>,
    pub duty: Option<f64>,
}

#[derive(Serialize)]
pub struct Gait {
    pub template: Archetype,
    pub walk_frames: usize,
    pub stride: f64,
    pub speed: f64,
    pub lift: f64,
    pub duty: f64,
    pub contacts: BTreeMap<String, f64>,
}

const Y: [f64; 3] = [0., 1., 0.];
const X: [f64; 3] = [1., 0., 0.];
const Z: [f64; 3] = [0., 0., 1.];

fn clip(frames: usize, blocks: Vec<Block>) -> Clip {
    Clip {
        frames,
        blocks,
        looped: true,
        fallback_deg: None,
    }
}
fn oscillate(bone: &str, axis: [f64; 3], amplitude_deg: f64, phase: f64) -> Block {
    Block::Hinge {
        bone: bone.into(),
        axis,
        amplitude_deg,
        phase,
        cycles: 1,
        limits_deg: [-75., 75.],
        shape: Shape::Sine,
        bias_deg: 0.,
    }
}
impl Profile {
    fn core(&self, axis: [f64; 3], amplitude: f64, bias: f64, cycles: u32, phase: f64) -> Block {
        Block::Core {
            bone: self.body.clone(),
            axis,
            amplitude,
            bias,
            cycles,
            phase,
        }
    }
    fn air_or_serpent(&self) -> Result<BTreeMap<String, Clip>, String> {
        if !self.legs.is_empty()
            || self.arms.is_some()
            || self.walk_frames.is_some()
            || self.duty.is_some()
            || self.stride.is_some()
            || self.lift.is_some()
        {
            return Err("ground settings on non-walking preset".into());
        }
        let mut clips = BTreeMap::new();
        for idle in [true, false] {
            let mut blocks = vec![];
            let (active, n) = match self.template {
                Archetype::Flyer => {
                    let wings = self.wings.as_ref().ok_or("flyer needs two wings")?;
                    if self.spine.is_some() || wings.contains(&self.body) {
                        return Err("invalid flyer bindings".into());
                    }
                    blocks.push(self.core(Y, if idle { 0.08 } else { 0.16 }, 0., 1, 0.1));
                    let angle = if idle { 12. } else { 42. };
                    blocks.push(oscillate(&wings[0], Z, angle, 0.));
                    blocks.push(oscillate(&wings[1], Z, -angle, 0.));
                    ("Fly", 24)
                }
                Archetype::Serpentine => {
                    let chain = self.spine.as_ref().ok_or("serpentine needs a spine")?;
                    if self.wings.is_some() || chain.len() < 2 {
                        return Err("invalid serpentine bindings".into());
                    }
                    blocks.push(self.core(X, if idle { 0.015 } else { 0.12 }, 0., 1, 0.));
                    blocks.push(Block::Wave {
                        chain: chain.clone(),
                        axis: Y,
                        amplitude_deg: if idle { 3. } else { 19. },
                        cycles: 1,
                        phase: 0.,
                        lag: 0.12,
                        limits_deg: [-25., 25.],
                    });
                    ("Slither", 48)
                }
                _ => unreachable!(),
            };
            clips.insert(
                if idle { "Idle" } else { active }.into(),
                clip(if idle { 90 } else { n }, blocks),
            );
        }
        Ok(clips)
    }

    pub fn recipe(self) -> Result<(MotionRecipe, Option<Gait>), String> {
        if self.version != 2 {
            return Err("expected v2 preset".into());
        }
        let sk = h5::skeleton(&self.bones)?;
        if self
            .expected_rest_hash
            .as_deref()
            .is_some_and(|h| h != sk.rest_hash())
        {
            return Err("rest hash mismatch".into());
        }
        let hash = sk.rest_hash().to_owned();
        let index = |name: &str| {
            sk.indices
                .get(name)
                .copied()
                .ok_or_else(|| format!("missing bone {name}"))
        };
        let body = index(&self.body)?;
        let mut used = HashSet::new();
        for leg in &self.legs {
            for name in [&leg.upper, &leg.lower, &leg.foot]
                .into_iter()
                .chain(leg.hock.iter())
            {
                if !used.insert(index(name)?) {
                    return Err("shared limb binding".into());
                }
            }
        }
        if self.arms.is_some() && self.template != Archetype::Biped {
            return Err("arms require biped".into());
        }
        for name in self
            .arms
            .iter()
            .flatten()
            .chain(self.wings.iter().flatten())
        {
            if !used.insert(index(name)?) {
                return Err("conflicting arm or wing".into());
            }
        }
        for name in self
            .legs
            .iter()
            .map(|l| &l.upper)
            .chain(self.arms.iter().flatten())
            .chain(self.wings.iter().flatten())
            .chain(self.spine.iter().filter_map(|s| s.first()))
        {
            let mut id = index(name)?;
            if id == body && self.template != Archetype::Serpentine {
                return Err("limb cannot be body".into());
            }
            while id != body {
                id = sk.rig().joints[id]
                    .parent
                    .ok_or("limb must descend from body")?;
                if used.contains(&id) {
                    return Err("nested limbs".into());
                }
            }
        }
        let (clips, gait) = match self.template {
            Archetype::Flyer | Archetype::Serpentine => (self.air_or_serpent()?, None),
            _ => {
                if self.wings.is_some() || self.spine.is_some() {
                    return Err("use a recipe for mixed presets".into());
                }
                let phases = self.template.schedule(self.legs.len())?;
                let bind = sk.forward(&[])?;
                let mut size = f64::INFINITY;
                let mut contacts = BTreeMap::new();
                for (leg, &phase) in self.legs.iter().zip(&phases) {
                    let a = bind[index(&leg.upper)?].translation;
                    let b = bind[index(&leg.lower)?].translation;
                    let c = bind[index(leg.hock.as_ref().unwrap_or(&leg.foot))?].translation;
                    size = size.min(a.distance(b) + b.distance(c));
                    contacts.insert(leg.foot.clone(), phase);
                }
                let (duty, sway, bob, beats) = match self.template {
                    Archetype::Biped => (0.60, 0.044, 0.022, 2),
                    Archetype::Quadruped => (0.65, 0.014, 0.012, 4),
                    Archetype::MultiLegged => (0.70, 0.008, 0.009, 2),
                    _ => unreachable!(),
                };
                let duty = self.duty.unwrap_or(duty);
                let stride = self.stride.unwrap_or(size * 0.65);
                let lift = self.lift.unwrap_or(size * 0.105);
                let walk_frames = self.walk_frames.unwrap_or(36);
                if !(12..=600).contains(&walk_frames)
                    || !(0.5..=0.85).contains(&duty)
                    || stride <= 0.
                    || lift <= 0.
                    || !stride.is_finite()
                    || !lift.is_finite()
                {
                    return Err("invalid gait parameters".into());
                }
                let mut idle = vec![self.core(Y, 0.009 * size, -0.009 * size, 1, 0.75)];
                let mut walk = vec![
                    self.core(Y, bob * size, -0.055 * size, beats, 0.25),
                    self.core(X, -sway * size, 0., 1, 0.),
                ];
                if let Some(arms) = &self.arms {
                    for (name, side) in arms.iter().zip([-1., 1.]) {
                        idle.push(oscillate(name, X, 1.15 * side, 0.));
                        walk.push(oscillate(name, X, 19. * side, duty * 0.5));
                    }
                }
                for (leg, phase) in self.legs.iter().zip(phases) {
                    let step = |stride, lift| Block::Stride {
                        leg: leg.clone(),
                        stride,
                        lift,
                        duty,
                        phase,
                        cycles: 1,
                        axis: Z,
                    };
                    idle.push(step(0., 0.));
                    walk.push(step(stride, lift));
                }
                let gait = Gait {
                    template: self.template,
                    walk_frames,
                    stride,
                    lift,
                    duty,
                    speed: stride * 30. / walk_frames as f64,
                    contacts,
                };
                (
                    BTreeMap::from([
                        ("Idle".into(), clip(90, idle)),
                        ("Walk".into(), clip(walk_frames, walk)),
                    ]),
                    Some(gait),
                )
            }
        };
        Ok((
            MotionRecipe {
                version: 1,
                bones: self.bones,
                expected_rest_hash: Some(hash),
                fps: 30,
                clips,
            },
            gait,
        ))
    }

    pub fn generate(self) -> Result<(Packet, Option<Gait>), String> {
        let (recipe, gait) = self.recipe()?;
        Ok((recipe.bake()?, gait))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn biped_alternates() {
        assert_eq!(Archetype::Biped.schedule(2).unwrap(), [0., 0.5]);
        assert!(Archetype::Biped.schedule(4).is_err());
    }
    #[test]
    fn quadruped_has_four_even_beats() {
        assert_eq!(
            Archetype::Quadruped.schedule(4).unwrap(),
            [0.25, 0.75, 0., 0.5]
        );
        assert!(Archetype::Quadruped.schedule(2).is_err());
    }
    #[test]
    fn multi_legged_alternates_tripods_or_tetrapods() {
        assert_eq!(
            Archetype::MultiLegged.schedule(6).unwrap(),
            [0., 0.5, 0.5, 0., 0., 0.5]
        );
        assert_eq!(
            Archetype::MultiLegged.schedule(8).unwrap(),
            [0., 0.5, 0.5, 0., 0., 0.5, 0.5, 0.]
        );
        assert_eq!(
            Archetype::MultiLegged.schedule(5).unwrap(),
            [0., 0.2, 0.4, 0.6, 0.8]
        );
        assert!(Archetype::MultiLegged.schedule(4).is_err());
    }
}
