"""Regression check for the FBX path: a known BVH -> Blender -> FBX -> fbx2bvh.py -> BVH -> `anim retarget`
must give the same R15 hand and foot targets as retargeting the original BVH directly.

    python convert/roundtrip_check.py            (from tools/engines/animation; needs a release build of anim)

Prints the worst difference per channel and exits 1 if any is over 0.02 studs.
Pass --break to export the FBX without its animation and confirm the check fails on that.
(Swapping the FBX export axes is NOT a break: retarget reads right/up/forward from each skeleton's rest pose, and an
axis-swapped export matched to 0.0001 studs on 2026-11-30.)
"""
import json, os, subprocess, sys, tempfile

BLENDER = os.environ.get("BLENDER", r"C:\Program Files\Blender Foundation\Blender 5.2\blender.exe")
ANIM = os.path.join("target", "release", "anim.exe")
HERE = os.path.dirname(os.path.abspath(__file__))

# Mixamo-style test skeleton, centimetres, Y up, facing +Z, T-pose (same as the Rust fixture).
J = [("Hips", None, (0, 100, 0)), ("Spine", "Hips", (0, 10, 0)), ("Spine1", "Spine", (0, 10, 0)), ("Spine2", "Spine1", (0, 10, 0)),
     ("Neck", "Spine2", (0, 15, 0)), ("Head", "Neck", (0, 10, 0)),
     ("LeftShoulder", "Spine2", (5, 10, 0)), ("LeftArm", "LeftShoulder", (10, 0, 0)), ("LeftForeArm", "LeftArm", (28, 0, 0)), ("LeftHand", "LeftForeArm", (25, 0, 0)),
     ("RightShoulder", "Spine2", (-5, 10, 0)), ("RightArm", "RightShoulder", (-10, 0, 0)), ("RightForeArm", "RightArm", (-28, 0, 0)), ("RightHand", "RightForeArm", (-25, 0, 0)),
     ("LeftUpLeg", "Hips", (9, -5, 0)), ("LeftLeg", "LeftUpLeg", (0, -45, 0)), ("LeftFoot", "LeftLeg", (0, -42, 0)), ("LeftToeBase", "LeftFoot", (0, -5, 12)),
     ("RightUpLeg", "Hips", (-9, -5, 0)), ("RightLeg", "RightUpLeg", (0, -45, 0)), ("RightFoot", "RightLeg", (0, -42, 0)), ("RightToeBase", "RightFoot", (0, -5, 12))]
FRAMES = [{}, {("RightArm", "Y"): 90}, {("LeftArm", "Z"): 90, ("RightForeArm", "Y"): 60}, {("RightUpLeg", "X"): -60, ("Spine", "X"): 20, ("Hips", "Yp"): 90}]


def fixture():
    out = ["HIERARCHY"]
    order = []
    def write(i, d):
        n, p, o = J[i]
        pad = "  " * d
        order.append(i)
        out.append(f"{pad}{'ROOT' if p is None else 'JOINT'} {n}\n{pad}{{\n{pad}  OFFSET {o[0]} {o[1]} {o[2]}")
        out.append(f"{pad}  CHANNELS " + ("6 Xposition Yposition Zposition Zrotation Xrotation Yrotation" if p is None else "3 Zrotation Xrotation Yrotation"))
        kids = [k for k in range(len(J)) if J[k][1] == n]
        if not kids:
            out.append(f"{pad}  End Site\n{pad}  {{\n{pad}    OFFSET 0 5 0\n{pad}  }}")
        for k in kids:
            write(k, d + 1)
        out.append(f"{pad}}}")
    write(0, 0)
    out.append(f"MOTION\nFrames: {len(FRAMES)}\nFrame Time: 0.0333333")
    for f in FRAMES:
        row = []
        for i in order:
            n, p, o = J[i]
            if p is None:
                row += [o[0], f.get((n, "Yp"), o[1]), o[2]]
            row += [f.get((n, "Z"), 0), f.get((n, "X"), 0), f.get((n, "Y"), 0)]
        out.append(" ".join(str(v) for v in row))
    return "\n".join(out) + "\n"


def retarget(bvh, name):
    r = subprocess.run([ANIM, "retarget", bvh, "--name", name], capture_output=True, text=True)
    print("   ", r.stdout.strip().splitlines()[0] if r.stdout else r.stderr)
    spec = json.load(open(os.path.join("specs", name + ".json")))
    os.remove(os.path.join("specs", name + ".json"))
    return spec


def main():
    broken = "--break" in sys.argv
    with tempfile.TemporaryDirectory() as d:
        src = os.path.join(d, "fixture.bvh")
        open(src, "w").write(fixture())
        fbx = os.path.join(d, "fixture.fbx")
        axes = ("-Z", "Y")
        expr = ("import bpy, addon_utils;[addon_utils.enable(m, default_set=True) for m in ('io_anim_bvh','io_scene_fbx')];"
                f"bpy.ops.wm.read_factory_settings(use_empty=True);[addon_utils.enable(m, default_set=True) for m in ('io_anim_bvh','io_scene_fbx')];"
                f"bpy.ops.import_anim.bvh(filepath=r'{src}', global_scale=0.01, frame_start=1);"
                f"bpy.ops.export_scene.fbx(filepath=r'{fbx}', use_selection=False, bake_anim={not broken}, axis_forward='{axes[0]}', axis_up='{axes[1]}', add_leaf_bones=False)")
        subprocess.run([BLENDER, "-b", "--factory-startup", "--python-expr", expr], capture_output=True, text=True, check=True)
        conv_dir = os.path.join(d, "converted")
        conv = subprocess.run([BLENDER, "-b", "--factory-startup", "-P", os.path.join(HERE, "fbx2bvh.py"), "--", fbx, conv_dir], capture_output=True, text=True)
        print("   ", [l for l in conv.stdout.splitlines() if l.startswith(("OK", "FAIL"))])
        if conv.returncode != 0 or "OK fixture" not in conv.stdout:
            print("FAIL: the converter did not produce a BVH"); sys.exit(1)
        direct = retarget(src, "_rt_direct")
        via_fbx = retarget(os.path.join(conv_dir, "fixture.bvh"), "_rt_fbx")
        if "--keep" in sys.argv:
            import shutil; shutil.copy(os.path.join(conv_dir, "fixture.bvh"), "reports/_roundtrip_converted.bvh"); shutil.copy(src, "reports/_roundtrip_source.bvh")
    worst = 0.0
    for ch in ("right_hand", "left_hand", "right_foot", "left_foot", "chest"):
        unit = "deg" if ch == "chest" else "studs"
        errs = []
        for a, b in zip(direct["keys"], via_fbx["keys"]):
            errs.append(max(abs(x - y) for x, y in zip(a[ch], b[ch])))
        e = max(errs)
        if unit == "studs":
            worst = max(worst, e)
        print(f"  {ch:<11} worst difference {e:.4f} {unit} over {len(errs)} frames")
    print(f"frames: direct {len(direct['keys'])}, via FBX {len(via_fbx['keys'])}")
    ok = worst <= 0.02 and len(direct["keys"]) == len(via_fbx["keys"])
    print("PASS" if ok else "FAIL")
    sys.exit(0 if ok else 1)


main()
