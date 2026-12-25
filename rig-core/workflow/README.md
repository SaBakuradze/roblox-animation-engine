# Boss workflow

The full pipeline behind four animated bosses: write clips in Python with real timing control, bake them, check them with
code, then look at them. Use it when a recipe written by hand is not enough, for attacks, deaths and heavy movement.

Needs Blender 5, ffmpeg, Python with `pip install numpy`, and `cargo build --release` run in `rig-core`. Run everything
from this `workflow` folder. Set the `BLENDER` environment variable if `blender.exe` is not in the usual 5.2 folder.

## Try it on the dog
```
blender -b --factory-startup --python dog/make_model.py
blender -b dog/dog.blend --python-exit-code 1 --python ../blender/rig_model.py -- dog/rig.json dog/rigged.blend dog/rig
python go.py dog -
```
That builds a model from loose blocks, rigs it, and animates it. Look at the pictures in `sheets`.

## Your own model
1. Make a folder with a `rig.json` for it ([format](../blender/rig_model.py)) and rig it as above. A model that already
   has an armature: `blender -b model.blend --python skin_extract.py -- boss/rig 1` (the last number is studs per unit),
   and save the model as `boss/rigged.blend`.
2. Copy [dog/anim.py](dog/anim.py), set `N` to your folder name and write the clips. `Clip.m` moves a joint, `Clip.r`
   turns it, `Clip.leg` places a foot, `Clip.stride` walks it. Calls on the same joint add up.
3. `python go.py boss -`, read the report, look at the sheets, fix, repeat. Add clip names to redo only those sheets.

## What it checks
- **Audit:** loops close without a jump, nothing sinks into the floor, planted feet stay put and at the right height.
  `plant()` in `anim.py` says when each foot must hold.
- **Bridge:** the Blender model follows the baked motion.
- **CLIP:** body parts that go through each other and don't in the rest pose. `limit` in `run()` allows a pair.

A pass means nothing is broken. Whether it looks good is still your call.

## Into Studio
Import the model's meshes into Studio first, keeping their names. Then, with Studio open, `python stage_builder.py 1` and
`python go.py boss 1` each print an `rbxasset://` address (use a new number every time; nothing is uploaded). In the
Command Bar:
```lua
local B = require(game:GetObjects("BUILDER ADDRESS")[1])
print(B.install(workspace.Boss, "BOSS ADDRESS", CFrame.new(0, 0, 0)))
```
- `B.install` is for separate MeshParts with no rig: it builds the joints and adds the clips. It refuses if a name or
  place does not match the Blender model.
- `B.installBones` is the same for a skinned mesh that already has the bones, for example an FBX from `rig_model.py`.
- The CFrame is the spot on the ground under the model's origin, turned so the model's front faces its +Z.
- `B.editCheck(workspace.Boss)` plays every clip on an installed MeshPart rig and measures it.

Don't use plain Insert from File on `boss/baked/clips.rbxmx` here: these clips are made for joints that line up with the
world axes, and `B.install` and `B.installBones` take care of that. The addresses only work on your PC, so upload the
clips before you publish your game.

`film.sh`
 turns a screen recording into a small video and a picture sheet.
