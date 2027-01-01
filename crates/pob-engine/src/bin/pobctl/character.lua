-- The open build as a made-up character in the shape of pathofexile.com, with no name of its own.
local seed = ...
local build = launch.main.modes["BUILD"]
local spec, itemsTab, skillsTab = build.spec, build.itemsTab, build.skillsTab
local poe2 = data.itemMods ~= nil and itemLib.getAffixPool ~= nil
local array = __native.array

local function roll(n)
	seed = (seed * 1103515245 + 12345) % 2147483648
	return math.floor(seed / 65536) % n + 1
end
local function list(own) return array(own or {}) end
local function value(text) return array({ array({ tostring(text), 0 }) }) end
local function property(name, text) return { name = name, values = value(text) } end
local function rolled(modLine)
	return (itemLib.applyRange(modLine.line, modLine.range or 0.5, 1))
end

local statOf = __statOf
if poe2 and not statOf then
	statOf = {}
	local known = LoadModule("Data/StatDescriptions/stat_descriptions")
	for stat in pairs(known) do
		if type(stat) == "string" and stat ~= "parent" and stat ~= "name" then
			local ok, lines = pcall(data.describeStats, { [stat] = 7 }, "stat_descriptions")
			if ok and lines and #lines == 1 then
				local key = StripEscapes(type(lines[1]) == "table" and lines[1].line or lines[1]):gsub("%d+%.?%d*", "#")
				if select(2, key:gsub("#", "")) == 1 then
					statOf[key] = statOf[key] or { stat }
				end
			end
			local other = stat:gsub("minimum", "maximum")
			if other ~= stat and known[other] then
				ok, lines = pcall(data.describeStats, { [stat] = 3, [other] = 9 }, "stat_descriptions")
				if ok and lines and #lines == 1 then
					local key = StripEscapes(type(lines[1]) == "table" and lines[1].line or lines[1]):gsub("%d+%.?%d*", "#")
					statOf[key] = statOf[key] or { stat, other }
				end
			end
		end
	end
	__statOf = statOf
end

-- The mods of an item by id with the values of their stats, when every line can be told apart.
local function modsById(item)
	if not poe2 or not item.crafted then return end
	local pool = itemLib.getAffixPool(item.base)
	local out, said = { explicit = list(), crafted = list(), fractured = list(), desecrated = list() }, 0
	for _, affixes in ipairs({ item.prefixes, item.suffixes }) do
		for _, affix in ipairs(affixes) do
			local mod = affix.modId ~= "None" and pool[affix.modId]
			if affix.modId ~= "None" and not mod then return end
			if mod then
				local stats = {}
				for index, line in ipairs(mod) do
					local range = type(affix.range) == "table" and affix.range[index] or affix.range or 0.5
					local text = itemLib.applyRange(line, type(range) == "number" and range or 0.5, 1)
					local own = statOf[(text:gsub("%d+%.?%d*", "#"))]
					local at = 0
					if not own then return end
					for number in text:gmatch("%d+%.?%d*") do
						at = at + 1
						if not own[at] or stats[own[at]] then return end
						stats[own[at]] = tonumber(number)
					end
					said = said + 1
				end
				local group = affix.fractured and "fractured" or affix.desecrated and "desecrated" or affix.crafted and "crafted" or "explicit"
				table.insert(out[group], { id = affix.modId, stats = stats })
			end
		end
	end
	local explicit = 0
	for _, modLine in ipairs(item.explicitModLines) do
		if item:CheckModLineVariant(modLine) then explicit = explicit + 1 end
	end
	if said == 0 or said < explicit then return end
	for group, own in pairs(out) do
		if not own[1] then out[group] = nil end
	end
	return out
end

local FRAME = { NORMAL = 0, MAGIC = 1, RARE = 2, UNIQUE = 3, RELIC = 9 }

local function itemOf(item)
	local own = {
		id = item.uniqueID or ("made-up-" .. item.id), frameType = FRAME[item.rarity] or 0, ilvl = item.itemLevel or 1,
		name = item.title or "", baseType = item.baseName and item.baseName:gsub(" %(.+%)$", "") or "", corrupted = item.corrupted or nil,
		mirrored = item.mirrored or nil, properties = list(), requirements = list(),
		sanctified = item.sanctified or nil, doubleCorrupted = item.doubleCorrupted or nil,
	}
	own.typeLine = item.title and own.baseType or (item.namePrefix or "") .. own.baseType .. (item.nameSuffix or "")
	if item.quality and item.quality > 0 then table.insert(own.properties, property("Quality", "+" .. item.quality .. "%")) end
	if item.jewelRadiusLabel then table.insert(own.properties, property("Radius", item.jewelRadiusLabel)) end
	if item.limit then table.insert(own.properties, property("Limited to", item.limit)) end
	local armour = item.armourData or {}
	for name, key in pairs({ Armour = "Armour", ["Evasion Rating"] = "Evasion", ["Energy Shield"] = "EnergyShield" }) do
		if (armour[key] or 0) > 0 then table.insert(own.properties, property(name, armour[key])) end
	end
	table.sort(own.properties, function(a, b) return a.name < b.name end)
	if item.requirements and item.requirements.level then table.insert(own.requirements, property("Level", item.requirements.level)) end
	local function said(lines, keep, plainText)
		local out = list()
		for _, modLine in ipairs(lines or {}) do
			if item:CheckModLineVariant(modLine) and keep(modLine) and modLine.line ~= "" then
				local text = rolled(modLine)
				local flags = {}
				for _, flag in ipairs({ "fractured", "crafted", "desecrated", "mutated" }) do flags[flag] = modLine[flag] and true or nil end
				table.insert(out, poe2 and not plainText and { description = text, flags = flags } or text)
			end
		end
		return out[1] and out or nil
	end
	local function all() return true end
	own.implicitMods = said(item.implicitModLines, function(l) return not l.line:find("^Grants Skill") end)
	own.enchantMods = said(item.enchantModLines, all)
	own.scourgeMods = said(item.scourgeModLines, all)
	own.crucibleMods = said(item.crucibleModLines, all)
	if poe2 then
		own.explicitMods = said(item.explicitModLines, all)
		own.runeMods = said(item.runeModLines, all, true)
		own.mods = roll(3) > 1 and modsById(item) or nil
	else
		own.fracturedMods = said(item.explicitModLines, function(l) return l.fractured end)
		own.craftedMods = said(item.explicitModLines, function(l) return l.crafted and not l.fractured end)
		own.explicitMods = said(item.explicitModLines, function(l) return not l.crafted and not l.fractured end)
		for _, influence in ipairs(itemLib.influenceInfo and itemLib.influenceInfo.default or {}) do
			if item[influence.key] then
				own.influences = own.influences or {}
				own.influences[influence.display:lower()] = true
			end
		end
	end
	return own
end

local PLACES = poe2 and {
	["Weapon 1"] = "Weapon", ["Weapon 2"] = "Offhand", ["Weapon 1 Swap"] = "Weapon2", ["Weapon 2 Swap"] = "Offhand2", ["Helmet"] = "Helm",
	["Body Armour"] = "BodyArmour", ["Gloves"] = "Gloves", ["Boots"] = "Boots", ["Amulet"] = "Amulet", ["Ring 1"] = "Ring", ["Ring 2"] = "Ring2",
	["Ring 3"] = "Ring3", ["Belt"] = "Belt",
} or {
	["Weapon 1"] = "Weapon", ["Weapon 2"] = "Offhand", ["Weapon 1 Swap"] = "Weapon2", ["Weapon 2 Swap"] = "Offhand2", ["Helmet"] = "Helm",
	["Body Armour"] = "BodyArmour", ["Gloves"] = "Gloves", ["Boots"] = "Boots", ["Amulet"] = "Amulet", ["Ring 1"] = "Ring", ["Ring 2"] = "Ring2",
	["Ring 3"] = "Ring3", ["Belt"] = "Belt", ["Graft 1"] = "BrequelGrafts", ["Graft 2"] = "BrequelGrafts2",
}

local function gemOf(gem)
	local known = gem.gemData
	local support = known and known.grantedEffect.support or gem.grantedEffect and gem.grantedEffect.support or false
	local name = known and (known.baseTypeName or known.name) or gem.nameSpec
	local own = {
		support = support, typeLine = name:gsub(" Support$", ""), baseType = name, corrupted = gem.corrupted or nil,
		properties = list({ property("Level", (gem.level or 1) .. (gem.level == 20 and " (Max)" or "")), property("Quality", "+" .. (gem.quality or 0) .. "%") }),
	}
	if own.typeLine:find("{0}", 1, true) then
		local minion = build.data.spectres[gem.skillMinion or ""]
		local reserved = own.typeLine:find("^Spectre") and "spectreReservation" or "companionReservation"
		if not minion or not minion[reserved] then return nil end
		-- PoB takes any monster of this name and reservation, in no fixed order.
		for id, other in pairs(build.data.spectres) do
			if id ~= gem.skillMinion and other.name == minion.name and other[reserved] == minion[reserved] then return nil end
		end
		own.typeLine = own.typeLine:gsub("{0}", (minion.name:gsub("%%", "%%%%")))
		table.insert(own.properties, property("Reservation", minion[reserved] .. (reserved == "companionReservation" and "% [Spirit]" or " [Spirit]")))
	end
	if not poe2 then
		own.typeLine = known and (known.name .. (support and not known.name:find("Support$") and " Support" or "")) or gem.nameSpec
		if known and known.vaalGem then
			own.hybrid = { isVaalGem = true, baseTypeName = known.secondaryGrantedEffect and known.secondaryGrantedEffect.name or known.name:gsub("^Vaal ", "") }
		end
	end
	return own
end

local groupsOf = {}
for _, group in ipairs(skillsTab.socketGroupList) do
	if group.slot and not group.source then
		groupsOf[group.slot] = groupsOf[group.slot] or {}
		table.insert(groupsOf[group.slot], group)
	end
end

local equipment, jewels = list(), list()
for _, slot in ipairs(itemsTab.orderedSlots) do
	local item = itemsTab.items[slot.selItemId]
	if item and item.base and not item.raw:find("Energy Blade") then
		local own
		local inventory, x = PLACES[slot.slotName], 0
		local flask, charm = slot.slotName:match("^Flask (%d)$"), slot.slotName:match("^Charm (%d)$")
		if flask then inventory, x = "Flask", tonumber(flask) - 1 end
		if charm then inventory, x = "Flask", tonumber(charm) + 1 end
		if slot.nodeId then
			for at, node in ipairs(spec.tree.jewelSlots or {}) do
				if node == slot.nodeId and spec.allocNodes[node] then inventory, x = "PassiveJewels", at - 1 end
			end
		end
		if inventory then
			own = itemOf(item)
			own.inventoryId, own.x = inventory, x
			if poe2 then
				local sockets, held = list(), list()
				for at = 1, item.itemSocketCount or 0 do
					table.insert(sockets, { type = "rune", group = at - 1 })
					if item.runes and item.runes[at] and item.runes[at] ~= "None" then table.insert(held, { baseType = item.runes[at], typeLine = item.runes[at], socket = at - 1 }) end
				end
				if sockets[1] then own.sockets, own.socketedItems = sockets, held end
			elseif not slot.nodeId then
				local sockets, held = list(), list()
				for at, group in ipairs(groupsOf[slot.slotName] or {}) do
					for _, gem in ipairs(group.gemList) do
						if gem.gemData then
							local own = gemOf(gem)
							own.socket = #sockets
							local colour = item.sockets and item.sockets[#sockets + 1] and item.sockets[#sockets + 1].color
							if not colour or colour == "A" then colour = ({ "R", "G", "B" })[gem.gemData.grantedEffect.color] or "W" end
							table.insert(sockets, { group = at - 1, sColour = colour, attr = ({ R = "S", G = "D", B = "I", W = "G" })[colour] })
							table.insert(held, own)
						end
					end
				end
				for at = #sockets + 1, #(item.sockets or {}) do
					local socket = item.sockets[at]
					if socket.color ~= "A" then table.insert(sockets, { group = 50 + (socket.group or 0), sColour = socket.color, attr = ({ R = "S", G = "D", B = "I", W = "G" })[socket.color] }) end
				end
				for at = 1, item.abyssalSocketCount or 0 do
					table.insert(sockets, { group = 90 + at, sColour = "A", attr = "A" })
					local inner = itemsTab.slots[slot.slotName .. " Abyssal Socket " .. at]
					local jewel = inner and itemsTab.items[inner.selItemId]
					if jewel then
						local own = itemOf(jewel)
						own.abyssJewel, own.socket = true, #sockets - 1
						table.insert(held, own)
					end
				end
				if sockets[1] then own.sockets, own.socketedItems = sockets, held end
			end
			table.insert(slot.nodeId and jewels or equipment, own)
		end
	end
end

local skills = list()
if poe2 then
	for _, group in ipairs(skillsTab.socketGroupList) do
		local first = group.gemList[1]
		if first and (first.gemData or first.grantedEffect) and not (first.gemData and first.gemData.grantedEffect.support) then
			local own = gemOf(first)
			if own then
				own.socketedItems = list()
				for at = 2, #group.gemList do
					local gem = group.gemList[at]
					if gem.gemData and gem.gemData.grantedEffect.support and roll(12) > 1 then table.insert(own.socketedItems, gemOf(gem)) end
				end
				table.insert(skills, own)
			end
		end
	end
end

local hashes, sets, masteries, overrides, extended = list(), {}, {}, {}, list()
local starts = {}
local ids = {}
for id in pairs(spec.allocNodes) do ids[#ids + 1] = id end
table.sort(ids)
for _, id in ipairs(ids) do
	local node = spec.allocNodes[id]
	if node.type ~= "ClassStart" and node.type ~= "AscendClassStart" and id < 65536 and spec.tree.nodes[id] and not node.campaignReward then
		if (node.allocMode or 0) > 0 then
			local key = "set" .. node.allocMode
			sets[key] = sets[key] or list()
			table.insert(sets[key], id)
		else
			table.insert(hashes, id)
		end
		if spec.masterySelections[id] then masteries[tostring(id)] = spec.masterySelections[id] end
		if poe2 and node.isAttribute and node.dn ~= "Attribute" then overrides[tostring(id)] = { name = node.dn } end
	end
end
for id, node in pairs(spec.hashOverrides or {}) do
	if not poe2 and spec.allocNodes[id] then
		overrides[tostring(id)] = { name = node.dn, icon = node.icon, activeEffectImage = node.activeEffectImage, isTattoo = true, stats = list(copyTable(node.sd)) }
	elseif poe2 and spec.allocNodes[id] and node.dn then
		overrides[tostring(id)] = overrides[tostring(id)] or { name = node.dn }
	end
end

local clusters = {}
if not poe2 then
	local at = 0
	local keys = {}
	for id in pairs(spec.subGraphs) do keys[#keys + 1] = id end
	table.sort(keys)
	for index, key in ipairs(keys) do
		local graph = spec.subGraphs[key]
		local own = { nodes = list(), proxy = graph.parentSocket.expansionJewel.proxy }
		local nodes = {}
		for _, node in ipairs(graph.nodes) do
			local id = tostring(at)
			nodes[id] = { group = "expansion_" .. index, orbitIndex = node.oidx, isMastery = node.type == "Mastery" or nil, isKeystone = node.type == "Keystone" or nil }
			table.insert(own.nodes, id)
			if spec.allocNodes[node.id] and node.type ~= "Mastery" then table.insert(extended, at) end
			at = at + 1
		end
		clusters[tostring(index)] = { subgraph = { groups = { ["expansion_" .. index] = own }, nodes = nodes } }
	end
end

local class = spec.curAscendClassId > 0 and spec.curAscendClassName or spec.curClassName
local passives = { hashes = hashes, mastery_effects = masteries, skill_overrides = overrides }
if poe2 then
	passives.specialisations = sets
	passives.quest_stats = list()
	for _, id in ipairs(ids) do
		local node = spec.allocNodes[id]
		if node.campaignReward then
			for _, line in ipairs(node.sd) do table.insert(passives.quest_stats, line) end
		end
	end
else
	passives.hashes_ex, passives.jewel_data = extended, clusters
	local bandits = { Oak = "Oak", Kraityn = "Kraityn", Alira = "Alira" }
	passives.bandit_choice = bandits[build.bandit or ""] or "Eramir"
	passives.pantheon_major, passives.pantheon_minor = build.pantheonMajorGod, build.pantheonMinorGod
	passives.alternate_ascendancy = (spec.curSecondaryAscendClassId or 0) > 0 and spec.curSecondaryAscendClass and spec.curSecondaryAscendClass.id or nil
end
return { name = "Tester", class = class, level = build.characterLevel, league = "Standard", equipment = equipment, jewels = jewels, skills = skills, passives = passives }
