"""Shared authoring, baking, audit and Roblox export. Made for four bosses, works for any rig. See README.md."""
import json, subprocess, shutil, math, sys
from pathlib import Path
import numpy as np
HERE = Path(__file__).parent
ENGINE = HERE.parent/"target/release/anim-rig-core.exe"
FPS = 30
def track(keys):
    """keys: (frame, value(s), flag). Cubic through the keys. Flags: '' eased, 'hit' arrives fast and stops dead,
    'go' leaves fast, 'lin' straight. Returns f(frame) -> array."""
    ks = [(k[0], np.atleast_1d(np.array(k[1], float)), k[2] if len(k) > 2 else "") for k in keys]
    t = np.array([k[0] for k in ks], float); v = np.array([k[1] for k in ks]); n = len(ks)
    if n == 1: return lambda f: v[0]
    h = np.diff(t)[:, None]; d = np.diff(v, axis=0)/h
    m = np.zeros_like(v)
    for i in range(1, n-1):
        a, b = d[i-1], d[i]; w1, w2 = 2*h[i]+h[i-1], h[i]+2*h[i-1]
        with np.errstate(divide="ignore", invalid="ignore"):
            m[i] = np.where(a*b > 0, (w1+w2)/(w1/a+w2/b), 0)
    mi, mo = m.copy(), m.copy()
    for i, k in enumerate(ks):
        if "hit" in k[2] and i: mi[i] = d[i-1]*1.7
        if "hit" in k[2]: mo[i] = 0
        if "go" in k[2] and i < n-1: mo[i] = d[i]*1.7
    def f(x):
        if x <= t[0]: return v[0]
        if x >= t[-1]: return v[-1]
        i = int(np.searchsorted(t, x, "right"))-1; H = h[i, 0]; u = (x-t[i])/H
        if "lin" in ks[i][2]: return v[i]+(v[i+1]-v[i])*u
        return ((2*u**3-3*u**2+1)*v[i]+(u**3-2*u**2+u)*H*mo[i]+(-2*u**3+3*u**2)*v[i+1]+(u**3-u**2)*H*mi[i+1])
    return f
class Clip:
    def freeze(s):
        """Sample every curve now, so later changes to loop variables cannot reach back into this clip."""
        def tab(q): t = [np.array(q(f), float) for f in range(s.n+1)]; return lambda f: t[int(f)]
        for d in (s.rot, s.mov):
            for k in d: d[k] = [tab(q) for q in d[k]]
        s.legs = {k: (l, tab(m), tab(r)) for k, (l, m, r) in s.legs.items()}; return s
    def __init__(s, frames, loop): s.n, s.loop, s.rot, s.mov, s.blocks, s.legs = frames, loop, {}, {}, [], {}
    def r(s, bone, *keys):
        s.rot.setdefault(bone, []).append(keys[0] if callable(keys[0]) else track(keys)); return s
    def m(s, bone, *keys):
        s.mov.setdefault(bone, []).append(keys[0] if callable(keys[0]) else track(keys)); return s
    def leg(s, leg, move=None, rot=None):
        z = lambda f: np.zeros(3)
        s.legs[leg["foot"]] = (leg, z if move is None else move if callable(move) else track(move), z if rot is None else rot if callable(rot) else track(rot)); return s
    def stride(s, leg, stride, lift, duty, phase, cycles=1):
        s.blocks.append(dict(solver="stride", leg=leg, stride=stride, lift=lift, duty=duty, phase=phase, cycles=cycles)); return s
    def _keys(s, mv, rt):
        ks = []
        for f in range(s.n+1):
            g = 0 if s.loop and f == s.n else f
            ks.append(dict(frame=f, move=[round(float(x), 6) for x in sum((q(g) for q in mv), np.zeros(3))],
                           rot=[round(float(x), 6) for x in sum((q(g) for q in rt), np.zeros(3))], ease="linear"))
        return ks
    def json(s):
        b = list(s.blocks)
        for bone in {**s.rot, **s.mov}: b.append(dict(solver="keys", bone=bone, keys=s._keys(s.mov.get(bone, []), s.rot.get(bone, []))))
        for leg, mv, rt in s.legs.values(): b.append(dict(solver="reach", leg=leg, keys=s._keys([mv], [rt])))
        return dict(frames=s.n, loop=s.loop, fallback_deg=0, blocks=b)
def sine(n, amp, cycles=1, phase=0.):
    a = np.array(amp, float); return lambda f: a*math.sin(2*math.pi*(cycles*f/n-phase))
def qmat(q):
    w, x, y, z = np.moveaxis(q, -1, 0)
    return np.stack([np.stack([1-2*(y*y+z*z), 2*(x*y-z*w), 2*(x*z+y*w)], -1), np.stack([2*(x*y+z*w), 1-2*(x*x+z*z), 2*(y*z-x*w)], -1),
                     np.stack([2*(x*z-y*w), 2*(y*z+x*w), 1-2*(x*x+y*y)], -1)], -2)
EPOCH = [0] # caches of authored curves are only valid within one bake
def bake(name, clips, only=None):
    EPOCH[0] += 1
    d = HERE/name; bones = json.loads((d/"rig_bones.json").read_text())
    (d/"recipe.json").write_text(json.dumps(dict(version=1, fps=FPS, bones=bones, clips={k: c.json() for k, c in clips.items()})))
    shutil.rmtree(d/"baked", ignore_errors=True)
    r = subprocess.run([str(ENGINE), "bake", "--rig", "h5", str(d/"recipe.json"), str(d/"baked")], capture_output=True, text=True)
    if r.returncode: raise SystemExit("BAKE " + r.stderr)
    return json.loads((d/"baked/packet.json").read_text()), json.loads((d/"baked/world.json").read_text())
def audit(name, packet, world, feet, plant, tol_floor=.06):
    """feet {joint: mesh}; plant(clip, foot, frame) -> True when that foot must hold; returns text and pass flag."""
    d = HERE/name; names = world["joints"]; ix = {n: i for i, n in enumerate(names)}
    bind = np.array([[b[2][3], b[2][7], b[2][11]] for b in packet["bones"]])
    own = json.loads((d/"rig_meshes.json").read_text(encoding="utf8")); V = None if skin(name) else np.load(d/"rig_verts.npz")
    out, ok = [], True; res = {}
    for c, rows in world["clips"].items():
        A = np.array(rows); P, R = A[..., :3], qmat(A[..., 3:]); n = len(rows)-1
        L = np.array(packet["clips"][c]); q = L[..., 3:]
        step = 2*np.degrees(np.arccos(np.clip(np.abs((q[1:]*q[:-1]).sum(-1)), 0, 1)))
        fs = f"{c}: {n} frames"
        loop = np.allclose(L[0], L[-1], atol=1e-9) and world_loop.get((name, c), True)
        if world_loop.get((name, c), False):
            v0 = (P[1]-P[0]); v1 = (P[-1]-P[-2]); acc = np.abs(np.diff(P, 2, axis=0)).max()
            seam = np.abs(v0-v1).max(); w = np.abs(step[0]-step[-1]).max(); mw = np.abs(np.diff(step, axis=0)).max()
            good = np.abs(L[0]-L[-1]).max() < 1e-9 and seam <= acc*1.05+1e-3 and w <= mw*1.05+.05
            fs += f" | seam delta {np.abs(L[0]-L[-1]).max():.1e}, seam velocity jump {seam:.4f} (largest inside clip {acc:.4f}) {'ok' if good else 'FAIL'}"; ok &= good
        low = skin_low(name, P, R, bind, names) if skin(name) else {}
        for m, j, *_ in [] if skin(name) else own:
            i = ix[j]; v = V[m]
            y = (np.einsum("fk,vk->fv", R[:, i, 1], v-bind[i])+P[:, i, 1][:, None]).min(1); low[j] = np.minimum(low.get(j, 1e9), y)
        worst = min(low.items(), key=lambda kv: kv[1].min()); wf = int(worst[1].argmin())
        good = worst[1].min() > -tol_floor or c in ("Fly_Cruise", "Hover_Flap") # airborne
        fs += f" | lowest {worst[0]} {worst[1].min():+.3f} at f{wf} {'ok' if good else 'SINKS'}"; ok &= good
        sl = 0; gap = 0; who = ""
        for j in feet:
            i = ix[j]; ref = None
            for f in range(n+1):
                k = plant(c, j, f, n)
                if k is None or k is False: ref = None; continue
                exp = np.array(k if not isinstance(k, bool) else (0, 0, 0), float)
                p = P[f, i]-exp
                if ref is None: ref = p
                e = np.linalg.norm(p-ref)
                if e > sl: sl, who = e, f"{j} f{f}"
                gap = max(gap, abs(low[j][f]-low_rest(name, j, own, V)))
        good = sl < .02 and gap < .08
        fs += f" | planted slide {sl:.4f} {who}, foot height error {gap:.3f} {'ok' if good else 'FAIL'}"; ok &= good
        fs += f" | fastest joint {names[int(step.max(0).argmax())]} {step.max():.0f} deg/frame"
        fs += f" | root travel {np.abs(P[:,0,[0,2]]-P[0,0,[0,2]]).max():.3f}"
        out.append(fs)
    return "\n".join(out), ok
world_loop = {}
_skins = {}
def skin(name):
    """Smooth-skinned boss: rest vertices, 4 joints + 4 weights each, and the joint that holds each vertex most. None when rigid."""
    f = HERE/name/"rig_skin.npz"
    if not f.exists(): return None
    if name not in _skins:
        z = np.load(f); _skins[name] = (z["v"].astype(float), z["j"], z["w"].astype(float), z["j"][np.arange(len(z["j"])), z["w"].argmax(1)])
    return _skins[name]
def skin_low(name, P, R, bind, names):
    """Lowest point per joint and frame, after real weight blending."""
    v, J, W, top = skin(name); y = np.zeros((len(P), len(v)))
    for k in range(4): y += W[:, k]*(np.einsum("fvc,vc->fv", R[:, J[:, k], 1], v-bind[J[:, k]])+P[:, J[:, k], 1])
    return {names[j]: y[:, top == j].min(1) for j in np.unique(top)}
def low_rest(name, j, own, V):
    if skin(name): v, _, _, top = skin(name); return v[top == list(binds(name)).index(j), 1].min()
    return min(V[m][:, 1].min() for m, k, *_ in own if k == j)
def rbxmx(name, packet, clips, root="HumanoidRootPart", rig=None):
    names = [b[0] for b in packet["bones"]]; par = [b[1]-1 for b in packet["bones"]]; kid = {}
    for i, p in enumerate(par): kid.setdefault(p, []).append(i)
    n = [0]
    def ref(): n[0] += 1; return f"RBX{n[0]}"
    def pose(nm, m, p, inner, w=1):
        v = [*p, *m.flatten()]; tags = ["X","Y","Z","R00","R01","R02","R10","R11","R12","R20","R21","R22"]
        cf = "".join(f"<{t}>{x:.6g}</{t}>" for t, x in zip(tags, v))
        return f'<Item class="Pose" referent="{ref()}"><Properties><string name="Name">{nm}</string><CoordinateFrame name="CFrame">{cf}</CoordinateFrame><token name="EasingDirection">0</token><token name="EasingStyle">0</token><float name="Weight">{w}</float></Properties>{inner}</Item>'
    s = ['<roblox version="4">', f'<Item class="Folder" referent="{ref()}"><Properties><string name="Name">{name}</string></Properties>']
    if rig is not None:
        s.append(f'<Item class="StringValue" referent="{ref()}"><Properties><string name="Name">Rig</string><string name="Value"><![CDATA[{json.dumps(rig, ensure_ascii=False)}]]></string></Properties></Item>')
    for c, rows in packet["clips"].items():
        L = np.array(rows); M = qmat(L[..., 3:])
        pr = 0 if clips[c].loop and c == "Idle" else 1 if clips[c].loop else 2
        s.append(f'<Item class="KeyframeSequence" referent="{ref()}"><Properties><string name="Name">{c}</string><bool name="Loop">{str(clips[c].loop).lower()}</bool><token name="Priority">{pr}</token></Properties>')
        for f in range(len(L)):
            def rec(i): return pose(names[i], M[f, i], L[f, i, :3], "".join(rec(k) for k in kid.get(i, [])))
            s.append(f'<Item class="Keyframe" referent="{ref()}"><Properties><string name="Name">Keyframe</string><float name="Time">{f/FPS:.6f}</float></Properties>' + pose(root, np.eye(3), (0, 0, 0), rec(0)) + "</Item>")
        s.append("</Item>")
    s.append("</Item></roblox>")
    return "".join(s)
def rig_data(name, packet):
    own = json.loads((HERE/name/"rig_meshes.json").read_text(encoding="utf8")) if (HERE/name/"rig_verts.npz").exists() else []
    return dict(joints=[[b[0], b[1], [b[2][3], b[2][7], b[2][11]]] for b in packet["bones"]], meshes=own)
def stage(name, text, rev):
    """Copy the file where the running Studio can read it. Nothing is uploaded."""
    exe = subprocess.run(["powershell", "-NoProfile", "-Command", "(Get-Process RobloxStudioBeta -ErrorAction Stop | Select-Object -First 1).Path"],
                         capture_output=True, text=True).stdout.strip()
    if not exe: raise SystemExit("Open Roblox Studio first, or use - as the revision to skip this step")
    d = Path(exe).parent/"content"/"anim_workflow"; d.mkdir(exist_ok=True)
    p = d/f"{name}_{rev}.rbxmx"
    if p.exists(): raise SystemExit(f"{p.name} exists, use a new revision")
    p.write_text(text, encoding="utf8"); return f"rbxasset://anim_workflow/{p.name}"
def Rx(d): c,s=math.cos(math.radians(d)),math.sin(math.radians(d)); return np.array([[1,0,0],[0,c,-s],[0,s,c]])
def Ry(d): c,s=math.cos(math.radians(d)),math.sin(math.radians(d)); return np.array([[c,0,s],[0,1,0],[-s,0,c]])
def Rz(d): c,s=math.cos(math.radians(d)),math.sin(math.radians(d)); return np.array([[c,-s,0],[s,c,0],[0,0,1]])
def mat(e): return Ry(e[1])@Rz(e[2])@Rx(e[0])
def euler(R):
    z=math.asin(max(-1,min(1,R[1,0]))); return np.degrees([math.atan2(-R[1,2],R[1,1]),math.atan2(-R[2,0],R[0,0]),z])
def binds(name): return {b[0]:np.array([b[2][3],b[2][7],b[2][11]]) for b in json.loads((HERE/name/"rig_bones.json").read_text())}
def cloud(name, joints):
    if skin(name): v,_,_,top=skin(name); n=list(binds(name)); return v[np.isin(top,[n.index(j) for j in joints])]
    own=json.loads((HERE/name/"rig_meshes.json").read_text(encoding="utf8")); V=np.load(HERE/name/"rig_verts.npz")
    return np.concatenate([V[m] for m,j,*_ in own if j in joints])
def sole(verts, pivot):
    """Ankle offset that keeps the lowest point of a turned foot at its rest height."""
    v=verts-pivot; y0=v[:,1].min()
    return lambda e: y0-(v@mat(e).T)[:,1].min()
def gait(n, stride, lift, duty, phase, toe=(0,0), base=(0,0,0), yaw=0, drop=None):
    """Foot path for reach(): straight stance, swing that matches ground speed at both ends, foot pitch only in swing."""
    base=np.array(base,float)
    def u(f): return (f/n-phase)%1
    def mv(f):
        x=u(f); p=max(0,(x-duty)/(1-duty)); s=p*p*(3-2*p); e=rt(f)
        return base+np.array([0,lift*math.sin(math.pi*p**.85)**2+(drop(e) if drop else 0),stride*(.5*duty-x+s)])
    def rt(f):
        x=u(f); p=max(0,(x-duty)/(1-duty)); w=math.sin(math.pi*p)**2
        return np.array([w*(toe[0]*(1-p)+toe[1]*p),yaw,0.])
    return mv, rt
def lows(name, world, clip, skip=()):
    if skin(name): A=np.array(world["clips"][clip]); return {k:v for k,v in skin_low(name,A[...,:3],qmat(A[...,3:]),np.array(list(binds(name).values())),world["joints"]).items() if k not in skip}
    own=json.loads((HERE/name/"rig_meshes.json").read_text(encoding="utf8")); V=np.load(HERE/name/"rig_verts.npz"); B=binds(name)
    A=np.array(world["clips"][clip]); ix={n:i for i,n in enumerate(world["joints"])}; R=qmat(A[...,3:]); r={}
    for m,j,*_ in own:
        if j in skip: continue
        i=ix[j]; y=np.einsum("fk,vk->fv",R[:,i,1],V[m]-B[j]).min(1)+A[:,i,1]; r[j]=np.minimum(r.get(j,1e9),y)
    return r
def lift_fix(name, clips, clip, bone, skip, passes=3, land=None, only=None):
    """Raise (and with land=(frame,...) lower) one bone's track until nothing it carries is under the floor."""
    c=clips[clip]; add=np.zeros(c.n+1); c.m(bone,lambda f:np.array([0,add[int(f)],0]))
    for _ in range(passes):
        _,w=bake(name,{clip:c}); lo=np.min([v for k,v in lows(name,w,clip,skip).items() if not only or k in only],0)
        need=np.maximum(0,-lo+.005)
        if land: 
            f=np.arange(c.n+1); need=np.where(f>=land,-lo+.005,need)
        k=np.array([1,2,3,2,1.])/9; pad=np.pad(need,4,mode="edge"); wide=np.convolve(np.array([pad[i-1:i+2].max() for i in range(1,len(pad)-1)]),k,"same")[3:-3]
        if land: wide=np.where(np.arange(c.n+1)>=land+3,need,wide)
        if clip and c.loop: wide[:]=wide.max()
        else: wide[:2]=0
        add+=wide
    return add
def follow(name, clips, clip, src, share, lag=1.5):
    """Smoothed, late copy of a joint's own rotation (degrees) from a first bake, for hanging plates and cloth."""
    c=clips[clip]; pk,_=bake(name,{clip:c}); i=[b[0] for b in pk["bones"]].index(src); q=qmat(np.array(pk["clips"][clip])[:,i,3:]); e=np.array([euler(m) for m in q])
    def f(x):
        t=x-lag; t=t%c.n if c.loop else max(0,min(c.n,t)); a=int(t); b=min(a+1,c.n); return (e[a]+(e[b]-e[a])*(t-a))*np.array(share)
    return f
def run(N, C, feet, plant, sheets, views, limit, rev, root="HumanoidRootPart", **kw):
    global world_loop
    world_loop.clear(); world_loop.update({(N,k):v.loop for k,v in C.items()})
    pk,wd=bake(N,C); txt,ok=audit(N,pk,wd,feet,plant); print(txt); print("AUDIT","PASS" if ok else "FAIL")
    if rev!="-": print("STAGED",stage(N,rbxmx(N,pk,C,root=root,rig=rig_data(N,pk)),rev))
    pr={b[0]:(pk["bones"][b[1]-1][0] if b[1] else None) for b in pk["bones"]}
    json.dump(dict(out=f"sheets/{N}",sheets=sheets,views=views,own=f"{N}/rig_meshes.json",parents=pr,limit=limit,**kw),open(f"{N}/sheet.json","w"))
    return pk,wd
