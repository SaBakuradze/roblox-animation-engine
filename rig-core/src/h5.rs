//! Replay evaluated H5 local channels from the Blender verification packet.
//! Mesh, face and palette fields have no role in skeletal evaluation.
use crate::{
    clip::Priority,
    r6::{escape, pose},
    Binding, Joint, Rig, Skeleton, Transform,
};
use glam::DMat3;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt::Write};

pub type Bone = (String, usize, [f64; 12]);
pub type Frame = Vec<[f64; 7]>;
#[derive(Deserialize, Serialize)]
pub struct Packet {
    #[serde(default)]
    pub version: Option<u32>,
    pub bones: Vec<Bone>,
    pub clips: BTreeMap<String, Vec<Frame>>,
    #[serde(default)]
    pub fps: Option<u32>,
    #[serde(default)]
    pub expected_rest_hash: Option<String>,
}

#[derive(Serialize)]
pub struct Replay {
    pub version: u32,
    pub fps: u32,
    pub rest_hash: String,
    pub joints: Vec<String>,
    pub clips: BTreeMap<String, Vec<Frame>>,
}

fn components(t: Transform) -> [f64; 12] {
    let mut m = [0.; 12];
    m[..3].copy_from_slice(&t.translation.to_array());
    m[3..].copy_from_slice(&DMat3::from_quat(t.rotation).transpose().to_cols_array());
    m
}

pub(crate) fn skeleton(bones: &[Bone]) -> Result<Skeleton, String> {
    let mut binds: Vec<Transform> = Vec::new();
    let mut joints = Vec::new();
    for (name, p, m) in bones.iter().cloned() {
        // Input is row-major 3x4 world bind in mesh-centered, Y-up studs.
        let [a, b, c, x, d, e, f, y, g, h, i, z] = m;
        let bind = Transform::from_bind(&[x, y, z, a, b, c, d, e, f, g, h, i])
            .map_err(|err| format!("{name}: {err}"))?;
        let parent = p.checked_sub(1);
        let local = match parent {
            None => bind,
            Some(index) => binds
                .get(index)
                .ok_or_else(|| format!("{name}: missing or forward parent"))?
                .inverse()
                .compose(bind),
        };
        binds.push(bind);
        joints.push(Joint {
            name,
            parent,
            binding: Binding::Bone {
                rest: components(local),
            },
            role: None,
            contact: None,
        });
    }
    Skeleton::new(Rig {
        id: "H5".into(),
        units: "studs".into(),
        basis: "right_handed_y_up".into(),
        joints,
    })
}

impl Packet {
    /// Every clip as a KeyframeSequence, for Insert from File in Studio. A Pose holds the joint's own
    /// delta from rest, which is what the packet stores, so the bones must come from the real rig
    /// (studio/read_rig.luau). Clips named in `one_shots` get Action priority and do not loop.
    pub fn rbxmx(&self, one_shots: &[String]) -> Result<String, String> {
        let sk = skeleton(&self.bones)?;
        let fps = self.fps.unwrap_or(30) as f64;
        let mut n = 0;
        let mut next = || {
            n += 1;
            n
        };
        let mut xml = String::from("<roblox version=\"4\">\n");
        for (name, frames) in &self.clips {
            if !crate::clip::valid_text(name) {
                return Err("a clip name has characters Studio cannot read".into());
            }
            let looped = !one_shots.contains(name);
            let priority = match (looped, name.as_str()) {
                (true, "Idle") => Priority::Idle,
                (true, _) => Priority::Movement,
                _ => Priority::Action,
            };
            writeln!(xml, r#"<Item class="KeyframeSequence" referent="RBX{}"><Properties><string name="Name">{}</string><bool name="Loop">{looped}</bool><token name="Priority">{}</token></Properties>"#, next(), escape(name), priority.token()).unwrap();
            for (f, row) in frames.iter().enumerate() {
                let row = row
                    .iter()
                    .map(|d| Transform::from_delta(*d))
                    .collect::<Result<Vec<_>, _>>()?;
                if row.len() != self.bones.len() {
                    return Err(format!("{name} frame {f}: wrong number of pose deltas"));
                }
                writeln!(xml, r#"<Item class="Keyframe" referent="RBX{}"><Properties><string name="Name">Keyframe</string><float name="Time">{}</float></Properties>"#, next(), f as f64 / fps).unwrap();
                pose(&mut xml, &sk, &row, 0, &mut next);
                xml.push_str("</Item>\n");
            }
            xml.push_str("</Item>\n");
        }
        xml.push_str("</roblox>\n");
        Ok(xml)
    }

    pub fn replay(self) -> Result<Replay, String> {
        // The original packet has no metadata and uses 30 Hz.
        let fps = self.fps.unwrap_or(30);
        if self.version.unwrap_or(1) != 1 || fps == 0 || self.clips.is_empty() {
            return Err("expected an H5 v1 packet with clips and positive fps".into());
        }
        let sk = skeleton(&self.bones)?;
        if self
            .expected_rest_hash
            .as_deref()
            .is_some_and(|h| h != sk.rest_hash())
        {
            return Err("H5 rest hash mismatch".into());
        }
        // Reuse each owned frame's output storage and one contiguous scratch row.
        let mut row = vec![Transform::IDENTITY; sk.rig.joints.len()];
        let mut clips = self.clips;
        // Dense channels are already baked. Preserve every supplied endpoint, including one-shots.
        for (name, frames) in &mut clips {
            if name.trim().is_empty() || frames.is_empty() {
                return Err("empty H5 clip".into());
            }
            for (i, frame) in frames.iter_mut().enumerate() {
                if frame.len() != row.len() {
                    return Err(format!("{name} frame {i}: wrong number of pose deltas"));
                }
                let context = |e: String| format!("{name} frame {i}: {e}");
                for (dest, src) in row.iter_mut().zip(frame.iter()) {
                    *dest = Transform::from_delta(*src).map_err(context)?;
                }
                sk.forward_in_place(&mut row).map_err(context)?;
                for (dest, src) in frame.iter_mut().zip(&row) {
                    *dest = src.as_array();
                }
            }
        }
        Ok(Replay {
            version: 1,
            fps,
            rest_hash: sk.hash,
            joints: sk.rig.joints.into_iter().map(|j| j.name).collect(),
            clips,
        })
    }
}
