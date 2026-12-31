-- PoB's numbers for one item of the build: its totals, and the lines of the stats that move in each slot.
local id, only = ...
local build = launch.main.modes.BUILD
local ARRAY = debug.getmetatable(__bridge.list_slots().slots)
local function list(t) return setmetatable(t, ARRAY) end
local tab, calcs = build.itemsTab, build.calcsTab
local item = tab.items[id]
local calc, base = calcs:GetMiscCalculator()
local db, PLAYER = calcs.mainEnv.modDB, { actor = "player" }
local out = { inc = {}, base = {}, more = {}, flags = {}, stats = {}, slots = {}, active = false, fullLife = build.configTab.input.conditionFullLife and true or false }
local of = { FlaskEffect = PLAYER, IronFlaskEffect = PLAYER, MagicUtilityFlaskEffect = PLAYER, CharmEffect = PLAYER, MagicCharmEffect = PLAYER,
	TinctureEffect = PLAYER, MagicTinctureEffect = PLAYER, TinctureManaBurnRate = PLAYER, TinctureCooldownRecovery = PLAYER }
for name in ("FlaskDuration FlaskEffect IronFlaskEffect MagicUtilityFlaskEffect FlaskRecoveryRate FlaskLifeRecovery FlaskLifeRecoveryRate FlaskManaRecovery ManaRegen FlaskManaRecoveryRate FlaskChargesUsed LifeFlaskChargesUsed ManaFlaskChargesUsed FlaskChargesGained LifeFlaskChargesGained ManaFlaskChargesGained CharmDuration CharmEffect MagicCharmEffect TinctureEffect MagicTinctureEffect TinctureManaBurnRate TinctureCooldownRecovery"):gmatch("%S+") do
	out.inc[name] = db:Sum("INC", of[name], name)
end
for name in ("FlaskInstantRecovery LifeFlaskInstantRecovery ManaFlaskInstantRecovery FlaskChargesGenerated LifeFlaskChargesGenerated ManaFlaskChargesGenerated UtilityFlaskChargesGenerated IronFlaskChargesGeneratedOnWardBreak FlaskChargesGeneratedPerEmptyFlask FlaskChanceNotConsumeCharges TincturesNotInflictManaBurn"):gmatch("%S+") do
	out.base[name] = db:Sum("BASE", nil, name)
end
for name in ("FlaskLifeRecovery FlaskLifeRecoveryRate FlaskLifeRecoveryLowLife FlaskManaRecovery TinctureManaBurnRate"):gmatch("%S+") do
	out.more[name] = db:More(of[name], name)
end
for name in ("LifeFlaskDoesNotApply LifeFlaskAppliesToEnergyShield ManaRegenAppliesToFlaskMana ManaFlaskAppliesToLife LifeFlaskEffectNotRemoved ManaFlaskEffectNotRemoved"):gmatch("%S+") do
	out.flags[name] = db:Flag(nil, name) and true or false
end
for name in ("LifeRecoveryRateMod ManaRecoveryRateMod EnergyShieldRecoveryRateMod"):gmatch("%S+") do out.stats[name] = calcs.mainOutput[name] end
local function changes(after)
	local function run(stats, actor, a, b)
		local lines = list({})
		build:CompareStatList({ AddLine = function(_, _, text) lines[#lines + 1] = text end }, stats, actor, a, b, "")
		table.remove(lines, 1)
		return lines
	end
	local env = calcs.mainEnv
	local row = { full = after.FullDPS, combined = after.CombinedDPS, ehp = after.TotalEHP, player = run(build.displayStats, env.player, base, after) }
	if env.player.mainSkill.minion and base.Minion and after.Minion then row.minion = run(build.minionDisplayStats, env.minion, base.Minion, after.Minion) end
	return row
end
local function upvalue(f, name)
	for i = 1, 100 do
		local n, v = debug.getupvalue(f, i)
		if not n then return end
		if n == name then return v end
	end
end
local kind = item.base.flask and "Flask" or item.base.charm and "Charm" or item.base.tincture and "Tincture"
if kind then
	out.active = calcs.mainEnv[kind:lower() .. "s"][item] and true or false
	out.switched = changes(calc({ ["toggle" .. kind] = item }))
	return out
end
if only and weaponSetSlotName and tab.slots[only].weaponSet then only = weaponSetSlotName(only, calcs.mainEnv.weaponSet) end
local shapes, rebuilt = upvalue(tab.AddItemStatDifferences or print, "itemChangesPassiveTree"), upvalue(tab.AddItemStatDifferences or print, "buildSpecForJewelComparison")
-- The same slots in the same order as PoB: a calculation can change what a later one gives.
local set = weaponSetSlotName and calcs.mainEnv.weaponSet or not weaponSetSlotName and (tab.activeItemSet.useSecondWeaponSet and 2 or 1)
local function open(slot)
	return not slot.inactive and (not slot.weaponSet or slot.weaponSet == set) and (weaponSetSlotName and slot.weaponSet or slot.shown())
end
for name, slot in pairs(tab.slots) do
	if only == name or not only and tab:IsItemValidForSlot(item, name) and open(slot) then
		local worn = tab.items[slot.selItemId]
		local override = { repSlotName = name, repItem = item ~= worn and item or nil }
		if shapes and slot.nodeId and (shapes(worn) or shapes(item)) then override.spec = rebuilt(tab, slot, override.repItem) end
		out.slots[name] = changes(calc(override))
	end
end
return out
