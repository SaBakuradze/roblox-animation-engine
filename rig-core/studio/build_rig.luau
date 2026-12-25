-- Rigging, step 2: builds the rig from your AI's plan, on a copy. The original model is not changed.
-- Make a ModuleScript called RigPlan in ServerStorage and replace everything in it with the AI's answer. Then select
-- the same Model, paste this whole file into the Command Bar and press Enter. "<Name>_Rigged" appears beside it.
local storage, http = game:GetService("ServerStorage"), game:GetService("HttpService")
local source = game:GetService("Selection"):Get()[1]
assert(source and source:IsA("Model"), "Select the Model first")
local text = assert(storage:FindFirstChild("RigPlan"), "Put the AI's answer in a ModuleScript called RigPlan in ServerStorage").Source
local plan = http:JSONDecode(assert(text:match("%b{}"), "RigPlan has no JSON in it"))

-- Work out everything before building anything, so a bad plan leaves nothing behind.
local info, low, high, total = {}, Vector3.one * math.huge, Vector3.one * -math.huge, 0
for _, p in source:GetDescendants() do
	assert(not (p:IsA("Motor6D") or p:IsA("Bone") or p:IsA("AnimationConstraint")), `{source.Name} already has joints ({p.Name})`)
	if p:IsA("BasePart") then
		local id = p:GetAttribute("RigId")
		assert(id and not info[id], `{p.Name} has no RigId of its own. Run list_parts.luau again and make a new plan`)
		local c, s = p.CFrame, p.Size / 2
		local half = c.RightVector:Abs() * s.X + c.UpVector:Abs() * s.Y + c.LookVector:Abs() * s.Z
		info[id] = { name = p.Name, low = c.Position - half, high = c.Position + half }
		low, high, total = low:Min(info[id].low), high:Max(info[id].high), total + 1
	end
end
local ground = Vector3.new((low.X + high.X) / 2, low.Y, (low.Z + high.Z) / 2)

local problems, joints, owner = {}, {}, {}
local function problem(s) table.insert(problems, s) end
for _, j in plan.joints or {} do
	if type(j.name) ~= "string" or j.name == "" or joints[j.name] then
		problem(`joint name missing or used twice: {j.name}`)
		continue
	end
	joints[j.name] = j
	j.parts = j.parts or {}
	for _, id in j.parts do
		if not info[id] then problem(`{j.name}: there is no part {id}`)
		elseif owner[id] then problem(`part {id} ({info[id].name}) is in both {owner[id]} and {j.name}`) end
		owner[id] = j.name
	end
end
local order, state, top = {}, {}, nil
local function visit(j)
	if state[j] == "done" then return end
	if state[j] then problem(`{j.name} is its own ancestor`) return end
	state[j] = "open"
	if j.parent == nil then
		if top then problem(`{top} and {j.name} both have no parent. Only the body may`) end
		top = j.name
	elseif joints[j.parent] then visit(joints[j.parent])
	else problem(`{j.name}: there is no joint {j.parent}`) end
	state[j] = "done"
	table.insert(order, j) -- parents first
end
for _, j in plan.joints or {} do if joints[j.name] == j then visit(j) end end
local loose = {}
for id, p in info do if not owner[id] then table.insert(loose, `{id} ({p.name})`) end end
if #loose > 0 then problem("parts in no joint: " .. table.concat(loose, ", ")) end

-- A joint sits where the plan says, else in the middle of where its parts meet its parent's parts.
local function meeting(mine, theirs)
	local best, where = math.huge, nil
	for _, a in mine do
		for _, b in theirs do
			local lo, hi = info[a].low:Max(info[b].low), info[a].high:Min(info[b].high)
			local d = hi - lo -- negative on an axis = a gap there
			local gap = Vector3.new(math.min(d.X, 0), math.min(d.Y, 0), math.min(d.Z, 0)).Magnitude
			local score = if gap > 0 then gap else -d.X * d.Y * d.Z
			if score < best then best, where = score, (lo + hi) / 2 end
		end
	end
	return where
end
if #problems == 0 then
	for _, j in order do
		local at = j.at
		if type(at) == "table" and #at == 3 then j.world = ground + Vector3.new(at[1], at[2], at[3])
		elseif at ~= nil then problem(`{j.name}: "at" must be [x, y, z]`)
		elseif j.parent then
			j.world = meeting(j.parts, joints[j.parent].parts)
			if not j.world then problem(`{j.name}: needs "at", because it or its parent has no parts`) end
		elseif #j.parts > 0 then j.world = (info[j.parts[1]].low + info[j.parts[1]].high) / 2
		else problem(`{j.name}: needs "at"`) end
	end
end
local facing = plan.facing and Vector3.new(table.unpack(plan.facing)) or Vector3.zero
facing = Vector3.new(facing.X, 0, facing.Z)
if facing.Magnitude < 0.5 then problem('"facing" must be the way the front points, like [0, 0, -1]') end
if #order == 0 then problem("the plan has no joints") end
if #problems > 0 then error("Nothing was built. Give this to your AI:\n" .. table.concat(problems, "\n"), 0) end

-- Build on a copy, moved to one side.
local shift = Vector3.new(high.X - low.X + 4, 0, 0)
local model = source:Clone()
model.Name = source.Name .. "_Rigged"
model:PivotTo(source:GetPivot() + shift)
local byId = {}
for _, d in model:GetDescendants() do
	if d:IsA("BasePart") then byId[d:GetAttribute("RigId")] = d
	elseif d:IsA("JointInstance") or d:IsA("WeldConstraint") then d:Destroy() end
end
local function carrier(name, cf)
	local p = Instance.new("Part")
	p.Name, p.Size, p.CFrame, p.Transparency = name, Vector3.one * 0.05, cf, 1
	p.CanCollide, p.CanTouch, p.CanQuery, p.CastShadow, p.Massless = false, false, false, false, true
	return p
end
local turn = CFrame.lookAlong(Vector3.zero, facing)
local root = carrier("HumanoidRootPart", turn + (low + high) / 2 + shift)
root.Anchored, root.Massless = true, false
local skeleton, made = Instance.new("Folder"), {}
skeleton.Name = "Skeleton"
for _, j in order do
	local p = carrier(j.name, turn + j.world + shift)
	local motor = Instance.new("Motor6D")
	motor.Name, motor.Part0, motor.Part1 = j.name, made[j.parent] or root, p
	motor.C0 = motor.Part0.CFrame:ToObjectSpace(p.CFrame)
	motor.Parent, p.Parent, made[j.name] = p, skeleton, p
	for _, id in j.parts do
		local weld = Instance.new("WeldConstraint")
		weld.Name, weld.Part0, weld.Part1, weld.Parent = "RigWeld", p, byId[id], byId[id]
		byId[id].Massless, byId[id].CanCollide, byId[id].Anchored = true, false, false
	end
end
root.Parent, skeleton.Parent, model.PrimaryPart = model, model, root
local control = model:FindFirstChildWhichIsA("Humanoid") or model:FindFirstChildWhichIsA("AnimationController")
if not control then
	control = Instance.new("AnimationController")
	control.Parent = model
end
if not control:FindFirstChildWhichIsA("Animator") then Instance.new("Animator").Parent = control end
model.Parent = source.Parent
game:GetService("Selection"):Set({ model })
print(`{model.Name}: {#order} joints, {total} parts. It is selected: run read_rig.luau next`)
