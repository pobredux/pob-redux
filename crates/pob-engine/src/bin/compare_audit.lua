-- Has PoB calculate every change, and counts the stats a rule of `compare_with` answers otherwise than PoB.
local C = __bridge._compare
local answer = C.output
__audit = { wrong = {}, id = "" }
local SURE = { "Life", "EnergyShield", "Str", "Dex", "Int", "CombinedDPS", "TotalEHP" }

local function apart(a, b)
	if type(a) == "table" or type(b) == "table" then return false end
	a, b = a or 0, b or 0
	if type(a) ~= "number" or type(b) ~= "number" then return a ~= b end
	return math.abs(a - b) > 0.001 and math.abs(a - b) > 1e-4 * math.max(math.abs(a), math.abs(b))
end

local function rule(to, stat)
	for _, name in ipairs({ "gone", "same", "leftOut" }) do
		for _, listed in ipairs(to[name]) do if listed == stat then return name end end
	end
	return to.scaled[stat] and "scaled" or to.changed[stat] ~= nil and "native" or "other"
end

function C.output(own, from, to, ask, special, slotName, grants, item)
	local asked, sameSwap
	local out = answer(own, from, to, function(stat, why) asked = true return ask(stat, why) end, special, slotName, grants, item)
	return setmetatable({}, { __index = function(_, stat)
		local outer = asked
		asked = false
		local got = out[stat]
		local answered = asked
		asked = outer
		if answered or stat == "Minion" or type(stat) ~= "string" or stat:find("^Spec:") or stat:find("^Full") then return got end
		local pob = ask(stat, "audit")
		local attr = C.ATTRIBUTES[stat]
		local hidden = attr and (got or 0) <= (ask(attr, "audit") or 0) and (pob or 0) <= (ask(attr, "audit") or 0)
			or stat == "AverageBurstDamage" and (ask("AverageBurstHits", "audit") or 0) <= 1
		if not hidden and apart(got, pob) then
			if sameSwap == nil then
				sameSwap = true
				for _, name in ipairs(SURE) do if stat ~= name and apart(out[name], ask(name, "audit")) then sameSwap = false end end
			end
			local key = ("%s: %s%s"):format(rule(to, stat), stat, sameSwap and "" or ", and the build's main stats differ too")
			local entry = __audit.wrong[key] or { count = 0, samples = {} }
			__audit.wrong[key] = entry
			entry.count = entry.count + 1
			if #entry.samples < 3 then
				entry.samples[#entry.samples + 1] = ("%s %s: had %s, answered %s, PoB %s"):format(__audit.id, slotName, tostring(own[stat]), tostring(got), tostring(pob))
			end
		end
		return got
	end })
end
return true
