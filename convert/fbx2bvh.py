"""FBX animation -> BVH, headless in Blender, for `anim retarget`.

    blender -b --factory-startup -P convert/fbx2bvh.py -- <file.fbx | folder> <out folder>

Every FBX is imported into an empty scene, its armature's action is exported as BVH (rotations relative to the
rest pose, positions in the file's own units). Axis conventions don't matter: `anim retarget` reads right, up and
forward from the skeleton's rest pose.
"""
import os
import sys

import addon_utils
import bpy

args = sys.argv[sys.argv.index("--") + 1:]
src, out = args[0], args[1]
os.makedirs(out, exist_ok=True)
for mod in ("io_scene_fbx", "io_anim_bvh"):
    addon_utils.enable(mod, default_set=True)

files = [os.path.join(src, f) for f in sorted(os.listdir(src)) if f.lower().endswith(".fbx")] if os.path.isdir(src) else [src]
ok = failed = 0
for path in files:
    name = os.path.splitext(os.path.basename(path))[0]
    try:
        bpy.ops.wm.read_factory_settings(use_empty=True)
        for mod in ("io_scene_fbx", "io_anim_bvh"):
            addon_utils.enable(mod, default_set=True)
        bpy.ops.import_scene.fbx(filepath=path)
        arms = [o for o in bpy.context.scene.objects if o.type == "ARMATURE"]
        arm = next((o for o in arms if o.animation_data and o.animation_data.action), None)
        if arm is None:
            raise RuntimeError(f"no animated armature (armatures: {[o.name for o in arms]})")
        start, end = (int(round(v)) for v in arm.animation_data.action.frame_range)
        scene = bpy.context.scene
        scene.frame_start, scene.frame_end = start, end
        for o in scene.objects:
            o.select_set(o == arm)
        bpy.context.view_layer.objects.active = arm
        dst = os.path.join(out, name + ".bvh")
        bpy.ops.export_anim.bvh(filepath=dst, frame_start=start, frame_end=end, rotate_mode="NATIVE", root_transform_only=False)
        print(f"OK {name}: {end - start + 1} frames, {len(arm.data.bones)} bones, {scene.render.fps} fps -> {dst}")
        ok += 1
    except Exception as e:  # keep going: one bad file must not stop a batch
        print(f"FAIL {name}: {e}")
        failed += 1
print(f"DONE {ok} converted, {failed} failed")
