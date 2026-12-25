import sys; from boss import stage; from pathlib import Path
s=Path("builder.luau").read_text(encoding="utf8")
print(stage("builder",f'<roblox version="4"><Item class="ModuleScript" referent="RBX1"><Properties><string name="Name">BossAnimTest</string><ProtectedString name="Source"><![CDATA[{s}]]></ProtectedString></Properties></Item></roblox>',sys.argv[1]))
