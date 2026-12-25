"""Stage a built clip in the RUNNING Studio's content folder (read with rbxasset://, nothing uploaded):
the KeyframeSequence plus the engine's predicted poses wrapped in a StringValue, so sample.luau can compare in Studio.

    python studio/stage.py reports/<name>      -> prints the NAME to put in sample.luau
"""
import hashlib, html, pathlib, subprocess, sys
import xml.etree.ElementTree as ET

src = pathlib.Path(sys.argv[1])
name = src.name
exe = subprocess.run(["powershell", "-NoProfile", "-Command",
                      "(Get-Process RobloxStudioBeta -ErrorAction Stop | Select-Object -First 1).Path"],
                     capture_output=True, text=True, check=True).stdout.strip()
dst = pathlib.Path(exe).parent / "content" / "anim_engine"
dst.mkdir(exist_ok=True)
clip = (src / f"{name}.rbxmx").read_bytes()
tag = f"{name}_{hashlib.sha1(clip).hexdigest()[:8]}"  # Studio caches rbxasset files by name
assert {i.get("class") for i in ET.fromstring(clip).iter("Item")} <= {"KeyframeSequence", "Keyframe", "Pose"}
(dst / f"{tag}.rbxmx").write_bytes(clip)
poses = (src / "poses.json").read_text()
(dst / f"{tag}_poses.rbxmx").write_text(
    '<roblox version="4"><Item class="StringValue" referent="RBX0"><Properties><string name="Name">poses</string>'
    f'<string name="Value">{html.escape(poses, quote=False)}</string></Properties></Item></roblox>', encoding="utf-8")
print(f"NAME = {tag}  (staged in {dst})")
