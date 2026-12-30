-- Reversible edits for the open build, as { name, there = { method, params }, back = { method, params } }.
local build = launch.main.modes["BUILD"]
local out = {}
local function add(name, there, back) out[#out + 1] = { name = name, there = there, back = back } end

local leaf
for id, node in pairs(build.spec.nodes) do
	if not node.alloc and node.type == "Normal" and node.path and #node.path == 1 and not node.ascendancyName and not node.isMultipleChoice and (not leaf or id < leaf) then leaf = id end
end
if leaf then add("node", { "tree_click", { id = leaf } }, { "tree_click", { id = leaf } }) end

local level = build.characterLevel
add("level", { "set_level", { level = level > 1 and level - 1 or 2 } }, { "set_level", { level = level } })

for _, name in ipairs({ "Helmet", "Body Armour", "Gloves", "Boots", "Weapon 1" }) do
	local slot = build.itemsTab.slots[name]
	if slot and (slot.selItemId or 0) ~= 0 then
		add("item", { "unequip_item", { slot = name } }, { "equip_item", { slot = name, itemId = slot.selItemId } })
		break
	end
end

local index = build.mainSocketGroup
local group = build.skillsTab.socketGroupList[index]
for i = #(group and group.gemList or {}), 1, -1 do
	local gem = group.gemList[i]
	if gem.enabled and gem.gemData and gem.gemData.grantedEffect and gem.gemData.grantedEffect.support then
		add("gem", { "set_gem", { groupIndex = index, gemIndex = i, enabled = false } }, { "set_gem", { groupIndex = index, gemIndex = i, enabled = true } })
		break
	end
end

local set = build.configTab.configSets[build.configTab.activeConfigSetId]
local was = set.input.usePowerCharges
add("config", { "set_config", { var = "usePowerCharges", value = not was } }, { "set_config", { var = "usePowerCharges", value = was } })

add("automatic level", { "set_level_auto", { auto = true } }, { "set_level_auto", { auto = false } })

local attribute, choice, mastery
for id, node in pairs(build.spec.allocNodes) do
	if node.isAttribute and (not attribute or id < attribute) then attribute = id end
	local options = (build.spec.tree.nodes[id] or {}).isMultipleChoiceVariant and build.spec.tree.nodes[id].options
	if options and #options > 1 and (not choice or id < choice.id) then choice = { id = id, options = options } end
	if node.type == "Mastery" and #(node.masteryEffects or {}) > 1 and (not mastery or id < mastery.id) then mastery = { id = id, own = node.masteryEffects } end
end
if attribute then add("attribute", { "switch_attribute", { id = attribute, attribute = 1 } }, { "switch_attribute", { id = attribute, attribute = 2 } }) end
if choice then
	add("choice", { "select_node_option", { id = choice.id, option = choice.options[1].effectId } }, { "select_node_option", { id = choice.id, option = choice.options[2].effectId } })
end
if mastery then
	local chosen, other = build.spec.masterySelections[mastery.id]
	local taken = {}
	for _, effect in pairs(build.spec.masterySelections) do taken[effect] = true end
	for _, option in ipairs(mastery.own) do
		if not taken[option.effect] then other = option.effect break end
	end
	if chosen and other then
		add("mastery", { "select_mastery", { id = mastery.id, effect = other } }, { "select_mastery", { id = mastery.id, effect = chosen } })
	end
end
return out
