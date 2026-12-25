-- Plays a staged clip on a fresh default R15 in Edit mode, samples every frame, and compares each part's position
-- (relative to the root) with the engine's prediction. Returns only the errors. Leaves nothing behind.
-- Usage: python studio/stage.py reports/<name>, then run this with NAME replaced, via execute_luau (Edit).
local NAME = "%NAME%"
local HS = game:GetService("HttpService")
local pred = HS:JSONDecode(game:GetObjects("rbxasset://anim_engine/" .. NAME .. "_poses.rbxmx")[1].Value)
local seq = game:GetObjects("rbxasset://anim_engine/" .. NAME .. ".rbxmx")[1]
local id = game:GetService("AnimationClipProvider"):RegisterAnimationClip(seq)
local m = game:GetService("Players"):CreateHumanoidModelFromDescription(Instance.new("HumanoidDescription"), Enum.HumanoidRigType.R15)
m.Name = "_AnimEngineSample"; m.HumanoidRootPart.Anchored = true
m:PivotTo(CFrame.new(0, 50, 0)); m.Parent = workspace
local animator = m.Humanoid:FindFirstChildOfClass("Animator") or Instance.new("Animator", m.Humanoid)
local a = Instance.new("Animation"); a.AnimationId = id
local track = animator:LoadAnimation(a)
local w = 0
while track.Length == 0 and w < 5 do w += task.wait(0.1) end
track:Play(0); track:AdjustSpeed(0)
local root = m.HumanoidRootPart
local worst, worstAt, perPart = 0, "", {}
for _, f in pred.frames do
	track.TimePosition = math.min(f.t, track.Length - 1e-4)
	animator:StepAnimations(0)
	for k, p in pred.parts do
		local v = root.CFrame:PointToObjectSpace(m[p].Position)
		local e = (v - Vector3.new(f.pos[k][1], f.pos[k][2], f.pos[k][3])).Magnitude
		perPart[p] = math.max(perPart[p] or 0, e)
		if e > worst then worst, worstAt = e, ("%s at t=%.3f"):format(p, f.t) end
	end
end
m:Destroy()
local rows = {}
for _, p in pred.parts do table.insert(rows, ("%s %.4f"):format(p, perPart[p])) end
return ("clip length %.3f s, %d frames compared\nworst %.4f studs (%s)\n"):format(track.Length, #pred.frames, worst, worstAt)
	.. table.concat(rows, "\n")
