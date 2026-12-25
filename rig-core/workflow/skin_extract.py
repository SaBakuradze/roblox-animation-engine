"""blender -b file --python skin_extract.py -- outprefix scale : existing skinned armature -> rig_bones.json, rig_meshes.json, rig_skin.npz"""
import bpy, sys, json, numpy as np
pre, S = sys.argv[sys.argv.index("--")+1:]; S = float(S)
rig = next(o for o in bpy.data.objects if o.type == "ARMATURE"); B = list(rig.data.bones); names = [b.name for b in B]
st = lambda p: [p[0]*S, p[2]*S, -p[1]*S]
json.dump([[b.name, names.index(b.parent.name)+1 if b.parent else 0, [1,0,0,(p:=st(rig.matrix_world@b.head_local))[0],0,1,0,p[1],0,0,1,p[2]]] for b in B], open(pre+"_bones.json","w"))
P, J, W, info, over, worst = [], [], [], [], 0, 0
for o in bpy.context.scene.objects:
    if o.type != "MESH" or o.find_armature() != rig: continue
    g = [names.index(x.name) if x.name in names else -1 for x in o.vertex_groups]; tot = np.zeros(len(names))
    for v in o.data.vertices:
        w = sorted(((e.weight, g[e.group]) for e in v.groups if g[e.group] >= 0 and e.weight > 1e-5), reverse=True)
        over += len(w) > 4; w = w[:4]; s = sum(x for x, _ in w); worst = max(worst, abs(s-1)); w += [(0, 0)]*(4-len(w))
        P.append(st(o.matrix_world@v.co)); W.append([x/s for x, _ in w]); J.append([j for _, j in w])
        for x, j in w: tot[j] += x
    info.append([o.name, names[int(tot.argmax())]])
np.savez(pre+"_skin.npz", v=np.array(P, "f4"), j=np.array(J), w=np.array(W, "f4"))
json.dump(info, open(pre+"_meshes.json", "w"))
print("SKIN", len(P), "verts", len(info), "meshes", len(names), "bones | over 4 influences:", over, "| worst weight sum error", worst)
