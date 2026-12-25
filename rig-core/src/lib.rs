//! Offline, parent-first forward kinematics. No dependency on anim's R15 layout.
pub mod clip;
pub mod creature;
pub mod h5;
pub mod r6;
mod transform;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
pub use transform::Transform;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    pub version: u32,
    pub jobs: Vec<Job>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub rig: Rig,
    pub expected_rest_hash: Option<String>,
    pub poses: Vec<Vec<Delta>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rig {
    pub id: String,
    pub units: String,
    pub basis: String,
    pub joints: Vec<Joint>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Joint {
    pub name: String,
    /// Zero-based index into joints. Only the first joint may omit its parent.
    pub parent: Option<usize>,
    pub binding: Binding,
    pub role: Option<String>,
    pub contact: Option<[f64; 3]>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Binding {
    Bone { rest: [f64; 12] },
    Motor6d { c0: [f64; 12], c1: [f64; 12] },
}

impl Binding {
    // Binary, length-delimited rest data keeps the hash independent of JSON
    // formatting. Signed zeros describe the same transform.
    fn hash_into(&self, digest: &mut Sha256) {
        let matrices: &[&[f64; 12]] = match self {
            Self::Bone { rest } => &[rest],
            Self::Motor6d { c0, c1 } => &[c0, c1],
        };
        digest.update([matrices.len() as u8]);
        for matrix in matrices {
            for &v in *matrix {
                let canonical = if v == 0.0 { 0.0 } else { v };
                digest.update(canonical.to_le_bytes());
            }
        }
    }

    fn offsets(&self) -> Result<(Transform, Transform), String> {
        match self {
            Self::Bone { rest } => Ok((Transform::from_bind(rest)?, Transform::IDENTITY)),
            Self::Motor6d { c0, c1 } => Ok((
                Transform::from_bind(c0)?,
                Transform::from_bind(c1)?.inverse(),
            )),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delta {
    pub joint: String,
    /// Translation XYZ followed by a quaternion in WXYZ order.
    pub transform: [f64; 7],
}

struct Link {
    before: Transform,
    after: Transform,
}

/// Validated, immutable hierarchy. Bind conversions and C1 inversions run once per rig.
pub struct Skeleton {
    rig: Rig,
    indices: HashMap<String, usize>,
    links: Vec<Link>,
    hash: String,
}

impl Skeleton {
    pub fn new(rig: Rig) -> Result<Self, String> {
        if rig.id.trim().is_empty() || rig.joints.is_empty() {
            return Err("expected a rig ID and at least one joint".into());
        }
        if rig.units != "studs" || rig.basis != "right_handed_y_up" {
            return Err("expected studs and right_handed_y_up coordinates".into());
        }
        let mut indices = HashMap::new();
        let mut links = Vec::with_capacity(rig.joints.len());
        // Hash the ordered rest data. Labels for contacts, roles and the asset ID
        // do not change compatibility. The format prefix also fixes units and axes.
        let mut digest = Sha256::new();
        digest.update(b"rig-v1/studs/right_handed_y_up\n");
        for (i, j) in rig.joints.iter().enumerate() {
            if j.name.trim().is_empty() || indices.insert(j.name.clone(), i).is_some() {
                return Err(format!(
                    "empty or duplicate joint name at {i}: {:?}",
                    j.name
                ));
            }
            match (i, j.parent) {
                (0, None) => (),
                (_, Some(p)) if p < i => (),
                _ => {
                    return Err(format!(
                        "{}: expected one root followed by parent-first joints",
                        j.name
                    ))
                }
            }
            if j.contact.is_some_and(|p| !p.iter().all(|n| n.is_finite())) {
                return Err(format!("{}: invalid contact", j.name));
            }
            let (before, after) = j
                .binding
                .offsets()
                .map_err(|e| format!("{}: {e}", j.name))?;
            links.push(Link { before, after });
            digest.update((j.name.len() as u64).to_le_bytes());
            digest.update(j.name.as_bytes());
            digest.update(j.parent.map_or(u64::MAX, |p| p as u64).to_le_bytes());
            j.binding.hash_into(&mut digest);
        }
        Ok(Self {
            rig,
            indices,
            links,
            hash: format!("{:x}", digest.finalize()),
        })
    }

    pub fn rig(&self) -> &Rig {
        &self.rig
    }

    pub fn rest_hash(&self) -> &str {
        &self.hash
    }

    /// Omitted joints are at rest. The returned order matches rig.joints.
    pub fn forward(&self, pose: &[Delta]) -> Result<Vec<Transform>, String> {
        let mut deltas = vec![Transform::IDENTITY; self.links.len()];
        let mut seen = HashSet::new();
        for d in pose {
            let &i = self
                .indices
                .get(&d.joint)
                .ok_or_else(|| format!("unknown joint {:?}", d.joint))?;
            if !seen.insert(i) {
                return Err(format!("duplicate delta for {}", d.joint));
            }
            deltas[i] =
                Transform::from_delta(d.transform).map_err(|e| format!("{}: {e}", d.joint))?;
        }
        self.forward_in_place(&mut deltas)?;
        Ok(deltas)
    }

    fn forward_dense(&self, deltas: &[Transform]) -> Result<Vec<Transform>, String> {
        let mut world = deltas.to_vec();
        self.forward_in_place(&mut world)?;
        Ok(world)
    }

    // Parent-first order means every parent has already been converted to world space.
    fn forward_in_place(&self, world: &mut [Transform]) -> Result<(), String> {
        if world.len() != self.links.len() {
            return Err("wrong number of pose deltas".into());
        }
        for (i, link) in self.links.iter().enumerate() {
            let joint = &self.rig.joints[i];
            let parent = joint.parent.map_or(Transform::IDENTITY, |p| world[p]);
            let delta = world[i];
            // Bone: P * rest * D. Motor6D: P * C0 * D * inverse(C1).
            let w = parent
                .compose(link.before)
                .compose(delta)
                .compose(link.after);
            if !w.translation.is_finite() || !w.rotation.is_finite() {
                return Err(format!("{}: world transform overflow", joint.name));
            }
            world[i] = w;
        }
        Ok(())
    }
}

#[derive(Serialize)]
pub struct Output {
    pub version: u32,
    pub results: Vec<Evaluation>,
}

#[derive(Serialize)]
pub struct Evaluation {
    pub id: String,
    pub rest_hash: String,
    pub joints: Vec<String>,
    pub world: Vec<Vec<[f64; 7]>>,
}

impl Batch {
    pub fn evaluate(self) -> Result<Output, String> {
        if self.version != 1 || self.jobs.is_empty() {
            return Err("expected version 1 and at least one job".into());
        }
        let mut ids = HashSet::new();
        let mut results = Vec::with_capacity(self.jobs.len());
        for job in self.jobs {
            let id = job.rig.id.clone();
            if !ids.insert(id.clone()) {
                return Err(format!("duplicate rig ID {id}"));
            }
            let skel = Skeleton::new(job.rig).map_err(|e| format!("{id}: {e}"))?;
            if job
                .expected_rest_hash
                .as_deref()
                .is_some_and(|h| h != skel.rest_hash())
            {
                return Err(format!("{id}: rest hash mismatch"));
            }
            let mut world = Vec::with_capacity(job.poses.len());
            for (i, pose) in job.poses.iter().enumerate() {
                let frame = skel
                    .forward(pose)
                    .map_err(|e| format!("{id} pose {i}: {e}"))?;
                world.push(frame.into_iter().map(Transform::as_array).collect());
            }
            results.push(Evaluation {
                id,
                rest_hash: skel.hash,
                joints: skel.rig.joints.into_iter().map(|j| j.name).collect(),
                world,
            });
        }
        Ok(Output {
            version: 1,
            results,
        })
    }
}
