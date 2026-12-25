"""One command for a whole pass: bake + audit every clip, put them on the Blender model, then a clipping check and a
picture sheet per clip.

    python go.py <folder> <rev> [clip ...]

<folder> holds anim.py and rigged.blend (from ../blender/rig_model.py). <rev> names the file staged for the running
Studio, a new one each time, or - to skip Studio. Set BLENDER if blender.exe is somewhere else.
"""
import json, os, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
os.chdir(Path(__file__).parent)
B = os.environ.get("BLENDER", r"C:\Program Files\Blender Foundation\Blender 5.2\blender.exe")
if len(sys.argv) < 3: raise SystemExit(__doc__)
n, rev, clips = sys.argv[1], sys.argv[2], sys.argv[3:]
def blender(blend, script, *args, keep):
    r = subprocess.run([B, "-b", "--factory-startup", "--disable-autoexec", blend, "--python-exit-code", "1", "--python", script, "--", *args],
                       capture_output=True, text=True, encoding="utf8", errors="replace")
    lines = [l for l in (r.stdout+r.stderr).splitlines() if l.startswith(keep) or "Error" in l or (r.returncode and "line " in l)]
    return r.returncode, "\n".join(lines)
if subprocess.run([sys.executable, "-X", "utf8", f"{n}/anim.py", rev]).returncode: raise SystemExit(1)
Path(f"{n}/animated.blend").unlink(missing_ok=True)
code, text = blender(f"{n}/rigged.blend", "../blender/model_bridge.py", "apply", f"{n}/baked", f"{n}/animated.blend", keep="BRIDGE")
print(text)
if code: raise SystemExit(text or "model_bridge failed")
clips = clips or list(json.load(open(f"{n}/sheet.json", encoding="utf8"))["sheets"])
with ThreadPoolExecutor(3) as pool:
    done = list(pool.map(lambda c: blender(f"{n}/animated.blend", "sheet.py", f"{n}/sheet.json", c, keep=("CLIP", "SHEET")), clips))
print("\n".join(t for _, t in done))
raise SystemExit(any(c for c, _ in done))
