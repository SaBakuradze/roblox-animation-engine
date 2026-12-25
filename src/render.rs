//! Software renderer: R15 parts as rounded boxes, soft two-light shading, front/back/left/right cameras,
//! 2x supersampling. No GPU and no Blender. Right limbs orange, left limbs blue, head and torso grey.
//! Outputs: a small contact sheet (for the AI) and, on demand, an MP4 and a GIF with all four views (for the user).
use crate::rig::*;
use crate::solve::Frame;
use glam::Vec3;
use std::io::Write;
use std::path::Path;

const BG: [u8; 3] = [24, 25, 31];
const GROUND: [u8; 3] = [92, 96, 108];
const TEXT: [u8; 3] = [235, 235, 240];
const BAR: [u8; 3] = [240, 190, 60];

#[derive(Clone, Copy, PartialEq)]
pub enum View { Front, Back, Left, Right, ThreeQuarter }
impl View {
    pub const ALL: [View; 4] = [View::Front, View::Back, View::Left, View::Right];
    fn label(self) -> &'static str {
        match self { View::Front => "FRONT", View::Back => "BACK", View::Left => "LEFT SIDE", View::Right => "RIGHT SIDE", View::ThreeQuarter => "3/4 VIEW" }
    }
    /// Direction from the character to the camera (Roblox space; the character faces -z).
    fn dir(self) -> Vec3 {
        match self {
            View::Front => Vec3::NEG_Z, View::Back => Vec3::Z, View::Left => Vec3::NEG_X, View::Right => Vec3::X,
            View::ThreeQuarter => Vec3::new(1.0, 0.0, -1.0).normalize(), // in front, off the character's right shoulder
        }
    }
}

#[derive(Clone)]
pub struct Img { pub w: u32, pub h: u32, pub px: Vec<u8> }

impl Img {
    pub fn new(w: u32, h: u32, c: [u8; 3]) -> Img { Img { w, h, px: c.repeat((w * h) as usize) } }
    fn set(&mut self, x: i32, y: i32, c: [u8; 3]) {
        if x >= 0 && y >= 0 && (x as u32) < self.w && (y as u32) < self.h {
            let i = ((y as u32 * self.w + x as u32) * 3) as usize;
            self.px[i..i + 3].copy_from_slice(&c);
        }
    }
    pub fn get(&self, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * self.w + x) * 3) as usize;
        [self.px[i], self.px[i + 1], self.px[i + 2]]
    }
    fn blit(&mut self, src: &Img, ox: u32, oy: u32) {
        for y in 0..src.h {
            let s = (y * src.w * 3) as usize;
            let d = (((oy + y) * self.w + ox) * 3) as usize;
            self.px[d..d + (src.w * 3) as usize].copy_from_slice(&src.px[s..s + (src.w * 3) as usize]);
        }
    }
    fn half(&self) -> Img {
        let (w, h) = (self.w / 2, self.h / 2);
        let mut o = Img::new(w, h, BG);
        for y in 0..h {
            for x in 0..w {
                let mut acc = [0u32; 3];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let c = self.get(x * 2 + dx, y * 2 + dy);
                    for k in 0..3 { acc[k] += c[k] as u32; }
                }
                o.set(x as i32, y as i32, [(acc[0] / 4) as u8, (acc[1] / 4) as u8, (acc[2] / 4) as u8]);
            }
        }
        o
    }
    fn text(&mut self, x: i32, y: i32, s: &str, scale: i32, c: [u8; 3]) {
        let mut cx = x;
        for ch in s.chars() {
            let g = glyph(ch.to_ascii_uppercase());
            for (row, bits) in g.iter().enumerate() {
                for (col, b) in bits.bytes().enumerate() {
                    if b == b'#' {
                        for sy in 0..scale { for sx in 0..scale { self.set(cx + col as i32 * scale + sx, y + row as i32 * scale + sy, c); } }
                    }
                }
            }
            cx += 6 * scale;
        }
    }
    pub fn save_png(&self, path: &Path) -> std::io::Result<()> {
        let f = std::io::BufWriter::new(std::fs::File::create(path)?);
        let mut e = png::Encoder::new(f, self.w, self.h);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        e.write_header()?.write_image_data(&self.px)?;
        Ok(())
    }
}

fn color(i: usize) -> Vec3 {
    let c = match i {
        HEAD | UT | LT => [196, 198, 202],
        RUA | RLA | RH | RUL | RLL | RF => [214, 146, 104],
        _ => [112, 158, 210],
    };
    Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32)
}

/// A rounded box mesh in the part's local space: (positions, normals, triangles).
struct Mesh { p: Vec<Vec3>, n: Vec<Vec3>, t: Vec<[u32; 3]> }
fn rounded_box(h: Vec3, radius: f32) -> Mesh {
    let r = radius.min(h.min_element() * 0.95);
    let inner = h - Vec3::splat(r);
    const N: u32 = 6;
    let mut m = Mesh { p: vec![], n: vec![], t: vec![] };
    for axis in 0..3 {
        for sgn in [-1.0f32, 1.0] {
            let (a1, a2) = ((axis + 1) % 3, (axis + 2) % 3);
            let base = m.p.len() as u32;
            for i in 0..=N {
                for j in 0..=N {
                    let mut q = Vec3::ZERO;
                    q[axis] = sgn * h[axis];
                    q[a1] = (i as f32 / N as f32 * 2.0 - 1.0) * h[a1];
                    q[a2] = (j as f32 / N as f32 * 2.0 - 1.0) * h[a2];
                    let c = q.clamp(-inner, inner);
                    let mut n = q - c;
                    if n.length_squared() < 1e-9 { n = Vec3::ZERO; n[axis] = sgn; }
                    let n = n.normalize();
                    m.p.push(c + n * r);
                    m.n.push(n);
                }
            }
            for i in 0..N {
                for j in 0..N {
                    let v = |a: u32, b: u32| base + a * (N + 1) + b;
                    let (a, b, c, d) = (v(i, j), v(i + 1, j), v(i + 1, j + 1), v(i, j + 1));
                    // Wind so the face normal points outward (backface culling uses it).
                    if sgn > 0.0 { m.t.push([a, b, c]); m.t.push([a, c, d]); } else { m.t.push([a, c, b]); m.t.push([a, d, c]); }
                }
            }
        }
    }
    m
}

pub struct Renderer { meshes: Vec<Mesh> }

struct Cam { eye: Vec3, f: Vec3, r: Vec3, u: Vec3, persp: bool, scale: f32, cx: f32, cy: f32 }
impl Cam {
    fn new(view: View, w: u32, h: u32, persp: bool) -> Cam {
        // Frame y from -3.7 (below the feet) to 4.7 (hand raised overhead).
        let target = Vec3::new(0.0, 0.5, 0.0);
        let dist = 18.0;
        let eye = target + (view.dir() + Vec3::Y * 0.12).normalize() * dist;
        let f = (target - eye).normalize();
        let r = f.cross(Vec3::Y).normalize();
        let u = r.cross(f);
        let fit = h as f32 * 0.94 / 8.4;
        Cam { eye, f, r, u, persp, scale: if persp { fit * dist } else { fit }, cx: w as f32 * 0.5, cy: h as f32 * 0.5 }
    }
    /// (screen x, screen y, view depth)
    fn project(&self, p: Vec3) -> (f32, f32, f32) {
        let d = p - self.eye;
        let (x, y, z) = (d.dot(self.r), d.dot(self.u), d.dot(self.f));
        if self.persp { (self.cx + x / z * self.scale, self.cy - y / z * self.scale, z) } else { (self.cx + x * self.scale, self.cy - y * self.scale, z) }
    }
}

impl Renderer {
    pub fn new(rig: &Rig) -> Renderer {
        let meshes = (0..16).map(|i| {
            let radius = match i { HEAD => 0.32, RH | LH | RF | LF => 0.1, _ => 0.16 };
            rounded_box(rig.size[i] * 0.5, radius)
        }).collect();
        Renderer { meshes }
    }

    /// One view at w x h (rendered at 2x and downsampled).
    pub fn view(&self, rig: &Rig, f: &Frame, view: View, w: u32, h: u32, persp: bool) -> Img {
        let (w2, h2) = (w * 2, h * 2);
        let cam = Cam::new(view, w2, h2, persp);
        let mut img = Img::new(w2, h2, BG);
        let mut zb = vec![f32::INFINITY; (w2 * h2) as usize];
        // A real floor (2-stud checker tiles) so feet sit on it from every angle and sliding feet show against the tiles.
        // The raster's interpolated attribute is the world position here, not a normal.
        let g = rig.ground_y;
        let c = [Vec3::new(-6.0, g, -6.0), Vec3::new(6.0, g, -6.0), Vec3::new(6.0, g, 6.0), Vec3::new(-6.0, g, 6.0)];
        let s = c.map(|p| cam.project(p));
        let tile = |p: Vec3| {
            let k = (p.x / 2.0).floor() as i32 + (p.z / 2.0).floor() as i32;
            let fade = (1.0 - (p.x.abs().max(p.z.abs()) - 3.0).max(0.0) / 3.0).clamp(0.0, 1.0);
            let base = if k % 2 == 0 { GROUND } else { [66, 70, 82] };
            let mix = |a: u8, b: u8| (b as f32 + (a as f32 - b as f32) * fade) as u8;
            [mix(base[0], BG[0]), mix(base[1], BG[1]), mix(base[2], BG[2])]
        };
        raster(&mut img, &mut zb, [s[0], s[1], s[2]], [c[0], c[1], c[2]], persp, tile);
        raster(&mut img, &mut zb, [s[0], s[2], s[3]], [c[0], c[2], c[3]], persp, tile);
        let key = (-cam.f + cam.u * 0.9 - cam.r * 0.5).normalize();
        let fill = (-cam.f * 0.5 + cam.r * 0.9 + cam.u * 0.1).normalize();
        let prop_meshes: Vec<Mesh> = f.props.iter().filter(|b| b.tris.is_none()).map(|b| rounded_box(b.half, 0.04)).collect();
        let body = (1..16).map(|i| (&self.meshes[i], f.world[i], color(i)));
        let weapon = f.props.iter().filter(|b| b.tris.is_none()).zip(&prop_meshes).map(|(b, m)| (m, b.xf, if b.metal { Vec3::new(176.0, 181.0, 192.0) } else { Vec3::new(122.0, 86.0, 54.0) }));
        for (m, xf, base) in body.chain(weapon) {
            let pw: Vec<Vec3> = m.p.iter().map(|&p| xf.point(p)).collect();
            let nw: Vec<Vec3> = m.n.iter().map(|&n| xf.r * n).collect();
            let sp: Vec<(f32, f32, f32)> = pw.iter().map(|&p| cam.project(p)).collect();
            for t in &m.t {
                let [a, b, c] = t.map(|k| k as usize);
                let fnorm = (pw[b] - pw[a]).cross(pw[c] - pw[a]);
                let to_cam = if persp { cam.eye - pw[a] } else { -cam.f };
                if fnorm.dot(to_cam) <= 0.0 { continue; }
                raster(&mut img, &mut zb, [sp[a], sp[b], sp[c]], [nw[a], nw[b], nw[c]], persp, |n| {
                    let n = n.normalize();
                    let l = 0.30 + 0.10 * n.y + 0.62 * n.dot(key).max(0.0) + 0.22 * n.dot(fill).max(0.0);
                    let c = base * l.min(1.15);
                    [c.x.min(255.0) as u8, c.y.min(255.0) as u8, c.z.min(255.0) as u8]
                });
            }
        }
        // Real weapon models: their own flat triangles and colours.
        for b in &f.props {
            let Some(tris) = &b.tris else { continue };
            for (t, c) in tris.iter() {
                let pw = t.map(|v| b.grip.point(v));
                let n = (pw[1] - pw[0]).cross(pw[2] - pw[0]).normalize_or_zero();
                let to_cam = if persp { cam.eye - pw[0] } else { -cam.f };
                if n.dot(to_cam) <= 0.0 { continue; }
                let base = Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32);
                raster(&mut img, &mut zb, pw.map(|p| cam.project(p)), [n, n, n], persp, |n| {
                    let n = n.normalize();
                    let l = 0.42 + 0.55 * n.dot(key).max(0.0) + 0.22 * n.dot(fill).max(0.0);
                    let c = base * l.min(1.2);
                    [c.x.min(255.0) as u8, c.y.min(255.0) as u8, c.z.min(255.0) as u8]
                });
            }
        }
        img.half()
    }

    /// The user's video frame: a large 3/4 view on the left, then a 2x2 grid of front, back, left and right,
    /// with labels, time and a progress bar. (Layout approved by the user 2026-11-30.)
    pub fn grid(&self, rig: &Rig, f: &Frame, progress: f32, tag: &str) -> Img {
        let (cw, ch) = (360u32, 330u32);
        let big_w = 480u32;
        let mut img = Img::new(big_w + 2 + cw * 2 + 2, ch * 2 + 2, [70, 74, 86]);
        let mut big = self.view(rig, f, View::ThreeQuarter, big_w, ch * 2 + 2, true);
        big.text(8, 8, View::ThreeQuarter.label(), 2, TEXT);
        img.blit(&big, 0, 0);
        for (k, v) in View::ALL.iter().enumerate() {
            let mut cell = self.view(rig, f, *v, cw, ch, true);
            cell.text(8, 8, v.label(), 2, TEXT);
            img.blit(&cell, big_w + 2 + (k as u32 % 2) * (cw + 2), (k as u32 / 2) * (ch + 2));
        }
        let (w, h) = (img.w as i32, img.h as i32);
        img.text(w - 6 * 2 * 10 - 8, h - 26, &format!("T={:.2} S", f.t), 2, TEXT);
        if !tag.is_empty() { img.text(8, h - 26, tag, 2, BAR); }
        let bar = (progress.clamp(0.0, 1.0) * w as f32) as i32;
        for x in 0..bar { for y in h - 5..h { img.set(x, y, BAR); } }
        img
    }
}

fn raster(img: &mut Img, zb: &mut [f32], s: [(f32, f32, f32); 3], n: [Vec3; 3], persp: bool, shade: impl Fn(Vec3) -> [u8; 3]) {
    let [a, b, c] = s;
    let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    if area.abs() < 1e-6 { return; }
    let x0 = a.0.min(b.0).min(c.0).floor().max(0.0) as i32;
    let x1 = a.0.max(b.0).max(c.0).ceil().min(img.w as f32 - 1.0) as i32;
    let y0 = a.1.min(b.1).min(c.1).floor().max(0.0) as i32;
    let y1 = a.1.max(b.1).max(c.1).ceil().min(img.h as f32 - 1.0) as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let mut w0 = ((b.0 - px) * (c.1 - py) - (b.1 - py) * (c.0 - px)) / area;
            let mut w1 = ((c.0 - px) * (a.1 - py) - (c.1 - py) * (a.0 - px)) / area;
            let mut w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 { continue; }
            if persp {
                // Perspective-correct weights.
                let (q0, q1, q2) = (w0 / a.2, w1 / b.2, w2 / c.2);
                let s = q0 + q1 + q2;
                w0 = q0 / s; w1 = q1 / s; w2 = q2 / s;
            }
            let d = w0 * a.2 + w1 * b.2 + w2 * c.2;
            let k = (y as u32 * img.w + x as u32) as usize;
            if d < zb[k] {
                zb[k] = d;
                img.set(x, y, shade(n[0] * w0 + n[1] * w1 + n[2] * w2));
            }
        }
    }
}

/// Indices of `n` frames spread evenly from first to last.
pub fn sheet_frames(count: usize, n: usize) -> Vec<usize> {
    if count <= n { return (0..count).collect(); }
    (0..n).map(|k| (k * (count - 1) + (n - 1) / 2) / (n - 1)).collect()
}

/// Contact sheet for the AI: top row front, bottom row right side, orthographic, small and fast.
pub fn sheet(r: &Renderer, rig: &Rig, frames: &[Frame], picks: &[usize]) -> Img {
    let cell = 220;
    let mut img = Img::new(cell * picks.len() as u32, cell * 2 + 2, [70, 74, 86]);
    for (col, &i) in picks.iter().enumerate() {
        for (row, v) in [View::Front, View::Right].into_iter().enumerate() {
            let mut c = r.view(rig, &frames[i], v, cell, cell, false);
            c.text(4, 4, &format!("{:.2}", frames[i].t), 1, TEXT);
            img.blit(&c, col as u32 * cell, row as u32 * (cell + 2));
        }
    }
    img
}

/// The user's video: the clip three times at normal speed (with a short hold between), then once at 1/4 speed.
/// Returns the rendered grid frames so the GIF can reuse them.
pub fn video(r: &Renderer, rig: &Rig, frames: &[Frame], fps: f32, looped: bool, path: &Path) -> std::io::Result<Vec<Img>> {
    let last = frames.len().saturating_sub(1).max(1) as f32;
    // Frames are independent: render them on every core (was one core, 20-90 s per clip).
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let chunk = frames.len().div_ceil(threads).max(1);
    let normal: Vec<Img> = std::thread::scope(|sc| {
        let hs: Vec<_> = frames.chunks(chunk).enumerate().map(|(c, part)| sc.spawn(move || {
            part.iter().enumerate().map(|(i, f)| r.grid(rig, f, (c * chunk + i) as f32 / last, "")).collect::<Vec<Img>>()
        })).collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    // Short clips: 3 loops then 1/4 speed. Long ones (mocap takes run 10-50 s): play once, no slow pass.
    let secs = frames.len() as f32 / fps;
    // Loops repeat with no pause and without their last frame (it is the first again), so the seam shows as in game.
    let (loops, slow_on) = if looped { ((10.0 / secs).ceil().max(2.0) as usize, secs <= 4.0) } else if secs <= 4.0 { (3, true) } else { (1, false) };
    // The slow pass is the same pictures with a tag (as grid() draws it), not a second render.
    let slow: Vec<Img> = if slow_on { normal.iter().map(|g| { let mut g = g.clone(); let h = g.h as i32; g.text(8, h - 26, "1/4 SPEED", 2, BAR); g }).collect() } else { vec![] };
    let (w, h) = (normal[0].w, normal[0].h);
    let mut child = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{w}x{h}"), "-r", &format!("{fps}"), "-i", "-",
               "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-crf", "18", "-movflags", "+faststart"])
        .arg(path).stdin(std::process::Stdio::piped()).spawn()?;
    {
        let stdin = child.stdin.as_mut().unwrap();
        let hold = if looped { 0 } else { (fps * 0.35) as usize };
        let play = if looped { normal.len().saturating_sub(1) } else { normal.len() };
        for _ in 0..loops {
            for f in &normal[..play] { stdin.write_all(&f.px)?; }
            for _ in 0..hold { stdin.write_all(&normal[normal.len() - 1].px)?; }
        }
        for f in &slow { for _ in 0..4 { stdin.write_all(&f.px)?; } }
    }
    let st = child.wait()?;
    if !st.success() { return Err(std::io::Error::other("ffmpeg failed")); }
    Ok(normal)
}

/// Looping GIF at normal speed from already rendered grid frames (half size, to keep it small).
pub fn gif(grids: &[Img], fps: f32, path: &Path) -> std::io::Result<()> {
    if grids.len() as f32 / fps > 8.0 { return Ok(()); } // long takes: the MP4 only (a GIF would be tens of MB)
    let (w, h) = (grids[0].w / 2, grids[0].h / 2);
    let mut enc = gif::Encoder::new(std::fs::File::create(path)?, w as u16, h as u16, &[]).map_err(std::io::Error::other)?;
    enc.set_repeat(gif::Repeat::Infinite).map_err(std::io::Error::other)?;
    let delay = (100.0 / fps).round().max(2.0) as u16;
    for g in grids {
        let small = g.half();
        let mut fr = gif::Frame::from_rgb_speed(w as u16, h as u16, &small.px, 20);
        fr.delay = delay;
        enc.write_frame(&fr).map_err(std::io::Error::other)?;
    }
    Ok(())
}

/// 5x7 bitmap font for labels.
fn glyph(c: char) -> [&'static str; 7] {
    match c {
        'A' => [" ### ", "#   #", "#   #", "#####", "#   #", "#   #", "#   #"],
        'B' => ["#### ", "#   #", "#   #", "#### ", "#   #", "#   #", "#### "],
        'C' => [" ####", "#    ", "#    ", "#    ", "#    ", "#    ", " ####"],
        'D' => ["#### ", "#   #", "#   #", "#   #", "#   #", "#   #", "#### "],
        'E' => ["#####", "#    ", "#    ", "#### ", "#    ", "#    ", "#####"],
        'F' => ["#####", "#    ", "#    ", "#### ", "#    ", "#    ", "#    "],
        'G' => [" ####", "#    ", "#    ", "#  ##", "#   #", "#   #", " ####"],
        'H' => ["#   #", "#   #", "#   #", "#####", "#   #", "#   #", "#   #"],
        'I' => ["#####", "  #  ", "  #  ", "  #  ", "  #  ", "  #  ", "#####"],
        'J' => ["  ###", "   # ", "   # ", "   # ", "#  # ", "#  # ", " ##  "],
        'K' => ["#   #", "#  # ", "# #  ", "##   ", "# #  ", "#  # ", "#   #"],
        'L' => ["#    ", "#    ", "#    ", "#    ", "#    ", "#    ", "#####"],
        'M' => ["#   #", "## ##", "# # #", "# # #", "#   #", "#   #", "#   #"],
        'N' => ["#   #", "##  #", "# # #", "#  ##", "#   #", "#   #", "#   #"],
        'O' => [" ### ", "#   #", "#   #", "#   #", "#   #", "#   #", " ### "],
        'P' => ["#### ", "#   #", "#   #", "#### ", "#    ", "#    ", "#    "],
        'Q' => [" ### ", "#   #", "#   #", "#   #", "# # #", "#  # ", " ## #"],
        'R' => ["#### ", "#   #", "#   #", "#### ", "# #  ", "#  # ", "#   #"],
        'S' => [" ####", "#    ", "#    ", " ### ", "    #", "    #", "#### "],
        'T' => ["#####", "  #  ", "  #  ", "  #  ", "  #  ", "  #  ", "  #  "],
        'U' => ["#   #", "#   #", "#   #", "#   #", "#   #", "#   #", " ### "],
        'V' => ["#   #", "#   #", "#   #", "#   #", "#   #", " # # ", "  #  "],
        'W' => ["#   #", "#   #", "#   #", "# # #", "# # #", "## ##", "#   #"],
        'X' => ["#   #", "#   #", " # # ", "  #  ", " # # ", "#   #", "#   #"],
        'Y' => ["#   #", "#   #", " # # ", "  #  ", "  #  ", "  #  ", "  #  "],
        'Z' => ["#####", "    #", "   # ", "  #  ", " #   ", "#    ", "#####"],
        '0' => [" ### ", "#   #", "#  ##", "# # #", "##  #", "#   #", " ### "],
        '1' => ["  #  ", " ##  ", "  #  ", "  #  ", "  #  ", "  #  ", " ### "],
        '2' => [" ### ", "#   #", "    #", "   # ", "  #  ", " #   ", "#####"],
        '3' => ["#### ", "    #", "    #", " ### ", "    #", "    #", "#### "],
        '4' => ["   # ", "  ## ", " # # ", "#  # ", "#####", "   # ", "   # "],
        '5' => ["#####", "#    ", "#### ", "    #", "    #", "#   #", " ### "],
        '6' => [" ### ", "#    ", "#    ", "#### ", "#   #", "#   #", " ### "],
        '7' => ["#####", "    #", "   # ", "  #  ", " #   ", " #   ", " #   "],
        '8' => [" ### ", "#   #", "#   #", " ### ", "#   #", "#   #", " ### "],
        '9' => [" ### ", "#   #", "#   #", " ####", "    #", "    #", " ### "],
        '.' => ["     ", "     ", "     ", "     ", "     ", "     ", "  #  "],
        '=' => ["     ", "     ", "#####", "     ", "#####", "     ", "     "],
        ':' => ["     ", "  #  ", "     ", "     ", "     ", "  #  ", "     "],
        '/' => ["    #", "    #", "   # ", "  #  ", " #   ", "#    ", "#    "],
        '-' => ["     ", "     ", "     ", "#####", "     ", "     ", "     "],
        '_' => ["     ", "     ", "     ", "     ", "     ", "     ", "#####"],
        _ => ["     "; 7],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::Spec;
    fn rest() -> (Rig, Frame) {
        let rig = Rig::r15();
        let f = crate::solve::bake(&rig, &Spec::parse(r#"{"name":"t","length":1,"keys":[{"t":0}]}"#).unwrap()).remove(0);
        (rig, f)
    }
    fn is_orange(c: [u8; 3]) -> bool { c[0] > c[2] + 30 }
    fn is_blue(c: [u8; 3]) -> bool { c[2] > c[0] + 30 }

    #[test]
    fn front_view_is_mirrored_and_back_view_is_not() {
        let (rig, f) = rest();
        let r = Renderer::new(&rig);
        // Orange (right) limbs sit on the viewer's left in the front view and on the viewer's right from behind.
        for (v, right_arm_on_left) in [(View::Front, true), (View::Back, false)] {
            let img = r.view(&rig, &f, v, 200, 200, true);
            let row = 100; // about chest height
            let (mut lo, mut lb, mut ro, mut rb) = (0, 0, 0, 0);
            for x in 0..200 {
                let c = img.get(x, row);
                if x < 100 { if is_orange(c) { lo += 1 } if is_blue(c) { lb += 1 } } else { if is_orange(c) { ro += 1 } if is_blue(c) { rb += 1 } }
            }
            assert!(lo + lb + ro + rb > 10, "nothing drawn at chest height");
            if right_arm_on_left { assert!(lo > 0 && rb > 0 && ro == 0 && lb == 0); } else { assert!(ro > 0 && lb > 0 && lo == 0 && rb == 0); }
        }
    }
    #[test]
    fn three_quarter_view_sees_the_right_side_nearest() {
        let (rig, f) = rest();
        let r = Renderer::new(&rig);
        let img = r.view(&rig, &f, View::ThreeQuarter, 200, 200, true);
        let row: Vec<[u8; 3]> = (0..200).map(|x| img.get(x, 100)).collect();
        let first_orange = row.iter().position(|&c| is_orange(c));
        let first_blue = row.iter().position(|&c| is_blue(c));
        assert!(first_orange.is_some() && first_blue.is_some(), "both arms must show in a 3/4 view");
        assert!(first_orange < first_blue, "the right (orange) arm should be on the viewer's left");
        // The camera is off the right shoulder, so the right side is nearer and less hidden by the torso.
        let count = |pred: fn([u8; 3]) -> bool| (0..200).flat_map(|y| (0..200).map(move |x| (x, y))).filter(|&(x, y)| pred(img.get(x, y))).count();
        let (orange, blue) = (count(is_orange), count(is_blue));
        assert!(orange as f32 > blue as f32 * 1.15, "right side should show more: orange {orange}, blue {blue}");
        // Turned 45 degrees: the figure is narrower than the front view's arm span but wider than the side view.
        let width = |v: View| { let i = r.view(&rig, &f, v, 200, 200, true); (0..200).filter(|&x| { let c = i.get(x, 100); c != BG }).count() };
        let (front, side, tq) = (width(View::Front), width(View::Right), width(View::ThreeQuarter));
        assert!(tq < front && tq > side, "front {front}, 3/4 {tq}, side {side}");
    }
    #[test]
    fn feet_stand_on_the_ground_line() {
        let (rig, f) = rest();
        let r = Renderer::new(&rig);
        let img = r.view(&rig, &f, View::Right, 200, 200, false);
        let lowest = (0..200).rev().find(|&y| (0..200).any(|x| { let c = img.get(x, y); is_orange(c) || is_blue(c) })).unwrap();
        let cam = Cam::new(View::Right, 400, 400, false);
        let ground = cam.project(Vec3::new(0.0, rig.ground_y, 0.0)).1 / 2.0;
        assert!((lowest as f32 - ground).abs() <= 2.0, "feet at {lowest}, ground at {ground}");
    }
}
