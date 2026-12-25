//! Baked frames -> Roblox KeyframeSequence (.rbxmx). Poses are nested by joint hierarchy and named after Part1,
//! which is how the Animator matches both Motor6D and AnimationConstraint rigs.
use crate::rig::*;
use crate::solve::Frame;
use std::fmt::Write;

pub fn rbxmx(rig: &Rig, name: &str, looped: bool, frames: &[Frame]) -> String {
    let mut s = String::with_capacity(frames.len() * 8000);
    let mut refn = 0usize;
    let mut next = || { refn += 1; format!("RBX{refn}") };
    s.push_str("<roblox xmlns:xmime=\"http://www.w3.org/2005/05/xmlmime\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" version=\"4\">\n");
    let _ = write!(s, "<Item class=\"KeyframeSequence\" referent=\"{}\"><Properties><string name=\"Name\">{}</string><bool name=\"Loop\">{}</bool><token name=\"Priority\">2</token></Properties>\n",
        next(), esc(name), looped);
    for f in frames {
        let _ = write!(s, "<Item class=\"Keyframe\" referent=\"{}\"><Properties><string name=\"Name\">Keyframe</string><float name=\"Time\">{:.6}</float></Properties>\n", next(), f.t);
        pose(rig, f, HRP, &mut s, &mut next);
        s.push_str("</Item>\n");
    }
    s.push_str("</Item>\n</roblox>\n");
    s
}

fn pose(rig: &Rig, f: &Frame, i: usize, s: &mut String, next: &mut dyn FnMut() -> String) {
    let x = &f.local[i];
    let m = glam::Mat3::from_quat(x.r);
    let r = |row: usize, col: usize| m.col(col)[row];
    let _ = write!(s, "<Item class=\"Pose\" referent=\"{}\"><Properties><string name=\"Name\">{}</string><CoordinateFrame name=\"CFrame\"><X>{:.6}</X><Y>{:.6}</Y><Z>{:.6}</Z><R00>{:.6}</R00><R01>{:.6}</R01><R02>{:.6}</R02><R10>{:.6}</R10><R11>{:.6}</R11><R12>{:.6}</R12><R20>{:.6}</R20><R21>{:.6}</R21><R22>{:.6}</R22></CoordinateFrame><token name=\"EasingDirection\">0</token><token name=\"EasingStyle\">0</token><float name=\"Weight\">1</float></Properties>\n",
        next(), PARTS[i], x.p.x, x.p.y, x.p.z, r(0, 0), r(0, 1), r(0, 2), r(1, 0), r(1, 1), r(1, 2), r(2, 0), r(2, 1), r(2, 2));
    for c in 1..16 {
        if rig.parent[c] == i { pose(rig, f, c, s, next); }
    }
    s.push_str("</Item>\n");
}

fn esc(t: &str) -> String { t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;") }

/// Predicted part positions (character space, Roblox axes) per frame, for comparing against Studio.
pub fn poses_json(frames: &[Frame]) -> String {
    let mut s = String::from("{\"parts\":[");
    s.push_str(&PARTS.iter().map(|p| format!("\"{p}\"")).collect::<Vec<_>>().join(","));
    s.push_str("],\"frames\":[");
    for (k, f) in frames.iter().enumerate() {
        if k > 0 { s.push(','); }
        let _ = write!(s, "{{\"t\":{:.4},\"pos\":[", f.t);
        s.push_str(&f.world.iter().map(|w| format!("[{:.4},{:.4},{:.4}]", w.p.x, w.p.y, w.p.z)).collect::<Vec<_>>().join(","));
        s.push_str("]}");
    }
    s.push_str("]}");
    s
}
