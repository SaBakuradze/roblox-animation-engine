"""Rigs a Blender model from a list of joints: builds the armature, binds every mesh and exports an FBX for Studio.

blender -b MODEL.blend --python-exit-code 1 --python rig_model.py -- list
blender -b MODEL.blend --python-exit-code 1 --python rig_model.py -- rig.json out.blend out_prefix [out.fbx]

`list` prints every mesh and empty (name, parent, centre, size in Blender units) so your AI can write rig.json:
  scale   studs per Blender unit
  joints  [[name, parent or null, pivot]], parents first, the first one being "Root". pivot is an object's name (its
          origin), ["mid", name, name] for halfway between two, or [x, y, z] in Blender units
  owner   {mesh: joint} for meshes that should not simply follow the nearest parent object that is a joint
  drop    [mesh] to leave out
Each mesh moves rigidly with its joint. For soft skin, "soft" gives a mesh a JSON file of weights (one row per vertex,
one column per joint), and "softmod" + "ends" call your own Python file that has soft(), weights() and top4().
The model must face -Y. The source .blend is not changed. out_prefix_bones.json is the "bones" list for a recipe."""
import bpy, json, sys, math
from mathutils import Matrix, Vector
import numpy as np
args = sys.argv[sys.argv.index("--")+1:]
if args == ["list"]:
    for o in bpy.context.scene.objects:
        if o.type not in ("MESH", "EMPTY"): continue
        c = [o.matrix_world @ Vector(v) for v in o.bound_box] if o.type == "MESH" else [o.matrix_world.translation]
        lo, hi = ([f(v[i] for v in c) for i in range(3)] for f in (min, max))
        print("PART", json.dumps(dict(name=o.name, parent=o.parent and o.parent.name, origin=[round(x, 3) for x in o.matrix_world.translation],
              at=[round((a+b)/2, 3) for a, b in zip(lo, hi)], size=[round(b-a, 3) for a, b in zip(lo, hi)]), ensure_ascii=False))
    sys.exit(0)
if len(args) not in (3, 4): raise SystemExit("usage: list | rig.json out.blend out_prefix [out.fbx]")
cfg_path, out, prefix = args[:3]
cfg = json.load(open(cfg_path, encoding="utf8"))
E = Matrix.Rotation(-math.pi/2, 4, "X"); S = cfg["scale"]
O = bpy.data.objects
piv = {}
for n, p, at in cfg["joints"]:
    piv[n] = O[at].matrix_world.translation.copy() if isinstance(at, str) else (O[at[1]].matrix_world.translation+O[at[2]].matrix_world.translation)/2 if at[0] == "mid" else Vector(at)
first = {}
for n, p, at in cfg["joints"]:
    if isinstance(at, str): first.setdefault(at, n)
meshes = [o for o in bpy.context.scene.objects if o.type == "MESH" and o.name not in cfg.get("drop", []) and not o.hide_render]
owner = {}
for o in meshes:
    if o.name in cfg.get("owner", {}): owner[o.name] = cfg["owner"][o.name]; continue
    q = o
    while q and q.name not in first: q = q.parent
    if not q: raise SystemExit(f"no joint for {o.name}")
    owner[o.name] = first[q.name]
world = {o.name: o.matrix_world.copy() for o in meshes}
arm = bpy.data.armatures.new("BossRig"); rig = bpy.data.objects.new("BossRig", arm)
bpy.context.scene.collection.objects.link(rig); bpy.context.view_layer.objects.active = rig
bpy.ops.object.mode_set(mode="EDIT")
kids = {}
for n, p, _ in cfg["joints"]: kids.setdefault(p, []).append(n)
for n, p, _ in cfg["joints"]:
    b = arm.edit_bones.new(n); b.head = piv[n]
    c = [piv[k] for k in kids.get(n, []) if (piv[k]-piv[n]).length > .02]
    b.tail = c[0] if len(c) == 1 else piv[n] + Vector((0, 0, .12))
    b.roll = 0
    if p: b.parent = arm.edit_bones[p]
bpy.ops.object.mode_set(mode="OBJECT")
soft = cfg.get("soft", {}); mod = None; skin = [[], [], []]
if cfg.get("softmod"):
    import importlib.util; sp = importlib.util.spec_from_file_location("skinw", cfg["softmod"]); mod = importlib.util.module_from_spec(sp); sp.loader.exec_module(mod)
    st3 = lambda v: np.array([v[0], v[2], -v[1]])*S
    pv = {n: st3(p) for n, p in piv.items()}; ends = {k: st3(O[v].matrix_world.translation) for k, v in cfg["ends"].items()}
    json.dump({k: v.tolist() for k, v in ends.items()}, open(prefix+"_ends.json", "w"))
V = {}; W = {}; info = []
names = [j[0] for j in cfg["joints"]]
for o in meshes:
    if o.data.users > 1: o.data = o.data.copy()
    o.parent = None; o.matrix_world = world[o.name]
    o.vertex_groups.clear()
    co = np.array([(world[o.name] @ v.co)[:] for v in o.data.vertices])
    st = np.stack([co[:,0], co[:,2], -co[:,1]], 1)*S
    if mod:
        i = len(skin[0]); one = names.index(owner[o.name])
        jj, ww = mod.top4(mod.weights(o.name, st, pv, ends), names) if mod.soft(o.name) else (np.tile([one, 0, 0, 0], (len(st), 1)), np.tile([1., 0, 0, 0], (len(st), 1)))
        skin[0].append(st); skin[1].append(jj); skin[2].append(ww); w = np.zeros((len(st), len(names)))
        for k in range(4): w[np.arange(len(st)), jj[:, k]] += ww[:, k]
        for j in np.nonzero(w.max(0) > 0)[0]:
            g = o.vertex_groups.new(name=names[j])
            for i in np.nonzero(w[:, j] > 0)[0]: g.add([int(i)], float(w[i, j]), "REPLACE")
    elif o.name in soft:
        w = np.array(json.load(open(soft[o.name]))) if isinstance(soft[o.name], str) else None
        for j in range(w.shape[1]):
            ids = np.nonzero(w[:, j] > 1e-4)[0]
            if len(ids):
                g = o.vertex_groups.new(name=names[j])
                for i in ids: g.add([int(i)], float(w[i, j]), "REPLACE")
    else:
        o.vertex_groups.new(name=owner[o.name]).add(range(len(o.data.vertices)), 1.0, "REPLACE")
    m = o.modifiers.new("BossRig", "ARMATURE"); m.object = rig
    o.parent = rig
    V[o.name] = st.astype("f4")
    lo, hi = st.min(0), st.max(0)
    info.append([o.name, owner[o.name], ((lo+hi)/2).round(4).tolist(), (hi-lo).round(4).tolist()])
np.savez(prefix+"_verts.npz", **V)
if mod: np.savez(prefix+"_skin.npz", v=np.concatenate(skin[0]).astype("f4"), j=np.concatenate(skin[1]), w=np.concatenate(skin[2]).astype("f4"))
bones = []
for n, p, _ in cfg["joints"]:
    x, y, z = (E @ piv[n])*S
    bones.append([n, names.index(p)+1 if p else 0, [1,0,0,x,0,1,0,y,0,0,1,z]])
json.dump(bones, open(prefix+"_bones.json", "w"))
json.dump(info, open(prefix+"_meshes.json", "w", encoding="utf8"), ensure_ascii=False)
bpy.context.preferences.filepaths.save_version = 0
bpy.ops.wm.save_as_mainfile(filepath=out)
if len(args) == 4:
    bpy.ops.object.select_all(action="DESELECT")
    for o in [rig, *meshes]: o.select_set(True)
    bpy.context.view_layer.objects.active = rig
    bpy.ops.export_scene.fbx(filepath=args[3], use_selection=True, object_types={"ARMATURE", "MESH"}, add_leaf_bones=False,
                             bake_anim=False, global_scale=S, apply_scale_options="FBX_SCALE_UNITS", axis_forward="Z", axis_up="Y",
                             mesh_smooth_type="FACE", colors_type="SRGB", path_mode="COPY", embed_textures=True)
print("RIG", len(bones), "bones", len(meshes), "meshes")
