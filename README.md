# Roblox animation engine (R15, R6 and custom rigs)

Turns a small JSON file (or a mocap file) into a Roblox animation. For **R15** characters it solves the arms and legs, checks the result
for clipping, snapping and overreaching, renders a preview video, and writes a `.rbxmx` you can import into Studio.

**Custom rigs** (monsters, animals, bosses, any number of legs) and **R6** have their own tool in
[rig-core](rig-core/README.md). It can also rig a model made of separate parts. Start there for those. The rest of this page is about R15.

It is made to be used with an AI coding tool such as Claude Code: the AI writes the JSON, runs the engine, reads what
failed and fixes it until every check passes. You can also write the JSON by hand.

## Setup (Windows)
1. Install Rust from https://rustup.rs (accept the Visual Studio C++ Build Tools if it asks).
2. Install ffmpeg, needed for the preview video: `winget install Gyan.FFmpeg`, then open a new terminal.
3. Download this repo (green **Code** button > **Download ZIP**, or `git clone`), open a terminal in its folder and run:

```
cargo build --release
```

For custom rigs and R6, run the same command inside the `rig-core` folder too.

Optional: Blender, only to convert FBX mocap to BVH. Python, only for the scripts in `studio/` and `convert/`.

## Try it
```
target\release\anim.exe run specs\demo_overhead_chop.json
```
Look in `reports\demo_overhead_chop\`:
- `clip.mp4`: preview from several angles, normal speed and then 1/4 speed
- `demo_overhead_chop.rbxmx`: the animation
- `report.json`: what passed or failed

`specs\walk.json`, `run.json` and `idle.json` are real mocap loops to try too. `run` is known to
fail one check (a small forearm overlap). Add `--video` to get the preview of a clip that fails.

## Get it into Roblox
1. In Studio, open the Animation Editor on an R15 rig and create any animation, so the rig gets an **AnimSaves** object.
2. In the Explorer, right-click **AnimSaves**, choose **Insert from File** and pick the `.rbxmx`.
3. In the Animation Editor, click **⋯ > Load** and pick the clip. Publish it to Roblox from the same **⋯** menu to get an
   animation ID for your game.

## Make your own with an AI
Open this folder in your AI coding tool and say something like:

> Read SPEC.md, then make me a heavy hammer slam. Run it until every check passes, then show me clip.mp4.

[SPEC.md](SPEC.md) explains the JSON, every check and the usual fixes. Each spec name gets 5 attempts, then the engine
stops so the AI doesn't loop forever. Add `--reset` to start the count again.

## Use mocap
```
blender -b --factory-startup -P convert/fbx2bvh.py -- my_clip.fbx mocap
target\release\anim.exe retarget mocap\my_clip.bvh --name my_clip
target\release\anim.exe run specs\my_clip.json
```
Skip the first line if you already have a BVH. It knows Mixamo, HumanIK, Unreal and 100STYLE bone names.
`anim loop` cuts a seamless loop out of a long take, `anim edit` trims or changes speed, and `anim join` chains clips.
Run `anim.exe` with nothing after it to see every command.

## After every clip
The engine can't judge feel. Ask whoever the clip is for: keep, fix or drop? Too light or too heavy? Too slow or too
fast? Which part is weakest? Anything clipping, stiff or snapping? What should it be called? Good base for similar moves?

## Limits
- This part is R15 only. Custom rigs and R6: [rig-core](rig-core/README.md).
- The preview video, the clipping checks and mocap are R15 only.
- Weapons show in the preview but are not exported with the animation.
- The checks catch broken poses, not boring ones.

Mocap credits, which your game may need to include: [CREDITS.md](CREDITS.md).
