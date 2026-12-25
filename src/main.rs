mod bvh;
mod check;
mod edit;
mod export;
mod looper;
mod prop;
mod render;
mod retarget;
mod rig;
mod solve;
mod spec;

use std::path::{Path, PathBuf};
use std::time::Instant;

pub const MAX_ATTEMPTS: u32 = 5;

const USAGE: &str = "usage:
  anim run <spec.json> [--out <dir>] [--reset] [--video]   build, check, render, export; exit 0 pass, 1 fail, 2 attempts used up
                                                 (video + GIF on a pass, or always with --video)
  anim rig                                       print the R15 landmarks spec authors need (spec space)
  anim retarget <in.bvh> [--name <n>] [--root-motion] [--calm <0-1>]   mocap -> specs/<n>.json (then `anim run` it);
                                                 --frames a:b uses part of the file; input faster than 30 fps is thinned;
                                                 --calm 0.4 keeps 40% of the body's sway/lean/hand travel (subtle idles)
  anim edit <spec.json> --name <n> [--cut a:b] [--speed from:to:k,...]
                                                 cut a stretch out and/or play stretches k times as fast (times are
                                                 seconds in the clip after --cut) -> specs/<n>.json
  anim join <a.json> <b.json> [...] --name <n> [--blend s]   clips in a row, crossfaded where they meet (default 0.15 s)
  anim loop <spec.json> --name <n> [--min s] [--max s] [--from s] [--to s] [--blend s] [--calm k]
                                                 cut a seamless forward-facing loop from a long take -> specs/<n>.json;
                                                 --calm > 0 prefers the quietest stretch (idles)
  anim render <spec.json>                        video + GIF for the user (four views); does not use an attempt
  anim probe <spec.json> <t>                     print every joint position and bend at time t (spec space), as text";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("run") if args.len() >= 2 => run(Path::new(&args[1]), &args[2..]),
        Some("rig") => { landmarks(); 0 }
        Some("probe") if args.len() >= 3 => probe(Path::new(&args[1]), &args[2]),
        Some("edit") if args.len() >= 2 => edit_cmd(Path::new(&args[1]), &args[2..]),
        Some("join") if args.len() >= 3 => join_cmd(&args[1..]),
        Some("loop") if args.len() >= 2 => loop_cmd(Path::new(&args[1]), &args[2..]),
        Some("render") if args.len() >= 2 => render_only(Path::new(&args[1])),
        Some("retarget") if args.len() >= 2 => retarget_cmd(Path::new(&args[1]), &args[2..]),
        _ => { eprintln!("{USAGE}"); 2 }
    };
    std::process::exit(code);
}

fn opt(rest: &[String], name: &str) -> Option<String> {
    rest.iter().position(|a| a == name).and_then(|i| rest.get(i + 1).cloned())
}

fn run(spec_path: &Path, rest: &[String]) -> i32 {
    let t0 = Instant::now();
    let text = match std::fs::read_to_string(spec_path) {
        Ok(t) => t,
        Err(e) => { println!("FAIL spec: cannot read {}: {e}", spec_path.display()); return 1; }
    };
    let spec = match spec::Spec::parse(&text) {
        Ok(s) => s,
        Err(e) => { println!("FAIL spec: {e}"); return 1; }
    };
    let out: PathBuf = opt(rest, "--out").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("reports").join(&spec.name));
    std::fs::create_dir_all(&out).expect("cannot create output folder");

    // Retry limit: count runs of this spec name; stop after MAX_ATTEMPTS until --reset.
    let attempts_file = out.join("attempts.txt");
    let mut attempt: u32 = std::fs::read_to_string(&attempts_file).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    if rest.iter().any(|a| a == "--reset") { attempt = 0; }
    if attempt >= MAX_ATTEMPTS {
        println!("STOP {}: {MAX_ATTEMPTS} attempts used. Report what still fails (see {}) instead of retrying; --reset only if the user asks.",
            spec.name, out.join("report.json").display());
        return 2;
    }
    attempt += 1;
    std::fs::write(&attempts_file, attempt.to_string()).unwrap();

    let rig = rig::Rig::r15();
    let frames = solve::bake(&rig, &spec);
    let mut fails = check::all(&rig, &frames, spec.fps);
    if spec.looped { fails.extend(check::seam(&frames, spec.fps)); }
    let t_built = t0.elapsed().as_millis();

    let clip = out.join(format!("{}.rbxmx", spec.name));
    std::fs::write(&clip, export::rbxmx(&rig, &spec.name, spec.looped, &frames)).unwrap();
    std::fs::write(out.join("poses.json"), export::poses_json(&frames)).unwrap();
    let picks = render::sheet_frames(frames.len(), 8);
    let renderer = render::Renderer::new(&rig);
    render::sheet(&renderer, &rig, &frames, &picks).save_png(&out.join("sheet.png")).unwrap();
    let pass = fails.is_empty();
    // The user's video (all four views) only when it passes or on request, so retries stay cheap.
    let want_video = pass || rest.iter().any(|a| a == "--video");
    let mut video_note = String::new();
    if want_video {
        match render::video(&renderer, &rig, &frames, spec.fps, spec.looped, &out.join("clip.mp4")) {
            Ok(grids) => { render::gif(&grids, spec.fps, &out.join("clip.gif")).unwrap(); }
            Err(e) => video_note = format!(" (video failed: {e}; is ffmpeg on PATH?)"),
        }
    }
    let ms = t0.elapsed().as_millis();

    let sheet_t: Vec<String> = picks.iter().map(|&i| format!("{:.2}", i as f32 / spec.fps)).collect();
    let report = serde_json::json!({
        "name": spec.name, "pass": pass, "attempt": attempt, "max_attempts": MAX_ATTEMPTS,
        "frames": frames.len(), "length": spec.length, "fps": spec.fps,
        "fails": fails.iter().map(|f| serde_json::json!({"check": f.check, "msg": f.msg})).collect::<Vec<_>>(),
        "sheet_columns_t": sheet_t,
        "files": {"clip": clip.display().to_string(), "sheet": out.join("sheet.png").display().to_string(),
                  "video": if want_video { out.join("clip.mp4").display().to_string() } else { String::new() },
                  "gif": if want_video { out.join("clip.gif").display().to_string() } else { String::new() }},
        "ms": {"build_and_check": t_built, "total": ms},
    });
    std::fs::write(out.join("report.json"), serde_json::to_string_pretty(&report).unwrap()).unwrap();

    println!("anim run {}  attempt {attempt}/{MAX_ATTEMPTS}  {} frames, {:.2} s  (build+check {t_built} ms, total {ms} ms)", spec.name, frames.len(), spec.length);
    if pass {
        println!("PASS all checks. Send the user clip.mp4 (four views, 3x normal speed then 1/4 speed){video_note}, then ask the 7 feedback questions (README: After every clip).");
    } else {
        println!("FAIL {} problem(s):", fails.len());
        for f in &fails { println!("  {}: {}", f.check, f.msg); }
    }
    println!("sheet.png columns at t = {} (top row front view, bottom row right side view; right limbs orange, left blue)", sheet_t.join(" "));
    println!("files in {}", out.display());
    if pass { 0 } else { 1 }
}

/// Mocap BVH -> an ordinary spec file (in place by default: horizontal root travel removed, height kept).
fn retarget_cmd(path: &Path, rest: &[String]) -> i32 {
    let t0 = Instant::now();
    let text = match std::fs::read_to_string(path) { Ok(t) => t, Err(e) => { println!("cannot read {}: {e}", path.display()); return 1; } };
    let mut b = match bvh::Bvh::parse(&text) { Ok(b) => b, Err(e) => { println!("FAIL bvh: {e}"); return 1; } };
    // --frames a:b keeps that part of the file (100STYLE lists usable ranges in Frame_Cuts.csv).
    let range = opt(rest, "--frames").and_then(|v| v.split_once(':').and_then(|(a, z)| Some((a.parse::<usize>().ok()?, z.parse::<usize>().ok()?))));
    if opt(rest, "--frames").is_some() && range.is_none() { println!("--frames must look like 300:1500"); return 1; }
    let (a, z) = range.unwrap_or((0, b.frames.len()));
    b.trim_to_30fps(a, z);
    if b.frames.len() < 2 { println!("FAIL bvh: no frames left in that range"); return 1; }
    let name = opt(rest, "--name").unwrap_or_else(|| path.file_stem().unwrap().to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect());
    let rig = rig::Rig::r15();
    match retarget::retarget(&rig, &b, &name, rest.iter().any(|a| a == "--root-motion")) {
        Ok((mut spec, rep)) => {
            if let Some(c) = opt(rest, "--calm").and_then(|v| v.parse::<f32>().ok()) { retarget::calm(&mut spec, c); println!("  calm {c}: sway, lean, twist and hand travel scaled toward the usual pose"); }
            let out = PathBuf::from("specs").join(format!("{name}.json"));
            std::fs::create_dir_all("specs").unwrap();
            std::fs::write(&out, serde_json::to_string(&spec).unwrap()).unwrap();
            println!("retargeted {} frames at {:.0} fps ({:.2} s) in {} ms -> {}", rep.frames, rep.fps, spec.length, t0.elapsed().as_millis(), out.display());
            println!("  scale {:.4} studs per mocap unit; {}", rep.scale, rep.facing);
            println!("  skipped {} calibration frame(s) at the start; hips shifted {:+.2} studs to put the feet on the ground", rep.skipped, rep.ground_shift);
            println!("  bones: {}", rep.bones);
            0
        }
        Err(e) => { println!("FAIL retarget: {e}"); 1 }
    }
}

fn load(path: &Path) -> Result<spec::Spec, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    spec::Spec::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn save(s: &spec::Spec) -> PathBuf {
    let out = PathBuf::from("specs").join(format!("{}.json", s.name));
    std::fs::write(&out, serde_json::to_string(s).unwrap()).unwrap();
    out
}

fn edit_cmd(path: &Path, rest: &[String]) -> i32 {
    let mut s = match load(path) { Ok(s) => s, Err(e) => { println!("FAIL {e}"); return 1; } };
    let Some(name) = opt(rest, "--name") else { println!("--name is required"); return 1; };
    if let Some(c) = opt(rest, "--cut") {
        let Some((a, b)) = c.split_once(':').and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?))) else { println!("--cut must look like 0.4:1.2"); return 1; };
        s = match edit::cut(&s, &name, a, b) { Ok(s) => s, Err(e) => { println!("FAIL {e}"); return 1; } };
    }
    if let Some(v) = opt(rest, "--speed") {
        let parsed: Option<Vec<(f32, f32, f32)>> = v.split(',').map(|p| {
            let n: Vec<f32> = p.split(':').filter_map(|x| x.parse().ok()).collect();
            (n.len() == 3).then(|| (n[0], n[1], n[2]))
        }).collect();
        let Some(st) = parsed else { println!("--speed must look like 0:0.4:0.5,0.4:0.6:2"); return 1; };
        s = match edit::retime(&s, &name, &st) { Ok(s) => s, Err(e) => { println!("FAIL {e}"); return 1; } };
    }
    s.name = name;
    println!("edited -> {} ({:.2} s)", save(&s).display(), s.length);
    0
}

fn join_cmd(args: &[String]) -> i32 {
    let Some(name) = opt(args, "--name") else { println!("--name is required"); return 1; };
    let blend = opt(args, "--blend").and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.15);
    let mut skip = false;
    let mut clips = vec![];
    for a in args {
        if skip { skip = false; continue; }
        if a == "--name" || a == "--blend" { skip = true; continue; }
        match load(Path::new(a)) { Ok(s) => clips.push(s), Err(e) => { println!("FAIL {e}"); return 1; } }
    }
    match edit::join(&clips, &name, blend) {
        Ok(s) => { println!("joined {} clips -> {} ({:.2} s)", clips.len(), save(&s).display(), s.length); 0 }
        Err(e) => { println!("FAIL join: {e}"); 1 }
    }
}

fn loop_cmd(path: &Path, rest: &[String]) -> i32 {
    let Ok(text) = std::fs::read_to_string(path) else { println!("cannot read {}", path.display()); return 1; };
    let take = match spec::Spec::parse(&text) { Ok(s) => s, Err(e) => { println!("FAIL spec: {e}"); return 1; } };
    let Some(name) = opt(rest, "--name") else { println!("--name is required"); return 1; };
    let num = |k: &str, d: f32| opt(rest, k).and_then(|v| v.parse::<f32>().ok()).unwrap_or(d);
    let o = looper::Opts { from: num("--from", 0.0), to: num("--to", take.length), min: num("--min", 0.8), max: num("--max", 1.6), blend: num("--blend", 0.2), calm: num("--calm", 0.0) };
    match looper::cut(&take, &name, &o) {
        Ok((s, r)) => {
            let out = PathBuf::from("specs").join(format!("{name}.json"));
            std::fs::write(&out, serde_json::to_string(&s).unwrap()).unwrap();
            println!("loop {name}: {:.2} s cut from {:.2} s of {} -> {}", r.length, r.start, take.name, out.display());
            println!("  seam mismatch before blending {:.2}; heading change inside the cut {:.0} deg", r.mismatch, r.turn_deg);
            println!("  feet slide back at {:.1} studs/s: the in-game speed this loop matches at 1x playback", r.ground_speed);
            0
        }
        Err(e) => { println!("FAIL loop: {e}"); 1 }
    }
}

/// Video for viewing only (not a fix attempt, so it does not count toward the retry limit).
fn render_only(spec_path: &Path) -> i32 {
    let t0 = Instant::now();
    let Ok(text) = std::fs::read_to_string(spec_path) else { println!("cannot read {}", spec_path.display()); return 1; };
    let spec = match spec::Spec::parse(&text) { Ok(s) => s, Err(e) => { println!("FAIL spec: {e}"); return 1; } };
    let rig = rig::Rig::r15();
    let frames = solve::bake(&rig, &spec);
    let out = PathBuf::from("reports").join(&spec.name);
    std::fs::create_dir_all(&out).unwrap();
    let r = render::Renderer::new(&rig);
    match render::video(&r, &rig, &frames, spec.fps, spec.looped, &out.join("clip.mp4")) {
        Ok(grids) => render::gif(&grids, spec.fps, &out.join("clip.gif")).unwrap(),
        Err(e) => { println!("video failed: {e} (is ffmpeg on PATH?)"); return 1; }
    }
    println!("rendered {} in {} ms -> {}", spec.name, t0.elapsed().as_millis(), out.join("clip.mp4").display());
    0
}

/// Joint positions at one time, as text (cheaper for the AI than reading images).
fn probe(spec_path: &Path, t: &str) -> i32 {
    use rig::*;
    let (Ok(text), Ok(t)) = (std::fs::read_to_string(spec_path), t.parse::<f32>()) else { println!("cannot read spec or time"); return 1; };
    let spec = match spec::Spec::parse(&text) { Ok(s) => s, Err(e) => { println!("FAIL spec: {e}"); return 1; } };
    let rig = Rig::r15();
    let frames = solve::bake(&rig, &spec);
    let i = ((t * spec.fps).round() as usize).min(frames.len() - 1);
    let f = &frames[i];
    let p = |v: glam::Vec3| { let s = solve::from_rbx(v); format!("[{:.2}, {:.2}, {:.2}]", s.x, s.y, s.z) };
    println!("{} at t={:.3} (frame {i}), spec space (x right, y up, z forward)", spec.name, f.t);
    for c in 1..16 {
        let pivot = f.world[c].point(rig.c1[c]);
        let (axis, ang) = f.local[c].r.to_axis_angle();
        let a = solve::from_rbx(axis);
        println!("  {:<14} at {}  rotated {:>5.1} deg about [{:.2}, {:.2}, {:.2}]", rig.joint[c], p(pivot), ang.to_degrees(), a.x, a.y, a.z);
    }
    println!("  RightWrist->hand end {}  LeftWrist->hand end {}", p(f.world[RH].point(glam::Vec3::new(0.0, -rig.size[RH].y * 0.5, 0.0))), p(f.world[LH].point(glam::Vec3::new(0.0, -rig.size[LH].y * 0.5, 0.0))));
    println!("  IK miss (studs): right hand {:.3}, left hand {:.3}, right foot {:.3}, left foot {:.3}", f.reach[0], f.reach[1], f.reach[2], f.reach[3]);
    0
}

/// Landmarks in spec space (x right, y up, z forward; studs from the HumanoidRootPart centre).
fn landmarks() {
    use rig::*;
    let r = Rig::r15();
    let w = r.forward(&[Xf::ID; 16]);
    let p = |v: glam::Vec3| { let s = solve::from_rbx(v); format!("[{:.2}, {:.2}, {:.2}]", s.x, s.y, s.z) };
    let arm = (r.c0[RLA] - r.c1[RUA] + r.c0[RH] - r.c1[RLA]).length();
    let leg = (r.c0[RLL] - r.c1[RUL] + r.c0[RF] - r.c1[RLL]).length();
    println!("R15 landmarks, spec space (x right, y up, z forward), studs from the HumanoidRootPart centre");
    println!("  right shoulder pivot {}   left {}", p(r.pivot(&w[UT], RUA)), p(r.pivot(&w[UT], LUA)));
    println!("  right wrist at rest  {}   left {}", p(r.pivot(&w[RLA], RH)), p(r.pivot(&w[LLA], LH)));
    println!("  arm reach shoulder->wrist max {arm:.2} (straight), elbow bends forward up to {} deg", solve::ELBOW_MAX_DEG);
    println!("  right hip pivot      {}   left {}", p(r.pivot(&w[LT], RUL)), p(r.pivot(&w[LT], LUL)));
    println!("  right ankle at rest  {}   left {}", p(r.pivot(&w[RLL], RF)), p(r.pivot(&w[LLL], LF)));
    println!("  leg reach hip->ankle max {leg:.2} (straight), knee bends up to {} deg", solve::KNEE_MAX_DEG);
    println!("  neck pivot {}  head top y {:.2}  ground y {:.2}", p(r.pivot(&w[UT], HEAD)), r.rest[HEAD].y + r.size[HEAD].y * 0.5, r.ground_y);
}
