//! Generate H5 local motion from a rest skeleton and explicit chain declarations.
pub mod batch;
mod chain;
mod ik;
pub mod locomotion;
pub mod recipe;
use crate::{
    h5::{self, Bone, Frame, Packet},
    Skeleton, Transform,
};
pub use chain::{Angles, Chain};
use glam::{DQuat, DVec3};
pub use recipe::MotionRecipe;
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use std::f64::consts::{PI, TAU};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub version: u32,
    pub species: String,
    pub expected_rest_hash: String,
    pub bones: Vec<Bone>,
    pub legs: Vec<Leg>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Leg {
    pub upper: String,
    pub lower: String,
    pub hock: Option<String>,
    pub paw: String,
    pub contact_phase: f64,
    pub chain: Chain,
}

struct Limb<'a> {
    spec: &'a Leg,
    upper: usize,
    lower: usize,
    hock: Option<usize>,
    paw: usize,
    offset: DVec3,
    chain: chain::Prepared,
}

impl Leg {
    fn resolve(&self, sk: &Skeleton, bind: &[Transform]) -> Result<Limb<'_>, String> {
        let index = |name: &str| {
            sk.indices
                .get(name)
                .copied()
                .ok_or_else(|| format!("missing {name}"))
        };
        let (upper, lower, paw) = (index(&self.upper)?, index(&self.lower)?, index(&self.paw)?);
        let hock = self.hock.as_deref().map(index).transpose()?;
        let end = hock.unwrap_or(paw);
        let parent = |i: usize| sk.rig.joints[i].parent;
        if parent(upper) != Some(index("Body")?)
            || parent(lower) != Some(upper)
            || parent(end) != Some(lower)
            || parent(paw) != Some(hock.unwrap_or(lower))
            || !(0.0..1.0).contains(&self.contact_phase)
        {
            return Err(format!(
                "{}: invalid chain hierarchy or contact phase",
                self.paw
            ));
        }
        let rest = [
            bind[lower].translation - bind[upper].translation,
            bind[end].translation - bind[lower].translation,
        ];
        Ok(Limb {
            spec: self,
            upper,
            lower,
            hock,
            paw,
            offset: rest[0] + rest[1],
            chain: self
                .chain
                .prepare(rest)
                .map_err(|e| format!("{}: {e}", self.paw))?,
        })
    }
}

/// Stance travels backwards at constant speed. Match that velocity at both ends of swing.
fn stride(u: f64) -> (f64, f64, f64) {
    const DUTY: f64 = 0.60;
    const SPAN: f64 = 1.062;
    if u <= DUTY {
        return (SPAN * (u / DUTY - 0.5), 0., 0.);
    }
    let p = (u - DUTY) / (1. - DUTY);
    let a = SPAN * (1. - DUTY) / DUTY;
    let s = (PI * p).sin();
    (
        SPAN * 0.5 + a * p - (SPAN + a) * p * p * (3. - 2. * p),
        0.295 * s * s,
        0.22 * (TAU * p).sin() * s,
    )
}

// The packet is Y-up, nose +Z. Blender's +Y maps to -Z, +Z maps to +Y.
// Convert each authored axis through that bone's absolute rest basis exactly once.
fn rotate(row: &mut [Transform], bind: &[Transform], i: usize, axis: DVec3, radians: f64) {
    let local = bind[i].rotation.conjugate() * axis;
    row[i].rotation = DQuat::from_axis_angle(local.normalize(), radians);
}

impl Limb<'_> {
    fn apply(
        &self,
        row: &mut [Transform],
        bind: &[Transform],
        t: f64,
        walk: bool,
        bob: f64,
    ) -> Result<(), String> {
        let (advance, lift, roll) = if walk {
            stride((t - self.spec.contact_phase).rem_euclid(1.))
        } else {
            (0., 0., 0.)
        };
        let goal = self.offset + DVec3::new(0., lift - bob, -advance);
        let Angles { axis, upper, lower } = self.chain.solve(goal)?;
        rotate(row, bind, self.upper, axis, upper);
        rotate(row, bind, self.lower, axis, lower);
        let counter = -(upper + lower);
        if let Some(hock) = self.hock {
            rotate(row, bind, hock, axis, counter);
            rotate(row, bind, self.paw, axis, roll);
        } else {
            rotate(row, bind, self.paw, axis, roll + counter);
        }
        Ok(())
    }
}

impl Profile {
    pub fn generate(self) -> Result<Packet, String> {
        if self.version != 1 || self.species != "legacy" {
            return Err("unsupported profile; retain the species' H5 Python callbacks".into());
        }
        let sk = h5::skeleton(&self.bones)?;
        if sk.rest_hash() != self.expected_rest_hash {
            return Err("rest hash mismatch".into());
        }
        let bind = sk.forward(&[])?;
        let limbs = self
            .legs
            .iter()
            .map(|leg| leg.resolve(&sk, &bind))
            .collect::<Result<Vec<_>, _>>()?;
        let paws: HashSet<_> = self.legs.iter().map(|leg| leg.paw.as_str()).collect();
        if limbs.len() != 4
            || paws != HashSet::from(["ForeLPaw", "ForeRPaw", "HindLPaw", "HindRPaw"])
        {
            return Err("expected four distinct legacy legs".into());
        }
        let index = |name: &str| {
            sk.indices
                .get(name)
                .copied()
                .ok_or_else(|| format!("missing {name}"))
        };
        let body = index("Body")?;
        let neck = index("Neck")?;
        let head = index("Head")?;
        let jaw = index("Jaw")?;
        let ears = [index("EarL")?, index("EarR")?];
        let tail = [index("Tail0")?, index("Tail1")?, index("Tail2")?];
        for (child, parent) in [
            (body, index("Root")?),
            (neck, body),
            (head, neck),
            (jaw, head),
            (ears[0], head),
            (ears[1], head),
            (tail[0], body),
            (tail[1], tail[0]),
            (tail[2], tail[1]),
        ] {
            if sk.rig.joints[child].parent != Some(parent) {
                return Err(format!(
                    "unexpected parent for {}",
                    sk.rig.joints[child].name
                ));
            }
        }
        let mut clips = BTreeMap::new();
        let mut row = vec![Transform::IDENTITY; bind.len()];
        for (name, n, walk) in [("Idle", 90, false), ("Walk", 32, true)] {
            let mut frames: Vec<Frame> = Vec::with_capacity(n + 1);
            for i in 0..n {
                let t = i as f64 / n as f64;
                let ph = t * TAU;
                let bob = if walk {
                    0.042 * (2. * ph - 0.286).sin()
                } else {
                    0.019 * ph.sin()
                };
                row.fill(Transform::IDENTITY);
                row[body].translation = bind[body].rotation.conjugate() * (DVec3::Y * bob);
                let nod = if walk { 2. * ph } else { ph };
                rotate(&mut row, &bind, neck, DVec3::X, 0.056 * (nod - 0.6).sin());
                rotate(
                    &mut row,
                    &bind,
                    head,
                    DVec3::X,
                    0.01 - 0.049 * (nod - 0.97).sin(),
                );
                rotate(
                    &mut row,
                    &bind,
                    jaw,
                    DVec3::X,
                    0.079 + 0.052 * (2. * ph + 0.7).sin(),
                );
                let sway = if walk { 0.14 } else { 0.114 };
                for (j, joint) in tail.into_iter().enumerate() {
                    rotate(
                        &mut row,
                        &bind,
                        joint,
                        DVec3::Y,
                        sway * (ph - 0.57 * j as f64).sin(),
                    );
                }
                for (j, joint) in ears.into_iter().enumerate() {
                    let axis = DVec3::new(0.89, 0., if j == 0 { -0.5 } else { 0.5 });
                    let flick = (ph - 1.22 - j as f64 * 0.42).cos().max(0.).powi(15);
                    rotate(&mut row, &bind, joint, axis, 0.21 * flick - 0.04);
                }
                for limb in &limbs {
                    limb.apply(&mut row, &bind, t, walk, bob)
                        .map_err(|e| format!("{name} frame {i} {}: {e}", limb.spec.paw))?;
                }
                frames.push(row.iter().copied().map(Transform::as_array).collect());
            }
            frames.push(frames[0].clone());
            clips.insert(name.into(), frames);
        }
        Ok(Packet {
            version: Some(1),
            fps: Some(30),
            bones: self.bones,
            expected_rest_hash: Some(self.expected_rest_hash),
            clips,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::stride;

    #[test]
    fn swing_meets_stance_without_a_position_or_velocity_jump() {
        let h = 1e-7;
        for (t, expected) in [(0., -0.531), (0.6, 0.531)] {
            let before = stride((t - h + 1.0) % 1.0);
            let after = stride(t + h);
            for sample in [before, after] {
                assert!((sample.0 - expected).abs() < 2e-7);
                assert!(sample.1.abs() < 1e-10 && sample.2.abs() < 1e-10);
            }
            assert!(((after.0 - before.0) / (2. * h) - 1.062 / 0.6).abs() < 1e-5);
        }
    }
}
