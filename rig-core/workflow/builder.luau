-- BossAnimTest: temporary rigging and test helper. Not game code. Removed when the work is finished.
local Http=game:GetService("HttpService")
local KSP=game:GetService("KeyframeSequenceProvider")
local B={}
local function clean(n) return (n:gsub(" • Amber core$",""):gsub(" • Vent glow$","")) end
function B.install(model,url,origin)
	local pack=game:GetObjects(url)[1]
	local rig=Http:JSONDecode(pack.Rig.Value)
	for _,n in {"Skeleton","HumanoidRootPart","AnimationController","Clips"} do local o=model:FindFirstChild(n) if o then o:Destroy() end end
	local owner,want={}, {}
	for _,m in rig.meshes do owner[m[1]]=m[2] want[m[1]]=m end
	local meshes,off,count,bad={},0,0,{}
	for _,d in model:GetDescendants() do
		if d:IsA("MeshPart") then
			local n=clean(d.Name)
			if not owner[n] then bad[#bad+1]=d.Name continue end
			meshes[d]=owner[n]
			if n==d.Name then
				local c,s=want[n][3],want[n][4]
				local e=(origin:PointToWorldSpace(Vector3.new(c[1],c[2],c[3]))-d.Position).Magnitude
				if e>.12 then bad[#bad+1]=("%s off %.3f"):format(d.Name,e) end
				off=math.max(off,e) count+=1
			end
		end
	end
	if #bad>0 then return "REFUSED: "..table.concat(bad,", ") end
	local function part(name,cf,anchored)
		local p=Instance.new("Part")
		p.Name=name p.Size=Vector3.one*.2 p.Transparency=1 p.CFrame=cf p.Anchored=anchored
		p.CanCollide=false p.CanTouch=false p.CanQuery=false p.CastShadow=false p.Massless=not anchored
		return p
	end
	local hrp=part("HumanoidRootPart",origin,true)
	local folder=Instance.new("Folder") folder.Name="Skeleton"
	local parts={}
	for i,j in rig.joints do
		local at=origin*CFrame.new(j[3][1],j[3][2],j[3][3])
		local p=part(j[1],at,false)
		local up=if j[2]==0 then hrp else parts[j[2]]
		local m=Instance.new("Motor6D")
		m.Name=j[1] m.Part0=up m.Part1=p m.C0=up.CFrame:ToObjectSpace(at) m.Parent=p
		p.Parent=folder parts[i]=p parts[j[1]]=p
	end
	for d,n in meshes do
		for _,w in d:GetChildren() do if w:IsA("WeldConstraint") then w:Destroy() end end
		local w=Instance.new("WeldConstraint") w.Name="RigWeld" w.Part0=parts[n] w.Part1=d w.Parent=d
		d.Massless=true d.CanCollide=false d.Anchored=false
	end
	hrp.Parent=model folder.Parent=model model.PrimaryPart=hrp
	local ctl=Instance.new("AnimationController") Instance.new("Animator").Parent=ctl ctl.Parent=model
	local clips=Instance.new("Folder") clips.Name="Clips"
	for _,s in pack:GetChildren() do if s:IsA("KeyframeSequence") then s.Parent=clips end end
	clips.Parent=model
	pack:Destroy()
	return ("installed: %d joints, %d parts checked, worst placement %.4f studs, %d clips"):format(#rig.joints,count,off,#clips:GetChildren())
end
-- Swap only the motion. The rig stays as it is.
function B.clips(model,url)
	local pack=game:GetObjects(url)[1]
	model.Clips:ClearAllChildren()
	for _,s in pack:GetChildren() do if s:IsA("KeyframeSequence") then s.Parent=model.Clips end end
	pack:Destroy()
	return #model.Clips:GetChildren().." clips"
end
function B.tracks(model)
	local a=model:FindFirstChildWhichIsA("AnimationController"):FindFirstChildOfClass("Animator") local t={}
	for _,s in model.Clips:GetChildren() do
		local an=Instance.new("Animation") an.AnimationId=KSP:RegisterKeyframeSequence(s) an.Name=s.Name
		t[s.Name]=a:LoadAnimation(an) t[s.Name].Looped=s.Loop
	end
	local w=0 for _,k in t do while k.Length==0 and w<10 do w+=task.wait(.05) end end
	return t,a
end
-- What the sequence says every joint should do at time t, from the rest offsets. Independent of the Animator.
function B.expect(model,seq,t,cache)
	if not cache.keys then
		cache.keys=seq:GetKeyframes() table.sort(cache.keys,function(a,b) return a.Time<b.Time end) cache.rows={}
		for i,k in cache.keys do local r={} for _,p in k:GetDescendants() do if p:IsA("Pose") then r[p.Name]=p.CFrame end end cache.rows[i]=r end
		cache.order={} for _,p in model.Skeleton:GetChildren() do cache.order[#cache.order+1]=p end
	end
	local i=1 while i<#cache.keys-1 and cache.keys[i+1].Time<=t do i+=1 end
	local a,b=cache.keys[i],cache.keys[i+1] local u=math.clamp((t-a.Time)/(b.Time-a.Time),0,1)
	local out={HumanoidRootPart=CFrame.identity}
	local function solve(p)
		if out[p.Name] then return out[p.Name] end
		local m=p:FindFirstChildOfClass("Motor6D")
		out[p.Name]=solve(m.Part0)*m.C0*cache.rows[i][p.Name]:Lerp(cache.rows[i+1][p.Name],u)
		return out[p.Name]
	end
	for _,p in cache.order do solve(p) end
	return out
end
function B.compare(model,seq,t,cache)
	local e,worst=B.expect(model,seq,t,cache),0 local who=""
	for _,p in model.Skeleton:GetChildren() do
		local d=(model.HumanoidRootPart.CFrame:ToObjectSpace(p.CFrame).Position-e[p.Name].Position).Magnitude
		if d>worst then worst,who=d,p.Name end
	end
	return worst,who
end
function B.editCheck(model)
	local tr,an=B.tracks(model) local o={}
	for n,t in tr do
		local c,worst,who={},0,"" local seq=model.Clips[n]
		local len=#seq:GetKeyframes()-1
		t:Play(0,1,1) t:AdjustSpeed(0)
		for f=0,len*2-1 do -- keys and half-frames
			local at=math.min(f/60,len/30-1e-4)
			t.TimePosition=at an:StepAnimations(0)
			local e,w=B.compare(model,seq,at,c) if e>worst then worst,who=e,w.." f"..f/2 end
		end
		t:Stop(0) an:StepAnimations(0) t:Destroy()
		o[#o+1]=("%s %d frames, worst joint error %.4f studs %s"):format(n,len,worst,who)
	end
	for _,m in model.Skeleton:GetDescendants() do if m:IsA("Motor6D") then m.Transform=CFrame.identity end end
	return table.concat(o,"\n")
end
-- Play mode, client side: plays every clip, checks each rendered frame against the sequence.
function B.playCheck(model,secs)
	local Run=game:GetService("RunService")
	local tr=B.tracks(model) local o={}
	for n,t in tr do
		local seq,c,worst,who,n0,loops=model.Clips[n],{},0,"",0,0
		local con=t.DidLoop:Connect(function() loops+=1 end)
		t:Play(0) local jump,prev,last=0,{},0
		local stop=os.clock()+(if seq.Loop then t.Length*(secs or 2.2) else t.Length-.05)
		while os.clock()<stop do
			Run.PreRender:Wait() n0+=1
			if t.TimePosition>0 then local e,w=B.compare(model,seq,t.TimePosition,c) if e>worst then worst,who=e,w end end -- at 0 the Animator has not posed the rig yet
			-- biggest move in one rendered frame, only across the loop wrap
			local wrap=t.TimePosition<last last=t.TimePosition
			for _,p in model.Skeleton:GetChildren() do
				local q=p.Position if prev[p] and wrap then jump=math.max(jump,(q-prev[p]).Magnitude) end prev[p]=q
			end
		end
		con:Disconnect() t:Stop(0)
		o[#o+1]=("%s frames %d worst %.4f %s loops %d wrap move %.3f"):format(n,n0,worst,who,loops,jump)
	end
	return table.concat(o,"\n")
end
-- Film: list of {clip, seconds, yaw, pitch, dist, height}. One reused label, one camera binding.
function B.film(model,shots,fov,drop)
	local Run=game:GetService("RunService") local cam=workspace.CurrentCamera
	local tr=B.tracks(model) local root=drop or model.HumanoidRootPart.CFrame
	local hidden={} for _,d in workspace:GetDescendants() do if d:IsA("BasePart") and not d:IsDescendantOf(model) and (d:FindFirstAncestorOfClass("Model") and d:FindFirstAncestorOfClass("Model")~=workspace) and d.LocalTransparencyModifier==0 then hidden[d]=true d.LocalTransparencyModifier=1 end end
	local g=Instance.new("ScreenGui") g.ResetOnSpawn=false g.Parent=game.Players.LocalPlayer.PlayerGui
	local l=Instance.new("TextLabel") l.Size=UDim2.new(1,0,0,40) l.BackgroundTransparency=1 l.TextColor3=Color3.new(1,1,1) l.TextStrokeTransparency=.4 l.TextSize=26 l.Font=Enum.Font.GothamBold l.Parent=g
	local cf Run:BindToRenderStep("BossFilm",Enum.RenderPriority.Last.Value,function() if cf then cam.FieldOfView=fov or 40 cam.CFrame=cf cam.Focus=root end end)
	local now
	for _,s in shots do
		local a,p=math.rad(s[3]),math.rad(s[4]) local at=root.Position+Vector3.new(0,s[6],0)
		cf=CFrame.lookAt(at+Vector3.new(math.sin(a)*math.cos(p),math.sin(p),math.cos(a)*math.cos(p))*s[5],at)
		l.Text=s[1] if now~=s[1] or not tr[s[1]].Looped then if now then tr[now]:Stop(0) end now=s[1] tr[now]:Play(0) end
		local hold=os.clock()+s[2]
		while os.clock()<hold do Run.PreRender:Wait() if not tr[now].Looped and tr[now].TimePosition>tr[now].Length-.04 then tr[now].TimePosition=tr[now].Length-.03 tr[now]:AdjustSpeed(0) end end
		tr[now]:AdjustSpeed(1)
	end
	tr[now]:Stop(0) g:Destroy() Run:UnbindFromRenderStep("BossFilm") cam.FieldOfView=70
	for d in hidden do d.LocalTransparencyModifier=0 end
	return "filmed"
end
-- Skinned boss: the bones already exist. Turn axis-aligned poses into each bone's own rest basis.
local function boneMap(model) local t={} for _,b in model:GetDescendants() do if b:IsA("Bone") then t[b.Name]=b end end return t end
function B.installBones(model,url,origin)
	local pack=game:GetObjects(url)[1] local rig=Http:JSONDecode(pack.Rig.Value) local bones,worst=boneMap(model),0
	for _,b in bones do b.Transform=CFrame.identity end
	local Q={}
	for _,j in rig.joints do
		local b=bones[j[1]] if not b then return "REFUSED: no bone "..j[1] end
		worst=math.max(worst,(origin:PointToObjectSpace(b.WorldPosition)-Vector3.new(j[3][1],j[3][2],j[3][3])).Magnitude)
		Q[j[1]]=origin:ToObjectSpace(b.WorldCFrame).Rotation
	end
	if worst>.02 then return "REFUSED: bones off by "..worst end
	local old=model:FindFirstChild("Clips") if old then old:Destroy() end
	local clips=Instance.new("Folder") clips.Name="Clips" local n=0
	for _,s in pack:GetChildren() do if s:IsA("KeyframeSequence") then
		for _,p in s:GetDescendants() do if p:IsA("Pose") and Q[p.Name] then local q=Q[p.Name] p.CFrame=q:Inverse()*p.CFrame*q n+=1 end end
		s.Parent=clips task.wait()
	end end
	clips.Parent=model pack:Destroy()
	return ("installed on %d bones, worst joint placement %.4f studs, %d clips, %d poses"):format(#rig.joints,worst,#clips:GetChildren(),n)
end
-- Compares the animated bones with the untouched packet (joint positions and rotations), not with the converted clips.
function B.boneRows(url)
	local pack=game:GetObjects(url)[1] local rig=Http:JSONDecode(pack.Rig.Value) local out={}
	for _,s in pack:GetChildren() do if s:IsA("KeyframeSequence") then
		local ks=s:GetKeyframes() table.sort(ks,function(a,b) return a.Time<b.Time end) local rows={}
		for i,k in ks do local loc={} for _,p in k:GetDescendants() do if p:IsA("Pose") then loc[p.Name]=p.CFrame end end
			rows[i]=loc end
		out[s.Name]=rows task.wait()
	end end
	return out,rig
end
function B.boneCheck(model,url,origin,play)
	local rows,rig=B.boneRows(url) local bones=boneMap(model) local o={} local Run=game:GetService("RunService")
	local Q={} if not play then for _,b in bones do b.Transform=CFrame.identity end end
	for n,b in bones do local r=b.CFrame local u=b.Parent while u:IsA("Bone") do r=u.CFrame*r u=u.Parent end Q[n]=origin:ToObjectSpace(u.CFrame*r).Rotation end
	local tr,an=B.tracks(model)
	for n,t in tr do
		local R,wp,wr,who,loops,frames=rows[n],0,0,"",0,0
		local function look(at)
			local i=math.clamp(math.floor(at*30+1e-4)+1,1,#R-1) local u=math.clamp(at*30-(i-1),0,1)
			local w={}
			for _,j in rig.joints do
				local up=rig.joints[j[2]] local rel=Vector3.new(table.unpack(j[3])) if up then rel-=Vector3.new(table.unpack(up[3])) end
				local e=(if up then w[up[1]] else CFrame.identity)*CFrame.new(rel)*R[i][j[1]]:Lerp(R[i+1][j[1]],u) w[j[1]]=e local g=origin:ToObjectSpace(bones[j[1]].TransformedWorldCFrame)
				local d=(g.Position-e.Position).Magnitude if d>wp then wp,who=d,j[1].." t"..("%.2f"):format(at) end
				local _,a=((e.Rotation*Q[j[1]]):Inverse()*g.Rotation):ToAxisAngle() wr=math.max(wr,math.deg(math.abs(a))) end
		end
		if play then
			local con=t.DidLoop:Connect(function() loops+=1 end) t:Play(0) local stop=os.clock()+(if t.Looped then t.Length*2.2 else t.Length-.05)
			while os.clock()<stop do Run.PreRender:Wait() frames+=1 if t.TimePosition>0 then look(t.TimePosition) end end con:Disconnect() t:Stop(0)
		else
			t:Play(0,1,1) t:AdjustSpeed(0) for f=0,#R-1 do local at=math.min(f/30,t.Length-1e-4) t.TimePosition=at an:StepAnimations(0) look(at) frames+=1 end t:Stop(0) an:StepAnimations(0) t:Destroy()
		end
		o[#o+1]=("%s %d frames, worst joint %.4f studs %s, rotation %.2f deg, loops %d"):format(n,frames,wp,who,wr,loops)
	end
	if not play then for _,b in bones do b.Transform=CFrame.identity end end
	return table.concat(o,"\n")
end
-- Mixed model: hard parts ride Motor6D carriers, the soft ones (isSoft(name)) are replaced by one skinned mesh ("SoftSkin", bones
-- "b_<joint>") welded to the root. The originals go to store. Used so far on one winged boss.
function B.installMixed(model,url,origin,skin,store,isSoft)
	local moved,sample=0,nil
	for _,p in model:GetDescendants() do if p:IsA("MeshPart") and isSoft(p.Name) then sample=p p.Parent=store moved+=1 end end
	local r=B.install(model,url,origin) if r:sub(1,3)=="REF" then return r end
	local hrp=model.HumanoidRootPart
	skin.Name="SoftSkin" skin.TextureID=sample.TextureID skin.Material=sample.Material skin.Color=sample.Color skin.DoubleSided=sample.DoubleSided skin.CastShadow=sample.CastShadow
	skin.CanCollide=false skin.CanTouch=false skin.CanQuery=false skin.Massless=true skin.Anchored=false skin.PivotOffset=CFrame.identity
	skin.CFrame=origin*CFrame.Angles(0,math.pi,0)*skin.CFrame.Rotation:Inverse()*skin.CFrame
	skin.Parent=model local w=Instance.new("WeldConstraint") w.Name="RigWeld" w.Part0=hrp w.Part1=skin w.Parent=skin
	local bones,worst=boneMap(skin),0
	for n,b in bones do worst=math.max(worst,(b.WorldPosition-model.Skeleton[n:sub(3)].Position).Magnitude) end
	return r..("\nskin: %d parts replaced, %d bones, worst joint offset %.4f\n"):format(moved,#skin:GetDescendants(),worst)..B.skinClips(model,origin)
end
function B.skinClips(model,origin)
	local bones=boneMap(model.SoftSkin) local Q={} for _,b in bones do b.Transform=CFrame.identity end
	for n,b in bones do Q[n]=origin:ToObjectSpace(b.WorldCFrame).Rotation end local made=0
	for _,s in model.Clips:GetChildren() do
		for _,k in s:GetKeyframes() do
			local old=k:FindFirstChild("SoftSkin") if old then old:Destroy() end
			local root=Instance.new("Pose") root.Name="SoftSkin" root.Weight=1
			local function copy(from,to) for _,p in from:GetSubPoses() do local n="b_"..p.Name if bones[n] then
				local c=Instance.new("Pose") c.Name=n c.EasingStyle=p.EasingStyle c.EasingDirection=p.EasingDirection c.Weight=1 c.CFrame=Q[n]:Inverse()*p.CFrame*Q[n] copy(p,c) c.Parent=to made+=1 end end end
			copy(k.HumanoidRootPart,root) root.Parent=k
		end
		task.wait()
	end
	return made.." bone poses"
end
function B.skinGap(model) -- how far each bone is from the carrier it shadows, now
	local worst,who=0,"" for n,b in boneMap(model.SoftSkin) do local c=model.Skeleton[n:sub(3)] local d=(b.TransformedWorldCFrame.Position-c.Position).Magnitude if d>worst then worst,who=d,n end end return worst,who
end
return B
