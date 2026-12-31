local step = ...
local spec, class = launch.main.modes.BUILD.spec, common.classes.PassiveSpec
if step.on ~= nil then __bridge.fixed_routes({ on = step.on }) end
if step.reverse then
	local list = {}
	for id, node in pairs(spec.allocNodes) do list[#list + 1] = { id, node } end
	for id in pairs(spec.allocNodes) do spec.allocNodes[id] = nil end
	for i = #list, 1, -1 do spec.allocNodes[list[i][1]] = list[i][2] end
	spec:BuildAllDependsAndPaths()
end
local taken, routes, sets = {}, {}, {}
for id, node in pairs(spec.allocNodes) do taken[#taken + 1] = { id, node.allocMode or 0 } end
local function ids(path)
	local list = {}
	for i, node in ipairs(path) do list[i] = node.id end
	return list
end
for id, node in pairs(spec.nodes) do
	if node.path and not node.alloc then
		local leapt = #node.intuitiveLeapLikesAffecting > 0
		routes[#routes + 1] = { id, node.pathDist, leapt, ids(node.path) }
		if class.GetEffectiveAllocationPath and not leapt and id % 20 == 0 then
			local before = spec.allocMode
			for mode = 0, 2 do
				spec.allocMode = mode
				local path = spec:GetEffectiveAllocationPath(node)
				sets[#sets + 1] = { id, mode, path and ids(path) or false }
			end
			spec.allocMode = before
		end
	end
end
return { taken = taken, routes = routes, sets = sets }
