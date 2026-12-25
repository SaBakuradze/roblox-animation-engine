"""Example: Idle, Walk and Pounce for the dog. Copy this file for your own model. Values are studs and degrees
[pitch, yaw, roll]; +pitch leans forward. A key is (frame, value, flag): "hit" arrives fast and stops, "go" leaves fast."""
import sys; sys.path.insert(0, "."); from boss import *
N = "dog"; LEGS = [f"{p}_{s}" for p in ("Front", "Hind") for s in "LR"]
leg = lambda t: dict(upper=t.replace("_", "Upper_"), lower=t.replace("_", "Lower_"), foot=t.replace("_", "Paw_"))
C = {}
# IDLE: breathing, a slow tail, the head a little behind the body
c = C["Idle"] = Clip(90, True)
c.m("Body", sine(90, [0, .05, 0], 1, .25)).r("Body", sine(90, [.6, 0, 0], 1, .3)).r("Head", sine(90, [-1.4, 0, 0], 1, .42)).r("Head", sine(90, [0, 3, 0], 1, .1))
for i, b in enumerate(("Tail1", "Tail2", "Tail3")): c.r(b, sine(90, [0, 7+2*i, 0], 2, .12*i))
for t in LEGS: c.leg(leg(t))
# WALK: legs land one at a time, the body rises twice per step cycle
STRIDE, LIFT, DUTY = 1.3, .4, .65; PHASE = dict(Hind_L=0, Front_L=.25, Hind_R=.5, Front_R=.75)
c = C["Walk"] = Clip(36, True)
c.m("Body", lambda f: np.array([0, -.1, 0])).m("Body", sine(36, [0, .05, 0], 2, .2)).r("Body", sine(36, [0, 0, 1.5], 1, .1)).r("Body", sine(36, [1, 0, 0], 2, .3))
c.r("Head", sine(36, [2.5, 0, 0], 2, .4))
for i, b in enumerate(("Tail1", "Tail2", "Tail3")): c.r(b, sine(36, [0, 9+3*i, 0], 1, .12*i))
for t in LEGS: c.stride(leg(t), STRIDE, LIFT, DUTY, PHASE[t])
# POUNCE: crouch, rear up and hang, slam in 4 frames, settle
c = C["Pounce"] = Clip(48, False)
c.m("Body", (0, [0, 0, 0]), (7, [0, -.3, -.15]), (18, [0, .4, -.4]), (21, [0, .43, -.42], "go"), (25, [0, -.45, .25], "hit"), (31, [0, -.38, .22]), (42, [0, .03, 0]), (48, [0, 0, 0]))
c.r("Body", (0, [0, 0, 0]), (7, [4, 0, 0]), (18, [-22, 0, 0]), (21, [-23, 0, 0], "go"), (25, [9, 0, 0], "hit"), (31, [7, 0, 0]), (42, [-.5, 0, 0]), (48, [0, 0, 0]))
c.r("Head", (0, [0, 0, 0]), (7, [8, 0, 0]), (18, [-10, 0, 0]), (21, [-12, 0, 0], "go"), (26, [14, 0, 0], "hit"), (32, [8, 0, 0]), (48, [0, 0, 0]))
c.r("Jaw", (0, [0, 0, 0]), (12, [4, 0, 0]), (20, [24, 0, 0], "go"), (25, [2, 0, 0], "hit"), (48, [0, 0, 0]))
for i, b in enumerate(("Tail1", "Tail2", "Tail3")): c.r(b, (0, [0, 0, 0]), (18+i, [10, 0, 0]), (22+i, [12, 0, 0], "go"), (27+i, [-14, 0, 0], "hit"), (36+i, [4, 0, 0]), (48, [0, 0, 0]))
for t in LEGS:
    if t.startswith("Hind"): c.leg(leg(t)); continue
    c.leg(leg(t), [(0, [0, 0, 0]), (8, [0, 0, 0]), (18, [0, 1.35, .45]), (21, [0, 1.4, .45], "go"), (25, [0, 0, .35], "hit"), (37, [0, 0, .35]), (41, [0, .2, .15]), (45, [0, 0, 0], "hit"), (48, [0, 0, 0])],
          [(0, [0, 0, 0]), (8, [0, 0, 0]), (18, [28, 0, 0]), (21, [28, 0, 0], "go"), (25, [0, 0, 0], "hit"), (48, [0, 0, 0])])
def plant(clip, foot, f, n):
    """Tells the audit when a foot must hold still: True, None for free, or where it should have slid to."""
    t = foot.replace("Paw", "")
    if clip == "Idle": return True
    if clip == "Walk":
        u = (f/n-PHASE[t]) % 1; return (0, 0, -STRIDE*u) if u < DUTY else None
    return t.startswith("Hind") or f <= 8 or 25 <= f <= 37
if __name__ == "__main__":
    views = {"Side": [0, 0, 3.4, 9.5, 90, 4], "Hero": [0, 0, 3.2, 9.5, 40, 15]}
    frames = dict(Idle=[0, 22, 45, 67], Walk=[0, 9, 18, 27], Pounce=[7, 20, 25, 40])
    run(N, C, [leg(t)["foot"] for t in LEGS], plant, {k: [[v, f] for v in views] for k, f in frames.items()}, views, {"Body|": 60}, sys.argv[1], floor=16)
