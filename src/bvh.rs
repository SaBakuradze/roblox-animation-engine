//! Minimal BVH reader with forward kinematics. Rotation channels apply in the order listed
//! (e.g. "Zrotation Xrotation Yrotation" -> Rz * Rx * Ry); with every channel at zero the skeleton is in its rest pose.
use glam::{Quat, Vec3};

#[derive(Clone, Copy, PartialEq)]
enum Ch { PX, PY, PZ, RX, RY, RZ }

pub struct Joint { pub name: String, pub parent: Option<usize>, pub offset: Vec3, ch: Vec<Ch> }

pub struct Bvh { pub joints: Vec<Joint>, pub frame_time: f32, pub frames: Vec<Vec<f32>> }

/// Global position and rotation of every joint in one frame.
pub struct Pose { pub pos: Vec<Vec3>, pub rot: Vec<Quat> }

impl Bvh {
    /// Keep frames `a..b` of the file (b is clamped), thinned to about 30 per second.
    pub fn trim_to_30fps(&mut self, a: usize, b: usize) {
        let b = b.min(self.frames.len());
        let step = ((1.0 / 30.0) / self.frame_time).round().max(1.0) as usize;
        self.frames = self.frames[a.min(b)..b].iter().step_by(step).cloned().collect();
        self.frame_time *= step as f32;
    }
    pub fn parse(text: &str) -> Result<Bvh, String> {
        let mut tok = text.split_whitespace().peekable();
        let mut joints: Vec<Joint> = Vec::new();
        let mut stack: Vec<Option<usize>> = Vec::new(); // None = an End Site block
        let num = |s: Option<&str>| -> Result<f32, String> { s.ok_or("unexpected end of file")?.parse::<f32>().map_err(|e| e.to_string()) };
        if tok.next() != Some("HIERARCHY") { return Err("not a BVH file (no HIERARCHY)".into()); }
        loop {
            let Some(t) = tok.next() else { return Err("no MOTION section".into()) };
            match t {
                "ROOT" | "JOINT" => {
                    let name = tok.next().ok_or("joint without a name")?.to_string();
                    let parent = stack.iter().rev().flatten().next().copied();
                    joints.push(Joint { name, parent, offset: Vec3::ZERO, ch: vec![] });
                    stack.push(Some(joints.len() - 1));
                }
                "End" => { tok.next(); stack.push(None); }
                "{" => {}
                "}" => { stack.pop(); }
                "OFFSET" => {
                    let v = Vec3::new(num(tok.next())?, num(tok.next())?, num(tok.next())?);
                    if let Some(Some(j)) = stack.last() { joints[*j].offset = v; }
                }
                "CHANNELS" => {
                    let n = num(tok.next())? as usize;
                    let j = stack.last().copied().flatten().ok_or("CHANNELS outside a joint")?;
                    for _ in 0..n {
                        let c = match tok.next().ok_or("missing channel")? {
                            "Xposition" => Ch::PX, "Yposition" => Ch::PY, "Zposition" => Ch::PZ,
                            "Xrotation" => Ch::RX, "Yrotation" => Ch::RY, "Zrotation" => Ch::RZ,
                            other => return Err(format!("unknown channel {other}")),
                        };
                        joints[j].ch.push(c);
                    }
                }
                "MOTION" => break,
                other => return Err(format!("unexpected token '{other}' in HIERARCHY")),
            }
        }
        if tok.next() != Some("Frames:") { return Err("expected 'Frames:'".into()); }
        let n = num(tok.next())? as usize;
        if (tok.next(), tok.next()) != (Some("Frame"), Some("Time:")) { return Err("expected 'Frame Time:'".into()); }
        let frame_time = num(tok.next())?;
        let per: usize = joints.iter().map(|j| j.ch.len()).sum();
        let mut frames = Vec::with_capacity(n);
        for f in 0..n {
            let mut row = Vec::with_capacity(per);
            for _ in 0..per { row.push(num(tok.next()).map_err(|e| format!("frame {f}: {e}"))?); }
            frames.push(row);
        }
        if joints.is_empty() || n == 0 { return Err("no joints or no frames".into()); }
        Ok(Bvh { joints, frame_time, frames })
    }

    /// Rest pose: rotations zero, and every position channel at its joint's OFFSET. Position channels hold the full
    /// local position (Blender writes them on the root and on unconnected bones such as Spine, Neck and shoulders).
    pub fn rest(&self) -> Pose {
        let mut row = Vec::with_capacity(self.frames[0].len());
        for j in &self.joints {
            for c in &j.ch {
                row.push(match c { Ch::PX => j.offset.x, Ch::PY => j.offset.y, Ch::PZ => j.offset.z, _ => 0.0 });
            }
        }
        self.pose_from(&row)
    }

    pub fn pose(&self, frame: usize) -> Pose { self.pose_from(&self.frames[frame]) }

    fn pose_from(&self, row: &[f32]) -> Pose {
        let mut pos = vec![Vec3::ZERO; self.joints.len()];
        let mut rot = vec![Quat::IDENTITY; self.joints.len()];
        let mut k = 0;
        for (i, j) in self.joints.iter().enumerate() {
            let mut local_p = j.offset;
            let mut local_r = Quat::IDENTITY;
            for c in &j.ch {
                let v = row[k];
                k += 1;
                match c {
                    Ch::PX => local_p.x = v, Ch::PY => local_p.y = v, Ch::PZ => local_p.z = v,
                    Ch::RX => local_r *= Quat::from_rotation_x(v.to_radians()),
                    Ch::RY => local_r *= Quat::from_rotation_y(v.to_radians()),
                    Ch::RZ => local_r *= Quat::from_rotation_z(v.to_radians()),
                }
            }
            // A root with position channels places itself absolutely; others hang off their parent.
            match j.parent {
                None => { pos[i] = local_p; rot[i] = local_r; }
                Some(p) => { pos[i] = pos[p] + rot[p] * local_p; rot[i] = (rot[p] * local_r).normalize(); }
            }
        }
        Pose { pos, rot }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rest_keeps_bones_apart_when_child_joints_have_position_channels() {
        // Blender's exporter gives unconnected bones position channels holding their full local position.
        let text = "HIERARCHY\nROOT Hips\n{\n OFFSET 0 0 1\n CHANNELS 6 Xposition Yposition Zposition Xrotation Yrotation Zrotation\n JOINT Spine\n {\n  OFFSET 0 0 0.1\n  CHANNELS 6 Xposition Yposition Zposition Xrotation Yrotation Zrotation\n  End Site\n  {\n   OFFSET 0 0 0.1\n  }\n }\n}\nMOTION\nFrames: 1\nFrame Time: 0.0333\n0 0 1 0 0 0 0 0 0.1 0 0 0\n";
        let b = Bvh::parse(text).unwrap();
        let (rest, f0) = (b.rest(), b.pose(0));
        assert!((rest.pos[1] - rest.pos[0]).length() > 0.09, "Spine collapsed onto Hips in the rest pose");
        assert!((rest.pos[1] - f0.pos[1]).length() < 1e-5, "rest and an all-neutral frame should agree");
    }
}
