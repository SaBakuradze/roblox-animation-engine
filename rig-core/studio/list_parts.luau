-- Rigging, step 1: lists a model's parts so your AI can decide where the joints go.
-- Select the Model in Studio, paste this whole file into the Command Bar and press Enter. It opens a script called
-- RigParts: give that text to your AI together with RIGGING_PROMPT.md. It only adds a RigId attribute to each part.
local model = game:GetService("Selection"):Get()[1]
assert(model and model:IsA("Model"), "Select the Model first")

local parts, low, high = {}, Vector3.one * math.huge, Vector3.one * -math.huge
for _, p in model:GetDescendants() do
	assert(not (p:IsA("Motor6D") or p:IsA("Bone") or p:IsA("AnimationConstraint")), `{model.Name} already has joints ({p.Name}). Use read_rig.luau`)
	if p:IsA("BasePart") then
		local c, s = p.CFrame, p.Size / 2
		-- half size along the world axes, so a tilted part still shows how far it reaches
		local half = c.RightVector:Abs() * s.X + c.UpVector:Abs() * s.Y + c.LookVector:Abs() * s.Z
		low, high = low:Min(c.Position - half), high:Max(c.Position + half)
		table.insert(parts, { part = p, at = c.Position, half = half })
	end
end
assert(#parts > 1, "Rigging needs a model made of separate parts. This one has " .. #parts)

local ground = Vector3.new((low.X + high.X) / 2, low.Y, (low.Z + high.Z) / 2)
local function row(v)
	return string.format("[%.2f,%.2f,%.2f]", v.X, v.Y, v.Z)
end
local http, lines = game:GetService("HttpService"), {}
for id, p in parts do
	p.part:SetAttribute("RigId", id)
	local group = if p.part.Parent == model then "" else `, "in": {http:JSONEncode(p.part.Parent.Name)}`
	table.insert(lines, `\{"id": {id}, "name": {http:JSONEncode(p.part.Name)}{group}, "at": {row(p.at - ground)}, "size": {row(p.half * 2)}}`)
end
local out = Instance.new("ModuleScript")
out.Name = "RigParts"
out.Source = `\{"model": {http:JSONEncode(model.Name)}, "size": {row(high - low)}, "parts": [\n{table.concat(lines, ",\n")}\n]}`
out.Parent = game:GetService("ServerStorage")
print(`{#parts} parts from {model.Name} -> ServerStorage.RigParts`)
pcall(function() game:GetService("ScriptEditorService"):OpenScriptDocumentAsync(out) end)
