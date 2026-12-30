local ids, paths, dists = ...
local build = launch.main.modes["BUILD"]
local calcsTab = build.calcsTab
local list = data.powerStatList
local spec = build.spec

local function values(output)
	local out = {}
	for _, s in ipairs(list) do
		if s.stat and s.stat ~= "FullDPS" and not s.ignoreForNodes then out[s.stat] = list.GetFromOutput(output, s) end
	end
	return out
end

local calcFunc, base = calcsTab:GetMiscCalculator()
local function score(change)
	local output = calcFunc(change, false)
	local out = values(output)
	out.offence, out.defence = calcsTab:CalculateCombinedOffDefStat(output, base)
	return out
end

-- An open mastery scores as its best free effect, floored at no change.
local function best(node, others)
	local top = nil
	for _, choice in ipairs(node.masteryEffects or {}) do
		local effect = not isValueInTable(spec.masterySelections, choice.effect) and spec.tree.masteryEffects[choice.effect]
		if effect then
			local own = { id = node.id, type = node.type, name = node.name, sd = {} }
			for k, line in ipairs(effect.sd or {}) do own.sd[k] = line end
			spec.tree:ProcessStats(own)
			if own.modKey ~= "" then
				local change = { [own] = true }
				for other in pairs(others or {}) do
					if other ~= node then change[other] = true end
				end
				local got = score({ addNodes = change })
				top = top or values(base)
				top.offence, top.defence = top.offence or 0, top.defence or 0
				for k, v in pairs(got) do top[k] = math.max(top[k] or v, v) end
			end
		end
	end
	return top
end

local mode = build.viewMode
build.viewMode = "CALCS"
local rows = {}
for i, id in ipairs(ids) do
	local node = spec.nodes[id]
	local field = node.alloc and "removeNodes" or "addNodes"
	local path = {}
	for _, pid in ipairs(paths[i]) do path[spec.nodes[pid]] = true end
	-- PoB takes the node's own score when one point reaches it.
	local hasPath = #paths[i] > 1 and (node.alloc or dists[i] > 1)
	local open = node.type == "Mastery" and node.allMasteryOptions
	rows[i] = open and { single = best(node), path = hasPath and best(node, path) or nil } or {
		single = score({ [field] = { [node] = true } }),
		path = hasPath and score({ [field] = path }) or nil,
	}
end
build.viewMode = mode
return { base = values(base), rows = rows }
