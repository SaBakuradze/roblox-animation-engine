//! Default Studio R6 only. The bind is used for FK, never folded into a Pose offset.
use crate::{
    clip::{blend, Clip},
    Skeleton, Transform,
};
use glam::{DMat3, DVec3};
use serde::Serialize;
use std::fmt::Write;

pub fn skeleton() -> Result<Skeleton, String> {
    Skeleton::new(serde_json::from_str(include_str!("../rig/r6.json")).map_err(|e| e.to_string())?)
}

#[derive(Serialize)]
pub struct Sample {
    pub t: f64,
    pub world: Vec<[f64; 7]>,
    pub leg_floor_y: [f64; 2],
}

#[derive(Serialize)]
pub struct Prediction {
    pub version: u32,
    pub rig_hash: String,
    pub joints: Vec<String>,
    pub samples: Vec<Sample>,
}

pub(crate) fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\r', "&#13;")
}

pub(crate) fn pose(
    s: &mut String,
    sk: &Skeleton,
    frame: &[Transform],
    i: usize,
    next: &mut impl FnMut() -> usize,
) {
    let x = frame[i];
    let p = x.translation;
    let m = DMat3::from_quat(x.rotation);
    let name = escape(&sk.rig.joints[i].name);
    write!(s,r#"<Item class="Pose" referent="RBX{}"><Properties><string name="Name">{name}</string><CoordinateFrame name="CFrame"><X>{}</X><Y>{}</Y><Z>{}</Z>"#,next(),p.x,p.y,p.z).unwrap();
    for row in 0..3 {
        for col in 0..3 {
            write!(s, "<R{row}{col}>{}</R{row}{col}>", m.col(col)[row]).unwrap();
        }
    }
    s.push_str(r#"</CoordinateFrame><token name="EasingDirection">0</token><token name="EasingStyle">0</token><float name="Weight">1</float></Properties>"#);
    for (child, j) in sk.rig.joints.iter().enumerate() {
        if j.parent == Some(i) {
            pose(s, sk, frame, child, next)
        }
    }
    s.push_str("</Item>\n");
}

fn leg_floor(w: Transform) -> f64 {
    // Default R6 legs are 1 x 2 x 1. Project the oriented half-extents onto world Y.
    w.translation.y
        - (w.rotation.conjugate() * DVec3::Y)
            .abs()
            .dot(DVec3::new(0.5, 1., 0.5))
}

/// Emit XML and independent world-space predictions at keys and half-frames.
pub fn export(clip: &Clip) -> Result<(String, Prediction), String> {
    let sk = skeleton()?;
    if clip.tracks.iter().any(|t| t.joint == "HumanoidRootPart") {
        return Err("R6 root is fixed; use Torso for relative body motion".into());
    }
    let frames = clip.bake(&sk)?;
    let mut samples = Vec::with_capacity(2 * frames.len() - 1);
    let mut counter = 0;
    let mut next = || {
        counter += 1;
        counter
    };
    let mut xml = String::from("<roblox version=\"4\">\n");
    writeln!(xml,r#"<Item class="KeyframeSequence" referent="RBX{}"><Properties><string name="Name">{}</string><bool name="Loop">{}</bool><token name="Priority">{}</token></Properties>"#,next(),escape(&clip.name),clip.looped,clip.priority.token()).unwrap();
    let mut markers: Vec<_> = clip.markers.iter().collect();
    markers.sort_by_key(|m| m.frame);
    let mut markers = markers.into_iter().peekable();
    let mut record = |index: f64, offsets: &[Transform]| -> Result<(), String> {
        let world = sk.forward_dense(offsets)?;
        if world.iter().any(|w| !w.translation.as_vec3().is_finite()) {
            return Err(format!(
                "frame {index}: world position exceeds Studio precision"
            ));
        }
        let leg_floor_y = ["Left Leg", "Right Leg"].map(|name| leg_floor(world[sk.indices[name]]));
        samples.push(Sample {
            t: index / clip.fps as f64,
            world: world.into_iter().map(Transform::as_array).collect(),
            leg_floor_y,
        });
        Ok(())
    };
    for (i, row) in frames.iter().enumerate() {
        record(i as f64, row)?;
        if let Some(after) = frames.get(i + 1) {
            let half: Vec<_> = row
                .iter()
                .zip(after)
                .map(|(&a, &b)| blend(a, b, 0.5))
                .collect();
            record(i as f64 + 0.5, &half)?;
        }
        writeln!(xml,r#"<Item class="Keyframe" referent="RBX{}"><Properties><string name="Name">Keyframe</string><float name="Time">{}</float></Properties>"#,next(),i as f64/clip.fps as f64).unwrap();
        while let Some(m) = markers.next_if(|m| m.frame as usize == i) {
            writeln!(xml,r#"<Item class="KeyframeMarker" referent="RBX{}"><Properties><string name="Name">{}</string><string name="Value">{}</string></Properties></Item>"#,next(),escape(&m.name),escape(&m.value)).unwrap();
        }
        pose(&mut xml, &sk, row, 0, &mut next);
        xml.push_str("</Item>\n");
    }
    xml.push_str("</Item>\n</roblox>\n");
    let prediction = Prediction {
        version: 1,
        rig_hash: sk.rest_hash().into(),
        joints: sk.rig.joints.into_iter().map(|j| j.name).collect(),
        samples,
    };
    Ok((xml, prediction))
}
