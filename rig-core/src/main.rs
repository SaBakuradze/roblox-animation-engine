//! Preserve the original stdin reader when no subcommand is selected.
use anim_rig_core::{creature::batch, h5::Packet, r6};
use std::fs;
use std::io::{self, BufWriter, Write};
use std::path::Path;

fn write_motion(dir: &Path, data: batch::Encoded) -> io::Result<()> {
    fs::create_dir(dir)?;
    if let Some(recipe) = data.recipe {
        fs::write(dir.join("recipe.json"), recipe)?;
    }
    if let Some(gait) = data.gait {
        fs::write(dir.join("gait.json"), gait)?;
    }
    fs::write(dir.join("packet.json"), data.channels)?;
    fs::write(dir.join("clips.rbxmx"), data.studio)?;
    fs::write(dir.join("world.json"), data.world)
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => (),
        [cmd, rig] if cmd == "hash" && rig == "r6" => {
            println!("{}", r6::skeleton()?.rest_hash());
            return Ok(());
        }
        [cmd, flag, rig, input, dir] if flag == "--rig" => {
            let dir = Path::new(dir);
            match (cmd.as_str(), rig.as_str()) {
                ("bake", "h5") => {
                    let recipe = serde_json::from_slice(&fs::read(input)?)?;
                    write_motion(dir, batch::Input::Recipe(recipe).encode()?)?;
                }
                ("bake", "r6") => {
                    let clip = serde_json::from_slice(&fs::read(input)?)?;
                    let (xml, pred) = r6::export(&clip)?;
                    let json = serde_json::to_vec(&pred)?;
                    fs::create_dir(dir)?;
                    fs::write(dir.join("samples.json"), json)?;
                    fs::write(dir.join("animation.rbxmx"), xml)?;
                }
                ("generate", "h5") => {
                    let profile: batch::Input = serde_json::from_slice(&fs::read(input)?)?;
                    write_motion(dir, profile.encode()?)?;
                }
                ("batch", "h5") => {
                    let batch: batch::Batch<batch::Input> = serde_json::from_slice(&fs::read(input)?)?;
                    let results = batch.encode()?;
                    fs::create_dir(dir)?;
                    for (i, data) in results.into_iter().enumerate() {
                        write_motion(&dir.join(format!("{i:04}")), data)?;
                    }
                }
                ("replay", "h5") => {
                    let packet: Packet = serde_json::from_slice(&fs::read(input)?)?;
                    let replay = serde_json::to_vec(&packet.replay()?)?;
                    fs::create_dir(dir)?;
                    fs::write(dir.join("world.json"), replay)?;
                }
                _ => return Err("expected bake --rig r6 or (bake|generate|batch|replay) --rig h5".into()),
            }
            return Ok(());
        }
        _ => {
            return Err(
                "usage: hash r6 | bake --rig r6 INPUT NEW_DIR | (bake|generate|batch|replay) --rig h5 INPUT NEW_DIR"
                    .into(),
            )
        }
    }
    let batch: anim_rig_core::Batch = serde_json::from_reader(io::stdin().lock())?;
    let result = batch.evaluate()?;
    let mut out = BufWriter::new(io::stdout().lock());
    serde_json::to_writer(&mut out, &result)?;
    out.flush()?;
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("rig-core: {err}");
            std::process::ExitCode::FAILURE
        }
    }
}
