//! Placeholder weapons: a few crude boxes per kind, only so previews show what the hand is doing and the weapon
//! check can catch a blade through the body. Not exported; the game's own weapon model replaces it.
//!
//! A weapon lies along the hand's forward axis (Roblox -Z in hand space): with the arm hanging, the blade points
//! forward, the usual way a Roblox tool is held. The edge faces the hand's -Y (down the arm).
//! ponytail: grip point and axis are a guess, not read from Studio's RightGripAttachment; read it before matching
//! a real weapon model.
use crate::rig::{Xf, LH, RH};
use glam::{Quat, Vec3};
use std::sync::Arc;

pub const KINDS: [&str; 7] = ["sword", "katana", "dagger", "axe", "hammer", "spear", "staff"];

/// One box: centre `at` studs along the weapon from the grip, `len` along it, `w` across the edge (hand Y),
/// `th` thickness (hand X), `side` offset along hand Y (an axe head sits off the shaft).
pub struct Piece { pub name: String, pub at: f32, pub len: f32, pub w: f32, pub th: f32, pub side: f32, pub metal: bool,
    /// Offset along hand X, and a real model's triangles in grip space with their colours (placeholders have none).
    pub off: f32, pub tris: Option<Arc<Vec<([Vec3; 3], [u8; 3])>>> }

pub struct Kind { pub pieces: Vec<Piece>, /// Where the second hand holds, studs along the weapon (two-handed kinds).
    pub second: f32 }

fn pc(name: &str, at: f32, len: f32, w: f32, th: f32, side: f32, metal: bool) -> Piece { Piece { name: name.into(), at, len, w, th, side, metal, off: 0.0, tris: None } }

/// A model from the 3D asset engine (`out/<name>/mesh.json`). Weapon space there: +y toward the tip, +x the edge
/// side, z thickness, origin at the grip. In the grip frame that is -Z, -Y and +X. Each part is one piece; the
/// weapon check uses its bounding box, the previews its real triangles.
pub fn from_asset(path: &str) -> Result<Kind, String> {
    #[derive(serde::Deserialize)]
    struct Part { name: String, finish: String, verts: Vec<[f32; 3]>, tris: Vec<[usize; 3]>, colors: Vec<[u8; 3]> }
    #[derive(serde::Deserialize)]
    struct Model { parts: Vec<Part> }
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read the weapon model {path}: {e}"))?;
    let m: Model = serde_json::from_str(&text).map_err(|e| format!("{path} is not a mesh.json from the asset engine: {e}"))?;
    let map = |v: [f32; 3]| Vec3::new(v[2], -v[0], -v[1]);
    let mut pieces = vec![];
    for part in m.parts {
        if part.tris.iter().flatten().any(|&i| i >= part.verts.len()) || part.colors.len() != part.tris.len() || part.verts.is_empty() {
            return Err(format!("{path}: part {} is damaged", part.name));
        }
        let (lo, hi) = part.verts.iter().map(|&v| map(v)).fold((Vec3::MAX, Vec3::MIN), |(a, b), v| (a.min(v), b.max(v)));
        let (mid, size) = ((lo + hi) * 0.5, hi - lo);
        let tris = part.tris.iter().zip(&part.colors).map(|(t, &c)| (t.map(|i| map(part.verts[i])), c)).collect();
        pieces.push(Piece { name: part.name, at: -mid.z, len: size.z, w: size.y, th: size.x, side: mid.y, metal: part.finish == "metal", off: mid.x, tris: Some(Arc::new(tris)) });
    }
    if pieces.is_empty() { return Err(format!("{path}: no parts")); }
    Ok(Kind { second: -0.45, pieces })
}

/// The weapon a spec asks for: a real model when `asset` is given, else the named placeholder.
pub fn load(kind: &str, asset: Option<&str>) -> Result<Kind, String> {
    match asset {
        Some(path) => from_asset(path),
        None => pieces(kind).ok_or(format!("prop kind '{kind}' unknown; use one of {KINDS:?}, or give \"asset\": a mesh.json")),
    }
}

pub fn pieces(kind: &str) -> Option<Kind> {
    Some(match kind {
        "sword" => Kind { second: -0.4, pieces: vec![pc("Pommel", -0.55, 0.2, 0.3, 0.3, 0.0, true), pc("Grip", -0.15, 0.7, 0.22, 0.22, 0.0, false),
            pc("Guard", 0.25, 0.2, 1.1, 0.3, 0.0, true), pc("Blade", 1.95, 3.2, 0.45, 0.12, 0.0, true)] },
        "katana" => Kind { second: -0.42, pieces: vec![pc("Grip", -0.3, 1.1, 0.22, 0.2, 0.0, false), pc("Guard", 0.28, 0.08, 0.45, 0.45, 0.0, true),
            pc("Blade", 1.82, 3.0, 0.28, 0.08, 0.0, true)] },
        "dagger" => Kind { second: -0.3, pieces: vec![pc("Grip", -0.05, 0.5, 0.2, 0.2, 0.0, false), pc("Guard", 0.23, 0.08, 0.5, 0.2, 0.0, true),
            pc("Blade", 0.85, 1.15, 0.3, 0.08, 0.0, true)] },
        "axe" => Kind { second: -0.45, pieces: vec![pc("Haft", 0.7, 3.4, 0.24, 0.24, 0.0, false), pc("Head", 2.0, 0.9, 1.3, 0.14, -0.45, true)] },
        "hammer" => Kind { second: -0.45, pieces: vec![pc("Haft", 0.8, 3.8, 0.26, 0.26, 0.0, false), pc("Head", 2.85, 0.9, 1.5, 0.9, 0.0, true)] },
        "spear" => Kind { second: -0.6, pieces: vec![pc("Shaft", 0.9, 6.0, 0.2, 0.2, 0.0, false), pc("Tip", 4.25, 0.75, 0.32, 0.1, 0.0, true)] },
        "staff" => Kind { second: -0.6, pieces: vec![pc("Shaft", 0.4, 5.0, 0.25, 0.25, 0.0, false), pc("Knob", 3.0, 0.5, 0.5, 0.5, 0.0, true)] },
        _ => return None,
    })
}

/// Grip frame in the hand's space: a little below the hand's centre, weapon along -Z.
pub fn grip(hand_size: Vec3) -> Xf { Xf::pos(Vec3::new(0.0, -hand_size.y * 0.15, 0.0)) }

pub struct PropBox { pub name: String, pub xf: Xf, pub half: Vec3, pub metal: bool,
    /// The grip frame in character space, and a real model's triangles inside it.
    pub grip: Xf, pub tris: Option<Arc<Vec<([Vec3; 3], [u8; 3])>>> }

/// The weapon's boxes in character space, from the holding hand's world transform.
pub fn boxes(kind: &Kind, hand: &Xf, hand_size: Vec3) -> Vec<PropBox> {
    let g = hand.mul(&grip(hand_size));
    kind.pieces.iter().map(|p| PropBox {
        name: p.name.clone(),
        xf: g.mul(&Xf::pos(Vec3::new(p.off, p.side, -p.at))),
        half: Vec3::new(p.th, p.w, p.len) * 0.5,
        metal: p.metal,
        grip: g,
        tris: p.tris.clone(),
    }).collect()
}

/// Where the second hand's wrist goes, and how it is turned, for a two-handed hold. `shoulder` is the second arm's
/// shoulder: the hand turns about the weapon's axis so its forearm points back toward it (copying the first hand's
/// turn twisted the wrist past 80 deg; a fixed half turn, 170 deg).
pub fn second_grip(kind: &Kind, hand: &Xf, hand_size: Vec3, wrist_in_hand: Vec3, shoulder: Vec3) -> Xf {
    let g = hand.mul(&grip(hand_size));
    let at0 = g.mul(&Xf::pos(Vec3::new(0.0, 0.0, -kind.second)));
    let d = at0.r.inverse() * (shoulder - at0.p);
    let at = Xf { r: (at0.r * Quat::from_rotation_z((-d.x).atan2(d.y))).normalize(), p: at0.p };
    // Same grip on the second hand: its wrist sits where the first hand's wrist sits relative to its grip.
    let wrist = at.point(grip(hand_size).p * -1.0 + wrist_in_hand);
    Xf { r: at.r, p: wrist }
}

pub fn holder(hand: &str) -> usize { if hand == "left" { LH } else { RH } }
