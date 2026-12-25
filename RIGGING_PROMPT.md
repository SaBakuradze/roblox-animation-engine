# Rigging prompt

Give your AI this whole block, the text of `RigParts` (made by [list_parts.luau](rig-core/studio/list_parts.luau)) and
one or two screenshots of the model.

```text
You decide where the joints of a 3D model go, so it can be animated. PARTS lists every part of the model: id, name,
the folder it is "in", "at" (its centre) and "size" (its box), in studs along X, Y (up) and Z, measured from the middle
of the model at ground level. Treat names as hints and positions as fact. Work out what the model is and which way it
faces before anything else. If you cannot tell which way it faces, ask.

Return one raw JSON object, no comments or markdown:
{"facing": [0,0,-1], "joints": [
  {"name": "Body", "parts": [1,2,9]},
  {"name": "Head", "parent": "Body", "parts": [3,4,5]},
  {"name": "Jaw", "parent": "Head", "parts": [6], "at": [0,3.1,-1.4]}
]}

- "facing" is the direction the front points: [0,0,-1], [0,0,1], [1,0,0] or [-1,0,0].
- Exactly one joint has no parent: the body (torso, pelvis or thorax). Everything else hangs off it.
- Every part id belongs to exactly one joint. Eyes, armour, spikes and trim go with the piece they are stuck to.
- Add a joint only where the model should bend. Use short unique names, with _L and _R for the model's own left and
  right as seen from inside it, not from the camera.
- A leg is three joints: upper, lower, foot, each the parent of the next. An arm is the same: upper, lower, hand. Tails,
  necks and tentacles are a chain of joints from the base to the tip. Wings start at the shoulder.
- "at" is the point the joint turns around: the hip, knee, ankle, jaw hinge, tail link. Leave it out and it goes in the
  middle of where the joint's parts meet its parent's parts, which is right when they touch or overlap only there.
  Give it yourself for big overlaps and long tilted parts. Mirror left and right exactly.
- A joint may have no parts, for example a foot when the leg ends in one piece: put it at the sole. It then needs "at".
- Knees and elbows need a slight bend at rest, or the leg solver has to be told which way they bend.
```

If `build_rig.luau` lists problems, paste them back to the AI.

## Blender models

Use [rig_model.py](rig-core/blender/rig_model.py) instead. Give your AI the text at the top of that file, the output of
its `list` command and a picture of the model, and ask for `rig.json`. The advice above about where joints go still
applies, but the file format is the one described in `rig_model.py`.
