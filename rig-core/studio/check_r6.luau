-- Edit-mode validation. Supply XML and predictions from a trusted local bake.
local function check(xml, samplesJson)
    assert(game:GetService("RunService"):IsEdit(), "Edit mode only")
    local pred = game:GetService("HttpService"):JSONDecode(samplesJson)
    local instances = game:GetService("SerializationService"):DeserializeInstancesAsync(buffer.fromstring(xml))
    local seq = instances[1]
    local model, anim, track
    local ok, outcome = pcall(function()
        assert(#instances == 1 and seq:IsA("KeyframeSequence"), "expected one sequence")
        local keys = seq:GetKeyframes()
        assert(#keys * 2 - 1 == #pred.samples, "sample count")
        local markers = {}
        for _, key in keys do
            for _, marker in key:GetMarkers() do
                table.insert(markers, {key.Time, marker.Name, marker.Value})
            end
        end
        local desc = Instance.new("HumanoidDescription")
        model = game:GetService("Players"):CreateHumanoidModelFromDescriptionAsync(desc, Enum.HumanoidRigType.R6)
        desc:Destroy()
        model.Name = "Phase2_R6_LocalQA"
        model.Archivable = false
        local root = model.HumanoidRootPart
        root.Anchored = true
        model:PivotTo(CFrame.new(0, 12, 0))
        model.Parent = workspace.CurrentCamera
        local animator = model.Humanoid:FindFirstChildOfClass("Animator") or Instance.new("Animator", model.Humanoid)
        for _, other in animator:GetPlayingAnimationTracks() do other:Stop(0) end
        anim = Instance.new("Animation")
        anim.AnimationId = game:GetService("AnimationClipProvider"):RegisterAnimationClip(seq)
        track = animator:LoadAnimation(anim)
        local deadline = os.clock() + 5
        while track.Length == 0 and os.clock() < deadline do task.wait() end
        assert(math.abs(track.Length - pred.samples[#pred.samples].t) < 1e-5, "length mismatch")
        track:Play(0, 1, 0)
        local result = {name=seq.Name, looped=seq.Loop, priority=seq.Priority.Name, markers=markers,
            length=track.Length, keys=#keys, midpoints=#keys-1, maxPosition=0, maxDegrees=0}
        for _, frame in pred.samples do
            -- Stepping just inside the last key avoids a wrap or non-loop track stop.
            track.TimePosition = math.min(frame.t, track.Length - 1e-6)
            animator:StepAnimations(0)
            for i, name in pred.joints do
                local v = frame.world[i]
                local want = CFrame.new(v[1],v[2],v[3],v[5],v[6],v[7],v[4])
                local actual = root.CFrame:ToObjectSpace(model[name].CFrame)
                local err = want:ToObjectSpace(actual)
                -- atan2 preserves small errors that trace-only acos rounds down to zero.
                local x, y, z = err.XVector, err.YVector, err.ZVector
                local skew = Vector3.new(y.Z-z.Y, z.X-x.Z, x.Y-y.X)
                local angle = math.atan2(skew.Magnitude, x.X+y.Y+z.Z-1)
                local dist = err.Position.Magnitude
                if dist > result.maxPosition then
                    result.maxPosition = dist
                    result.worst = name .. " at " .. frame.t
                end
                result.maxDegrees = math.max(result.maxDegrees, math.abs(math.deg(angle)))
            end
        end
        result.passed = result.maxPosition <= 0.001 and result.maxDegrees <= 0.1
        return result
    end)
    if track then track:Stop(0) track:Destroy() end
    if anim then anim:Destroy() end
    if model then model:Destroy() end
    for _, obj in instances do obj:Destroy() end
    assert(ok, tostring(outcome))
    return outcome
end

return check
