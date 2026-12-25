# Custom rigs and R6

Animates any rig with named joints: monsters, animals, bosses, wings, tails, tentacles, any number of legs. You (or
your AI) write a small JSON "recipe", and this turns it into a Studio animation file. Works with Motor6D,
AnimationConstraint and Bone rigs. No rig yet? It can build one too, for models made of separate parts.

Run everything below from this `rig-core` folder, after `cargo build --release`.

## Try it
```
target\release\anim-rig-core.exe bake --rig h5 examples\slam.json slam
target\release\anim-rig-core.exe generate --rig h5 examples\quadruped.json quad
```
The last word is a new folder; it must not exist yet. Inside it, `clips.rbxmx` is the file for Studio. `packet.json`
and `world.json` hold the same motion as numbers. (`h5` is just the engine's name for "custom rig".)

## Rig a model first
Your AI picks where the joints go and a script builds the rig. The original model is never changed. Skip this if the
model already has joints.

**In Studio**, for a model made of separate parts:
1. Select the Model, paste all of [studio/list_parts.luau](studio/list_parts.luau) into the Command Bar and press Enter.
   It opens a list called `RigParts`.
2. Give your AI that list, a screenshot or two and [RIGGING_PROMPT.md](../RIGGING_PROMPT.md).
3. In ServerStorage, make a ModuleScript called `RigPlan` and replace everything in it with the AI's answer.
4. Select the Model again and paste in [studio/build_rig.luau](studio/build_rig.luau). A rigged copy appears beside it.
   If the plan has mistakes, nothing is built and it lists what to fix: give that to the AI.

The rigged copy's root is anchored and its parts don't collide, so add your own hitbox and movement.

**In Blender**, for a model made of separate meshes that faces -Y:
```
blender -b model.blend --python-exit-code 1 --python blender/rig_model.py -- list
blender -b model.blend --python-exit-code 1 --python blender/rig_model.py -- rig.json rigged.blend rig model.fbx
```
Your AI writes `rig.json` from the list; the format is at the top of [rig_model.py](blender/rig_model.py). Import the
FBX into Studio.

**One-piece models:** a single solid mesh has no parts to move. The Blender script can bend one, but only if you give it
the skin weights, so rig those in Blender yourself.

## Animate your own rig
1. **Read the rig.** In Studio, select the rig's Model, paste all of [studio/read_rig.luau](studio/read_rig.luau) into
   the Command Bar and press Enter. It puts the joint list in `ServerStorage.RigBones`. Every joint needs its own name.
   Delete that script when you're done.
2. **Write the recipe.** Give your AI that joint list plus [MOTION_RECIPE_PROMPT.md](../MOTION_RECIPE_PROMPT.md) and say
   what you want ("a slow heavy walk", "rears up and slams its front legs"). Save its answer as `my_boss.json`.
3. **Bake it.** `target\release\anim-rig-core.exe bake --rig h5 my_boss.json my_boss`. If a leg can't reach or a joint
   goes past its limit, it says which one: give that message back to your AI.
4. **Import it.** Right-click `AnimSaves` in the rig and use **Insert from File** on `my_boss\clips.rbxmx`. It holds
   every clip. Then load and publish them from the Animation Editor.

Walks and runs play in place. Move the model yourself at `stride * cycles * fps / frames` studs per second or the feet
will slide.

## What a recipe can do
| Block | Use it for |
|---|---|
| `keys` | pose one joint by hand at chosen frames (attacks, deaths, head turns) |
| `reach` | place a foot or hand at chosen frames; the leg bends by itself; one key plants a foot |
| `stride` | walking and running legs, two moving links plus an optional hock |
| `core` | body bob and sway |
| `hinge` | jaws, flaps and wings, as a smooth swing or a snap |
| `wave` | tails, tentacles, necks, spines |

Set `"loop": false` on a clip for a one-shot. All fields: [motion-recipe.schema.json](motion-recipe.schema.json).

**Presets** write the recipe for you. Give `generate` a file like these, with your joints in it:
[biped](examples/biped.json), [quadruped](examples/quadruped.json), [multi-legged](examples/multi_legged.json),
[flyer](examples/flyer.json), [snake](examples/serpentine.json). Each also writes `recipe.json`, which you can edit and
`bake`. Hand-written recipes: [slam](examples/slam.json), [drifter](examples/drifter.json) (floating creature),
[tripod](examples/tripod.json).

## The boss workflow
For attacks, deaths and heavy movement there is a full pipeline in [workflow](workflow/README.md): clips written in
Python, checks for sliding feet, sinking and parts going through each other, and picture sheets to look at. It comes with
a complete example you can run.

## R6
```
target\release\anim-rig-core.exe bake --rig r6 examples\stride.json r6_walk
```
This writes `r6_walk\animation.rbxmx`. Copy [stride.json](examples/stride.json) (loop) or
[strike.json](examples/strike.json) (one-shot) to make your own.

## From Blender instead
[blender/model_bridge.py](blender/model_bridge.py) reads the joints from a `.blend` (`extract`), and puts a baked clip
back on the model with preview videos (`apply`). It needs Blender 5. The model must face -Y. Its joint list has no
rotations, so for a rig that is already in Studio use `read_rig.luau`, or the pose can come out twisted.

## Limits
Flat ground only. On its own this tool does not check for body parts passing through each other and makes no preview: the
[workflow](workflow/README.md) does both, in Blender.

Tests: `cargo test`.
