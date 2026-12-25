"""Contact sheets and clipping check. blender -b animated.blend --python sheet.py -- cfg.json
cfg: out, sheets {clip: [[view, frames]...]}, views {name: [cx,cy,cz,size,az,el]}, own (mesh joints json), parents {joint: parent}, allow [[a,b]]"""
import bpy, sys, json, math, subprocess, os
from mathutils import Vector
from mathutils.bvhtree import BVHTree
import numpy as np
cfg = json.load(open(sys.argv[sys.argv.index("--")+1], encoding="utf8"))
if sys.argv[-1] in cfg["sheets"]: cfg["sheets"] = {sys.argv[-1]: cfg["sheets"][sys.argv[-1]]}
src = bpy.context.scene; rig = next(o for o in bpy.data.objects if o.type == "ARMATURE")
ms = [o for o in src.objects if o.type == "MESH" and o.find_armature() == rig]
sc = bpy.data.scenes.new("Sheet"); [sc.collection.objects.link(o) for o in ms+[rig]]; bpy.context.window.scene = sc
rig.hide_render = True
def show(clip):
    a = bpy.data.actions[clip]; rig.animation_data.action = a; rig.animation_data.action_slot = a.slots[0]
own = {m: j for m, j, *_ in json.load(open(cfg["own"], encoding="utf8"))}; par = cfg["parents"]
def related(a, b): return par.get(a) == b or par.get(b) == a or (par.get(a) and par.get(a) == par.get(b))
def lim(k):
    for p, v in cfg.get("limit", {}).items():
        a, b = p.split("|")
        if (k[0].startswith(a) and k[1].startswith(b)) or (k[1].startswith(a) and k[0].startswith(b)): return v
    return 0
groups = {}
for o in ms:
    if o.name not in cfg.get("noclip", []): groups.setdefault(own[o.name], []).append(o)
def overlaps(f):
    sc.frame_set(f); dg = bpy.context.evaluated_depsgraph_get(); T = {}; B = {}
    for j, os_ in groups.items():
        vs, ps = [], []
        for o in os_:
            e = o.evaluated_get(dg); me = e.to_mesh(); k = len(vs); mw = e.matrix_world
            vs += [mw @ v.co for v in me.vertices]; ps += [[i+k for i in p.vertices] for p in me.polygons]; e.to_mesh_clear()
        a = np.array(vs); B[j] = (a.min(0), a.max(0)); T[j] = BVHTree.FromPolygons(vs, ps)
    r = {}; js = sorted(T)
    for i, a in enumerate(js):
        for b in js[i+1:]:
            if related(a, b) or (B[a][0] > B[b][1]).any() or (B[b][0] > B[a][1]).any(): continue
            n = len(T[a].overlap(T[b]))
            if n: r[(a, b)] = n
    return r
if cfg.get("clip", True):
    rig.data.pose_position = "REST"; base = overlaps(1); rig.data.pose_position = "POSE"
    for c in cfg["sheets"]:
        show(c); n = int(bpy.data.actions[c].frame_range[1]); hit = {}
        for f in np.linspace(1, n, cfg.get("samples", 9)).round().astype(int):
            for k, v in overlaps(int(f)).items():
                if v > max(base.get(k, 0)*1.5+cfg.get("slack", 6), lim(k)): hit.setdefault(k, []).append((int(f)-1, v))
        print("CLIP", c, "clean" if not hit else "; ".join(f"{a}x{b} {v}" for (a, b), v in sorted(hit.items(), key=lambda t: -max(x[1] for x in t[1]))[:12]))
w = bpy.data.worlds.new("w"); w.color = (.62, .66, .7); sc.world = w
cam = bpy.data.objects.new("SheetCam", bpy.data.cameras.new("SheetCam")); sc.collection.objects.link(cam); sc.camera = cam; cam.data.type = "ORTHO"; cam.data.clip_end = 500
bpy.ops.mesh.primitive_plane_add(size=cfg.get("floor", 12), location=(0, 0, cfg.get("floor_z", 0))); floor = bpy.context.object
sc.render.engine = "BLENDER_WORKBENCH"; sh = sc.display.shading; sh.light = "STUDIO"; sh.color_type = cfg.get("color", "MATERIAL"); sh.show_shadows = True; sh.show_cavity = True
R = cfg.get("res", 300); sc.render.resolution_x = sc.render.resolution_y = R; sc.render.image_settings.file_format = "PNG"
cfg["out"] = os.path.abspath(cfg["out"]).replace("\\", "/")
tmp = cfg["out"]+"_tmp"; os.makedirs(tmp, exist_ok=True)
for c, rows in cfg["sheets"].items():
    show(c); k = 0
    for v, frames in rows:
        x, y, z, s, az, el = cfg["views"][v]; az, el = math.radians(az), math.radians(el)
        d = Vector((math.sin(az)*math.cos(el), -math.cos(az)*math.cos(el), math.sin(el)))
        cam.location = Vector((x, y, z))+d*60; cam.rotation_euler = d.to_track_quat("Z", "Y").to_euler(); cam.data.ortho_scale = s
        floor.hide_render = el < 0 or v.startswith("nofloor")
        for f in frames:
            sc.frame_set(f+1); sc.render.filepath = f"{tmp}/{c}_{k:03d}.png"; bpy.ops.render.render(write_still=True); k += 1
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", f"{tmp}/{c}_%03d.png", "-vf", f"tile={len(rows[0][1])}x{len(rows)}", "-frames:v", "1", f"{cfg['out']}_{c}.png"], check=True)
    print("SHEET", c)
