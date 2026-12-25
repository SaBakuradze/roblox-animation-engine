"""Connect any Blender model to the recipe baker: an armature, or rigid parts parented at their joints.

blender -b MODEL --python-exit-code 1 --python model_bridge.py -- extract bones.json
        [--height STUDS] [--also REGEX] [--tip REGEX]
blender -b MODEL --python-exit-code 1 --python model_bridge.py -- apply BAKED_DIR OUT.blend [--video DIR]

extract writes the recipe's "bones". Every armature bone, or every part that has children, is a joint.
Other parts ride on their nearest joint. --also adds childless parts. --tip adds an end point ("NAME.tip")
at a part's lowest vertex, or at a bone's tail, for feet and claws with no joint of their own.
apply writes one action per baked clip, then measures every joint against world.json.
The model must face -Y in Blender. Binds are written axis-aligned, so rot X is pitch, Y is yaw, Z is roll.
"""
import argparse
import json
import math
from pathlib import Path
import re
import sys

import bpy
from mathutils import Matrix, Quaternion, Vector

TO_ENGINE = Matrix.Rotation(-math.pi / 2, 4, "X")  # Blender Z up, facing -Y -> Y up, facing +Z


def model():
    """Joint name -> (armature or part, parent joint name, rest position in Blender world space)."""
    rigs = [o for o in bpy.data.objects if o.type == "ARMATURE"]
    if len(rigs) > 1:
        raise SystemExit(f"Expected one armature, found {[o.name for o in rigs]}")
    if rigs:
        rig = rigs[0]
        return rig, {b.name: (rig, b.parent and b.parent.name, rig.matrix_world @ b.head_local)
                     for b in rig.data.bones}
    joints = {}
    for o in bpy.data.objects:
        if o.type in {"MESH", "EMPTY"}:
            joints[o.name] = (o, o.parent and o.parent.name, o.matrix_world.translation.copy())
    return None, joints


def extract(args):
    rig, everything = model()

    def match(pattern, name):
        return pattern and re.search(pattern, name)

    keep = [n for n, (o, _, _) in everything.items() if rig or o.children or match(args.also, n)]

    def owner(name):
        while name and name not in keep:
            name = everything[name][1]
        return name

    rows = [(n, owner(everything[n][1]), everything[n][2]) for n in keep]
    tips = []
    for n, (o, _, _) in everything.items():
        if match(args.tip, n):
            if rig:
                end = rig.matrix_world @ rig.data.bones[n].tail_local
            else:
                end = min((o.matrix_world @ v.co for v in o.data.vertices), key=lambda v: v.z)
            tips.append((n + ".tip", owner(n), end))
    for pattern in (args.also, args.tip):
        if pattern and not any(match(pattern, n) for n in everything):
            raise SystemExit(f"Nothing matches {pattern}")
    rows += tips
    roots = [r for r in rows if r[1] is None]
    if len(roots) != 1:
        rows = [("Root", None, Vector())] + [(n, p or "Root", v) for n, p, v in rows]
    height = [(o.matrix_world @ Vector(c)).z for o in bpy.data.objects if o.type == "MESH" for c in o.bound_box]
    scale = args.height / (max(height) - min(height)) if args.height else 1.0

    order, waiting = [], sorted(rows, key=lambda r: r[0])
    while waiting:  # parents first
        ready = [r for r in waiting if r[1] is None or r[1] in order]
        if not ready:
            raise SystemExit("Broken hierarchy")
        order += [r[0] for r in ready]
        waiting = [r for r in waiting if r not in ready]
    by_name = {r[0]: r for r in rows}
    bones = []
    for name in order:
        _, parent, p = by_name[name]
        x, y, z = (TO_ENGINE @ p) * scale
        bones.append([name, order.index(parent) + 1 if parent else 0, [1, 0, 0, x, 0, 1, 0, y, 0, 0, 1, z]])
    Path(args.path).write_text(json.dumps(bones, ensure_ascii=False), encoding="utf-8")
    print(f"BRIDGE extracted {len(bones)} joints, {len(tips)} tips, {scale:.4f} studs per Blender unit")


def apply(args):
    src, out = Path(args.path), Path(args.out).resolve()
    if out.exists():
        raise SystemExit(f"{out} already exists")
    packet = json.loads((src / "packet.json").read_text(encoding="utf-8"))
    world = json.loads((src / "world.json").read_text(encoding="utf-8"))
    names = world["joints"]
    binds = [Matrix((r[0:4], r[4:8], r[8:12], (0, 0, 0, 1))) for _, _, r in packet["bones"]]
    rig, everything = model()
    used = [(i, n) for i, n in enumerate(names) if n in everything]
    # Tips and the added Root are the only joints the model may lack.
    if lost := [n for n in names if n not in everything and n != "Root" and not n.endswith(".tip")]:
        raise SystemExit(f"Not in this model: {lost}")
    heads = {i: TO_ENGINE @ everything[n][2] for i, n in used}
    a, b = max(((i, j) for i in heads for j in heads), key=lambda p: (heads[p[0]] - heads[p[1]]).length)
    scale = (binds[a].translation - binds[b].translation).length / (heads[a] - heads[b]).length if a != b else 1.0
    if bad := [names[i] for i in heads if (heads[i] * scale - binds[i].translation).length > 1e-3 * scale]:
        raise SystemExit(f"Rest pose differs from the recipe at {bad[:5]}")
    to_engine = Matrix.Scale(scale, 4) @ TO_ENGINE
    undo = [to_engine.inverted() @ Matrix.Identity(4), [m.inverted() @ to_engine for m in binds]]

    def moved(row):
        """How far each joint has carried its part, in Blender world space."""
        return {names[i]: undo[0] @ Matrix.LocRotScale(Vector(v[:3]), Quaternion(v[3:]), None) @ undo[1][i]
                for i, v in enumerate(row)}

    if rig:
        parts = {n: rig.pose.bones[n] for _, n in used}
        frame = rig.matrix_world.copy()
        rest = {n: frame @ rig.data.bones[n].matrix_local for n in parts}
        owners = [rig]
    else:
        parts = {n: everything[n][0] for _, n in used}
        rest = {o.name: o.matrix_world.copy() for o in bpy.data.objects}
        inverse = {n: o.matrix_parent_inverse.copy() for n, o in parts.items()}
        owners = list(parts.values())

    def carrier(name):
        while name and name not in parts:
            name = everything[name][1]
        return name

    parent = {n: everything[n][1] for n in parts}
    scene = bpy.context.scene
    scene.render.fps, scene.render.fps_base = world["fps"], 1.0
    for p in parts.values():
        p.rotation_mode = "QUATERNION"
    actions = {}
    for clip, rows in world["clips"].items():
        action = bpy.data.actions.new(clip)
        action.use_fake_user = True
        for o in owners:
            (o.animation_data or o.animation_data_create()).action = action
        last = {}
        for f, row in enumerate(rows):
            shift = moved(row)
            for n, part in parts.items():
                up = parent[n]
                new = shift[n] @ rest[n]
                above = (shift[carrier(up)] if carrier(up) else Matrix.Identity(4)) @ rest[up] if up else None
                if rig:
                    local = above.inverted() @ new if up else rest[n].inverted() @ new
                    basis = (rest[up].inverted() @ rest[n]).inverted() @ local if up else local
                else:
                    basis = inverse[n].inverted() @ above.inverted() @ new if up else new
                loc, q, _ = basis.decompose()
                if n in last and q.dot(last[n]) < 0:
                    q.negate()
                last[n] = q.copy()
                part.location, part.rotation_quaternion = loc, q
                part.keyframe_insert("location", frame=f + 1, group=n)
                part.keyframe_insert("rotation_quaternion", frame=f + 1, group=n)
        for bag in (b for l in action.layers for s in l.strips for b in s.channelbags):
            for curve in bag.fcurves:
                for key in curve.keyframe_points:
                    key.interpolation = "LINEAR"
        actions[clip] = (action, {o: o.animation_data.action_slot for o in owners})

    def show(clip):
        action, slots = actions[clip]
        for o in owners:
            o.animation_data.action = action
            o.animation_data.action_slot = slots[o]
        scene.frame_start, scene.frame_end = 1, len(world["clips"][clip])

    worst = (0.0, "", "", 0)
    for clip, rows in world["clips"].items():
        show(clip)
        for f in sorted({0, len(rows) - 1, *range(0, len(rows), max(1, len(rows) // 8))}):
            scene.frame_set(f + 1)
            shift = moved(rows[f])
            for n, part in parts.items():
                got = frame @ part.matrix if rig else part.matrix_world
                want = shift[n] @ rest[n]
                error = scale * max((got.col[c] - want.col[c]).length for c in range(4))
                worst = max(worst, (error, clip, n, f))
    print(f"BRIDGE worst joint error {worst[0]:.6f} studs {worst[1:]}, {len(parts)} joints, {len(actions)} clips", flush=True)
    if worst[0] > 1e-3 * max(1.0, scale):
        raise SystemExit("The animated model does not follow the baked motion")
    bpy.context.preferences.filepaths.save_version = 0
    show(next(iter(actions)))
    scene.frame_set(1)
    bpy.ops.wm.save_as_mainfile(filepath=str(out))
    if args.video:
        video(Path(args.video).resolve(), actions, show, owners)


def video(folder, actions, show, owners):
    """Quick shaded three-quarter preview of each clip. The saved .blend is not changed."""
    folder.mkdir(parents=True, exist_ok=True)
    # A clean scene: the model's own may have camera cuts, a backdrop or slow render settings.
    source, scene = bpy.context.scene, bpy.data.scenes.new("Preview")
    scene.render.fps = source.render.fps
    scene.world = bpy.data.worlds.new("Preview")
    scene.world.color = (0.55, 0.6, 0.65)

    def follows(o):
        while o and o not in owners:
            o = o.parent
        return o

    shown = [o for o in bpy.data.objects if o.type == "MESH" and follows(o) and not o.hide_render]
    for o in {*shown, *owners}:
        scene.collection.objects.link(o)
    bpy.context.window.scene = scene
    points = []
    for clip in actions:
        show(clip)
        for f in range(1, source.frame_end + 1, 4):
            scene.frame_set(f)
            points += [o.matrix_world @ Vector(c) for o in shown for c in o.bound_box]
    low, high = (Vector(pick(p[i] for p in points) for i in range(3)) for pick in (min, max))
    camera = bpy.data.objects.new("PreviewCamera", bpy.data.cameras.new("PreviewCamera"))
    scene.collection.objects.link(camera)
    scene.camera = camera
    camera.data.type = "ORTHO"
    size = (high - low).length
    camera.data.ortho_scale = size
    camera.data.clip_end = size * 10
    direction = Vector((0.75, -1, 0.35)).normalized()
    camera.location = (low + high) / 2 + direction * size * 2
    camera.rotation_euler = direction.to_track_quat("Z", "Y").to_euler()
    bpy.ops.mesh.primitive_plane_add(size=size * 3, location=(low.x / 2 + high.x / 2, low.y / 2 + high.y / 2, min(0, low.z)))
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.display.shading.light = "STUDIO"
    scene.display.shading.color_type = "MATERIAL"
    scene.display.shading.show_shadows = True
    scene.render.resolution_x = scene.render.resolution_y = 640
    scene.render.resolution_percentage = 100
    scene.render.image_settings.media_type = "VIDEO"
    scene.render.ffmpeg.format = "MPEG4"
    scene.render.ffmpeg.codec = "H264"
    scene.render.use_file_extension = False
    for clip in actions:
        show(clip)
        scene.frame_start, scene.frame_end = source.frame_start, source.frame_end
        scene.render.filepath = str(folder / f"{clip}.mp4")
        bpy.ops.render.render(animation=True)


parser = argparse.ArgumentParser(prog="model_bridge.py")
commands = parser.add_subparsers(dest="command", required=True)
p = commands.add_parser("extract")
p.add_argument("path")
p.add_argument("--height", type=float)
p.add_argument("--also")
p.add_argument("--tip")
p = commands.add_parser("apply")
p.add_argument("path")
p.add_argument("out")
p.add_argument("--video")
args = parser.parse_args(sys.argv[sys.argv.index("--") + 1:])
{"extract": extract, "apply": apply}[args.command](args)
