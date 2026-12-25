# Writing an animation spec (read this before writing one)

You write a small JSON file; `anim run` builds, checks, renders and exports it. Read the printed failures, fix the spec, run again. **5 attempts per spec name**, then stop and report what still fails.

```
target\release\anim.exe rig                       landmarks (shoulders, wrists, hips, reach, ground)
target\release\anim.exe probe <spec> <t>          joint positions at time t, as text (free, does not use an attempt)
target\release\anim.exe run <spec>                the loop step: exit 0 pass, 1 fail, 2 attempts used up; on a pass it also writes clip.mp4
target\release\anim.exe render <spec>             the user's video (four views, rounded R15 look); does not use an attempt
```
Build once with `cargo build --release` (see README.md).

## Space and units
- **x = character's right, y = up, z = forward.** Studs, measured from the HumanoidRootPart centre.
- Angles are degrees `[pitch, yaw, roll]`: pitch > 0 bends forward, yaw > 0 turns right, roll > 0 tilts right.
- Landmarks (`anim rig`): right shoulder pivot `[0.97, 0.85, 0]`, right wrist at rest `[1.47, -0.73, 0]`, arm reach 1.66 (straight), right hip `[0.5, -1.0, 0]`, right ankle at rest `[0.5, -2.93, 0]`, leg reach 1.93, ground y −3.19. Left side mirrors x.

## Format
```json
{
  "name": "heavy_overhead_chop",
  "length": 1.2,
  "fps": 30,
  "keys": [
    {"t": 0.0, "note": "rest"},
    {"t": 0.4, "right_hand": [1.6, 1.5, -0.5], "right_elbow_pole": [1, -0.3, -0.6], "chest": [-8, 25, 0], "hips": [0, -0.2, 0], "note": "wind-up"},
    {"t": 0.6, "ease": "out", "right_hand": [1.0, -0.4, 1.8], "right_elbow_pole": [0.6, -1, 0], "note": "impact"}
  ]
}
```
| Channel | Value | Default when never keyed |
|---|---|---|
| `hips` | position offset of the hips | `[0,0,0]` |
| `hips_rot` | angles, whole body above the legs | `[0,0,0]` |
| `chest` | angles at the waist | `[0,0,0]` |
| `head` | angles at the neck | `[0,0,0]` |
| `right_hand`, `left_hand` | wrist position (IK) | arm hangs straight |
| `right_hand_rot`, `left_hand_rot` | wrist angles relative to the forearm | `[0,0,0]` |
| `right_hand_world_rot`, `left_hand_world_rot` | hand angles in character space; overrides `*_hand_rot` (retargeted clips write it from the mocap wrist) | not used |
| `right_foot`, `left_foot` | ankle position (IK) | planted at the rest spot, so lowering `hips` bends the knees |
| `right_foot_rot`, `left_foot_rot` | foot angles in character space | level |
| `right_elbow_pole`, `left_elbow_pole` | direction the elbow points, relative to the chest | `[0,0,-1]` (back) |
| `right_knee_pole`, `left_knee_pole` | direction the knee points, relative to the hips | `[0,0,1]` (forward) |
| `note` | free text, ignored | |

- A channel keyed first at a later time starts from its default at t=0. After its last key it holds.
- `ease` on a key shapes the segment that **leaves** it: `smooth` (default, flows through keys), `linear`, `in`, `out`, `inout`, `hold`.

## Top-level fields besides `keys`
- `"loop": true`: the clip is a loop (last frame = first). Clearance wraps round and the `loop_seam` check runs.
- `"layers"`: pose adjustments on top of the keys, without touching them. Each layer is
  `{"from": s, "to": s, "fade": s, "<channel>": [x, y, z], ...}` and adds its offsets between `from` and `to`,
  easing in and out over `fade` (default 0.1 s). Example, raise the right hand and lean back during a wind-up:
  `{"from": 0.2, "to": 0.6, "fade": 0.12, "right_hand": [0, 0.5, -0.2], "chest": [-8, 0, 0]}`.
  Angles add in degrees. A layer on a channel with no keys offsets its rest value.
- `"prop": {"kind": "sword", "hand": "right"}`: a placeholder weapon for the previews and the `weapon` check.
  Kinds: sword, katana, dagger, axe, hammer, spear, staff. `hand` is right, left or both. With both, the left
  hand is placed on the handle next to the right hand and its elbow points away from the weapon. R15 arms reach
  only 1.66 studs from the shoulder, so two-handed holds must sit near the middle of the chest.
  A mesh JSON of your own replaces the placeholder with `"prop": {"asset": "path/to/mesh.json", "hand": "right"}` (format: `src/prop.rs`). The weapon lies
  along the hand's forward axis (with the arm hanging, it points forward). It is not exported.

## Editing commands
- `anim edit <spec> --name n --cut a:b`: keep a stretch, starting at 0.
- `anim edit <spec> --name n --speed from:to:k,...`: play stretches k times as fast (k < 1 slows them down),
  eased at both ends. Times are clip seconds, after any `--cut`.
- `anim join a.json b.json ... --name n --blend 0.2`: clips in a row, crossfaded where they meet.
- `anim loop <take> --name n`: cut a seamless loop from a long take.
- Results are ordinary specs with one key per frame and layers baked in, so you can add new layers on top.

## Rules learned the hard way (2026-11-30)
1. **Re-key the elbow pole on every hand key.** A pole holds after its last key. On a relaxed arm, a held "out and down" pole rolled the arm 82° into the hip.
2. **The pole only acts once the elbow bends** (it fades in up to 30° of bend). For a straight arm, place the hand; the pole won't help.
3. **Extended means 1.3–1.6 studs from the shoulder.** A strike target only 1.0 from the shoulder folds the elbow to 130° and drives the forearm into the chest.
4. **Swing around the body, not through it.** Add an outside key (for example a hand at x = 1.8) between a wind-up behind and a strike in front.
5. **A hanging arm doesn't follow the chest twist away from the hips.** When `chest` yaws, key that hand out to x ≈ ±1.6 near full reach (about 1.5 from the shoulder).
6. **Near full reach, tiny target moves swing the elbow a lot.** End on the exact rest wrist `[±1.47, -0.73, 0]` or clearly inside reach, not 0.05 studs inside.
7. Use `probe` to see where joints really are before spending an attempt.

## Checks (what a failure means)
| Check | Fails when | Usual fix |
|---|---|---|
| `penetration` | a limb box goes more than 0.1 studs into a torso, head, leg or the other arm | move the target out or around, re-key the pole |
| `ground` | a foot, hand, torso, knee or elbow joint goes more than 0.05 under the ground | raise the hips or the target |
| `joint_limit` | an elbow or knee bends the wrong way or twists off its hinge; neck, waist, wrist or ankle past its range | smaller angles; the message names the channel |
| `pop` | a joint turns faster than 2000°/s, or snaps in one frame (3× faster than the frames around it) | spread the change over more frames; check for pole flips |
| `reach` | an IK target is farther than the limb can reach (more than 0.05 studs) | move it toward the pivot the message gives |
| `weapon` | a placeholder weapon piece goes more than 0.1 studs into a body part other than the hands holding it (and their forearms), or under the ground | turn the hand (`*_hand_rot` layer) or move the arm; a ground strike may be meant |
| `loop_seam` | a loop's first and last frames differ by more than 2 deg, or a joint changes speed by more than 400 deg/s at the restart | recut with `anim loop`, or a longer `--blend` |

Tolerances are proxies (the boxes are slightly bigger than the R15 meshes) and haven't been calibrated against approved clips yet. Feel is the user's call: after a pass, show the GIF and ask the 7 questions in README.md.
