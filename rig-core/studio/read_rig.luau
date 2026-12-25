-- Reads any rig (Motor6D, AnimationConstraint or Bone joints) and writes the "bones" list a recipe needs.
-- Select the rig's Model in Studio, paste this whole file into the Command Bar and press Enter. It opens a script
-- called RigBones holding the JSON: copy that into your recipe, or give it to your AI. The rig is not changed.
-- The rig must face its own forward (-Z of the root part) and be in its rest pose.
local model = game:GetService("Selection"):Get()[1]
assert(model and model:IsA("Model"), "Select the rig's Model first")

local joints, bones = {}, {} -- parent part -> joints leaving it; every Bone
local driven, hasJoint = {}, {}
for _, d in model:GetDescendants() do
	local a, b, c0, c1
	if d:IsA("Motor6D") then
		a, b, c0, c1 = d.Part0, d.Part1, d.C0, d.C1
	elseif d:IsA("AnimationConstraint") and d.Attachment0 and d.Attachment1 then
		a, b = d.Attachment0.Parent, d.Attachment1.Parent
		c0, c1 = d.Attachment0.CFrame, d.Attachment1.CFrame
	elseif d:IsA("Bone") then
		table.insert(bones, d)
		hasJoint[d:FindFirstAncestorWhichIsA("BasePart") or false] = true
	end
	if a and b then
		joints[a] = joints[a] or {}
		table.insert(joints[a], { part = b, c0 = c0, c1 = c1 })
		driven[b], hasJoint[a] = true, true
	end
end
-- The root is the part that drives others and that nothing drives.
local root = model.PrimaryPart
if not root or driven[root] or not hasJoint[root] then
	root = nil
	for part in hasJoint do
		if part and not driven[part] then
			assert(not root, "More than one root part. Set the model's PrimaryPart to the one that drives the rest")
			root = part
		end
	end
end
assert(root, "No Motor6D, AnimationConstraint or Bone found in this model")

local low = math.huge -- ground = lowest corner of the rig
for _, p in model:GetDescendants() do
	if p:IsA("BasePart") then
		local r, s = root.CFrame:ToObjectSpace(p.CFrame), p.Size / 2
		low = math.min(low, r.Y - math.abs(r.RightVector.Y) * s.X - math.abs(r.UpVector.Y) * s.Y - math.abs(r.LookVector.Y) * s.Z)
	end
end
-- The engine works with +Z forward and the ground at 0.
local toEngine = CFrame.new(0, -low, 0) * CFrame.Angles(0, math.pi, 0)

local rows, names, seenBones = {}, {}, 0
local function add(name, parent, at)
	assert(not names[name], `Two joints are called "{name}". Rename one: every joint needs its own name`)
	names[name] = true
	local x, y, z, a, b, c, d, e, f, g, h, i = at:GetComponents()
	table.insert(rows, { name, parent, { a, b, c, x, d, e, f, y, g, h, i, z } })
	return #rows
end
local walk
local function walkBones(holder, parent, at)
	for _, b in holder:GetChildren() do
		if b:IsA("Bone") then
			seenBones += 1
			local world = at * b.CFrame
			walkBones(b, add(b.Name, parent, world), world)
		end
	end
end
-- index: this part's row. at: where the part itself sits.
function walk(part, index, at)
	for _, j in joints[part] or {} do
		local frame = at * j.c0
		walk(j.part, add(j.part.Name, index, frame), frame * j.c1:Inverse())
	end
	walkBones(part, index, at)
end
walk(root, add(root.Name, 0, toEngine), toEngine)
if seenBones < #bones then
	warn(`{#bones - seenBones} bones are on a part that no joint connects to {root.Name}, so they were left out`)
end

local json = game:GetService("HttpService"):JSONEncode(rows)
local out = Instance.new("ModuleScript")
out.Name = "RigBones"
out.Source = json
out.Parent = game:GetService("ServerStorage")
print(`{#rows} joints from {model.Name} -> ServerStorage.RigBones. "{root.Name}" is the root: leave it still.`)
pcall(function() game:GetService("ScriptEditorService"):OpenScriptDocumentAsync(out) end)
