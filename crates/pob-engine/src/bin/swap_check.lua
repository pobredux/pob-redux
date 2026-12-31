local stats, slotName, raw = ...
local B = __bridge
local build = launch.main.modes["BUILD"]
local tab, spec, skills = build.itemsTab, build.spec, build.skillsTab

local function read()
	local output = build.calcsTab.mainOutput
	local function pick(from)
		local out = {}
		for _, stat in ipairs(stats) do out[stat] = tonumber(from[stat]) end
		return out
	end
	local main = build.calcsTab.mainEnv.player.mainSkill
	local nodes, groups = 0, 0
	for _ in pairs(spec.allocNodes) do nodes = nodes + 1 end
	for _ in ipairs(skills.socketGroupList) do groups = groups + 1 end
	return {
		player = pick(output),
		minion = output.Minion and pick(output.Minion) or nil,
		skill = main and main.activeEffect.grantedEffect.id,
		nodes = nodes,
		groups = groups,
		level = build.characterLevel,
	}
end

local before = read()
local mainPlace = build.mainSocketGroup
local group = skills.socketGroupList[mainPlace]
if not slotName then return { before = before } end
local slot = tab.slots[slotName]
local items, passives, sets = tab:CreateUndoState(), spec:CreateUndoState(), skills:CreateUndoState()
local wasEmpty = (slot.selItemId or 0) == 0
local auto, active = build.characterLevelAutoMode, {}
for name, s in pairs(tab.slots) do active[name] = s.active end
-- An auto level follows the passives in use, which is no part of the item change.
build.characterLevelAutoMode = false

local function weaponSets(g) return ("%s %s %s"):format(tostring(g.set1 ~= false), tostring(g.set2 ~= false), tostring(g.set3 ~= false)) end
local oldSets, worn = {}, {}
for _, g in ipairs(skills.socketGroupList) do oldSets[g] = weaponSets(g) end
for name, s in pairs(tab.slots) do worn[name] = s.selItemId or 0 end

local ok, result = pcall(function()
	if raw then
		B.equip_item_raw({ text = raw, slot = slotName })
	else
		B.equip_item({ slot = slotName, itemId = 0 })
	end
	-- PoB's item list also drops what the new item leaves no room for.
	tab:PopulateSlots()
	B.equip_item({ slot = slotName, itemId = tab.slots[slotName].selItemId })
	-- PoB keeps the main skill by its place in the list, so a group that goes away can hand its place to another skill.
	local at = isValueInArray(skills.socketGroupList, group)
	local moved = at and at ~= build.mainSocketGroup
	if moved then
		build.mainSocketGroup = at
		B.equip_item({ slot = slotName, itemId = tab.slots[slotName].selItemId })
	end
	-- The first calculation above may have followed it before the second one took it away.
	if not at and build.mainSocketGroup ~= mainPlace then
		build.mainSocketGroup = mainPlace
		B.equip_item({ slot = slotName, itemId = tab.slots[slotName].selItemId })
	end
	local after = read()
	after.moved = moved
	for _, g in ipairs(skills.socketGroupList) do
		if oldSets[g] and oldSets[g] ~= weaponSets(g) then after.side = "otherWeaponSet" end
	end
	for name, id in pairs(worn) do
		if name:match("^Weapon") and name ~= slotName and tab.slots[name].selItemId ~= id then after.side = "otherHandEmptied" end
	end
	__swapped = build.calcsTab.mainOutput
	after.filled = raw and wasEmpty and tab.slots[slotName].active or nil
	return after
end)

tab:RestoreUndoState(items)
for name, s in pairs(tab.slots) do
	s.active = active[name]
	if s.controls and s.controls.activate then s.controls.activate.state = s.active end
end
spec:RestoreUndoState(passives)
skills:RestoreUndoState(sets)
B.equip_item({ slot = slotName, itemId = tab.slots[slotName].selItemId })
build.characterLevelAutoMode = auto
return { before = before, real = ok and result or nil, error = not ok and tostring(result) or nil, restored = read() }
