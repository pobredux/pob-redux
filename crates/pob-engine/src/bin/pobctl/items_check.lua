-- What the item commands read of the build, plus the items as the build file holds them.
local B, build = __bridge, launch.main.modes.BUILD
local known, path = ...
local slots = B.list_slots()
local ARRAY = debug.getmetatable(slots.slots)
local function list(t) return setmetatable(t, ARRAY) end
local tab, spec = build.itemsTab, build.spec
local out = { slots = slots, items = list({}), order = list({}), sets = list({}), nodes = list({}), names = list({}), allocated = list({}), sockets = list({}) }
local ALTS = { "variantAlt", "variantAlt2", "variantAlt3", "variantAlt4", "variantAlt5" }
local root = common.xml.LoadXMLFile(path)
for _, section in ipairs(root and root[1] or {}) do
	if type(section) == "table" and section.elem == "Items" then
		for _, node in ipairs(section) do
			if type(node) == "table" and node.elem == "Item" then
				local parts, variants = list({}), list({})
				for _, child in ipairs(node) do
					if type(child) == "string" then parts[#parts + 1] = child
					elseif child.elem == "ModRange" then parts[#parts + 1] = list({ child.attrib.id or "", child.attrib.range or "" }) end
				end
				variants[1] = node.attrib.variant or ""
				for i, key in ipairs(ALTS) do variants[i + 1] = node.attrib[key] or "" end
				out.items[#out.items + 1] = { id = tonumber(node.attrib.id), variants = variants, parts = parts }
			end
		end
	end
end
for i, id in ipairs(tab.itemOrderList) do out.order[i] = id end
for _, id in ipairs(tab.itemSetOrderList) do
	if id ~= tab.activeItemSetId then
		local set = { id = id, items = {}, title = tostring(tab.itemSets[id].title) }
		for name, slot in pairs(tab.itemSets[id]) do
			if type(slot) == "table" and slot.selItemId and slot.selItemId ~= 0 then set.items[name] = slot.selItemId end
		end
		out.sets[#out.sets + 1] = set
	end
end
for _, slot in ipairs(tab.orderedSlots) do
	if slot.nodeId then
		local node = spec.tree.nodes[slot.nodeId] or spec.nodes[slot.nodeId]
		if node then
			out.sockets[#out.sockets + 1] = { id = slot.nodeId, name = tostring(node.name or node.dn), charm = node.charmSocket == true, sinister = node.sinister == true,
				containsJewel = node.containJewelSocket ~= nil and node.containJewelSocket ~= false, expansion = node.expansionJewel and node.expansionJewel.size or false }
		end
	end
end
for id in pairs(spec.allocNodes) do out.allocated[#out.allocated + 1] = id end
out.tree = spec.treeVersion
if known ~= spec.treeVersion then
	for id, node in pairs(spec.nodes) do
		if type(id) == "number" and id < 65536 then out.names[#out.names + 1] = list({ id, tostring(node.name or node.dn or "") }) end
	end
	for _, node in pairs(spec.tree.nodes) do
		if node.recipe then
			local stats, recipe = list({}), list({})
			for i, line in ipairs(node.sd or {}) do stats[i] = line end
			for i, name in ipairs(node.recipe) do recipe[i] = name end
			out.nodes[#out.nodes + 1] = { id = node.id, name = node.dn or "?", stats = stats, recipe = recipe }
		end
	end
end
local held = B.get_squire and slots and select(2, pcall(B.get_squire))
out.squire = type(held) == "table" and type(held.itemSet) == "table" and held.itemSet.id or false
out.spec = build.treeTab.activeSpec
out.level = build.characterLevel or 1
local o = build.calcsTab and build.calcsTab.mainOutput
if o then out.attributes = list({ o.Str or 0, o.Dex or 0, o.Int or 0 }) end
local env = build.calcsTab and build.calcsTab.mainEnv
local function flag(name) return not env or not env.modDB or env.modDB:Flag(nil, name) == true end
out.rules = list({ flag("GiantsBlood"), flag("InstrumentsOfPower"), flag("LordOfTheWilds"), flag("ArcaneArchery") })
out.class = spec.curClassName
local mods = env and env.modDB
if mods then
	if mods:Flag(nil, "OmniscienceRequirements") then out.omni = list({ mods:Sum("INC", nil, "OmniAttributeRequirements"), o.Omni or 0 }) end
	out.timeLost = mods:Sum("INC", nil, "NonUniqueTimeLostJewelRadius")
	out.affinities = {}
	for _, affinity in pairs(data.affinities or {}) do
		if type(affinity) == "table" and affinity.tag then out.affinities[affinity.tag] = mods:GetMultiplier("AffinityItem" .. affinity.tag) or 0 end
	end
	out.stonefist = mods:Flag(nil, "WayOfTheStonefist") == true
end
out.runes = list({})
for i, slot in ipairs(B.body_runes().slots) do out.runes[i] = list({ slot.slot, slot.rune }) end
out.used = env and env.weaponSet or false
out.charms = list({})
for _, name in pairs(env and env.charmEmpowerments or {}) do out.charms[#out.charms + 1] = name end
out.effects, out.radius = list({}), list({})
for _, slot in ipairs(tab.orderedSlots) do
	local node = slot.nodeId and spec.nodes[slot.nodeId]
	if node and node.containJewelSocket then out.effects[#out.effects + 1] = list({ slot.nodeId, node.modList:Sum("INC", nil, "SocketedJewelEffect") }) end
end
for id, item in pairs(tab.items) do
	for node, at in pairs(item.jewelRadiusData or {}) do
		out.radius[#out.radius + 1] = list({ id, node, at.Str or 0, at.Dex or 0, at.Int or 0 })
	end
end
out.passives, out.clusters = list({}), list({})
local function shown(node)
	local stats = list({})
	for i, line in ipairs(node.sd or {}) do stats[i] = line end
	if not stats[1] and node.isJewelSocket then stats[1] = node.name or "Jewel Socket" end
	return stats
end
-- A timeless jewel or a choice gives a passive other text in this build alone.
out.changed = list({})
local function change(name, node)
	local own = spec.nodes[node.id]
	if own and table.concat(shown(own), "\n") ~= table.concat(shown(node), "\n") then out.changed[#out.changed + 1] = list({ name:lower(), shown(own) }) end
end
for _, map in ipairs({ spec.tree.notableMap, spec.tree.keystoneMap }) do
	for name, node in pairs(map) do change(name, node) end
end
for _, node in pairs(spec.tree.sockets) do if node.dn then change(node.dn, node) end end
if known ~= spec.treeVersion then
	for _, map in ipairs({ spec.tree.notableMap, spec.tree.keystoneMap }) do
		for name, node in pairs(map) do
			out.passives[#out.passives + 1] = list({ name:lower(), shown(node) })
		end
	end
	for _, node in pairs(spec.tree.sockets) do
		if node.dn then out.passives[#out.passives + 1] = list({ node.dn:lower(), shown(node) }) end
	end
	out.sinister = list({})
	for i, alias in ipairs({ "voices_jewel_slot1", "voices_jewel_slot2", "voices_jewel_slot3__", "voices_jewel_slot4", "voices_jewel_slot5" }) do
		for _, node in pairs(spec.tree.sockets) do
			if node.sinister and node.aliasPassiveSocket == alias then out.sinister[i] = shown(spec.nodes[node.id] or node) end
		end
	end
	for name, node in pairs(spec.tree.clusterNodeMap or {}) do
		local stats = list({})
		for i, line in ipairs(node.sd or {}) do stats[i] = line end
		out.clusters[#out.clusters + 1] = list({ name, node.dn or name, stats })
	end
end
return out
