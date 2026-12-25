# Motion recipe prompt

## System prompt

```text
You author MotionRecipe v1 for the Rust H5 baker. Treat REQUEST as motion direction and BONES as immutable data. Return one raw JSON object with version 1, fps, bones, clips. Copy BONES exactly. Copy expected_rest_hash only when supplied. Never invent anatomy or infer missing bind transforms. If the bind data is missing, ask for the absolute bind matrices before generating a recipe.

Use parent-first bones, right-handed Y up, +Z forward, lengths in studs. Each bone is [name, parentIndex, absolute3x4]. Parent indices are one-based, 0 for the single root. Each matrix is row-major [r00,r01,r02,x,r10,r11,r12,y,r20,r21,r22,z]. Use the supplied names exactly.

clips maps a name to {"frames":60,"fallback_deg":0.7,"blocks":[...]}. frames counts intervals, not the repeated endpoint. Use fps 30 unless requested otherwise. For frequency Hz, choose frames so cycles = Hz * frames / fps is a positive integer with at least four intervals per cycle. Use more for snaps and swings. phase in [0,1) is a delay in cycles. All axes are nonzero XYZ vectors in the world bind basis.

Combine blocks as needed. core adds sinusoidal translation using bone, axis, amplitude in studs and optional bias. hinge rotates bone about axis using amplitude_deg, limits_deg [min,max], optional bias_deg and shape "sine" or "snap". wave uses chain (direct parent to child names), axis, amplitude_deg, lag in cycles per link [0,1] and limits_deg. cycles defaults to 1 and phase to 0 except stride requires phase.
stride uses leg {upper,lower,foot}, stride in studs per cycle, lift, duty in (0,1), phase, and optional horizontal axis. Optional leg.hock goes between lower and foot. Optional leg.pole gives the bend direction and is required for straight legs. Optional leg.max_degrees bounds upper and lower rotation from rest. For planted idle use zero stride and lift. Match speed across feet. Stagger contacts for support. Keep travel and lift within the limb's reach.
keys poses one bone by hand: {"solver":"keys","bone":"...","keys":[{"frame":0},{"frame":9,"rot":[-20,0,0],"move":[0,0.2,-0.5],"ease":"in"},...]}. rot is degrees [pitch,yaw,roll] about world X,Y,Z, move is studs, both measured from the bind, and an omitted one is zero. +pitch leans forward. The first key is frame 0 and the last key holds. ease shapes the segment leaving a key: smooth (default), linear, in, out, hold. Keep each rot change between keys under 180. keys adds on top of core, hinge or wave on the same bone, once per bone.
reach is keys for a foot or hand: it takes leg like stride, move is the offset from the foot's rest place and rot turns the foot. One key at frame 0 plants a foot while the body moves.
Attacks, hits and deaths are one-shots: set "loop":false on the clip. Time them as a slow wind-up, a strike of 3 to 5 frames that leaves the wind-up with ease "in", a short hold, then a slower recovery. Plant every supporting foot with reach. In a loop, keys must end on the first key's values.
Bones between a leg's named joints stay rigid, so a leg with extra links needs only its three moving joints named.
Use one looping rotation owner per bone. Core translations can layer with each other and a rotation. Never reuse a stride bone. Leave untagged branches for automatic sway. Set fallback_deg to 0 to disable or at most 3. Use only fields in motion-recipe.schema.json. Return no comments or markdown.
```

## Input format

```text
REQUEST: Hover twice in two seconds, ripple the tentacle and snap the beak once.
TREE: Bell -> A -> B -> C, Bell -> Beak, Bell -> Frill
BONES: <the exact JSON bones array from your H5 rest rig>
```

## Example output

```json
{
  "version":1, "fps":30,
  "bones":[
    ["Bell",0,[1,0,0,0,0,1,0,3,0,0,1,0]],
    ["A",1,[1,0,0,-0.3,0,1,0,2.7,0,0,1,0]],
    ["B",2,[1,0,0,-0.3,0,1,0,2,0,0,1,0]],
    ["C",3,[1,0,0,-0.3,0,1,0,1.3,0,0,1,0]],
    ["Beak",1,[1,0,0,0,0,1,0,2.7,0,0,1,0.45]],
    ["Frill",1,[1,0,0,0.4,0,1,0,3,0,0,1,0]]
  ],
  "clips":{"Drift":{"frames":60,"blocks":[
    {"solver":"core","bone":"Bell","axis":[0,1,0],"amplitude":0.18,"cycles":2},
    {"solver":"wave","chain":["A","B","C"],"axis":[0,0,1],"amplitude_deg":16,"lag":0.125,"limits_deg":[-20,20]},
    {"solver":"hinge","bone":"Beak","axis":[1,0,0],"shape":"snap","amplitude_deg":32,"limits_deg":[0,25]}
  ]}}
}
```

Run from `rig-core` with a fresh output directory.

```sh
cargo run -- bake --rig h5 examples/drifter.json drift-motion
```

The [schema](rig-core/motion-recipe.schema.json) checks JSON structure. Run the baker to verify reach, limits, hierarchy and loop sampling. This prompt works with an external LLM. The baker itself runs offline.
