//! The R15 rig, read once from Studio into rig/r15.json and compiled into the binary.
use glam::{Quat, Vec3};
use serde::Deserialize;
use std::collections::HashMap;

/// Part order used everywhere. Index 0 is the root; every other part has exactly one parent joint.
pub const PARTS: [&str; 16] = [
    "HumanoidRootPart", "LowerTorso", "UpperTorso", "Head",
    "RightUpperArm", "RightLowerArm", "RightHand",
    "LeftUpperArm", "LeftLowerArm", "LeftHand",
    "RightUpperLeg", "RightLowerLeg", "RightFoot",
    "LeftUpperLeg", "LeftLowerLeg", "LeftFoot",
];
pub const HRP: usize = 0;
pub const LT: usize = 1;
pub const UT: usize = 2;
pub const HEAD: usize = 3;
pub const RUA: usize = 4;
pub const RLA: usize = 5;
pub const RH: usize = 6;
pub const LUA: usize = 7;
pub const LLA: usize = 8;
pub const LH: usize = 9;
pub const RUL: usize = 10;
pub const RLL: usize = 11;
pub const RF: usize = 12;
pub const LUL: usize = 13;
pub const LLL: usize = 14;
pub const LF: usize = 15;

/// A rigid transform: rotation then position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Xf {
    pub r: Quat,
    pub p: Vec3,
}
impl Xf {
    pub const ID: Xf = Xf { r: Quat::IDENTITY, p: Vec3::ZERO };
    pub fn pos(p: Vec3) -> Xf { Xf { r: Quat::IDENTITY, p } }
    pub fn rot(r: Quat) -> Xf { Xf { r, p: Vec3::ZERO } }
    pub fn mul(&self, o: &Xf) -> Xf { Xf { r: (self.r * o.r).normalize(), p: self.p + self.r * o.p } }
    pub fn point(&self, v: Vec3) -> Vec3 { self.p + self.r * v }
}

pub struct Rig {
    pub size: [Vec3; 16],
    pub rest: [Vec3; 16],
    pub parent: [usize; 16],
    pub joint: [String; 16],
    pub c0: [Vec3; 16],
    pub c1: [Vec3; 16],
    pub ground_y: f32,
}

#[derive(Deserialize)]
struct PartJ { size: [f32; 3], rest: [f32; 3] }
#[derive(Deserialize)]
struct JointJ { part0: String, part1: String, c0: [f32; 3], c1: [f32; 3] }
#[derive(Deserialize)]
struct RigJ { parts: HashMap<String, PartJ>, joints: HashMap<String, JointJ> }

fn v(a: [f32; 3]) -> Vec3 { Vec3::from_array(a) }
fn idx(name: &str) -> usize { PARTS.iter().position(|p| *p == name).unwrap_or_else(|| panic!("unknown part {name}")) }

impl Rig {
    pub fn r15() -> Rig { Rig::from_json(include_str!("../rig/r15.json")).expect("rig/r15.json is broken") }

    pub fn from_json(text: &str) -> Result<Rig, String> {
        let j: RigJ = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let mut rig = Rig {
            size: [Vec3::ZERO; 16], rest: [Vec3::ZERO; 16], parent: [usize::MAX; 16],
            joint: Default::default(), c0: [Vec3::ZERO; 16], c1: [Vec3::ZERO; 16],
            ground_y: 0.0,
        };
        for (i, name) in PARTS.iter().enumerate() {
            let p = j.parts.get(*name).ok_or(format!("part {name} missing"))?;
            rig.size[i] = v(p.size);
            rig.rest[i] = v(p.rest);
        }
        for (name, jt) in &j.joints {
            let c = idx(&jt.part1);
            if rig.parent[c] != usize::MAX { return Err(format!("{} has two parent joints", jt.part1)); }
            rig.parent[c] = idx(&jt.part0);
            rig.joint[c] = name.clone();
            rig.c0[c] = v(jt.c0);
            rig.c1[c] = v(jt.c1);
        }
        for i in 1..16 {
            if rig.parent[i] == usize::MAX { return Err(format!("{} has no parent joint", PARTS[i])); }
            if rig.parent[i] >= i { return Err(format!("{} listed before its parent", PARTS[i])); }
            let err = (rig.rest[rig.parent[i]] + rig.c0[i] - rig.c1[i] - rig.rest[i]).length();
            if err > 1e-3 { return Err(format!("joint {} misses the rest pose by {err:.4} studs", rig.joint[i])); }
        }
        rig.ground_y = rig.rest[RF].y - rig.size[RF].y * 0.5;
        Ok(rig)
    }

    /// World (character-space) transform of every part, given each joint's animation transform.
    pub fn forward(&self, local: &[Xf; 16]) -> [Xf; 16] {
        let mut w = [Xf::ID; 16];
        for i in 1..16 {
            w[i] = self.child(&w[self.parent[i]], i, &local[i]);
        }
        w
    }

    /// Part1 = Part0 * C0 * Transform * C1^-1 (all rest rotations are identity for this rig).
    pub fn child(&self, parent: &Xf, i: usize, t: &Xf) -> Xf {
        parent.mul(&Xf::pos(self.c0[i])).mul(t).mul(&Xf::pos(-self.c1[i]))
    }

    /// Joint pivot of part i in world space, given its parent's world transform.
    pub fn pivot(&self, parent: &Xf, i: usize) -> Vec3 { parent.point(self.c0[i]) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rest_pose_rebuilds() {
        let rig = Rig::r15();
        let w = rig.forward(&[Xf::ID; 16]);
        for i in 0..16 { assert!((w[i].p - rig.rest[i]).length() < 1e-3, "{}", PARTS[i]); }
    }
    #[test]
    fn broken_rig_is_refused() {
        let bad = include_str!("../rig/r15.json").replace("\"c0\":[0.00000,-0.35501,0.00000]", "\"c0\":[0.00000,-0.30501,0.00000]");
        assert!(Rig::from_json(&bad).err().unwrap().contains("RightElbow"));
    }
}
