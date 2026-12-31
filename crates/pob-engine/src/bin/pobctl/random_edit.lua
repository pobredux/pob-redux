-- One edit for the open build, chosen by `seed`, as { method, params }.
local seed = ...
local build = launch.main.modes["BUILD"]
local spec, itemsTab, skillsTab, configTab = build.spec, build.itemsTab, build.skillsTab, build.configTab
local groups = skillsTab.socketGroupList

local function roll(n)
	seed = (seed * 1103515245 + 12345) % 2147483648
	return math.floor(seed / 65536) % n + 1
end
build.__reduxFirst = build.__reduxFirst or build:SaveDB("first")
if os.getenv("REDUX_MERGE") and seed % 4 == 1 then
	local function maybe() return roll(3) == 1 end
	local tree = roll(2) == 1
	return { "merge_build", {
		xml = build.__reduxFirst, tree = tree, gear = not tree or roll(2) == 1,
		deleteJewels = maybe(), deleteEquipment = maybe(), deleteSkills = maybe(), ignoreWeaponSwap = maybe(),
	} }
end
local function pick(list) return list[roll(math.max(#list, 1))] end
local function sorted(map, keep)
	local ids = {}
	for id, value in pairs(map) do
		if type(id) == "number" and keep(value, id) then ids[#ids + 1] = id end
	end
	table.sort(ids)
	return ids
end
if os.getenv("REDUX_SQUIRE") and seed % 2 == 1 then
	local worn = {}
	for name, slot in pairs(itemsTab.slots) do worn[slot.selItemId] = name end
	local slot = pick({ "Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots" })
	local ids = sorted(itemsTab.items, function(item)
		local base = item.base or {}
		return item.type == slot or slot:find("^Weapon") and (base.weapon or base.tags and base.tags.shield)
	end)
	local id = roll(4) > 1 and pick(ids) or 0
	if worn[id] and id ~= 0 and roll(8) > 1 then return { "unequip_item", { slot = worn[id] } } end
	return { "set_squire_item", { slot = slot, itemId = id } }
end
if os.getenv("REDUX_MERCENARY") and seed % 4 > 0 then
	local B = __bridge
	local own = B.get_mercenary()
	if not own.available then return { "add_mercenary", {} } end
	local group, ids = pick(own.groups), sorted(itemsTab.items, function() return true end)
	local makes = {
		function() return { "set_mercenary", { type = pick(own.types).id } } end,
		function() return { "set_mercenary", { type = pick(own.types).name, level = roll(100) } } end,
		function() if roll(3) == 1 then return { "set_mercenary", { newItemSet = "Own " .. roll(9) } } end end,
		function() local set = pick(own.itemSets) return set and { "set_mercenary", { itemSetId = roll(4) > 1 and set.id or roll(4) } } end,
		function() local slot = pick(own.slots) return slot and { "set_mercenary_item", { slot = slot.slot, itemId = pick(slot.options) or 0 } } end,
		function() local slot = pick(own.slots) return slot and { "set_mercenary_item", { slot = slot.slot, itemId = pick(roll(2) == 1 and slot.worn or ids) } } end,
		function() local slot, id = pick(own.slots), pick(slot and slot.worn or {}) return id and { "set_mercenary_item", { slot = slot.slot, text = itemsTab.items[id]:BuildRaw() } } end,
		function() local slot, id = pick(own.slots), pick(slot and slot.worn or {}) return id and { "set_mercenary_item", { slot = slot.slot, text = itemsTab.items[id]:BuildRaw() } } end,
		function() local skill = pick(own.skills) return skill and { "add_mercenary_skill", { gemId = roll(2) == 1 and skill.name or skill.gemId } } end,
		function() local skill = pick(own.skills) return skill and { "add_mercenary_skill", { gemId = skill.gemId } } end,
		function() local gem = group and pick(group.supportOptions) return gem and { "add_mercenary_support", { group = group.index, gemId = roll(2) == 1 and gem.name or gem.gemId } } end,
		function() local gem = group and pick(group.supportOptions) return gem and { "add_mercenary_support", { group = group.index, gemId = gem.gemId } } end,
		function() return group and { "remove_mercenary_support", { group = group.index, gemIndex = roll(#group.gems) } } end,
		function() return group and roll(3) == 1 and { "remove_mercenary_skill", { group = group.index } } or nil end,
		function() return group and { "set_mercenary_group", { group = group.index, enabled = roll(3) > 1, main = roll(2) == 1 or nil } } end,
	}
	for _ = 1, 40 do
		local call = pick(makes)()
		if call then return call end
	end
end
if os.getenv("REDUX_ITEMS") and seed % 3 > 0 then
	local B, id = __bridge, pick(itemsTab.itemOrderList)
	local item = id and itemsTab.items[id]
	local function slotOf(one)
		if roll(3) == 1 then return end
		local fits = {}
		for _, slot in ipairs(itemsTab.orderedSlots) do
			if not slot.inactive and itemsTab:IsItemValidForSlot(one, slot.slotName) then fits[#fits + 1] = slot.slotName end
		end
		return pick(fits)
	end
	local function base()
		local kind = pick(build.data.itemBaseTypeList)
		return kind, pick(build.data.itemBaseLists[kind]).name
	end
	local makes = {
		function() return { "set_item_props", { itemId = id, quality = roll(31) - 1, corrupted = roll(4) == 1, itemLevel = roll(100) } } end,
		function() return { "equip_item_raw", { text = item:BuildRaw(), slot = slotOf(item), strict = item.type == "Jewel" } } end,
		function() local to = pick(itemsTab.itemOrderList) return { "item_edit", { itemId = roll(3) > 1 and to or nil, text = item:BuildRaw() } } end,
		function()
			local list = B.item_db_list({ db = "unique" }).items
			local one = pick(list)
			return one and { "item_db_equip", { db = "unique", name = one.name, strict = one.name:find("Jewel$") ~= nil or roll(2) == 1 } }
		end,
		function() local kind, name = base() return { "craft_item", { type = kind, baseName = name, rarity = roll(2) == 1 and "RARE" or "NORMAL", equip = not kind:find("Jewel") and roll(2) == 1 } } end,
		function() local kind, name = base() return { "craft_rare", { type = kind, baseName = name, equip = not kind:find("Jewel") and roll(3) > 1 } } end,
		function()
			local runes = itemsTab.GetValidRunesForItem and (item.itemSocketCount or 0) > 0 and itemsTab:GetValidRunesForItem(item)
			return runes and { "set_item_rune", { itemId = id, index = roll(item.itemSocketCount), name = pick(runes).name } }
		end,
		function()
			local own = B.item_anoints({ itemId = id, withNodes = true })
			local node = own.anointable and type(own.nodes) == "table" and pick(own.nodes)
			return node and { "set_item_anoint", { itemId = id, slot = roll(own.slots), nodeId = roll(4) > 1 and node.id or nil } }
		end,
		function()
			local own = pick(B.item_variants({ itemId = id }).picks)
			return own and { "set_item_variant", { itemId = id, pick = 1, value = pick(B.item_variants({ itemId = id }).picks[1].options) } }
		end,
		function()
			local own = B.item_shape({ itemId = id })
			if own.canBeInfluenced and roll(2) == 1 then return { "set_item_shape", { itemId = id, influences = { "shaper" } } } end
			if own.socketLimit > 0 then return { "set_item_shape", { itemId = id, sockets = { { colour = "R", group = 0 }, { colour = "B", group = roll(2) - 1 } } } } end
		end,
		function()
			local own = B.item_corruptions({ itemId = id })
			local mod = own.corruptible and pick(own.mods)
			return mod and { "corrupt_item", { itemId = id, modIds = { mod.id } } }
		end,
		function()
			local slot = pick(B.body_runes().slots)
			return slot and { "set_body_rune", { slot = slot.slot, name = pick(slot.options).name } }
		end,
	}
	if os.getenv("REDUX_ITEMS") == "2" then
		makes = {
			function()
				local boss = pick(B.list_bosses().bosses)
				if boss and roll(2) == 1 then return { "set_enemy", { monster = boss.id } } end
				return { "set_enemy", { boss = pick({ "None", "Boss", "Pinnacle", "Uber" }), penalty = roll(2) == 1 and -60 or nil } }
			end,
			function() return { "set_config", { var = "presetBossSkills", value = pick(build.data.bossSkillsList).val } } end,
			function()
				local held = {}
				for node in pairs(build.spec.allocNodes) do held[#held + 1] = node end
				table.sort(held)
				local node = pick(held)
				local own = B.node_tattoos({ node = node })
				if type(own.applied) == "table" and roll(2) == 1 then return { "set_node_tattoo", { node = node, remove = true } } end
				return own.available and { "set_node_tattoo", { node = node, tattoo = pick(own.options).id } }
			end,
			function()
				local file = io.open(os.getenv("REDUX_OTHER") or "", "rb")
				if not file then return end
				local xml = file:read("*a")
				file:close()
				return { "copy_config", { xml = xml } }
			end,
			function() return { "checkpoint", { label = "kept" } } end,
			function() return { "rollback", { label = "kept" } } end,
		}
	end
	for _ = 1, 20 do
		local ok, call = pcall(pick(makes))
		if ok and call then return call end
	end
end
local function other(list, active)
	local ids = {}
	for _, id in ipairs(list) do
		if id ~= active then ids[#ids + 1] = id end
	end
	return pick(ids)
end
local function group(needed)
	local own = {}
	for i, g in ipairs(groups) do
		if not g.source and #g.gemList >= needed then own[#own + 1] = i end
	end
	return pick(own)
end
local function gem()
	local g = group(1)
	if g then return g, roll(#groups[g].gemList) end
end
local function anyGem()
	local ids = {}
	for _, g in ipairs(groups) do
		for _, one in ipairs(g.gemList) do
			if not g.source and one.gemId then ids[#ids + 1] = one.gemId end
		end
	end
	return pick(ids)
end
local function filled(keep)
	local names = {}
	for _, slot in ipairs(itemsTab.orderedSlots) do
		if (slot.selItemId or 0) ~= 0 and (not keep or keep(slot)) then names[#names + 1] = slot.slotName end
	end
	return pick(names)
end
local function sets(kind)
	local kinds = {
		item = { itemsTab.itemSetOrderList, itemsTab.activeItemSetId },
		skill = { skillsTab.skillSetOrderList, skillsTab.activeSkillSetId },
		config = { configTab.configSetOrderList, configTab.activeConfigSetId },
	}
	return kinds[kind][1], kinds[kind][2]
end

local PARTY_TEXT = {
	partyMemberStats = "Life=5000\nMovementSpeedMod|percent|max=130\nMainHand.CritChance=7.5\nPartyMemberFortifyEqualToYours",
	auras = "Grace\n112.5\n1200|Skill:Grace|Evasion|BASE|-|-|type=GlobalEffect/effectType=Aura/effectName=Grace\n---\nDespair Aura_Debuff\n130\n-20|Skill:None|ChaosResist|BASE|-|-|type=GlobalEffect/effectType=AuraDebuff\n---\nVaal Haste\n100\n36|Skill:Haste|Speed|INC|Attack|-|type=GlobalEffect/effectType=Aura\n---\nextraAura\n15|Item:4:The Ring, Gold Ring|Damage|INC|-|Fire|type=Condition/var=LowLife/neg=true\ntrue|Tree:4|Condition:Tailwind|FLAG|-|-|-\n---\notherEffects\nRallying Cry|120|10|Skill:RallyingCry|Damage|INC|Attack|-|type=Multiplier/var=NearbyAlly/threshold=3\n---",
	curses = "--- Curse Limit ---\n2\nPoacher's Mark\n130\ntrue\n-40|Skill:PoachersMark|Evasion|INC|-|-|type=GlobalEffect/effectType=Curse\n---\nDespair\n90\nfalse\n-25|Skill:Despair|ChaosResist|BASE|-|-|type=GlobalEffect/effectType=Curse\n---",
	warcries = "Enduring Cry\n120\n10|Skill:EnduringCry|PhysicalDamageReduction|BASE|-|-|type=GlobalEffect/effectType=Buff\n---",
	links = "Vampiric Link\n140\n5|Skill:VampiricLink|ParentLifeLeech|BASE|-|-|type=PerStat/stat=Life/actor=parent/div=100\n---",
	enemyConditions = "Condition:Shocked\nCondition:Shocked\nBlinded",
	enemyMods = "DamageTaken\n15|Skill:X|DamageTaken|INC|-|-|type=Condition/var=Shocked\nCondition:Maimed\ntrue|Tree:4|Condition:Maimed|FLAG|-|-|-",
}
local edits = {
	function() local g = group(1) local id = anyGem() if g and id then return { "add_gem", { groupIndex = g, gemId = id } } end end,
	function() local g, i = gem() if g then return { "set_gem", { groupIndex = g, gemIndex = i, level = roll(20) } } end end,
	function() local g, i = gem() if g then return { "set_gem", { groupIndex = g, gemIndex = i, quality = roll(21) - 1 } } end end,
	function() local g, i = gem() if g then return { "set_gem", { groupIndex = g, gemIndex = i, enabled = not groups[g].gemList[i].enabled } } end end,
	function() local g, i = gem() local id = anyGem() if g and id then return { "set_gem", { groupIndex = g, gemIndex = i, gemId = id } } end end,
	function() local g, i = gem() if g then return { "remove_gem", { groupIndex = g, gemIndex = i } } end end,
	function() local g = group(2) if g then return { "move_gem", { groupIndex = g, from = roll(#groups[g].gemList), to = roll(#groups[g].gemList) } } end end,
	function() if #groups > 1 then return { "move_socket_group", { from = roll(#groups), to = roll(#groups) } } end end,
	function() return { "add_socket_group", { label = "Added" } } end,
	function() local g = group(0) if g then return { "remove_socket_group", { index = g } } end end,
	function() local g = group(1) if g then return { "set_socket_group", { index = g, enabled = not groups[g].enabled } } end end,
	function() local g = group(1) if g then return { "set_socket_group", { index = g, includeInFullDPS = not groups[g].includeInFullDPS } } end end,
	function() if groups[1] then return { "set_main_skill", { index = roll(#groups) } } end end,
	function() if groups[1] then return { "set_main_skill", { index = roll(#groups) } } end end,
	function() local slot = filled() if slot then return { "unequip_item", { slot = slot } } end end,
	function() local slot = filled() if slot then return { "unequip_item", { slot = slot } } end end,
	function()
		local slot = pick(itemsTab.orderedSlots)
		local ids = {}
		for _, id in ipairs(itemsTab.itemOrderList) do
			if itemsTab:IsItemValidForSlot(itemsTab.items[id], slot.slotName) then ids[#ids + 1] = id end
		end
		if ids[1] then return { "equip_item", { slot = slot.slotName, itemId = pick(ids) } } end
	end,
	function()
		local slot = filled(function(s) return not s.nodeId end)
		if slot then return { "equip_item", { slot = slot, itemId = itemsTab.slots[slot].selItemId } } end
	end,
	function()
		local slot = filled(function(s) return s.controls and s.controls.activate end)
		if slot then return { "set_slot_active", { slot = slot, active = not itemsTab.slots[slot].active } } end
	end,
	function()
		local id = pick(itemsTab.itemOrderList)
		if id then return { "item_edit", { itemId = id, text = itemsTab.items[id]:BuildRaw() } } end
	end,
	function() local id = pick(itemsTab.itemOrderList) if id then return { "set_item_props", { itemId = id, quality = roll(21) - 1 } } end end,
	function() local id = pick(itemsTab.itemOrderList) if id then return { "delete_item", { itemId = id } } end end,
	function() return { "set_weapon_set", { set = roll(2) } } end,
	function() return { "set_weapon_set", { set = roll(2) } } end,
	function() if __bridge and build.acts then return { "start_levelling_path", {} } end end,
	function() return { "record_path_refunds", { on = roll(2) == 1 } } end,
	function() if build.acts and roll(4) == 1 then return { "delete_levelling_path", {} } end end,
	function()
		local path = build.spec.__reduxPath
		if path and path[2] then return { "path_take_next", { id = path[roll(#path)].id, after = roll(#path) - 1 } } end
	end,
	function()
		local order = {}
		for g, group in ipairs(groups) do
			for i in ipairs(group.gemList) do if roll(4) == 1 then table.insert(order, roll(#order + 1), { group = g, gem = i }) end end
		end
		return { "set_gem_order", { order = order } }
	end,
	function()
		local version = treeVersionList[#treeVersionList + 1 - roll(4)]
		local tree = main:LoadTree(version)
		for _, spec in ipairs(build.treeTab.specList) do
			local class = spec.tree.classes[spec.curClassId]
			if tree.classIntegerIdMap and not tree.classIntegerIdMap[class.integerId] then return end
		end
		return { "convert_tree", { version = version, replace = roll(2) == 1, all = roll(4) == 1 } }
	end,
	function()
		-- PoB's links hold two bits for each ascendancy, and lose the choice of a PoE2 passive.
		local spec = build.treeTab.specList[roll(#build.treeTab.specList)]
		if build.acts or spec.curAscendClassId > 3 then return end
		for _, own in ipairs({ spec, build.spec }) do
			for _, node in pairs(own.allocNodes) do if node.isBloodline then return end end
		end
		return { "import_tree_url", { url = spec:EncodeURL("https://www.pathofexile.com/passive-skill-tree/") } }
	end,
	function()
		local kinds = { "partyMemberStats", "auras", "curses", "warcries", "links", "enemyConditions", "enemyMods" }
		local k = roll(7)
		return { "set_party_text", { kind = kinds[k], text = roll(4) == 1 and "" or roll(3) == 1 and "--- Curse Limit ---\n" .. roll(3) .. "\nA <b> & 'c' \"d\"" or PARTY_TEXT[kinds[k]] } }
	end,
	function() if roll(4) == 1 then return { "party_clear", {} } end end,
	function()
		local ids = {}
		for id in pairs(build.data.minions) do ids[#ids + 1] = id end
		table.sort(ids)
		return { "set_minion_library", { kind = roll(2) == 1 and "beast" or "spectre", ids = { ids[roll(#ids)], ids[roll(#ids)], "none" } } }
	end,
	function() return spec.tree.campaignRewards and { "set_campaign_rewards", { taken = pick({ "all", "none" }) } } end,
	function() return { "calc_skill", { group = groups[1] and roll(#groups) or nil } } end,
	function() return { "set_overview_stats", { columns = { [pick({ "offence", "resources", "resists", "defences" })] = roll(3) == 1 and "default" or { "Life", "TotalDPS", "Speed" } } } } end,
	function()
		local ids = {}
		local id = pick(sorted(spec.nodes, function(node) return not node.alloc and node.path and #node.path <= 6 and node.type ~= "Mastery" and not node.isMultipleChoice end))
		for _, node in ipairs(id and spec.nodes[id].path or {}) do table.insert(ids, 1, node.id) end
		if ids[1] then return { "alloc_trace", { ids = ids } } end
	end,
	function() return { "ignore_finding", { id = "gem:" .. roll(3), severity = ({ "high", "medium", "low" })[roll(3)] } } end,
	function() return { "restore_finding", { id = "gem:" .. roll(3) } } end,
	function() if groups[1] then return { "paste_socket_group", { text = __bridge.copy_socket_group({ index = roll(#groups) }).text } } end end,
	function() local g = group(1) if g then return { "optimise_sockets", { index = g } } end end,
	function() return { "set_gem_levels", { level = roll(100), raise = roll(2) == 1 } } end,
	function() return { "set_skills_options", { defaultGemQuality = roll(24) - 1, sortGemsByDPS = roll(2) == 1, showLegacyGems = roll(2) == 1 } } end,
	function()
		local g, i = gem()
		local own = g and groups[g].gemList[i]
		if own and own.gemData then return { "add_gem", { groupIndex = g, nameSpec = own.gemData.name:gsub("(%a)%l+", "%1"):gsub(" ", "") } } end
	end,
	function()
		local id = pick(sorted(spec.nodes, function(node) return not node.alloc and node.path and #node.path <= 6 and node.type ~= "Mastery" and not node.isMultipleChoice end))
		if id then return { "tree_click", { id = id } } end
	end,
	function()
		local id = pick(sorted(spec.allocNodes, function(node) return node.type ~= "ClassStart" and node.type ~= "AscendClassStart" and #(node.depends or {}) <= 4 end))
		if id then return { "tree_click", { id = id } } end
	end,
	function()
		local id = pick(sorted(spec.allocNodes, function(node) return node.isAttribute end))
		if id then return { "switch_attribute", { id = id, attribute = roll(3) } } end
	end,
	function()
		local id = pick(sorted(spec.allocNodes, function(_, id) return (spec.tree.nodes[id] or {}).isMultipleChoiceVariant and spec.tree.nodes[id].options end))
		if id then return { "select_node_option", { id = id, option = pick(spec.tree.nodes[id].options).effectId } } end
	end,
	function()
		local id = pick(sorted(spec.nodes, function(node) return node.type == "Mastery" and node.masteryEffects and (node.alloc or node.path and #node.path <= 3) end))
		if id and spec.nodes[id].masteryEffects[1] then return { "select_mastery", { id = id, effect = pick(spec.nodes[id].masteryEffects).effect } } end
	end,
	function() if build.spec.undo[2] then return { "tree_undo" } end end,
	function() if build.spec.undo[2] then return { "tree_undo" } end end,
	function() return { "tree_redo" } end,
	function() return { "tree_redo" } end,
	function() return { "set_level", { level = roll(100) } } end,
	function() return { "set_level_auto", { auto = roll(2) == 1 } } end,
	function()
		local var = pick({ "usePowerCharges", "useFrenzyCharges", "useEnduranceCharges", "conditionLowLife", "conditionFullLife", "buffOnslaught", "conditionEnemyShocked", "conditionEnemyChilled", "conditionMoving" })
		return { "set_config", { var = var, value = roll(2) == 1 } }
	end,
	function() return { "set_config", { var = pick({ "enemyLevel", "enemyFireResist", "overridePowerCharges", "multiplierNearbyEnemies" }), value = roll(60) } } end,
	function() return { "set_config", { var = "enemyIsBoss", value = pick({ "None", "Boss", "Pinnacle" }) } } end,
	function() return { "add_custom_mod_block", { title = "Added" } } end,
	function() local list = configTab.configSets[configTab.activeConfigSetId].customModsList if list and list[1] then return { "set_custom_mod_block", { index = #list, text = "+" .. roll(50) .. " to maximum Life" } } end end,
	function() return { "set_notes", { text = "Note " .. roll(1000) } } end,
	function() if build.treeTab.specList[2] then return { "select_spec", { index = roll(#build.treeTab.specList) } } end end,
	function() return { "copy_spec", {} } end,
	function() if build.treeTab.specList[2] then return { "delete_spec", { index = roll(#build.treeTab.specList) } } end end,
	function()
		local names = __bridge.get_loadouts().loadouts
		if names[1] then return { "select_loadout", { name = pick(names) } } end
	end,
	function() return { "checkpoint", { label = "edits" } } end,
	function() return { "rollback", { label = "edits" } } end,
	function() return { "set_level", {} } end,
	function() return { "equip_item", { slot = "Helmet", itemId = 99999 } } end,
}
for _, kind in ipairs({ "item", "skill", "config" }) do
	edits[#edits + 1] = function()
		local list, active = sets(kind)
		local id = other(list, active)
		if id then return { "select_" .. kind .. "_set", { id = id } } end
	end
	edits[#edits + 1] = function() local _, active = sets(kind) return { "copy_" .. kind .. "_set", { id = active } } end
	edits[#edits + 1] = function()
		local list = sets(kind)
		local id = pick(list)
		local times = 0
		for _, one in ipairs(list) do times = times + (one == id and 1 or 0) end
		-- PoB cannot delete a set that a build file lists twice: it breaks every later save.
		if list[2] and times == 1 then return { "delete_" .. kind .. "_set", { id = id } } end
	end
end

for _ = 1, 40 do
	local call = pick(edits)()
	if call then return call end
end
return { "set_level", { level = roll(100) } }
