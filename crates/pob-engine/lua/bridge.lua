-- JSON-facing method table over the live Path of Building state.
--
-- Every method takes one table of params (or nil) and returns a JSON-friendly
-- table. Arrays must be marked with `array()` so empty ones serialise as [].
-- Methods raise Lua errors for bad input; Rust turns those into error strings.
--
-- The method set started from pob-mcp's lua/pob_bridge.lua (same author, MIT).

local native = __native
local null = native.null
local ARRAY_MT = debug.getmetatable(native.array({}))
local function array(t)
	return setmetatable(t, ARRAY_MT)
end
local dkjson = require("dkjson")

local main = launch.main
local build = main.modes["BUILD"]
main.__reduxBuildGeneration = 0
main.notSupportedModTooltips = true
main.notSupportedTooltipText = " ^8(not calculated)"

-- PoB's sidebar rows carry only text. Feeding AddDisplayStatList one entry at
-- a time tags every row it appends with the entry's stat key and actor, which
-- is what the UI groups on; PoB's own spacer logic is unchanged by the split.
do
	local addStats = build.AddDisplayStatList
	build.AddDisplayStatList = function(self, statList, actor, actorName)
		local list = self.controls.statBox.list
		for _, statData in ipairs(statList) do
			local before = #list
			addStats(self, { statData }, actor, actorName)
			for i = before + 1, #list do
				list[i].stat = statData.stat or statData.labelStat
				list[i].actor = actorName
			end
		end
	end
end

local function frame()
	runCallback("OnFrame")
end

-- Tables, not locals: the main chunk is at LuaJIT's 200-local limit.
local nodeUtil, gemUtil, itemUtil, jewelUtil, gearUtil, cmpUtil, timelessUtil, partyUtil, plannerUtil, identityUtil, setUtil = {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}

-- Calcs owns socket and active selection; unsupported detail selectors follow the main skill.
local calcsSelection = {
	twins = {
		skillPart = "skillPartCalcs",
		skillStageCount = "skillStageCountCalcs",
		skillMineCount = "skillMineCountCalcs",
		skillMinion = "skillMinionCalcs",
		skillMinionItemSet = "skillMinionItemSetCalcs",
		skillMinionSkill = "skillMinionSkillCalcs",
		skillMinionSkillStatSetIndexLookup = "skillMinionSkillStatSetIndexLookupCalcs",
		statSet = "statSetCalcs",
	},
}

function calcsSelection.sync()
	if not build or not build.calcsTab or not build.skillsTab then return false end
	local changed = false
	-- Only non-default table-valued stat sets count as changed after PoB reloads them.
	local function set(t, key, value)
		if t[key] == value then return end
		if type(value) == "table" then
			if key == "statSetCalcs" then
				for id, idx in pairs(value) do
					if idx ~= 1 and (type(t[key]) ~= "table" or t[key][id] ~= idx) then changed = true end
				end
			end
		else
			changed = true
		end
		t[key] = value
	end
	for _, group in ipairs(build.skillsTab.socketGroupList or {}) do
		for _, gem in ipairs(group.gemList or {}) do
			for main, twin in pairs(calcsSelection.twins) do set(gem, twin, gem[main]) end
		end
	end
	return changed
end

function calcsSelection.startOnMainSkill()
	local changed = false
	local input = build.calcsTab.input
	local skillNumber = build.mainSocketGroup or 1
	if input.skill_number ~= skillNumber then
		input.skill_number = skillNumber
		changed = true
	end
	for _, group in ipairs(build.skillsTab.socketGroupList or {}) do
		local activeSkill = group.mainActiveSkill or 1
		if group.mainActiveSkillCalcs ~= activeSkill then
			group.mainActiveSkillCalcs = activeSkill
			changed = true
		end
	end
	return changed
end

-- Calcs follows a main skill change unless the Calcs toolbar picked something else.
function calcsSelection.setMainSocketGroup(index)
	local list = build.skillsTab.socketGroupList
	local input = build.calcsTab.input
	if list[tonumber(input.skill_number) or 1] == list[build.mainSocketGroup or 1] then input.skill_number = index end
	calcsSelection.rememberMain()
	build.mainSocketGroup = index
	calcsSelection.rememberMain()
end

function calcsSelection.setMainActiveSkill(group, index)
	if (group.mainActiveSkillCalcs or 1) == (group.mainActiveSkill or 1) then group.mainActiveSkillCalcs = index end
	group.mainActiveSkill = index
end

-- Mark the build dirty and run one frame: PoB rebuilds calc output, the
-- sidebar stat list and dependent tab state inside OnFrame.
local function refresh()
	calcsSelection.sync()
	-- Headless skill edits skip the controls that update the assignment counts.
	if build.skillsTab and build.skillsTab.UpdateGlobalGemCountAssignments then
		build.skillsTab:UpdateGlobalGemCountAssignments()
	end
	build.buildFlag = true
	build.modFlag = true
	local level = build.characterLevel
	frame()
	-- PoB sets an auto level after the calc that used the old one.
	if itemUtil.minionOwnSet() or build.characterLevel ~= level then
		build.buildFlag = true
		frame()
	end
end

local function ensureBuild(p)
	if p and p.generation ~= nil and p.generation ~= main.__reduxBuildGeneration then
		error("the build changed; paste the item again", 0)
	end
	if not build or not build.calcsTab or not build.calcsTab.mainOutput then
		error("no build is loaded; call new_build, load_build_xml or load_build_code first", 0)
	end
end

-- PoB's calculator repeats the Full DPS pass (one calc per included skill)
-- for every candidate while the build is in tree view, whatever the caller
-- asked for. Scoring that reads any other stat runs with the view switched
-- away for the duration.
local function withoutFullDPS(fn, ...)
	local mode = build.viewMode
	build.viewMode = "CALCS"
	local ok, a, b = pcall(fn, ...)
	build.viewMode = mode
	if not ok then
		error(a, 0)
	end
	return a, b
end

local function isScalar(v)
	local t = type(v)
	return t == "number" or t == "string" or t == "boolean"
end

local function opt(v)
	if v == nil then return null end
	return v
end

local function strArray(t)
	local out = array({})
	for i, v in ipairs(t or {}) do out[i] = tostring(v) end
	return out
end

-- A PoB tooltip as sized, colour-coded lines. `header` names the rarity art
-- PoB would frame it with (UNIQUE, RARE, MAGIC, NORMAL, RELIC, GEM); `font`
-- is set on the lines PoB draws in the game font ("FONTIN SC").
local function tooltipPayload(tt)
	local lines = array({})
	for _, l in ipairs(tt.lines) do
		lines[#lines + 1] = {
			size = l.size or 14,
			text = l.text or "",
			center = l.center == true,
			sep = (l.separatorImage ~= nil or l.text == nil) and true or false,
			font = opt(l.font),
		}
	end
	return {
		lines = lines,
		header = tt.tooltipHeader and tostring(tt.tooltipHeader):upper() or null,
		runic = tt.runicItem ~= nil,
		uniqueGem = tt.isUniqueGem == true,
	}
end

-- Which game this PoB is for. The two forks share their class and tab layout;
-- the differences the bridge has to bracket are keyed on this.
local GAME = (tostring(APP_NAME or ""):find("PoE2", 1, true) or tostring(liveTargetVersion or ""):match("^0_")) and "poe2" or "poe1"
local IS_POE2 = GAME == "poe2"

-- CalcSetup's addExtraSupports sets fromItem on the shared data.skills support, so it leaks into
-- every later build; PoB resets its caches through wipeGlobalCache, so restore the shipped flags there.
do
	local shipped = {}
	for id, ge in pairs(data.skills) do
		if ge.support then shipped[id] = ge.fromItem or false end
	end
	local wipe = wipeGlobalCache
	function wipeGlobalCache(...)
		for id, flag in pairs(shipped) do
			local ge = data.skills[id]
			if ge and (ge.fromItem or false) ~= flag then ge.fromItem = flag or nil end
		end
		return wipe(...)
	end
end

-- PoB finds a tree by its listed name, which carries a version prefix on an older tree, moves an unnamed item set to the first one, and errors on a {link} whose set was deleted.
do
	local getLoadout = build.GetLoadoutByName
	function build:GetLoadoutByName(name)
		local ok, found = pcall(getLoadout, self, name)
		local lo = ok and found or {}
		if not lo.specId then
			for i, spec in ipairs(self.treeTab.specList) do
				if (spec.title or "Default") == name then lo.specId = i break end
			end
		end
		if not lo.specId then return nil end
		lo.itemSetId = lo.itemSetId or self.itemsTab.activeItemSetId
		lo.skillSetId = lo.skillSetId or self.skillsTab.activeSkillSetId
		lo.configSetId = lo.configSetId or self.configTab.activeConfigSetId
		return lo
	end
end

-- PoE1's CountAllocNodes stops at the socket count; the weapon-set counts are PoE2's.
local function countAllocNodes(spec)
	local used, ascUsed, secAscUsed, sockets, ws1, ws2, ws3 = spec:CountAllocNodes()
	return used or 0, ascUsed or 0, secAscUsed or 0, sockets or 0, ws1 or 0, ws2 or 0, ws3 or 0
end

-- Same arithmetic as buildMode:EstimatePlayerProgress: a point buys a node in every weapon set, so only the largest set costs points.
function nodeUtil.passivePointsSpent(used, ws1, ws2, ws3)
	return used - (ws1 + ws2 + ws3 - math.max(ws1, ws2, ws3))
end

-- Set III passives keep set III open after the node that granted it is removed, as in PoB's point count.
function itemUtil.weaponSetCount()
	if not IS_POE2 or not build.itemsTab.GetWeaponSetCount then return 2 end
	local _, _, _, _, _, _, ws3 = countAllocNodes(build.spec)
	return math.max(build.itemsTab:GetWeaponSetCount(), ws3 > 0 and 3 or 2)
end

-- PoB's gem data has no character level requirement (grantedEffect levels all
-- report levelRequirement 0), only a `Tier`. Skill/spirit gems follow the 1-20
-- ladder; support gems use Uncut Support Gem 1-5 drop levels; lineage supports
-- are Tier 0 endgame drops.
gemUtil.GEM_TIER_LEVEL = { 1, 3, 6, 10, 14, 18, 22, 26, 31, 36, 41, 46, 52, 58, 64, 66, 72, 78, 84, 90 }
gemUtil.SUPPORT_TIER_LEVEL = { 1, 16, 33, 45, 55 }
gemUtil.LINEAGE_REQ_LEVEL = 65

function gemUtil.isLineageSupport(gemData)
	if not IS_POE2 or not gemData then return false end
	local ge = gemData.grantedEffect
	return (ge and ge.isLineage == true) or (gemData.tags and gemData.tags.lineage == true) or false
end

function gemUtil.gemReqLevel(tier, gemData)
	if not IS_POE2 then
		local lv = gemData and gemData.grantedEffect and gemData.grantedEffect.levels and gemData.grantedEffect.levels[1]
		return lv and lv.levelRequirement or nil
	end
	local ge = gemData and gemData.grantedEffect
	if ge and ge.support then
		if gemUtil.isLineageSupport(gemData) or not tier then return gemUtil.LINEAGE_REQ_LEVEL end
		return gemUtil.SUPPORT_TIER_LEVEL[tier]
	end
	return tier and gemUtil.GEM_TIER_LEVEL[tier] or nil
end

-- PoB drops the game's spirit gem flag; skill gems are cut at odd levels and spirit gems at even ones.
function gemUtil.uncutGem(gemData)
	local tier = IS_POE2 and gemData and gemData.Tier or 0
	if tier < 1 then return nil end
	local kind = gemData.grantedEffect.support and "Support" or tier % 2 == 0 and "Spirit" or "Skill"
	return string.format("Uncut %s Gem (Level %d)", kind, tier)
end

function gemUtil.effectiveGemReqLevel(gem)
	local gd = gem and gem.gemData
	local ge = gd and gd.grantedEffect
	local tier = gd and gd.Tier and gd.Tier > 0 and gd.Tier or nil
	local tierReq = gemUtil.gemReqLevel(tier, gd) or 0
	local lvlReq = ge and ge.levels and ge.levels[gem.level] and ge.levels[gem.level].levelRequirement or 0
	return math.max(tierReq, lvlReq), tierReq, lvlReq
end

function gemUtil.gemBaseSockets(tier)
	if not tier or tier < 1 then return nil end
	if tier >= 20 then return 5 end
	if tier >= 15 then return 4 end
	if tier >= 10 then return 3 end
	return 2
end

gemUtil.ATTR_BY_COLOR = { [1] = "Str", [2] = "Dex", [3] = "Int" }

-- The attribute a gem's colour stands for. Supports have no requirement of
-- their own; each one socketed adds 5 to a build-wide source for its colour.
function gemUtil.gemAttr(gemData)
	local ge = gemData and gemData.grantedEffect
	return ge and gemUtil.ATTR_BY_COLOR[ge.color] or nil
end

-- The highest gem level the character level allows: gem levels carry their
-- own character level requirement (grantedEffect.levels[i].levelRequirement).
function gemUtil.usableGemLevel(gemData, charLevel)
	local ge = gemData and gemData.grantedEffect
	local max = gemData and gemData.naturalMaxLevel or 1
	if not ge or not ge.levels then return math.max(1, max) end
	local best = 1
	for i = 1, math.max(1, max) do
		local lv = ge.levels[i]
		if lv and (lv.levelRequirement or 0) <= (charLevel or 100) then best = i end
	end
	return best
end

-- What a gem asks of the character at one gem level, by PoB's own formula.
-- gemData.reqStr/reqDex/reqInt are attribute weightings (100 = pure), not
-- requirements; the requirement comes from the gem level's level requirement.
-- PoE1's calcLib takes (level, isSupport, multi); PoE2's (level, multi, isSupport).
function gemUtil.gemStatRequirement(level, multi, isSupport)
	if IS_POE2 then return calcLib.getGemStatRequirement(level, multi, isSupport) end
	return calcLib.getGemStatRequirement(level, isSupport, multi)
end

function gemUtil.gemRequirements(gemData, gemLevel)
	local ge = gemData and gemData.grantedEffect
	local lv = ge and ge.levels and ge.levels[gemLevel]
	local charLevel = lv and lv.levelRequirement or 0
	local isSupport = ge and ge.support or false
	return {
		level = charLevel,
		str = gemUtil.gemStatRequirement(charLevel, gemData.reqStr or 0, isSupport),
		dex = gemUtil.gemStatRequirement(charLevel, gemData.reqDex or 0, isSupport),
		int = gemUtil.gemStatRequirement(charLevel, gemData.reqInt or 0, isSupport),
	}
end

-- Skills the game hands out rather than sells as gems: default weapon attacks
-- (Mace Strike, Bow Shot), Raise Shield, and skills unique items grant. PoB
-- gives them tier 0 because no uncut gem makes them. They can still carry
-- supports, so the game lists them among the character's skills.
function gemUtil.grantedGemNote(gemData)
	if not gemData or gemData.Tier ~= 0 then return nil end
	local ge = gemData.grantedEffect
	if ge and ge.support then return nil end
	local variant = gemData.variantId or ""
	if variant == "PlayerDefaultUnarmed" then return "default attack with empty hands, not a gem" end
	if variant:find("^PlayerDefault") then
		return "default attack of " .. tostring(gemData.weaponRequirements or "the weapon") .. "; comes with the weapon, not a gem"
	end
	if gemData.weaponRequirements then
		return "comes with " .. tostring(gemData.weaponRequirements) .. ", not a gem"
	end
	return "granted by an item or effect, not a gem"
end

-- SkillsTab's slot.corruptLevel.shown; PoE1's SkillsTab has no corruption control.
function gemUtil.corruptible(gem)
	if not IS_POE2 then return false end
	local active = gem.grantedEffect or gem.gemData and gem.gemData.grantedEffect
	if gem.fromItem or gem.fromTree or active and (active.fromItem or active.fromTree) then return false end
	local list = gem.gemData and gem.gemData.grantedEffectList or { gem.grantedEffect }
	for n, ge in ipairs(list) do
		if not ge.support and not ge.hideFromSideBar and (not ge.hasGlobalEffect or gem["enableGlobal" .. n]) then
			return true
		end
	end
	return false
end

-- PoB leaves the "{0}" in "Spectre: {0}" and "Companion: {0}" until the library has a minion to name.
function gemUtil.skillDisplayName(activeSkill)
	local ok, name = pcall(build.calcsTab.calcs.getActiveSkillDisplayName, activeSkill)
	local ge = activeSkill.activeEffect and activeSkill.activeEffect.grantedEffect
	name = (ok and name) or (ge and ge.name)
	return name and name:gsub("%s*:?%s*{0}", ""):match("^%s*(.-)%s*$") or nil
end

function gemUtil.weaponSets(group)
	if not IS_POE2 or group.mercenary then return null end
	local tab = build.skillsTab
	local locked = tab:IsSocketGroupWeaponSetLocked(group)
	local sets, shown, usable = array({}), {}, {}
	for set = 1, build.itemsTab:GetWeaponSetCount() do
		local on = group["set" .. set] ~= false
		shown["set" .. set] = on
		usable[set] = locked and on or not locked and tab:IsSocketGroupWeaponSetValid(group, set)
	end
	-- PoB corrects the sets of a group its Skills tab shows; opening a build or item set leaves them as stored.
	if not locked and not group.forcedBoth then tab:ApplySocketGroupWeaponSetValidity(shown, usable) end
	for set, ok in ipairs(usable) do
		sets[set] = { set = set, on = shown["set" .. set], usable = ok }
	end
	return { sets = sets, lock = locked and "item" or group.forcedBoth and "spirit" or null }
end

function gemUtil.setWeaponSets(group, list)
	local info = gemUtil.weaponSets(group)
	if info == null then error("this skill has no weapon sets to choose", 0) end
	if info.lock == "item" then error("this skill comes from a weapon and only works in that weapon's set", 0) end
	if info.lock == "spirit" then error("this skill reserves Spirit in every weapon set, so it stays in all of them", 0) end
	local wanted = {}
	for _, set in ipairs(type(list) == "table" and list or {}) do
		local entry = info.sets[tonumber(set)]
		if not entry then error("unknown weapon set " .. tostring(set), 0) end
		if not entry.usable then error("this skill cannot be used with the weapons in set " .. entry.set, 0) end
		wanted[entry.set] = true
	end
	if not next(wanted) then error("a skill needs at least one weapon set", 0) end
	for _, entry in ipairs(info.sets) do group["set" .. entry.set] = wanted[entry.set] == true end
end

-- SkillsTab:Draw does this for the group on show, and a headless frame draws nothing. `true` checks every group.
function gemUtil.dropUnusableSets(group)
	if IS_POE2 and build.skillsTab:ReconcileSocketGroupWeaponSets(build.calcsTab.mainEnv, group) then refresh() end
end

function gemUtil.isBarePunch(group)
	return group.source == "Default Attack" and #group.gemList == 1 and group.gemList[1].skillId == "MeleeUnarmedPlayer"
end

function gemUtil.attackForms(group)
	local forms = data.characterShapeShiftBasicSkills
	if not forms or group.source ~= "Default Attack" or not group.gemList[1] then return null end
	local list, current = array({}), false
	for _, gem in ipairs(forms) do
		if gem then
			local on = group.gemList[1].skillId == gem.grantedEffectId
			current = current or on
			list[#list + 1] = { skillId = gem.grantedEffectId, name = gem.name, on = on }
		end
	end
	return current and list or null
end

function gemUtil.setAttackForm(group, wanted)
	local forms = gemUtil.attackForms(group)
	if forms == null then error("only a Talisman's default attack has forms to choose", 0) end
	local names = {}
	for _, form in ipairs(forms) do
		if form.skillId == wanted or form.name:lower() == tostring(wanted):lower() then
			if form.on then return end
			local old = group.gemList[1]
			group.gemList[1] = { skillId = form.skillId, nameSpec = form.name, level = old.level, quality = old.quality, enabled = true, count = 1, enableGlobal1 = true, enableGlobal2 = true, fromItem = true }
			group.mainActiveSkill, group.mainActiveSkillCalcs = 1, 1
			return
		end
		names[#names + 1] = form.name
	end
	error("unknown attack form " .. tostring(wanted) .. "; choose " .. table.concat(names, ", "), 0)
end

-- Where an item-granted socket group comes from. Such a group cannot be
-- removed or re-socketed; it leaves with the item.
function gemUtil.grantedBy(group)
	if not group.source then return null end
	local src = tostring(group.source)
	if src == "Default Attack" then
		local slot = group.slot and build.itemsTab.slots[group.slot]
		local weapon = slot and build.itemsTab.items[slot.selItemId]
		return { kind = "attack", item = opt(weapon and (weapon.title or weapon.name)), node = null, slot = opt(group.slot), source = src, sources = null }
	end
	local item = group.sourceItem
	local itemName = item and (item.name or item.title) or src:match("^Item:%d+:(.+)$")
	local node = group.sourceNode
	local nodeName = node and node.dn or node and node.name
	if not nodeName and src:match("^Tree:") then
		local n = build.spec and build.spec.nodes[tonumber(src:match("^Tree:(%d+)"))]
		nodeName = n and (n.dn or n.name)
	end
	-- PoB also synthesises groups for mechanics ("Thorns", "Explode") so it can
	-- show their damage; those have no item or node behind them.
	local kind = itemName and "item" or nodeName and "node" or "mechanic"
	local sources = kind == "mechanic" and gemUtil.mechanicSources(group) or null
	return { kind = kind, item = opt(itemName), node = opt(nodeName), slot = opt(group.slot), source = src, sources = sources }
end

-- PoB's SkillsTab isGeneratedSourceGem: the source rewrites this gem's level and quality on every calc.
function gemUtil.isGenerated(group, index)
	return index == 1 and (group.source or group.sourceItem or group.sourceNode) ~= nil
end

-- CalcSetup's getGrantedSkillLevel lowers an item's skill to the level the character level and attributes allow.
function gemUtil.levelCap(gem)
	local gd = gem.gemData
	local grants = tonumber(gem.sourceLevel)
	if not (gem.fromItem and grants and gd and gd.grantedEffect) or (tonumber(gem.level) or grants) >= grants then return null end
	local levelData = gd.grantedEffect.levels[grants]
	local reqLevel = levelData and levelData.levelRequirement or 0
	local output = build.calcsTab.mainOutput or {}
	local charLevel = build.characterLevel or 1
	local needs = array({})
	if reqLevel > charLevel then needs[#needs + 1] = { stat = "level", need = reqLevel, have = charLevel } end
	for _, attr in ipairs({ "Str", "Dex", "Int" }) do
		local need = calcLib.getGemStatRequirement(reqLevel, gd["req" .. attr], false)
		local have = math.max(math.floor((tonumber(output[attr]) or 0) + 0.5), 0)
		if need > have then needs[#needs + 1] = { stat = attr, need = need, have = have } end
	end
	return { grants = grants, needs = needs }
end

function gemUtil.sourceOf(src)
	src = tostring(src or "")
	local id, name = src:match("^Item:(%d+):(.+)$")
	if id then
		local item = build.itemsTab.items[tonumber(id)]
		return item and (item.title or item.name) or name, "item", item and item.rarity
	end
	local nodeId = tonumber(src:match("^Tree:(%d+)$"))
	if nodeId then
		local node = build.spec and build.spec.nodes[nodeId]
		return node and node.dn or null, "node"
	end
	local skillId = src:match("^Skill:(.+)$")
	if skillId then return data.skills[skillId] and data.skills[skillId].name or skillId, "skill" end
	return src ~= "" and src or null, "other"
end

-- PoB records explosion sources but not Thorns sources; this mirrors its modDBHasThornsDamage check.
function gemUtil.mechanicSources(group)
	local list, seen = array({}), {}
	local function add(name, kind, rarity)
		if name == nil or name == null or seen[name] then return end
		seen[name] = true
		list[#list + 1] = { name = name, kind = kind, rarity = opt(rarity) }
	end
	if group.explodeSources then
		for _, s in pairs(group.explodeSources) do
			if s.dn then add(s.dn, "node") else add(s.title or s.name, "item", s.rarity) end
		end
	elseif group.source == "Thorns" and ModFlag.Thorns then
		local stats = { "PhysicalMin", "PhysicalMax", "FireMin", "FireMax", "ColdMin", "ColdMax", "LightningMin", "LightningMax", "ChaosMin", "ChaosMax" }
		local env = build.calcsTab.mainEnv
		local db = env and env.modDB
		while db do
			for _, stat in ipairs(stats) do
				for _, mod in ipairs(db.mods[stat] or {}) do
					if mod.type == "BASE" and bit.band(mod.flags or 0, ModFlag.Thorns) ~= 0 then add(gemUtil.sourceOf(mod.source)) end
				end
			end
			db = db.parent
		end
		for _, other in ipairs(build.skillsTab.socketGroupList) do
			if other.source ~= "Thorns" and other.enabled ~= false then
				for _, gem in ipairs(other.gemList) do
					local effect = gem.enabled ~= false and data.skills[gem.skillId]
					if effect and effect.grantsThornsDamage then add(effect.name, "skill") end
				end
			end
		end
	end
	table.sort(list, function(a, b) return a.name < b.name end)
	return list
end

function gemUtil.requirementSummary()
	local o = build.calcsTab.mainOutput or {}
	local env = build.calcsTab and build.calcsTab.mainEnv
	local modDB = env and env.modDB
	local omniReq = modDB and select(2, pcall(function() return modDB:Flag(nil, "OmniscienceRequirements") end)) == true
	local out = {}
	local attrs = omniReq and { "Omni", "Str", "Dex", "Int" } or { "Str", "Dex", "Int" }
	for _, attr in ipairs(attrs) do
		local need = o["Req" .. attr] or 0
		local have = o[attr] or 0
		local src = o["Req" .. attr .. "Item"]
		local from = null
		if type(src) == "table" then
			if src.source == "Item" and src.sourceItem then
				from = string.format("item %s (%s)", src.sourceItem.name or "?", src.sourceSlot or "")
			elseif src.source == "Gem" and src.sourceGem then
				from = string.format("gem %s %d", src.sourceGem.nameSpec or "?", src.sourceGem.level or 0)
			elseif src.source == "Support Gems" then
				from = string.format("%d %s support gems (5 each, one shared source)", math.floor((src[attr] or 0) / 5), attr)
			else
				from = tostring(src.source)
			end
		end
		out[attr:lower()] = { need = need, have = have, met = have >= need, from = from }
	end
	local level = build.characterLevel or 1
	local need, from = 0, null
	local overLevel = array({})
	for _, slot in ipairs(build.itemsTab.orderedSlots) do
		local item = not slot.inactive and (not slot.nodeId or build.spec.allocNodes[slot.nodeId]) and build.itemsTab.items[slot.selItemId or 0]
		local req = item and item.requirements and tonumber(item.requirements.level)
		if req and req > need then need, from = req, string.format("item %s (%s)", item.name or "?", slot.slotName) end
		if req and req > level then
			overLevel[#overLevel + 1] = { kind = "item", name = item.name or "?", slot = slot.slotName, need = req }
		end
	end
	for gi, group in ipairs(build.skillsTab.socketGroupList) do
		local slot = group.slot and build.itemsTab.slots[group.slot]
		if group.enabled ~= false and not (slot and slot.inactive) then
			for _, gem in ipairs(group.gemList or {}) do
				if gem.enabled ~= false and gem.gemData then
					local req = gemUtil.effectiveGemReqLevel(gem)
					local label = string.format("gem %s %d", gem.gemData.name or gem.nameSpec or "?", gem.level or 0)
					if req > need then need, from = req, label end
					if req > level then
						local tier = gem.gemData.Tier and gem.gemData.Tier > 0 and gem.gemData.Tier or nil
						overLevel[#overLevel + 1] = {
							kind = (gem.gemData.grantedEffect and gem.gemData.grantedEffect.support) and "support" or "skill",
							name = gem.gemData.name or gem.nameSpec or "?",
							group = gi,
							gemLevel = gem.level or 0,
							tier = opt(tier),
							lineage = gemUtil.isLineageSupport(gem.gemData) or nil,
							need = req,
						}
					end
				end
			end
		end
	end
	out.level = { need = need, have = level, met = level >= need, from = from }
	out.overLevel = overLevel
	return out
end

-- Skills that need no keypress once set up: persistent buffs stay on, triggers
-- and meta gems fire from their own condition. Warcries carry PoB's `trigger`
-- tag because they exert attacks, but the player still presses them.
local POE1_TOGGLE_BUFFS = {
	["Righteous Fire"] = true,
	["Righteous Fire of Arcane Devotion"] = true,
	["Blood Rage"] = true,
	["Arctic Armour"] = true,
	["Tempest Shield"] = true,
	["Petrified Blood"] = true,
}

function gemUtil.gemPressClass(gemData, activeSkill)
	if not IS_POE2 then
		-- PoE1 gems carry no persistent or meta tags; the calculated skill types say the same.
		if activeSkill and activeSkill.skillData and (activeSkill.skillData.triggeredByAutoexertion or activeSkill.skillData.SupportedByAutoexertion) then
			return "trigger"
		end
		if activeSkill and activeSkill.effectList then
			for _, eff in ipairs(activeSkill.effectList) do
				local n = eff.grantedEffect and eff.grantedEffect.name
				if n == "Automation" or n == "Autoexertion" then return "trigger" end
			end
		end
		local name = (activeSkill and activeSkill.activeEffect and activeSkill.activeEffect.grantedEffect and activeSkill.activeEffect.grantedEffect.name)
			or (gemData and gemData.name)
		if name and POE1_TOGGLE_BUFFS[name] then return "persistent" end
		local types = activeSkill and activeSkill.skillTypes or (gemData and gemData.grantedEffect and gemData.grantedEffect.skillTypes)
		if not types then return "active" end
		if types[SkillType.Triggered] then return "trigger" end
		if types[SkillType.HasReservation] or types[SkillType.Stance] then return "persistent" end
		return "active"
	end
	local tags = gemData and gemData.tags
	if not tags then return "active" end
	if tags.warcry then return "active" end
	if tags.meta then return "meta" end
	if tags.trigger then return "trigger" end
	if tags.persistent then return "persistent" end
	return "active"
end

-- Quest passive points are campaign progress, not level, so this is the total
-- available once an act is finished. PoE1: PoB's own act table (Build.lua),
-- 23 points over ten acts; killing the bandits adds 1 through ExtraPoints.
local POE1_ACTS = {
	{ level = 1, questPoints = 0 }, { level = 12, questPoints = 2 }, { level = 22, questPoints = 4 },
	{ level = 32, questPoints = 6 }, { level = 40, questPoints = 7 }, { level = 44, questPoints = 9 },
	{ level = 50, questPoints = 12 }, { level = 54, questPoints = 15 }, { level = 60, questPoints = 18 },
	{ level = 64, questPoints = 20 }, { level = 67, questPoints = 23 },
}

-- Area levels of the PoE2 quests that give passive points, two points each.
local POE2_QUEST_LEVELS = { 10, 12, 21, 28, 34, 44, 47, 51, 56, 59, 63, 64 }

local function questPointsForLevel(level, extra)
	extra = extra or 0
	if not IS_POE2 then
		local act = 1
		while POE1_ACTS[act + 1] and level >= POE1_ACTS[act + 1].level do act = act + 1 end
		-- The kill-all bandit point is in ExtraPoints from level 1, but Build.lua only counts it after Act 2.
		local input = build and build.configTab and build.configTab.input or {}
		local bandit = input.bandit or (build and build.bandit)
		local killAll = bandit ~= "Oak" and bandit ~= "Kraityn" and bandit ~= "Alira"
		local function extraAt(a) return extra - ((killAll and a <= 2) and 1 or 0) end
		local high = math.min(act + 1, #POE1_ACTS)
		return POE1_ACTS[act].questPoints, POE1_ACTS[high].questPoints, extraAt(act), extraAt(high)
	end
	-- Players run a few levels either side of a quest's area level, so a level only brackets the points.
	local low, high = 0, 0
	for _, areaLevel in ipairs(POE2_QUEST_LEVELS) do
		if areaLevel <= level - 3 then low = low + 2 end
		if areaLevel <= level + 3 then high = high + 2 end
	end
	-- Claimed after the campaign and not by everyone, so it only raises the top of the range.
	local out = build and build.calcsTab and build.calcsTab.mainOutput
	local optional = level >= 65 and out and out.OptionalExtraPoints or 0
	return low, high, extra, extra + optional
end

function gemUtil.expectedAscendancy(level)
	if IS_POE2 then
		if level >= 75 then return 8
		elseif level >= 60 then return 6
		elseif level >= 38 then return 4
		elseif level >= 22 then return 2 end
		return 0
	end
	if level >= 75 then return 8
	elseif level >= 68 then return 6
	elseif level >= 55 then return 4
	elseif level >= 33 then return 2 end
	return 0
end

function gemUtil.stageLimits(level)
	level = math.max(1, math.min(100, math.floor(tonumber(level) or (build and build.characterLevel) or 1)))
	local o = build and build.calcsTab and build.calcsTab.mainOutput or {}
	local questLow, questHigh, extraLow, extraHigh = questPointsForLevel(level, o.ExtraPoints or 0)
	local out = {
		characterLevel = level,
		passivePointsMin = math.max(0, level - 1) + questLow + extraLow,
		passivePointsMax = math.max(0, level - 1) + questHigh + extraHigh,
		maxAscendancyPoints = gemUtil.expectedAscendancy(level),
		recommendedItemLevel = math.min(level, IS_POE2 and 82 or 86),
	}
	if IS_POE2 then
		local maxSkillTier, maxSupportTier = 1, 1
		for t, req in ipairs(gemUtil.GEM_TIER_LEVEL) do
			if req <= level then maxSkillTier = t end
		end
		for t, req in ipairs(gemUtil.SUPPORT_TIER_LEVEL) do
			if req <= level then maxSupportTier = t end
		end
		out.maxSkillGemTier = maxSkillTier
		out.maxSupportTier = maxSupportTier
		out.lineageSupportsAvailable = level >= gemUtil.LINEAGE_REQ_LEVEL
		out.baseSupportSockets = gemUtil.gemBaseSockets(maxSkillTier) or 2
		out.jewellerOrbsAvailable = level >= 25
		out.expectedQuestSpirit = level >= 55 and 100 or (level >= 35 and 60 or (level >= 10 and 30 or 0))
	end
	return out
end

local function decodeCode(code)
	code = code:gsub("%s+", ""):gsub("-", "+"):gsub("_", "/")
	local ok, decoded = pcall(common.base64.decode, code)
	if not ok or not decoded then
		error("failed to base64-decode build code", 0)
	end
	local xml = Inflate(decoded)
	if not xml or xml == "" then
		error("build code did not inflate to XML", 0)
	end
	return xml
end

local function encodeCode(xml)
	local deflated = Deflate(xml)
	if not deflated or deflated == "" then
		error("deflate failed", 0)
	end
	return common.base64.encode(deflated):gsub("+", "-"):gsub("/", "_")
end

local M = {}

-- PoB counts outputRevision from 1 in every build. Callers cache by `rev`, so theirs carries on from the last build's.
M._revision = { base = 0 }
function M._revision.now()
	return M._revision.base + (build and build.outputRevision or 0)
end

-- ---------------------------------------------------------------------------
-- Meta
-- ---------------------------------------------------------------------------

M.ping = function()
	return { ok = true, buildLoaded = (build.calcsTab ~= nil and build.calcsTab.mainOutput ~= nil) }
end

-- Lua heap in MB, as it stands; `gc` runs a full collection first.
M.mem = function()
	return { mb = math.floor(collectgarbage("count") / 1024) }
end

M.gc = function()
	collectgarbage("collect")
	return M.mem()
end

-- The engine thread calls this while no request is waiting; true asks for another call. `hold` only takes the work off the frames.
M.idle_step = function(p)
	if p and p.hold then return itemUtil.holdItemDb() end
	return itemUtil.stepItemDb()
end

M.version = function()
	return {
		game = GAME,
		pobVersion = launch.versionNumber,
		pobBranch = opt(launch.versionBranch),
		treeVersions = strArray(treeVersionList),
		latestTreeVersion = latestTreeVersion,
		previewTreeVersions = (function()
			local list = array({})
			for _, v in ipairs(treeVersionList) do
				if treeVersions[v].preview then list[#list + 1] = v end
			end
			return list
		end)(),
		liveTargetVersion = liveTargetVersion,
		userPath = main.userPath,
		buildPath = main.buildPath,
	}
end

M.take_clipboard = function()
	local t = __clipboard
	__clipboard = nil
	return { text = opt(t) }
end

M.set_paste = function(p)
	__paste = p and p.text or nil
	return { ok = true }
end

M.refresh = function()
	ensureBuild()
	refresh()
	return { rev = M._revision.now() }
end

M.build_rev = function()
	return { rev = M._revision.now(), build = build and tostring(build) or null, game = GAME }
end

-- ---------------------------------------------------------------------------
-- Build lifecycle
-- ---------------------------------------------------------------------------

-- Which checkpoints rollback may restore. `build` changes with every build opened; `root` stays when a tool opened it.
M._scope = { build = 0, root = 0 }

-- A build PoB rejects leaves its emptied tree tab behind, which breaks the next build's Init.
local function openBuild(path, name, xml)
	-- PoB stops reading a tree at an empty URL element, which Mobalytics codes carry; the nodes attribute holds the tree.
	if xml then
		xml = xml:gsub("<URL>%s*</URL>", ""):gsub("<URL%s*/>", "")
		-- Solved Exile writes tags with nested braces and rune ids, which PoB's item reader takes for mod text.
		xml = xml:gsub("{stats:%b{}}", ""):gsub("Rune ID: ([^\r\n]*)\r?\n", function(id)
			local rune = __rune_ids[id:match("[^/]+$")]
			return rune and "Rune: " .. rune .. "\n" or ""
		end)
	end
	gearUtil.endOptimiserRuns()
	local before = build and main.mode == "BUILD" and build.calcsTab and build.calcsTab.mainOutput
		and { xml = build:SaveDB("code"), path = build.dbFileName or false, name = build.buildName, unsaved = build.unsaved }
	local reason
	local showMessage = main.OpenMessagePopup
	main.OpenMessagePopup = function(_, title, msg) reason = msg or title end
	launch.promptMsg = nil
	M._revision.base = M._revision.now()
	main:SetMode("BUILD", path, name, xml)
	local ok, err = pcall(frame)
	main.OpenMessagePopup = showMessage
	main.__reduxBuildGeneration = main.__reduxBuildGeneration + 1
	build = main.modes["BUILD"]
	if not ok or launch.promptMsg or main.mode ~= "BUILD" or not (build.calcsTab and build.calcsTab.mainOutput) then
		local prompt = launch.promptMsg and tostring(launch.promptMsg):match("^%^1Error:\n\n%^0([^\n]*)")
		prompt = prompt and prompt:gsub("%^x%x%x%x%x%x%x", ""):gsub("%^%d", ""):gsub("^In 'OnFrame': ", "")
		local damaged = prompt and prompt:match("^Error parsing '[^']*': (.+)")
		local message = reason or (not ok and tostring(err))
			or (damaged and "This build is damaged, so Path of Building cannot read it (" .. damaged .. ")")
			or (prompt ~= "" and prompt)
			or "Path of Building could not open this build"
		launch.promptMsg = nil
		build.treeTab, build.spec = nil, nil
		if before then
			main:SetMode("BUILD", before.path, before.name, before.xml)
			frame()
			build = main.modes["BUILD"]
			if not before.unsaved then build:ResetModFlags() end
			frame()
		end
		error(message:gsub("%s*\n%s*", " "), 0)
	end
	M._scope = { build = main.__reduxBuildGeneration, root = main.__reduxBuildGeneration }
	build.__reduxFileModified = path and native.file_modified_ms(path) or nil
	setUtil.dropRepeats()
	M._health.state()
	M._overview.state()
	M._path.load()
	calcsSelection.loadMains()
	local changed = calcsSelection.startOnMainSkill()
	if calcsSelection.sync() then changed = true end
	local unsaved = build.unsaved
	if itemUtil.minionOwnSet() then changed = true end
	if M._questFlags.apply() then changed = true end
	-- PoB sets an auto level after the calc that used the saved one.
	if build.calcsTab.mainEnv.modDB.multipliers.Level ~= build.characterLevel then changed = true end
	if changed then
		refresh()
		if not unsaved then
			build:ResetModFlags()
			frame()
		end
	end
	return M.get_build()
end

M.new_build = function(p)
	p = p or {}
	local classId, ascendClassId, secondaryId = nil, nil, nil
	local wantClass = p.classId ~= nil and p.classId or p.class
	local wantAsc = p.ascendClassId ~= nil and p.ascendClassId or p.ascendancy
	local wantSec = p.secondaryAscendClassId ~= nil and p.secondaryAscendClassId or p.bloodline
	if wantClass ~= nil or wantAsc ~= nil or wantSec ~= nil then
		local tree = (build and build.spec and build.spec.tree) or main:LoadTree(latestTreeVersion)
		if wantClass ~= nil and tostring(wantClass) ~= "" then
			local n = tonumber(wantClass)
			if n and tree.classes[n] then
				classId = n
			else
				local q = tostring(wantClass):lower()
				for cid, cd in pairs(tree.classes) do
					if cd.name and cd.name:lower() == q then classId = cid break end
				end
			end
			if classId == nil then
				error(string.format("Unknown class %s; list_classes gives the valid names and ids.", tostring(wantClass)), 0)
			end
		end
		if wantAsc ~= nil and tostring(wantAsc) ~= "" then
			local q = tostring(wantAsc):lower()
			local n = tonumber(wantAsc)
			if q == "none" or n == 0 then
				ascendClassId = 0
			elseif classId ~= nil then
				local sub = tree.classes[classId].classes or {}
				if n and sub[n] then
					ascendClassId = n
				else
					for aid, ad in pairs(sub) do
						if aid ~= 0 and ad.name and ad.name:lower() == q then ascendClassId = aid break end
					end
				end
				if ascendClassId == nil then
					error(string.format("Unknown ascendancy %s for %s; list_classes gives the valid names and ids.", tostring(wantAsc), tree.classes[classId].name or tostring(classId)), 0)
				end
			else
				for cid, cd in pairs(tree.classes) do
					for aid, ad in pairs(cd.classes or {}) do
						if aid ~= 0 and ad.name and ad.name:lower() == q then
							classId = cid
							ascendClassId = aid
							break
						end
					end
					if ascendClassId ~= nil then break end
				end
				if ascendClassId == nil then
					error(string.format("Unknown ascendancy %s; pass class too or check list_classes.", tostring(wantAsc)), 0)
				end
			end
		end
		if wantSec ~= nil and tostring(wantSec) ~= "" and tree.alternate_ascendancies then
			local n = tonumber(wantSec)
			local q = tostring(wantSec):lower()
			if q == "none" or n == 0 then
				secondaryId = 0
			elseif n and tree.alternate_ascendancies[n] then
				secondaryId = n
			else
				for sid, sd in pairs(tree.alternate_ascendancies) do
					if sid ~= 0 and sd.name and sd.name:lower() == q then secondaryId = sid break end
				end
			end
			if secondaryId == nil then
				error(string.format("Unknown bloodline %s; list_classes gives secondaryAscendancies.", tostring(wantSec)), 0)
			end
		end
	end
	openBuild(false, (p.name and tostring(p.name) ~= "" and tostring(p.name)) or "Unnamed build")
	if classId ~= nil or ascendClassId ~= nil or secondaryId ~= nil then
		M.select_class({ classId = classId, ascendClassId = ascendClassId, secondaryAscendClassId = secondaryId, resetTree = true })
	end
	if not p.withoutRewards and M._rewards.start(build.spec) then
		build.spec:ResetUndo()
		local unsaved = build.unsaved
		refresh()
		if not unsaved then
			build:ResetModFlags()
			frame()
		end
	end
	if p.level ~= nil then
		local lvl = tonumber(p.level)
		if lvl then
			build.characterLevel = math.max(1, math.min(100, math.floor(lvl)))
			build.characterLevelAutoMode = false
			build.configTab:BuildModList()
			refresh()
		end
	end
	return M.get_build()
end

M.load_build_xml = function(p)
	if not p or type(p.xml) ~= "string" or p.xml == "" then
		error("params.xml is required", 0)
	end
	-- `path` keeps the build attached to its file, for a snapshot of a saved
	-- build restored at startup.
	local path = type(p.path) == "string" and p.path ~= "" and p.path or false
	-- Unsaved edits win; a clean snapshot gives way to a file changed since the snapshot's stamp of it.
	if path and type(p.fileModified) == "number" and p.unsaved ~= true then
		local modified = native.file_modified_ms(path)
		if modified and modified ~= p.fileModified then
			local ok, info = pcall(M.load_build_file, { path = path })
			if ok then return info end
		end
	end
	local info = openBuild(path, p.name or "Imported build", p.xml)
	if type(p.unsaved) ~= "boolean" then return info end
	if p.unsaved then build.modFlag = true else build:ResetModFlags() end
	-- The old stamp shows auto-save that the file changed after this work was last saved.
	if path and p.unsaved and type(p.fileModified) == "number" then build.__reduxFileModified = p.fileModified end
	frame()
	return M.get_build()
end

M.load_build_code = function(p)
	if not p or type(p.code) ~= "string" or p.code == "" then
		error("params.code is required", 0)
	end
	return M.load_build_xml({ xml = decodeCode(p.code), name = p.name })
end

-- Which game a share code is for, without loading it, so the app can switch
-- game first when a code from the other one is pasted.
M.code_game = function(p)
	if not p or type(p.code) ~= "string" or p.code == "" then error("params.code is required", 0) end
	local xml = decodeCode(p.code)
	local game = null
	if xml then
		if xml:find("<PathOfBuilding2[%s>]") then game = "poe2"
		elseif xml:find("<PathOfBuilding[%s>]") then game = "poe1" end
	end
	return { game = game }
end

M.load_build_file = function(p)
	if not p or type(p.path) ~= "string" then
		error("params.path is required", 0)
	end
	local name = p.path:match("([^/\\]+)%.xml$") or p.path:match("([^/\\]+)$")
	return openBuild(p.path, name)
end

-- params: { method, params }; the user did not pick this build, so rollback can still return to the one it replaces.
M.open_for_tool = function(p)
	local root = M._scope.root
	local ok, info = pcall(M[p.method], p.params)
	M._scope.root = root
	if not ok then error(info, 0) end
	info.checkpointScope = root
	return info
end

-- `native` leaves the build as it was. PoB's own save reads every item again from its text, which can change the item.
M.save_build_xml = function(p)
	ensureBuild()
	if p and p.native then
		local items, texts = build.itemsTab.items, {}
		for _, item in pairs(items) do
			texts[item] = item.raw
			item.BuildAndParseRaw = function(self) self.raw = self:BuildRaw() end
		end
		local ok, xml = pcall(M._later.save, build, "code")
		for _, item in pairs(items) do item.BuildAndParseRaw, item.raw = nil, texts[item] end
		if not ok then error(xml, 0) end
		return { xml = xml, fileModified = null, unsaved = build.unsaved == true }
	end
	return { xml = build:SaveDB("code"), fileModified = build.__reduxFileModified or null, unsaved = build.unsaved == true }
end

-- For the native engine: an edit leaves PoB's Calcs pass and item calculator until something reads them.
M._later = { fields = { calcsEnv = true, calcsOutput = true, miscCalculator = true }, reads = 0 }

-- What a finished calculation may correct in the saved build.
function M._later.selection()
	local out = {}
	local function add(value) out[#out + 1] = type(value) == "table" and "table" or tostring(value) end
	add(build.calcsTab.input.skill_number)
	for _, group in ipairs(build.skillsTab.socketGroupList) do
		add(group)
		add(group.mainActiveSkill or 1)
		add(group.mainActiveSkillCalcs)
		for _, gem in ipairs(group.gemList) do
			for _, twin in pairs(calcsSelection.twins) do add(gem[twin]) end
		end
	end
	return table.concat(out, ",")
end

function M._later.leave(tab)
	local later = M._later
	local class = getmetatable(tab)
	if tab == later.tab then class = later.class end
	later.tab, later.class = tab, class
	for field in pairs(later.fields) do tab[field] = nil end
	local inner = class.__index
	setmetatable(tab, { __index = function(t, key)
		if later.fields[key] then
			later.reads = later.reads + 1
			later.calculate()
			return rawget(t, key)
		end
		if type(inner) == "function" then return inner(t, key) end
		return inner[key]
	end })
end

-- PoB drops its Thorns group and adds it again while it calculates other skills, so its place depends on every calculation.
function M._later.whole()
	for _, group in ipairs(build.skillsTab.socketGroupList) do
		if group.source == "Thorns" then build.__reduxThorns = true end
	end
	return build.__reduxThorns == true
end

-- The skills of a default attack that PoB lists only once its Impale sources were listed.
function M._later.uninspected(group)
	if M._later.sources ~= build or group.source ~= "Default Attack" or group.displaySkillList and group.displaySkillList[1] then return nil end
	local env, found = build.calcsTab.mainEnv, nil
	for _, skill in ipairs(env.player.activeSkillList) do
		if skill.socketGroup == group and (found or getImpaleSourceId(skill, env, skill.activeEffect.statSet.index)) then
			found = found or {}
			found[#found + 1] = skill
		end
	end
	return found
end

-- A selection the Calcs pass would move: a later edit can make it valid again and hide that PoB moved it.
function M._later.misplaced()
	local skillsTab, index = build.skillsTab, build.calcsTab.input.skill_number or 1
	local group = skillsTab.socketGroupList[index]
	if not group then return index > 1 end
	if group.mercenary or skillsTab.IsCallMercenaryGroup and skillsTab:IsCallMercenaryGroup(group) then return true end
	local listed = group.displaySkillList and #group.displaySkillList or 0
	return listed > 0 and (group.mainActiveSkillCalcs or 1) > listed
end

-- True when PoB's corrections changed what a save holds.
function M._later.finish()
	local later = M._later
	later.calculate()
	if later.sources == build then
		local before = later.selection()
		setUtil.impaleSources()
		later.changed = later.changed or before ~= later.selection()
	end
	local changed = later.changed == true
	later.sources, later.changed = nil, nil
	return changed
end

function M._later.restore()
	local later = M._later
	local tab = later.tab
	if not tab then return nil end
	setmetatable(tab, later.class)
	later.tab, later.class = nil, nil
	tab.GetMiscCalculator = nil
	return tab
end

function M._later.calculate()
	local later = M._later
	local tab = later.restore()
	if not tab or tab ~= build.calcsTab then return end
	local before = later.selection()
	tab.calcsEnv = tab.calcs.buildOutput(build, "CALCS")
	tab.calcsOutput = tab.calcsEnv.player.output
	tab.miscCalculator = { tab.calcs.getMiscCalculator(build) }
	build.configTab.calcFunc, build.configTab.calcBase = tab:GetMiscCalculator()
	later.changed = later.changed or before ~= later.selection()
end

-- PoB calculates every skill after the main one only to warn of a cost its pool cannot pay.
M._later.cost = {
	pools = { Mana = "ManaUnreserved", Life = "LifeUnreserved", ES = "EnergyShield", Ward = IS_POE2 and "Ward" or nil, Rage = "Rage", ManaPercent = "ManaUnreservedPercent", LifePercent = "LifeUnreservedPercent" },
	converts = { ManaCostAsLifeCost = "Life", BaseManaCostAsLifeCost = "Life", HybridManaAndLifeCost_Life = "Life", ManaCostAsEnergyShieldCost = "ES", WardCostAsPercentOfLifeCost = "Ward", WardCostAsPercentOfManaCost = "Ward" },
	swaps = { CostLifeInsteadOfMana = "Life", SpellCostESInsteadOfMana = "ES", CostESInsteadOfManaOrLife = "ES" },
	gates = { Condition = true, ActorCondition = true, SkillType = true, SkillName = true, SkillId = true, SkillPart = true, SlotName = true, StatThreshold = true, MultiplierThreshold = true, GlobalEffect = true },
	unknown = { CostRageInsteadOfSouls = true, EternalLife = true },
}

function M._later.cost.names(name)
	return name:find("Cost") and not name:find("^Soul") or name == "SupportManaMultiplier" or M._later.cost.unknown[name]
end

-- What modifiers can add to a skill's costs at most, whatever their conditions; false when that is unknown.
function M._later.cost.add(sum, mod)
	local cost, name, value = M._later.cost, mod.name, mod.value
	if cost.unknown[name] then return false end
	if cost.swaps[name] then sum.into[cost.swaps[name]] = sum.into[cost.swaps[name]] + 1 return true end
	local efficiency = name:find("CostEfficiency$")
	if not (efficiency or cost.converts[name] or name == "SupportManaMultiplier" or name:find("Cost$") or name:find("CostBase$") or name:find("CostNoMult$") or name:find("CostOverride$")) then return true end
	if type(value) ~= "number" then return false end
	if (efficiency and -value or value) <= 0 then return true end
	for _, tag in ipairs(mod) do
		if not cost.gates[tag.type] then return false end
	end
	if efficiency then
		if mod.type == "INC" then sum.efficiency = sum.efficiency + value / 100 else sum.moreEfficiency = sum.moreEfficiency * (1 + value / 100) end
	elseif cost.converts[name] then
		sum.into[cost.converts[name]] = sum.into[cost.converts[name]] + value / 100
	elseif name == "SupportManaMultiplier" then
		sum.support = sum.support * (1 + value / 100)
	elseif mod.type == "INC" then
		sum.inc = sum.inc + value / 100
	elseif mod.type == "MORE" then
		sum.more = sum.more * (1 + value / 100)
	elseif mod.type == "BASE" or mod.type == "OVERRIDE" then
		local resource = name:match("^Base(.-)CostOverride$") or name:match("^(.-)CostBase$") or name:match("^(.-)CostNoMult$") or name:match("^(.-)Cost$")
		sum.flat[resource] = (sum.flat[resource] or 0) + value
	end
	return true
end

function M._later.cost.read(sum, store)
	local cost = M._later.cost
	while store do
		if store.mods then
			local known = cost.stores[store]
			if known == nil then
				known = {}
				for name, list in pairs(store.mods) do
					if cost.names(name) then
						for _, mod in ipairs(list) do known[#known + 1] = mod end
					end
				end
				cost.stores[store] = known
			end
			for _, mod in ipairs(known) do
				if not cost.add(sum, mod) then return false end
			end
		else
			for _, mod in ipairs(store) do
				if cost.names(mod.name) and not cost.add(sum, mod) then return false end
			end
		end
		store = store.parent
	end
	return true
end

-- True when the skill's costs stay at or below half of every pool, so that PoB's pass finds nothing to warn of.
function M._later.cost.payable(env, skill)
	local cost, group, output = M._later.cost, skill.socketGroup, env.player.output
	if skill == env.player.mainSkill then return false end
	local base = skill.activeEffect.grantedEffectLevel.cost
	if IS_POE2 then
		if not group or (env.configInput.impaleSource or "") ~= "" then return false end
		-- A skill of the other weapon set has its own environment, and the first of them lists that set's skills.
		local here = group.usingSkillSet == env.weaponSet
		if not (base and next(base)) then return here or cost.listed[group.usingSkillSet] == true end
		if not here then return false end
	end
	if skill.actor ~= env.player or skill.skillTypes[SkillType.ReservationBecomesCost] then return false end
	local sum = { flat = {}, inc = 0, more = 1, support = 1, efficiency = 0, moreEfficiency = 1, into = { Life = 0, ES = 0, Ward = 0 } }
	if not cost.read(sum, skill.skillModList) then return false end
	local efficiency = (1 + sum.efficiency) * sum.moreEfficiency
	if efficiency < 0.1 then return false end
	local all, most = sum.flat[""] or 0, {}
	for _, resource in ipairs({ "Mana", "Life", "ES", "Ward", "Rage", "ManaPercent", "LifePercent" }) do
		local flat = base and base[resource] and base[resource] / data.costs[resource].Divisor or 0
		flat = flat + (sum.flat[resource] or 0) + all
		most[resource] = flat > 0 and (flat * sum.support + 2) * (1 + sum.inc) * sum.more / efficiency + 2 or 0
	end
	most.LifePercent = most.LifePercent + most.ManaPercent * sum.into.Life
	most.Life = most.Life + most.Mana * sum.into.Life
	most.ES = most.ES + (most.Mana + most.Life) * sum.into.ES
	most.Ward = most.Ward + (most.Mana + most.Life) * sum.into.Ward
	for resource, pool in pairs(cost.pools) do
		if (output[pool] or 0) < 2 * most[resource] then return false end
	end
	return true
end

-- The Impale source list reads the calculation of every skill.
function M._later.cost.calculate()
	local cost = M._later.cost
	local skipped, env = cost.skipped, build.calcsTab.mainEnv
	cost.skipped = nil
	if not skipped or skipped.env ~= env then return end
	local lists = {}
	for _, group in ipairs(build.skillsTab.socketGroupList) do lists[group] = group.displaySkillList end
	for _, skill in ipairs(skipped) do
		local uuid = cacheSkillUUID(skill, env)
		if not GlobalCache.cachedData.MAIN[uuid] then build.calcsTab.calcs.buildActiveSkill(env, "MAIN", skill, uuid, nil, nil, env.impaleSource) end
	end
	for group, list in pairs(lists) do group.displaySkillList = list end
end

function M._later.cost.leave(owner, buildOutput)
	local cost, calcs = M._later.cost, build.calcsTab.calcs
	local buildActiveSkill, calcFullDPS = calcs.buildActiveSkill, calcs.calcFullDPS
	local last, skipped, inner, ranSet, dueSet = false, {}, false, nil, nil
	cost.stores, cost.listed = {}, {}
	calcs.calcFullDPS = function(...)
		local full = calcFullDPS(...)
		last = true
		return full
	end
	calcs.buildActiveSkill = function(env, mode, skill, ...)
		if last and not inner and mode == "MAIN" and cost.payable(env, skill) then
			skipped.env, skipped[#skipped + 1] = env, skill
			local group = IS_POE2 and skill.socketGroup
			-- The skill's own calculation picks its group as the main one, which corrects the group's chosen skill.
			if group and group.displaySkillList[1] then group.mainActiveSkill = math.min(#group.displaySkillList, group.mainActiveSkill or 1) end
			if group then dueSet, ranSet = group.usingSkillSet, ranSet or env.weaponSet end
			return
		end
		local outer = inner
		inner = true
		local out = buildActiveSkill(env, mode, skill, ...)
		inner = outer
		local set = mode == "MAIN" and skill.socketGroup and skill.socketGroup.usingSkillSet
		if set then cost.listed[set], ranSet, dueSet = true, set, nil end
		return out
	end
	local ok, env = pcall(buildOutput, owner, "MAIN")
	calcs.buildActiveSkill, calcs.calcFullDPS = buildActiveSkill, calcFullDPS
	-- Tree nodes keep the modifiers of the weapon set that was calculated last.
	if ok and dueSet and dueSet ~= ranSet then buildActiveSkill(env, "MAIN", table.remove(skipped), nil, nil, nil, env.impaleSource) end
	cost.stores, cost.listed, cost.skipped = nil, nil, ok and skipped or nil
	if not ok then error(env, 0) end
	if skipped[1] then env.player.output.EnergyShieldProtectsMana = env.modDB:Flag(nil, "EnergyShieldProtectsMana") end
	return env
end

-- PoB puts item limit warnings on the environment before this one and leaves the Calcs pass to repeat them.
function M._later.main(owner, old, buildOutput)
	local kept, found = old.itemWarnings, {}
	old.itemWarnings = found
	local ok, env = pcall(M._later.cost.leave, owner, buildOutput)
	old.itemWarnings = kept
	if not ok then error(env, 0) end
	for name, list in pairs(found) do env.itemWarnings[name] = env.itemWarnings[name] or list end
	return env
end

M.finish_calculation = function()
	return { changed = M._later.finish(), reads = M._later.reads }
end

-- params: { method, params }; an edit that recalculates only what the sidebar shows.
M.edit_sidebar_first = function(p)
	local tab = build and build.calcsTab
	if not tab or not tab.calcs or tab.displayData or build.viewMode == "CALCS" or build.controls.breakdown.pinned then
		return { result = opt(M[p.method](p.params)), later = false }
	end
	local later, calcs, moved = M._later, tab.calcs, false
	local buildOutput, getMiscCalculator, buildAll = calcs.buildOutput, calcs.getMiscCalculator, tab.BuildOutput
	calcs.buildOutput = function(owner, mode)
		if later.skip and mode == "CALCS" then return { player = { output = {} } } end
		if later.skip and tab.mainEnv then return later.main(owner, tab.mainEnv, buildOutput) end
		return buildOutput(owner, mode)
	end
	calcs.getMiscCalculator = function(owner)
		if not later.skip then return getMiscCalculator(owner) end
	end
	tab.BuildOutput = function(self, ...)
		later.skip, later.sources = not later.whole(), nil
		if not later.skip then later.restore() end
		local ok, err = pcall(buildAll, self, ...)
		local skipped = later.skip
		later.skip = false
		if not ok then error(err, 0) end
		if later.whole() then
			if skipped then
				later.restore()
				wipeGlobalCache()
				buildAll(self, ...)
			end
			return
		end
		later.leave(self)
		-- PoB's frame asks once, right after the calculation, only to keep it for its own Config tab.
		self.GetMiscCalculator = function() self.GetMiscCalculator = nil end
		moved = later.misplaced()
	end
	local ok, result = pcall(M[p.method], p.params)
	calcs.buildOutput, calcs.getMiscCalculator, tab.BuildOutput = buildOutput, getMiscCalculator, nil
	if moved then later.calculate() end
	if not ok then error(result, 0) end
	return { result = opt(result), later = M._later.tab ~= nil }
end

M._later.entities = { ["<"] = "&lt;", [">"] = "&gt;", ["&"] = "&amp;", ["'"] = "&apos;", ['"'] = "&quot;" }

-- Writes the same text as PoB's own ComposeXML.
function M._later.compose(root)
	local entities, tabs, frag, n = M._later.entities, { [0] = "" }, { '<?xml version="1.0" encoding="UTF-8"?>\n' }, 1
	for i = 1, 12 do tabs[i] = tabs[i - 1] .. "\t" end
	local function escape(text)
		return text:find("[<>&'\"]") and (text:gsub("[<>&'\"]", entities)) or text
	end
	local function write(node, level)
		local indent = tabs[level] or string.rep("\t", level)
		local head = indent .. "<" .. node.elem
		local keys = {}
		for key, value in pairs(node.attrib or keys) do
			if value then keys[#keys + 1] = key end
		end
		table.sort(keys)
		for i, key in ipairs(keys) do keys[i] = " " .. key .. '="' .. escape(node.attrib[key]) .. '"' end
		n = n + 1
		frag[n] = head .. table.concat(keys) .. (node[1] and ">\n" or "/>\n")
		if not node[1] then return end
		for _, child in ipairs(node) do
			if type(child) == "table" then
				write(child, level + 1)
			else
				n = n + 1
				frag[n] = (tabs[level + 1] or string.rep("\t", level + 1)) .. escape(child) .. "\n"
			end
		end
		n = n + 1
		frag[n] = indent .. "</" .. node.elem .. ">\n"
	end
	write(root, 0)
	return table.concat(frag)
end

-- The build without PoB's own results, which the native engine does not read.
function M._later.save(self, name)
	local xml, compose = common.xml, common.xml.ComposeXML
	local stats, extra, minion = self.displayStats, self.extraSaveStats, self.minionDisplayStats
	local waits = M._later.tab == self.calcsTab
	self.displayStats, self.extraSaveStats, self.minionDisplayStats, xml.ComposeXML = {}, {}, {}, M._later.compose
	if waits then rawset(self.calcsTab, "calcsOutput", {}) end
	local ok, text = pcall(self.SaveDB, self, name)
	if waits then rawset(self.calcsTab, "calcsOutput", nil) end
	self.displayStats, self.extraSaveStats, self.minionDisplayStats, xml.ComposeXML = stats, extra, minion, compose
	if not ok then error(text, 0) end
	return text
end

-- Replace the passive trees from a `<Tree>` section of build XML, leaving
-- items, skills and config as they are. Worker engines take this instead of
-- a full reload when a save differs from what they hold only in that
-- section; PoB loads the section the same way inside Build:Init.
M.sync_tree = function(p)
	ensureBuild()
	if not p or type(p.xml) ~= "string" or p.xml == "" then
		error("params.xml is required", 0)
	end
	local doc, err = common.xml.ParseXML(p.xml)
	if err or not doc or not doc[1] or doc[1].elem ~= "Tree" then
		error("sync_tree: expected a <Tree> section" .. (err and (": " .. tostring(err)) or ""), 0)
	end
	if build.treeTab:Load(doc[1], build.dbFileName) then
		error("sync_tree: PoB rejected the tree section", 0)
	end
	build.treeTab:PostLoad()
	refresh()
	return { rev = M._revision.now() }
end

M.save_build_code = function()
	ensureBuild()
	return { code = encodeCode(build:SaveDB("code")) }
end

M.build_file_code = function(p)
	if not p or type(p.path) ~= "string" then
		error("params.path is required", 0)
	end
	local f = io.open(p.path, "r")
	if not f then error("could not read " .. p.path, 0) end
	local xml = f:read("*a")
	f:close()
	if not xml:find("<" .. (IS_POE2 and "PathOfBuilding2" or "PathOfBuilding") .. "[%s>]") then
		error("that file is not a " .. (IS_POE2 and "Path of Exile 2" or "Path of Exile 1") .. " build", 0)
	end
	return { code = encodeCode(xml) }
end

M.save_build_file = function(p)
	ensureBuild()
	local path = p and p.path or build.dbFileName
	if not path then
		error("build has no file name; pass params.path", 0)
	end
	if type(path) ~= "string" or not (path:match("^[/\\]") or path:match("^%a:[/\\]")) then
		error("the build file path must be absolute: " .. tostring(path), 0)
	end
	if p and p.auto then
		if p.generation ~= main.__reduxBuildGeneration or not build.unsaved then return { skipped = "current" } end
		if native.file_modified_ms(path) ~= build.__reduxFileModified then return { skipped = "changed" } end
	end
	local xml = build:SaveDB(path)
	if not xml then
		error("could not serialize " .. path, 0)
	end
	local ok, err = pcall(native.save_build_file, path, xml)
	if not ok then error("could not write " .. path .. ": " .. tostring(err), 0) end
	if p and p.path then
		build.dbFileName = path
		build.buildName = path:match("([^/\\]+)%.xml$") or build.buildName
	end
	build.__reduxFileModified = native.file_modified_ms(path)
	build:ResetModFlags()
	frame()
	local result = { ok = true, path = build.dbFileName, unsaved = build.unsaved == true }
	if p and p.snapshot == true then
		result.snapshot = { xml = xml, fileModified = build.__reduxFileModified or null, unsaved = result.unsaved }
		result.generation = main.__reduxBuildGeneration
		result.rev = M._revision.now()
	end
	return result
end

-- Rename the open build. PoB ties the name to the file, so a saved build's
-- file moves with it (the same folder, the new name); unsaved changes stay
-- in memory and the next Save writes to the new path.
M.set_build_name = function(p)
	ensureBuild()
	local name = p and type(p.name) == "string" and p.name:gsub("^%s+", ""):gsub("%s+$", "") or ""
	if name == "" then error("params.name is required", 0) end
	if name:find("[\\/:%*%?\"<>|%c]") then error("a build name cannot contain \\ / : * ? \" < > |", 0) end
	local old = build.dbFileName
	if old then
		local dir = old:match("^(.*[/\\])[^/\\]+$") or ""
		local new = dir .. name .. ".xml"
		if new ~= old then
			local exists = io.open(new, "r")
			if exists then
				exists:close()
				error("a build named " .. name .. " already exists in that folder", 0)
			end
			local f = io.open(old, "r")
			if f then
				f:close()
				local ok, err = os.rename(old, new)
				if not ok then error("could not rename the build file: " .. tostring(err), 0) end
			end
			build.dbFileName = new
		end
	end
	build.buildName = name
	frame()
	return M.get_build()
end

-- For a file already moved on disk; a reload would drop unsaved changes.
M.set_build_file = function(p)
	ensureBuild()
	local path = p and p.path
	if type(path) ~= "string" or not (path:match("^[/\\]") or path:match("^%a:[/\\]")) then
		error("params.path must be an absolute path", 0)
	end
	build.dbFileName = path
	build.buildName = path:match("([^/\\]+)%.xml$") or build.buildName
	frame()
	return M.get_build()
end

M.get_build = function()
	ensureBuild()
	local spec = build.spec
	local out = build.calcsTab.mainOutput
	-- Same arithmetic as buildMode:EstimatePlayerProgress.
	local used, ascUsed, secAscUsed, socketsUsed, ws1, ws2, ws3 = countAllocNodes(spec)
	local extra = out and out.ExtraPoints or 0
	local extraWs = out and out.PassivePointsToWeaponSetPoints or 0
	local points = {
		used = nodeUtil.passivePointsSpent(used, ws1, ws2, ws3),
		max = IS_POE2 and (99 + (build.maxWeaponSets or 0) + extra + (out and out.OptionalExtraPoints or 0)) or (99 + 23 + extra),
		ascUsed = ascUsed,
		ascMax = 8,
		weaponSet1Used = ws1,
		weaponSet2Used = ws2,
		weaponSet3Used = ws3,
		weaponSetCount = itemUtil.weaponSetCount(),
		weaponSetMax = (build.maxWeaponSets or 0) + extraWs,
		socketsUsed = socketsUsed or 0,
		requiredLevelText = opt(build.controls.pointDisplay and build.controls.pointDisplay.req),
		act = opt(type(build.Act) == "number" and (build.Act == build.maxActs and "Endgame" or "Act " .. build.Act) or build.Act),
	}
	return {
		points = points,
		name = build.buildName,
		file = type(build.dbFileName) == "string" and build.dbFileName or null,
		level = build.characterLevel,
		levelAuto = build.characterLevelAutoMode == true,
		classId = spec.curClassId,
		className = spec.curClassName,
		ascendClassId = spec.curAscendClassId,
		ascendClassName = opt(spec.curAscendClassName),
		-- PoE1 only; PoE2 trees carry no alternate ascendancies.
		secondaryAscendClassId = spec.curSecondaryAscendClassId or 0,
		secondaryAscendClassName = opt(spec.curSecondaryAscendClassName),
		mainSocketGroup = build.mainSocketGroup,
		treeVersion = spec.treeVersion,
		rev = M._revision.now(),
		generation = main.__reduxBuildGeneration,
		checkpointScope = M._scope.root,
		unsaved = build.unsaved == true,
		findingsRev = M._health.rev,
		title = __window_title,
		targetVersion = build.targetVersion,
		characterLinked = type(build.importTab.lastCharacterHash) == "string" and build.importTab.lastCharacterHash ~= "",
	}
end

-- ---------------------------------------------------------------------------
-- Stats
-- ---------------------------------------------------------------------------

-- Stat keys as callers tend to write them: "life", "fire_resist",
-- "lightning resistance". Matched against the real keys with case, spaces and
-- underscores ignored, and a few common words mapped onto PoB's spelling.
local STAT_ALIASES = { resistance = "resist", res = "resist", dps = "dps", ehp = "totalehp", hp = "life", strength = "str", dexterity = "dex", intelligence = "int" }
local function resolveStatKey(output, key)
	if output[key] ~= nil then return key end
	local words = {}
	for w in tostring(key):lower():gmatch("[^%s_%-]+") do words[#words + 1] = STAT_ALIASES[w] or w end
	local norm = table.concat(words)
	if norm == "resist" then return nil end
	local best
	for k in pairs(output) do
		if type(k) == "string" and isScalar(output[k]) then
			local kn = k:lower()
			if kn == norm then return k end
			if not best and (kn == norm .. "resist" or kn == "total" .. norm or kn == norm .. "mod") then best = k end
		end
	end
	return best
end

M.get_stats = function(p)
	ensureBuild()
	local output = build.calcsTab.mainOutput
	local stats = {}
	if p and p.fields then
		local unknown = {}
		for _, key in ipairs(p.fields) do
			local minionKey = type(key) == "string" and key:match("^Minion%.(.+)$")
			local source = output
			if minionKey then source = output.Minion end
			local real = type(source) == "table" and resolveStatKey(source, minionKey or key)
			if minionKey then
				stats[key] = real and isScalar(source[real]) and source[real] or null
			elseif real then
				stats[key] = isScalar(output[real]) and output[real] or null
				if real ~= key then stats[real] = stats[key] end
			else
				stats[key] = null
				unknown[#unknown + 1] = tostring(key)
			end
		end
		if #unknown > 0 then
			return {
				stats = stats,
				rev = M._revision.now(),
				unknown = strArray(unknown),
				hint = "these keys do not exist; call list_stat_keys for the real names (Life, FireResist, ColdResist, LightningResist, ChaosResist, TotalEHP, CombinedDPS, Str, Dex, Int)",
			}
		end
	else
		for key, value in pairs(output) do
			if isScalar(value) then
				stats[key] = value
			end
		end
	end
	return { stats = stats, rev = M._revision.now() }
end

M.list_stat_keys = function()
	ensureBuild()
	local keys = array({})
	for key, value in pairs(build.calcsTab.mainOutput) do
		if isScalar(value) then
			keys[#keys + 1] = key
		end
	end
	table.sort(keys)
	return { keys = keys }
end

-- PoB ignores the <OverviewStats> section and drops it when it saves the build.
M._overview = { COLUMNS = { "offence", "resources", "resists", "defences" }, MAX = 6, RENAMED = IS_POE2 and { Darkness = "Nightguard", ReservedDarkness = "ReservedNightguard" } or {} }

function M._overview.clean(list)
	local out, seen = {}, {}
	for _, key in ipairs(type(list) == "table" and list or {}) do
		key = M._overview.RENAMED[key] or key
		if type(key) == "string" and (key:match("^[%w_]+$") or key:match("^Minion%.[%w_]+$")) then
			if not seen[key] and #out < M._overview.MAX then
				seen[key] = true
				out[#out + 1] = key
			end
		end
	end
	return out
end

function M._overview.state()
	local state = build.__reduxOverview
	-- PoB reuses the build table across loads; Build:Init gives each load a new xmlSectionList.
	if not state or build.__reduxOverviewIn ~= build.xmlSectionList then
		state = {}
		for _, node in ipairs(build.xmlSectionList or {}) do
			if type(node) == "table" and node.elem == "OverviewStats" then
				for _, child in ipairs(node) do
					local a = type(child) == "table" and child.elem == "Column" and child.attrib
					if a and type(a.id) == "string" then
						local keys = {}
						for key in tostring(a.stats or ""):gmatch("[^,]+") do keys[#keys + 1] = key end
						state[a.id] = M._overview.clean(keys)
					end
				end
			end
		end
		build.__reduxOverview, build.__reduxOverviewIn = state, build.xmlSectionList
	end
	if build.savers then
		build.savers.OverviewStats = next(state) and {
			Save = function(_, xml)
				for _, id in ipairs(M._overview.COLUMNS) do
					if state[id] then xml[#xml + 1] = { elem = "Column", attrib = { id = id, stats = table.concat(state[id], ",") } } end
				end
			end,
		} or nil
	end
	return state
end

function M._overview.columns()
	local state = M._overview.state()
	local out = {}
	for _, id in ipairs(M._overview.COLUMNS) do out[id] = state[id] and strArray(state[id]) or null end
	return out
end

M.get_overview_stats = function(p)
	ensureBuild()
	local fields, seen = {}, {}
	local function add(key)
		if type(key) == "string" and not seen[key] then
			seen[key] = true
			fields[#fields + 1] = key
		end
	end
	for _, key in ipairs(p and p.fields or {}) do add(key) end
	for _, list in pairs(M._overview.state()) do
		for _, key in ipairs(list) do add(key) end
	end
	return { columns = M._overview.columns(), stats = M.get_stats({ fields = fields }).stats, minion = build.calcsTab.mainOutput.Minion ~= nil }
end

M.set_overview_stats = function(p)
	ensureBuild()
	local columns = p and p.columns
	if type(columns) ~= "table" then error("columns required", 0) end
	local state = M._overview.state()
	for _, id in ipairs(M._overview.COLUMNS) do
		local list = columns[id]
		if list == "default" then
			state[id] = nil
		elseif type(list) == "table" then
			state[id] = M._overview.clean(list)
		end
	end
	M._overview.state()
	build.modFlag = true
	frame()
	return { columns = M._overview.columns() }
end

M.overview_stat_catalog = function()
	ensureBuild()
	local out, seen = array({}), {}
	local function add(list, prefix)
		for _, e in ipairs(list or {}) do
			local key = e.stat and not e.childStat and not e.hideStat and type(e.label) == "string" and prefix .. e.stat
			if key and not seen[key] then
				seen[key] = true
				out[#out + 1] = { key = key, label = e.label, fmt = e.fmt or "d", pc = e.pc == true, mod = e.mod == true, minion = prefix ~= "" }
			end
		end
	end
	add(build.displayStats, "")
	add(build.minionDisplayStats, "Minion.")
	return { stats = out }
end

M._enemy = {
	known = {},
	option = function(var, quick)
		local known = M._enemy.known
		if quick and known[var] then return known[var] end
		for _, o in ipairs(M.list_config_options().options) do
			if o.var == var then
				known[var] = o
				return o
			end
		end
	end,
	campaign = function(level)
		local self = M._enemy
		if not self.acts then
			local starts, last = {}, 0
			for id, a in pairs(data.worldAreas or {}) do
				-- Story areas only: PoE2 names them G<act>_, PoE1 <part>_<act>_; a town carries its act's last level.
				if (id:match("^G%d+_") or id:match("^%d+_%d+_")) and not id:find("town", 1, true) and a.act and a.act <= 10 and (a.level or 0) > 1 then
					starts[a.act] = math.min(starts[a.act] or a.level, a.level)
					last = math.max(last, a.level)
				end
			end
			self.acts = { starts = starts, last = last }
		end
		if not level or level > self.acts.last then return nil end
		local act = 1
		for n, start in pairs(self.acts.starts) do
			if start <= level and n > act then act = n end
		end
		return { act = act, penalty = IS_POE2 and (1 - act) * 10 or (act <= 5 and 0 or -30) }
	end,
	library = function()
		local self = M._enemy
		if not self.lib then
			local d = (__bosses or {})[IS_POE2 and "poe2" or "poe1"] or {}
			self.lib = { list = d.bosses or {}, byId = {}, penalties = d.penalties or {}, version = d.version }
			for _, b in ipairs(self.lib.list) do self.lib.byId[b.id] = b end
		end
		return self.lib
	end,
	defences = function(b)
		return {
			enemyLevel = b.level,
			enemyArmour = round((data.monsterArmourTable[b.level] or 0) * (1 + b.armour / 100)),
			enemyEvasion = round((data.monsterEvasionTable[b.level] or 0) * (1 + b.evasion / 100)),
			enemyFireResist = math.min(b.fire, data.misc.EnemyMaxResist),
			enemyColdResist = math.min(b.cold, data.misc.EnemyMaxResist),
			enemyLightningResist = math.min(b.lightning, data.misc.EnemyMaxResist),
			enemyChaosResist = math.min(b.chaos, data.misc.EnemyMaxResist),
		}
	end,
	tier = function(b) return b.pinnacle and "Pinnacle" or "Boss" end,
	inputs = { "enemyLevel", "enemyArmour", "enemyEvasion", "enemyFireResist", "enemyColdResist", "enemyLightningResist", "enemyChaosResist" },
	areaPenalty = function(level)
		local penalty
		for _, step in ipairs(M._enemy.library().penalties) do
			if level >= step[1] then penalty = step[2] end
		end
		return penalty
	end,
	-- The pick is not stored: the boss is whichever one the config inputs still describe, so a hand edit drops it.
	matched = function(input)
		local self = M._enemy
		local picked = false
		for _, var in ipairs(self.inputs) do picked = picked or input[var] ~= nil end
		if not picked then return end
		-- PoB saves no input that equals its default, so a reopened build misses those.
		local function shown(var)
			if input[var] ~= nil then return input[var] end
			return build.configTab:GetDefaultState(var)
		end
		for _, b in ipairs(self.library().list) do
			local same = shown("enemyIsBoss") == self.tier(b)
			if same then
				for var, value in pairs(self.defences(b)) do
					if shown(var) ~= value then same = false break end
				end
			end
			if same then return b end
		end
	end,
	sync = function(var)
		local configTab = build.configTab
		local control = configTab.varControls and configTab.varControls[var]
		if control and control._className == "DropDownControl" then
			control:SelByValue(configTab.configSets[configTab.activeConfigSetId].input[var] or configTab:GetDefaultState(var), "val")
		end
	end,
	-- `quick` leaves out the Impale sources, which take a calculation for each skill.
	summary = function(quick)
		local self = M._enemy
		local configTab = build.configTab
		local input = configTab.configSets[configTab.activeConfigSetId].input
		local function choices(o)
			local out = array({})
			for _, e in ipairs(o and o.list or {}) do out[#out + 1] = { val = e.val, label = e.label } end
			return out
		end
		local bossOpt, penaltyOpt = self.option("enemyIsBoss", quick), self.option("resistancePenalty", quick)
		local bossDefault = bossOpt and bossOpt.defaultState ~= null and bossOpt.defaultState or "None"
		local penaltyDefault = penaltyOpt and tonumber(penaltyOpt.defaultState) or -60
		local boss = input.enemyIsBoss or bossDefault
		local penalty = tonumber(input.resistancePenalty) or penaltyDefault
		local camp = self.campaign(build.characterLevel)
		local picked = self.matched(input)
		-- PoB writes list defaults into input on load, so "untouched" can only mean "still at the defaults".
		local untouched = camp and not picked and boss == bossDefault and penalty == penaltyDefault
		local act = picked and picked.act or untouched and camp.act or IS_POE2 and (penalty <= -60 and 10 or 1 - penalty / 10) or nil
		return {
			boss = boss,
			monster = picked and { id = picked.id, name = picked.name, area = picked.area, act = picked.act, pinnacle = picked.pinnacle, content = picked.content or null } or null,
			hasMonsters = #self.library().list > 0,
			act = act or null,
			level = configTab.enemyLevel or build.characterLevel,
			penalty = penalty,
			bosses = choices(bossOpt),
			penalties = choices(penaltyOpt),
			campaign = camp and { act = camp.act, penalty = camp.penalty } or null,
		}
	end,
}

-- Sets "Is the enemy a Boss?" and the resistance penalty together, so a campaign character recalculates once.
M.set_enemy = function(p)
	ensureBuild()
	p = p or {}
	local configTab = build.configTab
	local input = configTab.configSets[configTab.activeConfigSetId].input
	local E = M._enemy
	if p.monster ~= nil then
		local b = E.library().byId[p.monster]
		if not b then error("no boss " .. tostring(p.monster), 0) end
		p.boss = E.tier(b)
		if p.penalty == nil and IS_POE2 then p.penalty = E.areaPenalty(b.level) end
		for var, value in pairs(E.defences(b)) do input[var] = value end
	elseif p.boss ~= nil then
		for _, var in ipairs(E.inputs) do input[var] = nil end
	end
	for var, value in pairs({ enemyIsBoss = p.boss, resistancePenalty = p.penalty }) do
		if value ~= nil then
			local o = M._enemy.option(var)
			local match
			for _, e in ipairs(o and o.list or {}) do
				if tostring(e.val) == tostring(value) then match = e break end
			end
			if not match then error(string.format("%s has no choice %s", var, tostring(value)), 0) end
			input[var] = match.val ~= null and match.val or nil
			M._enemy.sync(var)
		end
	end
	configTab:BuildModList()
	configTab.modFlag = true
	refresh()
	return M._enemy.summary()
end

M.list_bosses = function()
	local lib = M._enemy.library()
	local out = array({})
	for _, b in ipairs(lib.list) do
		local d = M._enemy.defences(b)
		out[#out + 1] = {
			id = b.id, name = b.name, area = b.area, act = b.act, level = b.level, pinnacle = b.pinnacle, content = b.content or null,
			armour = d.enemyArmour, evasion = d.enemyEvasion, fire = d.enemyFireResist, cold = d.enemyColdResist, lightning = d.enemyLightningResist, chaos = d.enemyChaosResist,
		}
	end
	return { version = lib.version or null, bosses = out }
end

-- The sidebar exactly as PoB renders it: rows carry PoB colour escapes
-- (^7, ^xRRGGBB) which the UI parses. `h` is PoB's row height (6 = spacer).
-- Rows with `hasBreakdown` accept `sidebar_breakdown { rowIndex }`.
M.get_sidebar = function(p)
	ensureBuild()
	local mainOut = build.calcsTab and build.calcsTab.mainOutput or {}
	local minionOut = mainOut.Minion or {}
	local later = p ~= nil and p.native == true and not M._later.whole()
	if later then M._later.sources = build end
	local rows = array({})
	for _, row in ipairs(build.controls.statBox.list) do
		local rawValue = nil
		if row.stat then
			local src = row.actor == "minion" and minionOut or mainOut
			local v = src[row.stat]
			if type(v) == "number" and v == v and v ~= math.huge and v ~= -math.huge then
				rawValue = v
			end
		end
		rows[#rows + 1] = {
			h = row.height or 16,
			lhs = opt(row[1]),
			rhs = opt(row[2]),
			breakdown = opt(row.breakdown),
			hasBreakdown = (row.breakdown ~= nil or row.modNames ~= nil) and true or false,
			align = opt(row.align),
			stat = opt(row.stat),
			actor = opt(row.actor),
			value = opt(rawValue),
		}
	end
	local warnings = strArray(build.controls.warnings and build.controls.warnings.lines or {})
	return { rows = rows, warnings = warnings, notCounted = M._nc.list(), enemy = M._enemy.summary(later), rev = M._revision.now() }
end

M.build_warnings = function()
	ensureBuild()
	local function plain(s) return (tostring(s):gsub("%^x%x%x%x%x%x%x", ""):gsub("%^%d", "")) end
	local lines = {}
	for _, l in ipairs(build.controls.warnings and build.controls.warnings.lines or {}) do lines[#lines + 1] = plain(l) end
	local env = build.calcsTab.mainEnv
	local main = env and env.player and env.player.mainSkill
	return { warnings = strArray(lines), mainSkillDisabled = main and main.disableReason and plain(main.disableReason) or null }
end

-- Ignored health findings live in an <IgnoredFindings> section PoB ignores and drops on save.
M._health = { RANK = { low = 1, medium = 2, high = 3 }, rev = 0 }

function M._health.saver(state)
	return {
		Save = function(_, xml)
			local ids = {}
			for id in pairs(state) do ids[#ids + 1] = id end
			table.sort(ids)
			for _, id in ipairs(ids) do xml[#xml + 1] = { elem = "Finding", attrib = { id = id, severity = state[id] } } end
		end,
	}
end

function M._health.state()
	local state = build.__reduxIgnored
	if not state or build.__reduxIgnoredIn ~= build.xmlSectionList then
		state = {}
		for _, node in ipairs(build.xmlSectionList or {}) do
			if type(node) == "table" and node.elem == "IgnoredFindings" then
				for _, child in ipairs(node) do
					local a = type(child) == "table" and child.elem == "Finding" and child.attrib
					if a and type(a.id) == "string" and M._health.RANK[a.severity] then state[a.id] = a.severity end
				end
			end
		end
		build.__reduxIgnored, build.__reduxIgnoredIn = state, build.xmlSectionList
	end
	if build.savers then build.savers.IgnoredFindings = next(state) and M._health.saver(state) or nil end
	return state
end

-- The order an author took passives and gems in, kept in a <LevellingPath> section PoB ignores and drops on save.
M._path = {}

function M._path.saver()
	return {
		Save = function(_, xml)
			for index, spec in ipairs(build.treeTab.specList) do
				local steps = {}
				M._path.sync(spec)
				for i, op in ipairs(spec.__reduxPath or {}) do
					steps[i] = (op.remove and "-" or "") .. op.id .. ((op.set or 0) > 0 and ":" .. op.set or "")
				end
				if spec.__reduxPath then xml[#xml + 1] = { elem = "Tree", attrib = { index = tostring(index), steps = table.concat(steps, ",") } } end
			end
			for _, id in ipairs(build.skillsTab.skillSetOrderList) do
				local set = build.skillsTab.skillSets[id]
				local places = {}
				for i, entry in ipairs(M._path.gems(set)) do places[i] = entry.place end
				if places[1] then
					xml[#xml + 1] = { elem = "Skills", attrib = { id = tostring(id), level = set.reduxStageLevel and tostring(set.reduxStageLevel), gems = table.concat(places, ",") } }
				end
			end
		end,
	}
end

function M._path.keep()
	M._path.watch()
	local found = false
	for _, spec in ipairs(build.treeTab.specList) do
		found = found or spec.__reduxPath ~= nil
		if spec.undo[1] then spec.undo[1].reduxPath = spec.__reduxPath end
	end
	local saved = build.skillsTab.undo[1]
	if saved then saved.skillSets = build.skillsTab:CreateUndoState().skillSets end
	for _, set in pairs(build.skillsTab.skillSets) do found = found or M._path.gems(set)[1] ~= nil end
	build.savers.LevellingPath = found and M._path.saver() or nil
end

function M._path.load()
	for _, section in ipairs(build.xmlSectionList or {}) do
		for _, child in ipairs(type(section) == "table" and section.elem == "LevellingPath" and section or {}) do
			local a = type(child) == "table" and child.attrib or {}
			local spec = child.elem == "Tree" and build.treeTab.specList[tonumber(a.index)]
			local set = child.elem == "Skills" and build.skillsTab.skillSets[tonumber(a.id)]
			if spec then
				local ops = {}
				for sign, id, weaponSet in tostring(a.steps or ""):gmatch("(%-?)(%d+):?(%d*)") do
					ops[#ops + 1] = { id = tonumber(id), set = tonumber(weaponSet), remove = sign == "-" or nil }
				end
				spec.__reduxPath = ops
			elseif set then
				local n = 0
				set.reduxStageLevel = tonumber(a.level)
				for g, i in tostring(a.gems or ""):gmatch("(%d+)%.(%d+)") do
					local group = set.socketGroupList[tonumber(g)]
					local gem = group and group.gemList[tonumber(i)]
					if gem then
						n = n + 1
						gem.reduxPickup = n
					end
				end
			end
		end
	end
	M._path.keep()
end

function M._path.levelFor(used, shared)
	local acts = IS_POE2 and build.acts or POE1_ACTS
	local extra = not IS_POE2 and build.calcsTab.mainOutput and build.calcsTab.mainOutput.ExtraPoints or 0
	local act, level = 0, 1
	repeat
		act = act + 1
		local gained = acts[act].questPoints + (act > 2 and extra or 0)
		level = math.min(math.max(used + 1 - gained - shared, acts[act].level), 100)
	until act == #acts or level <= acts[act + 1].level
	return level
end

function M._path.isBase(node)
	return node.type == "ClassStart" or node.type == "AscendClassStart" or node.isFreeAllocate ~= nil
end

-- Brings the path in line with the tree: new passives go at the end, and a refund is a step only while recording.
function M._path.sync(spec)
	local path = spec.__reduxPath
	if not path then return end
	local kept = {}
	for i, op in ipairs(path) do kept[op.id] = not op.remove and i or nil end
	local ops, dropped, added, count = {}, {}, {}, 0
	for id, i in pairs(kept) do
		if not spec.allocNodes[id] then dropped[i] = true end
	end
	for id, node in pairs(spec.allocNodes) do
		if not kept[id] and not M._path.isBase(node) then
			added[id] = node
			count = count + 1
		end
	end
	if count == 0 and not next(dropped) then return end
	for i, op in ipairs(path) do
		if not dropped[i] or M._path.refunds then ops[#ops + 1] = op end
	end
	if M._path.refunds then
		for i, op in ipairs(path) do
			if dropped[i] then ops[#ops + 1] = { id = op.id, remove = true } end
		end
	end
	while count > 0 do
		local ready = {}
		for id, node in pairs(added) do
			for _, other in ipairs(node.linked or {}) do
				if spec.allocNodes[other.id] and not added[other.id] then
					ready[#ready + 1] = id
					break
				end
			end
		end
		if #ready == 0 then
			for id in pairs(added) do ready[#ready + 1] = id end
		end
		table.sort(ready)
		for _, id in ipairs(ready) do
			ops[#ops + 1] = { id = id, set = added[id].allocMode or 0 }
			added[id] = nil
			count = count - 1
		end
	end
	spec.__reduxPath = ops
end

-- The path travels in PoB's own undo states, so undo, tree copies and version conversions all keep it.
function M._path.watch()
	local class = common.classes.PassiveSpec
	if class.__reduxPathWatched then return end
	class.__reduxPathWatched = true
	local create, restore = class.CreateUndoState, class.RestoreUndoState
	class.CreateUndoState = function(self, ...)
		M._path.sync(self)
		local state = create(self, ...)
		state.reduxPath = self.__reduxPath
		return state
	end
	class.RestoreUndoState = function(self, state, ...)
		restore(self, state, ...)
		self.__reduxPath = state.reduxPath
	end
end

function M._path.ops(spec)
	M._path.sync(spec)
	local held, out = {}, {}
	for _, op in ipairs(spec.__reduxPath) do
		local node = spec.nodes[op.id]
		if node and not M._path.isBase(node) and (held[op.id] or not op.remove) then
			held[op.id] = not op.remove
			out[#out + 1] = { id = op.id, set = op.set or 0, remove = op.remove }
		end
	end
	return out
end

function M._path.set(path)
	build.spec.__reduxPath = path
	build.spec:AddUndoState()
	M._path.keep()
	frame()
	return M.get_levelling_path()
end

M.start_levelling_path = function()
	ensureBuild()
	return M._path.set(build.spec.__reduxPath or {})
end

M.delete_levelling_path = function()
	ensureBuild()
	return M._path.set(nil)
end

-- params: { on }; while on, a refunded passive stays in the path as a step
M.record_path_refunds = function(p)
	M._path.refunds = type(p) == "table" and p.on == true
	return { on = M._path.refunds }
end

-- params: { id, after }; moves a passive, and what connects it, to follow the first `after` steps
M.path_take_next = function(p)
	ensureBuild()
	local spec = build.spec
	if not spec.__reduxPath then error("this tree has no path", 0) end
	local id, after = tonumber(p and p.id), tonumber(p and p.after)
	if not id or not after then error("params.id and params.after are required", 0) end
	local ops = M._path.ops(spec)
	after = math.max(0, math.min(math.floor(after), #ops))
	local held, later = {}, {}
	for i, op in ipairs(ops) do
		if i <= after then
			held[op.id] = not op.remove or nil
		elseif not op.remove and not later[op.id] then
			later[op.id] = i
		end
	end
	if held[id] or not later[id] then error("that passive is not later in the path", 0) end
	local from, queue, at = { [id] = 0 }, { id }, 1
	local nearest
	while queue[at] and not nearest do
		local here = queue[at]
		at = at + 1
		for _, other in ipairs(spec.nodes[here].linked or {}) do
			local node = spec.allocNodes[other.id]
			if held[other.id] or (node and M._path.isBase(node)) then
				nearest = here
				break
			elseif later[other.id] and not from[other.id] then
				from[other.id] = here
				queue[#queue + 1] = other.id
			end
		end
	end
	local out, moved = {}, {}
	for i = 1, after do out[i] = ops[i] end
	local step = nearest or id
	while step ~= 0 do
		moved[later[step]] = true
		out[#out + 1] = ops[later[step]]
		step = from[step]
	end
	local cursor = #out
	for i = after + 1, #ops do
		if not moved[i] then out[#out + 1] = ops[i] end
	end
	local result = M._path.set(out)
	result.after = cursor
	return result
end

M.get_levelling_path = function()
	ensureBuild()
	local spec = build.spec
	if not spec.__reduxPath then return { path = null } end
	local held, takenAt, sets = {}, {}, { 0, 0, 0 }
	local used, ascendancy, level, last = 0, 0, 1, 1
	local steps, base = array({}), array({})
	local function count(op, by)
		local node = spec.nodes[op.id]
		if node.ascendancyName then
			if not node.isMultipleChoiceOption then ascendancy = ascendancy + by end
			return true
		end
		used = used + by
		if sets[op.set] then sets[op.set] = sets[op.set] + by end
	end
	for _, op in ipairs(M._path.ops(spec)) do
		local at
		local before = held[op.id]
		if before then count(before, -1) end
		if op.remove then
			at = math.max(level, takenAt[op.id] or 1)
			held[op.id] = nil
		else
			held[op.id] = op
			if count(op, 1) then
				-- authors often click the whole ascendancy first, so its points do not hold back the passives after it
				at = 1
				while at < 100 and gemUtil.expectedAscendancy(at) < math.min(ascendancy, 8) do at = at + 1 end
			else
				level = math.max(level, M._path.levelFor(used, sets[1] + sets[2] + sets[3] - math.max(sets[1], sets[2], sets[3])))
				at = level
			end
			at = math.max(at, takenAt[op.id] or 1)
		end
		if before or not op.remove then
			takenAt[op.id] = at
			last = math.max(last, at)
			steps[#steps + 1] = { id = op.id, level = at, set = op.set, remove = op.remove == true, ascendancy = spec.nodes[op.id].ascendancyName ~= nil }
		end
	end
	for id, node in pairs(spec.allocNodes) do
		if M._path.isBase(node) then base[#base + 1] = id end
	end
	table.sort(base)
	return { path = { steps = steps, base = base, lastLevel = last } }
end

-- A gem's place sits on the gem itself, so PoB's undo states and set copies carry it.
function M._path.gems(set)
	local out = {}
	for g, group in ipairs(set.socketGroupList) do
		for i, gem in ipairs(group.gemList) do
			if gem.reduxPickup and not gemUtil.isGenerated(group, i) then out[#out + 1] = { gem = gem, place = g .. "." .. i } end
		end
	end
	table.sort(out, function(a, b) return a.gem.reduxPickup < b.gem.reduxPickup end)
	return out
end

function M._path.pickups()
	local out = {}
	for n, entry in ipairs(M._path.gems(build.skillsTab)) do out[entry.gem] = n end
	return out
end

-- Lines PoB parsed only partly or not at all; its calcs skip them (Item:BuildModList, PassiveTree:ProcessStats).
M._nc = {
	itemTables = { "implicitModLines", "explicitModLines", "enchantModLines", "buffModLines", "runeModLines", "scourgeModLines", "crucibleModLines" },
}

function M._nc.nodeLines(node)
	local sd = node.sd
	local mods = node.mods
	if not sd or not mods then return nil end
	local out
	for i = 1, #sd do
		local line = sd[i]
		local mod = mods[i]
		if mod and not mod.isVariantName and line ~= " " and (mod.extra or not mod.list) then
			if not out then out = { line } else out[#out + 1] = line end
		end
	end
	return out
end

function M._nc.needsChoice(node)
	for _, mod in ipairs(node.mods or {}) do
		if mod.isVariantName then return true end
	end
	return false
end

function M._nc.itemLines(item)
	local out = {}
	for _, key in ipairs(M._nc.itemTables) do
		for _, modLine in ipairs(item[key] or {}) do
			if modLine.extra and not modLine.disabled and (not item.CheckModLineVariant or item:CheckModLineVariant(modLine))
				and not (itemLib.isZeroValueLine and itemLib.isZeroValueLine(modLine.line)) then
				out[#out + 1] = modLine.line
			end
		end
	end
	return out
end

-- Equipped items in the active weapon set and allocated passives, as the last calculation saw them.
function M._nc.list()
	local env = build.calcsTab and build.calcsTab.mainEnv
	local out = { count = 0, items = array({}), nodes = array({}) }
	if not env then return out end
	local slots = {}
	for slot in pairs(env.player.itemList or {}) do slots[#slots + 1] = slot end
	table.sort(slots)
	for _, slot in ipairs(slots) do
		local item = env.player.itemList[slot]
		local lines = item and M._nc.itemLines(item) or {}
		if #lines > 0 then
			out.items[#out.items + 1] = { slot = slot, name = item.name, lines = strArray(lines) }
			out.count = out.count + #lines
		end
	end
	local ids = {}
	for id in pairs(env.allocNodes or {}) do ids[#ids + 1] = id end
	table.sort(ids)
	for _, id in ipairs(ids) do
		local node = env.allocNodes[id]
		local choose = M._nc.needsChoice(node)
		local lines = choose and {} or M._nc.nodeLines(node)
		if lines then
			out.nodes[#out.nodes + 1] = { id = id, name = opt(node.dn), lines = strArray(lines), choose = choose or nil }
			out.count = out.count + (choose and 1 or #lines)
		end
	end
	return out
end

-- Serialise the typed sections a CalcBreakdownControl built (TEXT lines,
-- TABLE with preformatted coloured cells, RADIUS marker).
local function breakdownSections(ctl)
	local itemsTab = build.itemsTab
	-- PoB keeps a row's item and node in hover closures; these are the ids behind them.
	local function rowLink(r, index)
		local node = r.sourceNameNode
		if type(node) == "table" and node.id then
			return { row = index, col = "sourceName", nodeId = node.id }
		end
		local mod = type(r.mod) == "table" and r.mod or nil
		local itemId = r.sourceNameTooltip and mod and type(mod.source) == "string" and tonumber(mod.source:match("^Item:(%d+):"))
		if itemId and itemsTab.items[itemId] then
			local slot = mod.sourceSlot
			local socket = slot == "Jewel" and mod.sourceSlotNum and itemsTab.sockets[mod.sourceSlotNum]
			if socket then slot = socket.slotName end
			return { row = index, col = "sourceName", itemId = itemId, slot = opt(itemsTab.slots[slot] and slot) }
		end
		local item = r.sourceLabelTooltip and type(r.item) == "table" and r.item
		if item and item.id and itemsTab.items[item.id] then
			return { row = index, col = "sourceLabel", itemId = item.id, slot = opt(itemsTab.slots[r.source] and r.source) }
		end
	end
	local sections = array({})
	local function add(s, section)
		section.breakdown = s.breakdown
		sections[#sections + 1] = section
	end
	for _, s in ipairs(ctl.sectionList or {}) do
		if s.type == "TEXT" then
			add(s, { type = "text", size = s.textSize or 16, lines = strArray(s.lines) })
		elseif s.type == "TABLE" then
			local cols = array({})
			for _, c in ipairs(s.colList) do
				cols[#cols + 1] = { label = c.label or "", key = c.key, right = c.right == true }
			end
			local rows = array({})
			local links = array({})
			for i, r in ipairs(s.rowList) do
				local rr = {}
				for _, c in ipairs(s.colList) do
					local v = r[c.key]
					if isScalar(v) then rr[c.key] = tostring(v) end
				end
				rows[#rows + 1] = rr
				links[#links + 1] = rowLink(r, i - 1)
			end
			add(s, { type = "table", label = opt(s.label), footer = opt(s.footer), cols = cols, rows = rows, links = links })
		elseif s.type == "RADIUS" then
			add(s, { type = "radius", radius = s.radius })
		end
	end
	return sections
end

-- Marks each section with the output its breakdown explains.
function M._nc.breakdownControl()
	local ctl = build.controls.breakdown
	if not rawget(ctl, "AddBreakdownSection") then
		local add = ctl.AddBreakdownSection
		ctl.AddBreakdownSection = function(self, data)
			local first = #self.sectionList + 1
			add(self, data)
			for i = first, #self.sectionList do self.sectionList[i].breakdown = data.breakdown end
		end
	end
	return ctl
end

-- Breakdown popup for one sidebar row, via Build's own breakdown control
-- (GetSidebarBreakdown → CalcBreakdownControl against mainEnv).
local function lineBreakdown(line)
	if not line or (not line.breakdown and not line.modNames) then
		return { sections = array({}), rev = M._revision.now() }
	end
	local displayData = build:GetSidebarBreakdown(line.breakdown, line.modNames, line.ignoredSections, line.actorName)
	local ctl = M._nc.breakdownControl()
	ctl:SetBreakdownData(displayData, false, line.actorName == "minion" and "minion" or nil)
	local sections = breakdownSections(ctl)
	ctl:SetBreakdownData()
	return { sections = sections, actor = line.actorName, rev = M._revision.now() }
end

M.sidebar_breakdown = function(p)
	ensureBuild()
	local line = build.controls.statBox.list[tonumber(p and p.rowIndex) or -1]
	if not line then error("unknown sidebar row " .. tostring(p and p.rowIndex), 0) end
	return lineBreakdown(line)
end

-- Same popup keyed by stat: the first sidebar row for `stat` on `actor` (default player).
M.stat_breakdown = function(p)
	ensureBuild()
	p = p or {}
	local minion = p.actor == "minion"
	for _, line in ipairs(build.controls.statBox.list) do
		if line.stat == p.stat and (line.actor == "minion") == minion and (line.breakdown or line.modNames) then
			return lineBreakdown(line)
		end
	end
	return lineBreakdown(nil)
end

-- PoE2's CalcSectionControl exposes its cell formatter as FormatStr; PoE1
-- keeps the same code file-local, so it is repeated here for that game.
local function formatVal(val, p)
	return formatNumSep(tostring(round(val, p)))
end

local function formatCalcStr(section, str, actor, colData)
	if section.FormatStr then return section:FormatStr(str, actor, colData) end
	str = str:gsub("{output:([%a%.:]+)}", function(c)
		local ns, var = c:match("^(%a+)%.(%a+)$")
		if ns then
			return actor.output[ns] and actor.output[ns][var] or ""
		end
		return actor.output[c] or ""
	end)
	str = str:gsub("{(%d+):output:([%a%.:]+)}", function(p, c)
		local ns, var = c:match("^(%a+)%.(%a+)$")
		if ns then
			return formatVal(actor.output[ns] and actor.output[ns][var] or 0, tonumber(p))
		end
		return formatVal(actor.output[c] or 0, tonumber(p))
	end)
	str = str:gsub("{(%d+):mod:([%d,]+)}", function(p, n)
		local numList = {}
		for num in n:gmatch("%d+") do
			numList[#numList + 1] = tonumber(num)
		end
		local modType = colData[numList[1]].modType
		local modTotal = modType == "MORE" and 1 or 0
		for _, num in ipairs(numList) do
			local sectionData = colData[num]
			local modCfg = (sectionData.cfg and actor.mainSkill[sectionData.cfg .. "Cfg"]) or {}
			if sectionData.modSource then
				modCfg.source = sectionData.modSource
				modCfg.ignoreSourceInCheckConditions = true
			end
			if sectionData.actor then
				modCfg.actor = sectionData.actor
			end
			local modStore = (sectionData.enemy and actor.enemy.modDB) or (sectionData.cfg and actor.mainSkill.skillModList) or actor.modDB
			local modVal
			if type(sectionData.modName) == "table" then
				modVal = modStore:Combine(sectionData.modType, modCfg, unpack(sectionData.modName))
			else
				modVal = modStore:Combine(sectionData.modType, modCfg, sectionData.modName)
			end
			if modType == "MORE" then
				modTotal = modTotal * modVal
			else
				modTotal = modTotal + modVal
			end
		end
		if modType == "MORE" then
			modTotal = (modTotal - 1) * 100
		end
		return formatVal(modTotal, tonumber(p))
	end)
	return str
end

-- The Calcs tab grid: PoB's own section controls with every cell's format
-- string resolved against the requested actor.
local BUFF_MODES = { UNBUFFED = true, BUFFED = true, COMBAT = true, EFFECTIVE = true }

-- Which buffs the Calcs tab assumes. The sidebar is always EFFECTIVE, as in PoB.
M.calc_mode = function(p)
	ensureBuild()
	local input = build.calcsTab.input
	if p and p.mode ~= nil then
		local mode = string.upper(tostring(p.mode))
		if not BUFF_MODES[mode] then error("mode must be UNBUFFED, BUFFED, COMBAT or EFFECTIVE", 0) end
		input.misc_buffMode = mode
		pcall(function() build.calcsTab.controls.mode:SelByValue(mode, "buffMode") end)
		build.calcsTab:AddUndoState()
		refresh()
	end
	return { mode = input.misc_buffMode or "EFFECTIVE", modes = array({ "UNBUFFED", "BUFFED", "COMBAT", "EFFECTIVE" }) }
end

M.calc_skill = function(p)
	ensureBuild()
	local function state()
		local input = build.calcsTab.input
		local list = build.skillsTab.socketGroupList or {}
		local groups = array({})
		for i, group in ipairs(list) do
			local label = group.displayLabel or group.label
			if not label or label == "" then label = "Group " .. i end
			groups[#groups + 1] = { index = i, label = label }
		end
		local groupIndex = tonumber(input.skill_number) or 1
		local group = list[groupIndex]
		if not group and list[1] then
			groupIndex = 1
			group = list[1]
			input.skill_number = 1
		end
		local skills = array({})
		local display = (group and group.displaySkillListCalcs) or {}
		for i, skill in ipairs(display) do
			local ae = skill.activeEffect
			local src = ae and ae.srcInstance
			local explodeSource = src and src.explodeSource
			local explodeName = explodeSource and (explodeSource.name or explodeSource.dn)
			local label
			if explodeName then
				label = "From " .. (colorCodes[explodeSource.rarity or "NORMAL"] or "") .. explodeName
			else
				label = gemUtil.skillDisplayName(skill) or ("Skill " .. i)
			end
			skills[#skills + 1] = { index = i, label = label }
		end
		local active = group and tonumber(group.mainActiveSkillCalcs) or nil
		if #skills > 0 and (not active or not display[active]) then
			active = 1
			group.mainActiveSkillCalcs = 1
		end
		local env = build.calcsTab.calcsEnv or build.calcsTab.mainEnv
		return {
			group = group and groupIndex or null,
			groups = groups,
			activeSkill = active or null,
			activeSkills = skills,
			hasMinion = env and env.minion ~= nil or false,
		}
	end

	local changed = false
	local list = build.skillsTab.socketGroupList or {}
	if p and p.group ~= nil then
		local index = tonumber(p.group)
		if not index or index % 1 ~= 0 or not list[index] then error("unknown socket group " .. tostring(p.group), 0) end
		if build.calcsTab.input.skill_number ~= index then
			build.calcsTab.input.skill_number = index
			changed = true
		end
	end
	if p and p.activeSkill ~= nil then
		local groupIndex = tonumber(build.calcsTab.input.skill_number) or 1
		local group = list[groupIndex]
		local index = tonumber(p.activeSkill)
		local display = group and group.displaySkillListCalcs or {}
		if not index or index % 1 ~= 0 or not display[index] then error("unknown active skill " .. tostring(p.activeSkill), 0) end
		if group.mainActiveSkillCalcs ~= index then
			group.mainActiveSkillCalcs = index
			changed = true
		end
	end
	if changed then
		build.calcsTab:AddUndoState()
		refresh()
	end
	return state()
end

local EFFECT_ART_NAMES = {
	["Power Charges"] = "Power Charge",
	["Absorption Charges"] = "Absorption Charge",
	["Frenzy Charges"] = "Frenzy Charge",
	["Affliction Charges"] = "Affliction Charge",
	["Endurance Charges"] = "Endurance Charge",
	["Brutal Charges"] = "Brutal Charge",
	["Brine Charges"] = "Brine Charge",
	["Siphoning Charges"] = "Siphoning Charge",
	["Challenger Charges"] = "Challenger Charge",
	["Blitz Charges"] = "Blitz Charge",
	["Inspiration Charges"] = "Inspiration Charge",
	["Blood Charges"] = "Blood Charge",
	["Spirit Charges"] = "Spirit Charge",
	["Spirit Infusions"] = "Spirit Infusion",
	["Ghost Shrouds"] = "Ghost Shroud",
	["Crab Barriers"] = "Crab Barrier",
	["ArmourBreak"] = "Armour Break",
}

-- PoB filters these status effects for the selected buff mode and actor.
M.calc_effects = function(p)
	ensureBuild()
	local env = build.calcsTab.calcsEnv or build.calcsTab.mainEnv
	local actor = (p and p.actor == "minion" and env.minion) or env.player
	local output = actor and actor.output or {}
	local effects = array({})
	local seen = {}
	local function add(name, kind, count)
		if not name or name == "" then return end
		local label = tostring(name):gsub(":%s*{%d+}", "")
		label = label:gsub("(%l)(%u)", "%1 %2")
		local previous = seen[label]
		if previous then
			if count and (previous.count == null or count > previous.count) then previous.count = count end
			return
		end
		local effect = {
			name = label,
			artName = EFFECT_ART_NAMES[name] or label,
			kind = kind,
			count = count or null,
		}
		seen[label] = effect
		effects[#effects + 1] = effect
	end
	local function addList(value, kind)
		for text in tostring(value or ""):gmatch("[^,]+") do
			text = text:gsub("^%s+", ""):gsub("%s+$", "")
			local name, stacks = text:match("^(.-)%s+%((%d+)%s+stacks?%)$")
			if name then
				add(name, kind, tonumber(stacks))
			else
				local count, countedName = text:match("^(%d+)%s+(.+)$")
				add(countedName or text, kind, tonumber(count))
			end
		end
	end
	addList(output.BuffList, "buff")
	addList(output.CombatList, "buff")
	addList(output.CurseList, "debuff")
	local rage = tonumber(output.Rage)
	if rage and rage > 0 then add("Rage", "buff", math.floor(rage)) end
	return { effects = effects, rev = M._revision.now() }
end

M.calc_sections = function(p)
	ensureBuild()
	local calcsTab = build.calcsTab
	local env = calcsTab.calcsEnv or calcsTab.mainEnv
	local actor = (p and p.actor == "minion" and env.minion) or env.player
	local out = array({})
	for sIndex, section in ipairs(calcsTab.sectionList) do
		if section.subSection and section.id ~= "SkillSelect" then
			local enabled = calcsTab:CheckFlag(section, actor, env.player)
			local colour = section.colour
			local hex = null
			if type(colour) == "string" then
				hex = colour:match("^%^x(%x%x%x%x%x%x)$") and ("#" .. colour:sub(3)) or null
			elseif type(colour) == "table" then
				hex = string.format("#%02x%02x%02x", (colour[1] or 1) * 255, (colour[2] or 1) * 255, (colour[3] or 1) * 255)
			end
			local secOut = {
				index = sIndex,
				id = section.id,
				label = opt(section.subSection[1] and section.subSection[1].label),
				group = opt(section.group),
				colour = hex,
				enabled = enabled and true or false,
				subSections = array({}),
			}
			if enabled then
				for si, subSec in ipairs(section.subSection) do
					local sub = { index = si, label = subSec.label or "", colWidth = opt(subSec.data.colWidth), rows = array({}) }
					local okExtra, extra = pcall(function()
						return subSec.data.extra and formatCalcStr(section, subSec.data.extra, actor)
					end)
					sub.extra = (okExtra and extra) and extra or null
					for ri, rowData in ipairs(subSec.data) do
						if calcsTab:CheckFlag(rowData, actor, env.player) then
							local label = rowData.label
							if type(label) == "string" and label:find("^Socket Group") then label = "Socket Group" end
							local row = { index = ri, label = opt(label), textSize = opt(rowData.textSize), cells = array({}) }
							local keep = true
							for ci, colData in ipairs(rowData) do
								local text = ""
								if colData.format then
									local okF, formatted = pcall(formatCalcStr, section, colData.format, actor, colData)
									text = okF and formatted or "?"
								end
								row.cells[#row.cells + 1] = {
									index = ci,
									text = text,
									hasBreakdown = #colData > 0,
								}
							end
							if keep then sub.rows[#sub.rows + 1] = row end
						end
					end
					secOut.subSections[#secOut.subSections + 1] = sub
				end
			end
			out[#out + 1] = secOut
		end
	end
	return { sections = out, rev = M._revision.now() }
end

-- A Calcs-grid cell uses the same breakdown entries as PoB's click control.
M.calc_cell_breakdown = function(p)
	ensureBuild()
	local section = build.calcsTab.sectionList[tonumber(p and p.section) or -1]
	local subSec = section and section.subSection and section.subSection[tonumber(p.sub) or -1]
	local rowData = subSec and subSec.data[tonumber(p.row) or -1]
	local colData = rowData and rowData[tonumber(p.col) or -1]
	if not colData then error("unknown calc cell", 0) end
	local ctl = M._nc.breakdownControl()
	local ok, sections = pcall(function()
		ctl:SetBreakdownData(colData, false, p.actor == "minion" and "minion" or nil)
		return breakdownSections(ctl)
	end)
	ctl:SetBreakdownData()
	if not ok then error(sections, 0) end
	return { sections = sections, rev = M._revision.now() }
end

M.calc_report = function(p)
	ensureBuild()
	p = p or {}
	local function plain(s) return (tostring(s or ""):gsub("%^x%x%x%x%x%x%x", ""):gsub("%^%d", "")) end
	local want = type(p.section) == "string" and p.section ~= "" and p.section:lower() or nil
	local rowWant = type(p.row) == "string" and p.row ~= "" and p.row:lower() or nil
	local function breakdown(sec, sub, row)
		local lines = {}
		for _, cell in ipairs(row.cells) do
			if cell.hasBreakdown then
				local ok, res = pcall(M.calc_cell_breakdown, { section = sec.index, sub = sub.index, row = row.index, col = cell.index, actor = p.actor })
				for _, part in ipairs(ok and res.sections or {}) do
					if part.type == "text" then
						for _, l in ipairs(part.lines) do lines[#lines + 1] = plain(l) end
					elseif part.type == "table" then
						for _, tr in ipairs(part.rows) do
							local bits = {}
							for _, c in ipairs(part.cols) do
								if tr[c.key] then bits[#bits + 1] = (c.label ~= "" and plain(c.label) .. " " or "") .. plain(tr[c.key]) end
							end
							lines[#lines + 1] = table.concat(bits, " | ")
						end
					end
				end
			end
		end
		-- Mod-list breakdowns can run to hundreds of lines; the head carries the total and the biggest sources.
		if #lines > 80 then
			local more = #lines - 80
			for i = #lines, 81, -1 do lines[i] = nil end
			lines[#lines + 1] = string.format("(%d more lines)", more)
		end
		return strArray(lines)
	end
	local out = array({})
	for _, sec in ipairs(M.calc_sections({ actor = p.actor }).sections) do
		if sec.enabled then
			local labels = {}
			for _, sub in ipairs(sec.subSections) do labels[#labels + 1] = plain(sub.label) end
			if not want then
				out[#out + 1] = { id = sec.id, subSections = strArray(labels) }
			elseif sec.id:lower():find(want, 1, true) or table.concat(labels, "\n"):lower():find(want, 1, true) then
				local subs = array({})
				for _, sub in ipairs(sec.subSections) do
					local rows = array({})
					for _, row in ipairs(sub.rows) do
						local label = row.label ~= null and plain(row.label) or ""
						local values = {}
						for _, cell in ipairs(row.cells) do values[#values + 1] = plain(cell.text) end
						local r = { label = label, values = strArray(values) }
						if rowWant and label:lower():find(rowWant, 1, true) then r.breakdown = breakdown(sec, sub, row) end
						rows[#rows + 1] = r
					end
					subs[#subs + 1] = { label = plain(sub.label), extra = sub.extra ~= null and plain(sub.extra) or null, rows = rows }
				end
				out[#out + 1] = { id = sec.id, subSections = subs }
			end
		end
	end
	if want and #out == 0 then error("no Calcs section matches " .. p.section .. "; call get_calcs without a section for the list", 0) end
	return { sections = out }
end

-- Which config options PoB would show for the current build (each control's
-- `shown` closure evaluates ifSkill/ifFlag/ifCond/... against the live env).
M.config_visibility = function()
	ensureBuild()
	local vis = {}
	for var, control in pairs(build.configTab.varControls) do
		local ok, shown = pcall(control.IsShown, control)
		vis[var] = (ok and shown) and true or false
	end
	local sources = setUtil.impaleSources()
	return { visibility = vis, lists = { impaleSource = sources or null }, rev = M._revision.now() }
end

M.set_level = function(p)
	ensureBuild()
	local level = tonumber(p and p.level)
	if not level then error("params.level is required", 0) end
	local previousLevel = build.characterLevel
	build.characterLevel = math.max(1, math.min(100, math.floor(level)))
	build.characterLevelAutoMode = false
	if build.characterLevel ~= previousLevel then
		build.configTab:BuildModList()
	end
	refresh()
	return M.get_build()
end

-- PoB's Auto/Manual level button: in auto mode EstimatePlayerProgress sets
-- the level from the points spent on every stat refresh.
M.set_level_auto = function(p)
	ensureBuild()
	build.characterLevelAutoMode = p and p.auto == true
	refresh()
	return M.get_build()
end

-- ---------------------------------------------------------------------------
-- Class / ascendancy
-- ---------------------------------------------------------------------------

M.list_classes = function(p)
	local version = p and p.version
	if version and not treeVersions[version] then error("unknown tree version " .. tostring(version), 0) end
	local tree = version and main:LoadTree(version) or (build and build.spec and build.spec.tree) or main:LoadTree(latestTreeVersion)
	local classes = array({})
	for classId, classData in pairs(tree.classes) do
		local ascendancies = array({})
		for ascendId, ascendData in pairs(classData.classes or {}) do
			if ascendId ~= 0 then
				ascendancies[#ascendancies + 1] = { id = ascendId, name = ascendData.name, internalId = opt(ascendData.internalId) }
			end
		end
		table.sort(ascendancies, function(a, b) return a.id < b.id end)
		classes[#classes + 1] = { id = classId, name = classData.name, ascendancies = ascendancies,
			str = opt(classData.base_str), dex = opt(classData.base_dex), int = opt(classData.base_int) }
	end
	table.sort(classes, function(a, b) return a.id < b.id end)
	local secondary = array({})
	for id, data in pairs(tree.alternate_ascendancies or {}) do
		if id ~= 0 and data.name then secondary[#secondary + 1] = { id = id, name = data.name } end
	end
	table.sort(secondary, function(a, b) return a.id < b.id end)
	return { classes = classes, secondaryAscendancies = secondary }
end

M.select_class = function(p)
	ensureBuild()
	if not p then error("params.classId or params.ascendClassId is required", 0) end
	-- SelectClass mutates before validating; snapshot so a bad id never leaves
	-- a half-applied state.
	local function allocated()
		local n = 0
		for _ in pairs(build.spec.allocNodes) do n = n + 1 end
		return n
	end
	local before = allocated()
	local newClass = tonumber(p.classId)
	if p.classId ~= nil and not (newClass and build.spec.tree.classes[newClass]) then
		error(string.format("No class %s; list_classes gives the ids.", tostring(p.classId)), 0)
	end
	local apart = newClass and newClass ~= build.spec.curClassId and before > 1 and not build.spec:IsClassConnected(newClass)
	if p.strict and not p.resetTree and not p.connectPath and apart then
		error(string.format("%s starts away from the allocated tree, so the allocated nodes it cannot reach would be dropped. Pass connect_path to allocate a path to its start first, or reset_tree to drop them; nodesDropped then says how many went.",
			build.spec.tree.classes[newClass].name or tostring(newClass)), 0)
	end
	local snapshot = build:SaveDB("snapshot")
	local connected
	local ok, err = pcall(function()
		if apart and p.connectPath then
			if not build.spec:ConnectToClass(newClass) then error("no path connects the tree to that class", 0) end
			connected = allocated() - before
		end
		if p.classId ~= nil and tonumber(p.classId) ~= build.spec.curClassId then
			build.spec:SelectClass(tonumber(p.classId))
		end
		if p.ascendClassId ~= nil then
			build.spec:SelectAscendClass(tonumber(p.ascendClassId))
		end
		if p.secondaryAscendClassId ~= nil and build.spec.SelectSecondaryAscendClass then
			build.spec:SelectSecondaryAscendClass(tonumber(p.secondaryAscendClassId))
		end
	end)
	if not ok then
		local scope = M._scope
		M.load_build_xml({ xml = snapshot, name = build.buildName })
		M._scope = scope
		error("select_class failed and was rolled back: " .. tostring(err), 0)
	end
	build.spec:AddUndoState()
	refresh()
	local info = M.get_build()
	if p.strict then info.nodesDropped = math.max(0, before + (connected or 0) - allocated()) end
	info.nodesConnected = opt(connected)
	return info
end

-- PoB's ConnectToClass allocates the path it finds, so it is measured on a copy of the tree.
M.class_change_check = function(p)
	ensureBuild()
	local spec = build.spec
	local classId = tonumber(p and p.classId)
	if not (classId and spec.tree.classes[classId]) then
		error(string.format("No class %s; list_classes gives the ids.", tostring(p and p.classId)), 0)
	end
	local used, ascUsed = spec:CountAllocNodes()
	local out = { classId = classId, used = used, ascUsed = ascUsed, connected = true, pathNodes = 0 }
	if classId == spec.curClassId or used == 0 or spec:IsClassConnected(classId) then return out end
	out.connected = false
	local probe = new("PassiveSpec"):PassiveSpec(build, spec.treeVersion)
	probe.jewels = copyTable(spec.jewels)
	probe:RestoreUndoState(spec:CreateUndoState())
	out.pathNodes = probe:ConnectToClass(classId) and (probe:CountAllocNodes() - used) or null
	return out
end

-- ---------------------------------------------------------------------------
-- Passive tree
-- ---------------------------------------------------------------------------

local function requireNode(p)
	local id = tonumber(p and p.id)
	if not id then error("params.id (node id) is required", 0) end
	local node = build.spec.nodes[id]
	if not node then error("unknown node id " .. tostring(id), 0) end
	return node
end


local function nodeSummary(id, node)
	return {
		id = id,
		name = opt(node.dn or node.name),
		type = opt(node.type),
		stats = strArray(node.sd),
		allocated = node.alloc == true,
		ascendancyName = opt(node.ascendancyName),
		pathCost = node.path and #(nodeUtil.mainPath(node)) or null,
		reminder = node.reminderText and strArray(node.reminderText) or null,
	}
end

-- PoE1 masteries: the effects a mastery can take. An effect is unique on the
-- tree, so one held by another mastery of the same kind is marked taken.
local function masteryOptions(node)
	local spec = build.spec
	local out = array({})
	if IS_POE2 or node.type ~= "Mastery" or not node.masteryEffects then return out end
	for _, effect in ipairs(node.masteryEffects) do
		local taken = nil
		for nid, eid in pairs(spec.masterySelections or {}) do
			if eid == effect.effect and nid ~= node.id then taken = nid break end
		end
		local data = spec.tree.masteryEffects and spec.tree.masteryEffects[effect.effect]
		out[#out + 1] = { effect = effect.effect, stats = strArray(data and data.sd or effect.stats), takenBy = opt(taken) }
	end
	return out
end

-- Two uniques move their radius onto a keystone they name instead of using
-- their socket: From Nothing on PoE2, Impossible Escape on PoE1. Item.lua fills
-- these tables only for those jewels, and PassiveSpec:NodeInKeystoneRadius
-- branches on the table rather than the item title, so this does too.
local function radiusKeystoneNames(jewel)
	local jd = jewel and jewel.jewelData
	if not jd then return nil end
	local names = IS_POE2 and jd.fromNothingKeystones or jd.impossibleEscapeKeystones
	if type(names) ~= "table" or not next(names) then return nil end
	return names
end

--- The keystone node ids such a jewel's radius follows, or nil for an ordinary
--- jewel. keystoneMap is keyed by display name and its lowercase, which is the
--- form the parsed mod stores.
local function radiusKeystoneIds(jewel, tree)
	local names = radiusKeystoneNames(jewel)
	if not names then return nil end
	local ids = array({})
	for name in pairs(names) do
		local keystone = tree.keystoneMap and tree.keystoneMap[name]
		if keystone and keystone.x and keystone.y then ids[#ids + 1] = keystone.id end
	end
	if #ids == 0 then return nil end
	table.sort(ids)
	return ids
end

M.get_tree_state = function()
	ensureBuild()
	local spec = build.spec
	local alloc = array({})
	local weaponSetNodes = { array({}), array({}), array({}) }
	-- Nodes whose content differs from tree.json: attribute nodes switched to
	-- Str/Dex/Int, and `isSwitchable` ascendancy variants (e.g. Abyssal Lich).
	-- The renderer overlays these onto its static model.
	local overrides = {}
	local function override(id, node)
		overrides[tostring(id)] = {
			name = opt(node.dn),
			icon = opt(node.type == "Mastery" and node.activeIcon or node.icon),
			effect = opt(node.activeEffectImage),
			stats = strArray(node.sd),
			overlay = node.overlay and node.overlay.alloc and {
				alloc = node.overlay.alloc,
				path = node.overlay.path,
				unalloc = node.overlay.unalloc,
			} or null,
		}
	end
	local unsupported = {}
	local hiddenNodes = array({})
	for id, node in pairs(spec.nodes) do
		local tnode = spec.tree.nodes[id]
		local nc = M._nc.nodeLines(node)
		if nc then unsupported[tostring(id)] = strArray(nc) end
		if nodeUtil.variantHidden(spec, node) or nodeUtil.locked(spec, node) then hiddenNodes[#hiddenNodes + 1] = id end
		if node.alloc then
			alloc[#alloc + 1] = id
			local set = weaponSetNodes[node.allocMode or 0]
			if set then set[#set + 1] = id end
			if node.isAttribute and node.dn and node.dn ~= "Attribute" then
				override(id, node)
			end
			-- An allocated PoE1 mastery shows its chosen effect, not the option list.
			if not IS_POE2 and node.type == "Mastery" and spec.masterySelections and spec.masterySelections[id] then
				override(id, node)
			end
		end
		if tnode and tnode.isSwitchable then
			override(id, node)
		end
		-- Timeless jewels and tattoos rewrite a node in place (PassiveSpec:ReplaceNode);
		-- the renderer's static model still holds the original.
		if tnode and not overrides[tostring(id)] and (node.conqueredBy or (spec.hashOverrides and spec.hashOverrides[id]) or node.dn ~= tnode.dn) then
			override(id, node)
		end
	end
	table.sort(alloc)
	table.sort(hiddenNodes)
	for _, set in ipairs(weaponSetNodes) do table.sort(set) end
	local sockets = array({})
	-- Every socket in the spec, cluster jewel sub-sockets included; tree.sockets
	-- has only the base tree's.
	local socketIds = {}
	for nodeId, snode in pairs(spec.nodes) do
		if snode.type == "Socket" then socketIds[#socketIds + 1] = nodeId end
	end
	table.sort(socketIds)
	for _, nodeId in ipairs(socketIds) do
		local ok, _, jewel = pcall(build.itemsTab.GetSocketAndJewelForNodeID, build.itemsTab, nodeId)
		if ok and jewel then
			sockets[#sockets + 1] = {
				nodeId = nodeId,
				itemId = jewel.id,
				name = jewel.name,
				title = opt(jewel.title),
				baseName = opt(jewel.baseName),
				rarity = opt(jewel.rarity),
				radiusIndex = opt(spec.GetJewelRadiusIndex and spec:GetJewelRadiusIndex(jewel) or jewel.jewelRadiusIndex),
				radiusLabel = opt(jewel.jewelRadiusLabel),
				-- Timeless-style jewels: which legion's ring pair to draw.
				conqueror = opt(jewel.jewelData and jewel.jewelData.conqueredBy and jewel.jewelData.conqueredBy.conqueror and jewel.jewelData.conqueredBy.conqueror.type),
				-- Where this jewel's ring really belongs (PassiveTreeView.drawJewelRadius).
				radiusKeystones = opt(radiusKeystoneIds(jewel, spec.tree)),
			}
		end
	end
	local keystoneRadii = array({})
	for _, leap in pairs(IS_POE2 and spec.intuitiveLeapLikeNodes or {}) do
		if leap.from == "Keystone" then keystoneRadii[#keystoneRadii + 1] = leap.radiusIndex end
	end
	local coins = array({})
	for _, slot in ipairs(build.itemsTab.orderedSlots or {}) do
		if slot.slotName:match("^Prospero's Coin %d+$") then
			local ok, shown = pcall(slot.shown)
			local item = slot.selItemId and slot.selItemId ~= 0 and build.itemsTab.items[slot.selItemId] or nil
			coins[#coins + 1] = {
				slot = slot.slotName,
				shown = ok and shown and true or false,
				itemId = item and item.id or 0,
				name = item and item.name or null,
				rarity = item and opt(item.rarity) or null,
			}
		end
	end
	-- Cluster jewel subgraphs (PoE1): nodes PoB generates from the socketed
	-- jewel, absent from tree.json. Their ids start at 65536.
	local dynamic = array({})
	if not IS_POE2 then
		-- Everything a subgraph places: the jewel's own passives (ids from
		-- 65536) and the tree's sub-socket nodes PoB moves into the cluster.
		local seen = {}
		for _, sg in pairs(spec.subGraphs or {}) do
			for _, node in pairs(sg.nodes or {}) do
				local id = node.id
				if type(id) == "number" and node.x and node.y and not seen[id] then
					seen[id] = true
					local links = array({})
					for _, other in ipairs(node.linked or {}) do links[#links + 1] = other.id end
					dynamic[#dynamic + 1] = {
						id = id,
						name = opt(node.dn),
						type = opt(node.type),
						stats = strArray(node.sd),
						x = node.x,
						y = node.y,
						icon = opt(node.icon),
						links = links,
						expansion = node.expansionJewel ~= nil,
						allocated = node.alloc == true,
					}
				end
			end
		end
	end
	-- One entry per cluster subgraph: its centre and the orbits it uses, which
	-- pick the ring art (PassiveTreeView.lua renderGroup with isExpansion).
	local dynamicGroups = array({})
	if not IS_POE2 then
		for _, sg in pairs(spec.subGraphs or {}) do
			local g = sg.group
			if g and g.x and g.y then
				local orbits = array({})
				for orbit in pairs(g.oo or {}) do orbits[#orbits + 1] = orbit end
				table.sort(orbits)
				dynamicGroups[#dynamicGroups + 1] = { x = g.x, y = g.y, orbits = orbits }
			end
		end
	end
	-- Anoint and Megalomaniac passives live in grantedPassives, not spec.allocNodes.
	local granted = array({})
	local grantedPassives = build.calcsTab.mainEnv and build.calcsTab.mainEnv.grantedPassives or {}
	if next(grantedPassives) then
		local sources = {}
		local function resolve(value)
			if spec.ResolveGrantedPassiveNodes then return spec:ResolveGrantedPassiveNodes(value) end
			local name = type(value) == "table" and value.name or value
			if type(name) ~= "string" then return {} end
			return { spec.tree.notableMap[name] or spec.tree.ascendancyMap[name] }
		end
		for _, slot in ipairs(build.itemsTab.orderedSlots or {}) do
			local itemId = slot.nodeId and (spec.jewels[slot.nodeId] or slot.selItemId) or slot.selItemId
			local item = build.itemsTab.items[itemId]
			local mods = item and (item.modList or (item.slotModList and item.slotModList[slot.slotNum or 1]))
			if mods and (not slot.nodeId or spec.allocNodes[slot.nodeId]) then
				for _, mod in ipairs(mods) do
					if mod.name == "GrantedPassive" or mod.name == "GrantedAscendancyNode" then
						for _, node in pairs(resolve(mod.value)) do
							if not sources[node.id] then sources[node.id] = { item = item.title or item.name, rarity = item.rarity, slot = not slot.nodeId and (slot.label or slot.slotName) or nil } end
						end
					end
				end
			end
		end
		for id in pairs(grantedPassives) do
			local src = sources[id] or {}
			granted[#granted + 1] = { id = id, source = opt(src.item), rarity = opt(src.rarity), slot = opt(src.slot) }
		end
		table.sort(granted, function(a, b) return a.id < b.id end)
	end
	local used, ascUsed, secondaryAscUsed, socketCount, ws1Used, ws2Used, ws3Used = countAllocNodes(spec)
	local level = build.characterLevel or 1
	local mainOutput = build.calcsTab.mainOutput or {}
	local extra = mainOutput.ExtraPoints or 0
	local questLow, questHigh, extraLow, extraHigh = questPointsForLevel(level, extra)
	return {
		hasPath = spec.__reduxPath ~= nil,
		treeVersion = spec.treeVersion,
		classId = spec.curClassId,
		className = spec.curClassName,
		ascendClassId = spec.curAscendClassId,
		ascendClassName = opt(spec.curAscendClassName),
		allocatedNodes = alloc,
		allocatedNodeCount = #alloc,
		grantedNodes = granted,
		unsupported = unsupported,
		weaponSet1Nodes = weaponSetNodes[1],
		weaponSet2Nodes = weaponSetNodes[2],
		weaponSet3Nodes = weaponSetNodes[3],
		weaponSetCount = itemUtil.weaponSetCount(),
		pointsUsed = used,
		passivePointsSpent = nodeUtil.passivePointsSpent(used, ws1Used, ws2Used, ws3Used),
		mainTreePointsUsed = used - ws1Used - ws2Used - ws3Used,
		ascendancyPointsUsed = ascUsed,
		secondaryAscendancyPointsUsed = secondaryAscUsed,
		jewelSocketsUsed = socketCount,
		weaponSet1PointsUsed = ws1Used,
		weaponSet2PointsUsed = ws2Used,
		weaponSet3PointsUsed = ws3Used,
		weaponSetPointsAvailablePerSet = IS_POE2 and (build.maxWeaponSets or 0) + (mainOutput.PassivePointsToWeaponSetPoints or 0) or 0,
		-- PoB tracks points spent but not the budget. Levels give 1 point each
		-- after the first; the rest are campaign quest rewards, which depend on
		-- progress rather than level, hence the range.
		characterLevel = level,
		pointsFromLevels = math.max(0, level - 1),
		questPointsMin = questLow,
		questPointsMax = questHigh,
		extraPoints = extra,
		pointsAvailableMin = math.max(0, level - 1) + questLow + extraLow,
		pointsAvailableMax = math.max(0, level - 1) + questHigh + extraHigh,
		ascendancyPointsAvailable = 8,
		overrides = overrides,
		hiddenNodes = hiddenNodes,
		sockets = sockets,
		keystoneRadii = keystoneRadii,
		coins = coins,
		dynamicNodes = dynamic,
		dynamicGroups = dynamicGroups,
		rev = M._revision.now(),
	}
end

-- Allocated node ids of any spec, without switching to it (compare overlay).
M.spec_alloc = function(p)
	ensureBuild()
	local spec = build.treeTab.specList[tonumber(p and p.index) or -1]
	if not spec then error("unknown spec index " .. tostring(p and p.index), 0) end
	local ids = array({})
	for id, node in pairs(spec.nodes) do
		if node.alloc then ids[#ids + 1] = id end
	end
	table.sort(ids)
	local masteries = array({})
	for id, effect in pairs(spec.masterySelections or {}) do
		if spec.nodes[id] and spec.nodes[id].alloc then masteries[#masteries + 1] = { id = id, effect = effect } end
	end
	table.sort(masteries, function(a, b) return a.id < b.id end)
	return { index = tonumber(p.index), allocatedNodes = ids, masteries = masteries }
end

-- Only the tree view sends a weapon set, so every other caller allocates into the main tree.
local function weaponSetParam(p)
	local mode = IS_POE2 and tonumber(p and p.weaponSet) or 0
	return (mode == 1 or mode == 2 or mode == 3 and itemUtil.weaponSetCount() == 3) and mode or 0
end

local function checkedWeaponSetParam(p)
	local raw = p and p.weaponSet
	if raw == nil or raw == null then return 0 end
	local mode = tonumber(raw)
	if not mode or mode ~= math.floor(mode) or mode < 0 or mode > 3 then
		error("params.weaponSet must be 0, 1, 2 or 3", 0)
	end
	if mode == 0 then return 0 end
	if not IS_POE2 then error("weapon set passives are only supported in Path of Exile 2", 0) end
	local count = itemUtil.weaponSetCount()
	if mode > count then
		error(string.format("weapon set %d is not available (this build has %d weapon sets)", mode, count), 0)
	end
	return mode
end

local function withAllocMode(mode, fn, ...)
	if not IS_POE2 then return fn(...) end
	local spec = build.spec
	spec.allocMode = mode
	local ok, res = pcall(fn, ...)
	spec.allocMode = 0
	if not ok then error(res, 0) end
	return res
end

function nodeUtil.touchesWeaponSet(node)
	for i = 2, #(node.path or {}) do
		local other = node.path[i]
		if other.alloc and (other.allocMode or 0) > 0 then return true end
	end
	for _, other in ipairs(node.linked or {}) do
		if other.alloc and (other.allocMode or 0) > 0 then return true end
	end
	return false
end

--- The main tree route PoB really allocates; `node.path` leaves out weapon set passives it would move.
function nodeUtil.mainPath(node)
	local path = node.path or {}
	if IS_POE2 and node.path and not node.alloc then
		local spec = build.spec
		local ok, eff = pcall(withAllocMode, 0, spec.GetEffectiveAllocationPath, spec, node)
		if ok and eff then path = eff end
	end
	local moved = 0
	for _, n in ipairs(path) do
		if n.alloc and (n.allocMode or 0) > 0 then moved = moved + 1 end
	end
	return path, moved
end

--- The route PoB allocates for `mode` (0 = main tree, 1-3 = weapon set).
function nodeUtil.weaponSetPath(node, mode)
	if mode == 0 then
		local path, moved = nodeUtil.mainPath(node)
		return path, moved, nil
	end
	if node.alloc then return {}, 0, nil end
	if not node.path then
		return {}, 0, string.format("%s has no path from the allocated tree", node.dn or node.name or tostring(node.id))
	end
	local ok, eff = pcall(withAllocMode, mode, build.spec.GetEffectiveAllocationPath, build.spec, node)
	if ok and not eff then
		return {}, 0, string.format("No path reaches %s in weapon set %d", node.dn or node.name or tostring(node.id), mode)
	end
	return (ok and eff) or node.path, 0, nil
end

function nodeUtil.openMastery(node)
	return not IS_POE2 and node.type == "Mastery" and node.allMasteryOptions and true or false
end

--- Nodes that change rules more often than amounts, so PoB checks each native score.
function nodeUtil.changesRules(node)
	return node.type == "Keystone" or node.ascendancyName ~= nil or nodeUtil.openMastery(node)
end

function nodeUtil.masteryEffectNodes(node)
	local spec = build.spec
	local list = {}
	for _, choice in ipairs(node.masteryEffects or {}) do
		local takenBy = isValueInTable(spec.masterySelections, choice.effect)
		local effect = (not takenBy or takenBy == node.id) and spec.tree.masteryEffects[choice.effect]
		if effect then
			local effectNode = { id = node.id, type = node.type, name = node.name, sd = {} }
			for k, line in ipairs(effect.sd or {}) do effectNode.sd[k] = line end
			spec.tree:ProcessStats(effectNode)
			if effectNode.modKey ~= "" then list[#list + 1] = effectNode end
		end
	end
	return list
end

-- PoB keeps the chosen option of a multiple-choice node in hashOverrides, as variantEffectId.
function nodeUtil.variantOptions(node)
	local spec = build.spec
	local tnode = spec.tree.nodes[node.id]
	local out = array({})
	if not (tnode and tnode.isMultipleChoiceVariant) then return out, null end
	for _, option in ipairs(tnode.options or {}) do
		out[#out + 1] = { effect = option.effectId, name = opt(option.dn or option.name), stats = strArray(option.sd or {}) }
	end
	local chosen = spec.hashOverrides and spec.hashOverrides[node.id]
	return out, opt(chosen and chosen.variantEffectId)
end

function nodeUtil.variantHidden(spec, node)
	return node.variantRequirement ~= nil and spec.IsNodeVariantVisible ~= nil and not spec:IsNodeVariantVisible(node)
end

-- PoB draws a node with an unlock constraint only once all its unlock nodes are allocated (PassiveTreeView checkUnlockConstraints).
function nodeUtil.locked(spec, node)
	local lock = node.unlockConstraint
	if not lock then return false end
	for _, id in ipairs(lock.nodes or {}) do
		if not (spec.nodes[id] and spec.nodes[id].alloc) then return true end
	end
	return false
end

function nodeUtil.findVariant(node, choice)
	local options = nodeUtil.variantOptions(node)
	local tnode = build.spec.tree.nodes[node.id]
	local label = tnode and tnode.dn or node.dn or node.id
	if #options == 0 then error(string.format("%s has no options to choose", label), 0) end
	local want = tonumber(choice)
	local names = {}
	for _, o in ipairs(options) do
		if (want and o.effect == want) or (not want and type(choice) == "string" and o.name ~= null and o.name:lower() == choice:lower()) then return o.effect end
		names[#names + 1] = string.format("%d (%s)", o.effect, o.name ~= null and o.name or "?")
	end
	error(string.format("%s has no option %s; pass option as one of %s", label, tostring(choice), table.concat(names, ", ")), 0)
end

-- Node i of a score_nodes call takes the main engine's path when one is supplied: shortest paths can tie.
function nodeUtil.powerPathChange(p, i, node, effectNode)
	local fallback = (effectNode or not node.alloc) and node.path or node.depends
	local set = {}
	local given = p.paths and p.paths[i]
	if type(given) == "table" and #given > 0 then
		for _, pid in ipairs(given) do
			local pn = build.spec.nodes[pid]
			if pn then set[pn] = true end
		end
	else
		for _, pn in pairs(fallback or {}) do set[pn] = true end
	end
	if effectNode then
		set[node] = nil
		set[effectNode] = true
	elseif node.alloc then
		return { removeNodes = set }
	end
	return { addNodes = set }
end

--- Must match PowerBuilder's cache key: one modKey can stand for nodes that calculate differently.
function nodeUtil.powerKey(node)
	local env = build.calcsTab.mainEnv
	local key = node.modKey .. "|" .. node.type .. (node.isAttribute and "|attribute" or "")
		.. (node.ascendancyName and "|" .. node.ascendancyName or "") .. "|" .. (node.allocMode or 0)
		.. (node.isTattoo and "|" .. tostring(node.overrideType) or "")
	for index, rad in ipairs(env and env.radiusJewelList or {}) do
		if rad.nodes[node.id] then key = key .. "|" .. index end
	end
	return key
end

-- What PoB scores changes against, so another engine can check that it starts from the same numbers.
function nodeUtil.powerBase(calcsTab)
	local powerStat = calcsTab.powerStat
	local _, output = nodeUtil.powerCalc(calcsTab, powerStat)
	if powerStat and powerStat.stat then
		return array({ data.powerStatList.GetFromOutput(output, powerStat) })
	end
	return array({
		output.CombinedDPS + (output.Minion and output.Minion.CombinedDPS or 0),
		output.LifeUnreserved, output.Life, output.Armour, output.Evasion,
		output.EnergyShieldRecoveryCap or output.EnergyShield,
		output.LifeRegenRecovery, output.EnergyShieldRegenRecovery,
	})
end

--- Must calculate as PowerBuilder does: PoE2's reads only the Full DPS roll-up, or skips EHP unless the stat needs it.
function nodeUtil.powerCalc(calcsTab, powerStat)
	local useFullDPS = powerStat and powerStat.stat == "FullDPS"
	local calcFunc, calcBase = calcsTab:GetMiscCalculator()
	if not IS_POE2 then
		return function(override) return calcFunc(override, useFullDPS) end, calcBase
	end
	if useFullDPS and calcBase.FullDPS then
		local fast = { fullDPSOnly = true }
		return function(override) return calcFunc(override, true, fast) end, calcBase
	end
	local skipEHP = not (powerStat and powerStat.requiresEHP)
	return function(override) return calcFunc(override, useFullDPS, nil, skipEHP) end, calcBase
end

--- PoE2's PowerBuilder scores a whole path only for the nodes its power report lists.
function nodeUtil.reportsPath(node)
	if IS_POE2 then return build.treeTab:IsPowerReportNode(node) end
	return not node.ascendancyName
end

-- PassiveTreeView's rule for keystones and jewel sockets: the reason a click is refused, or nil.
local function weaponSetBlock(node, mode)
	if not IS_POE2 or not (node.type == "Keystone" or node.type == "Socket" or node.containJewelSocket) then return nil end
	local kind = node.type == "Keystone" and "keystones" or "jewel sockets"
	if not node.alloc and node.path then
		if mode > 0 then return "Cannot allocate " .. kind .. " while weapon set " .. mode .. " is selected" end
		if nodeUtil.touchesWeaponSet(node) then return "Cannot allocate " .. kind .. " connected to weapon set passives" end
	elseif node.alloc and (node.allocMode or 0) == 0 and mode > 0 then
		return "Cannot remove main tree " .. kind .. " while weapon set " .. mode .. " is selected"
	end
	return nil
end

local function wrongWeaponSetAlloc(node, mode)
	if not IS_POE2 or not node.alloc then return nil end
	local cur = node.allocMode or 0
	if cur == mode then return nil end
	local label = node.dn or node.name or tostring(node.id)
	local from = cur == 0 and "the main tree" or ("weapon set " .. cur)
	local to = mode == 0 and "the main tree" or ("weapon set " .. mode)
	return string.format("%s is already allocated in %s (deallocate it first to move it to %s)", label, from, to)
end

-- Allocate a traced path (shift-hover in the tree). `ids` must run from the
-- tree side to the target; PoB's AllocNode takes it as the alternate path.
M.alloc_trace = function(p)
	ensureBuild()
	if not p or type(p.ids) ~= "table" or #p.ids == 0 then error("params.ids is required", 0) end
	local spec = build.spec
	local nodes = {}
	for i, id in ipairs(p.ids) do
		local n = spec.nodes[tonumber(id)]
		if not n then error("unknown node id " .. tostring(id), 0) end
		nodes[i] = n
	end
	-- PoB takes an explicit path on trust: GetEffectiveAllocationPath returns
	-- altPath unchecked, and a chain that never reaches the tree is then
	-- dropped by BuildAllDependsAndPaths. The call reports success having
	-- allocated nothing, so connectivity is checked here instead.
	local mode = checkedWeaponSetParam(p)
	local first = nodes[1]
	if not first.alloc then
		local rooted = false
		for _, other in ipairs(first.linked or {}) do
			if other.alloc and (mode == 0 or (other.allocMode or 0) == 0 or other.allocMode == mode) then
				rooted = true break
			end
		end
		if not rooted then
			if mode > 0 then
				error("node " .. first.id .. " does not touch the main tree or weapon set " .. mode, 0)
			end
			error("node " .. first.id .. " does not touch the allocated tree, so this path has no root", 0)
		end
	elseif mode > 0 and (first.allocMode or 0) > 0 and first.allocMode ~= mode then
		error(string.format("Cannot path from weapon set %d into weapon set %d", first.allocMode, mode), 0)
	end
	for i = 2, #nodes do
		local prev, cur = nodes[i - 1], nodes[i]
		local linked = false
		for _, other in ipairs(prev.linked or {}) do
			if other.id == cur.id then linked = true break end
		end
		if not linked then
			error("nodes " .. prev.id .. " and " .. cur.id .. " are not connected", 0)
		end
	end

	local target = nodes[#nodes]
	local blocked = weaponSetBlock(target, mode)
	if not blocked and mode > 0 and target.isCampaignReward then
		blocked = "Campaign reward nodes stay on the main tree"
	end
	if not blocked then
		blocked = wrongWeaponSetAlloc(target, mode)
	end
	if blocked then error(blocked, 0) end
	if not target.path then error("target node cannot be reached", 0) end
	if mode > 0 then
		for i = 1, #nodes - 1 do
			if not nodes[i].alloc then
				local reason = weaponSetBlock(nodes[i], mode)
				if reason then error(reason, 0) end
			elseif (nodes[i].allocMode or 0) > 0 and nodes[i].allocMode ~= mode then
				error(string.format("Cannot path from weapon set %d into weapon set %d", nodes[i].allocMode, mode), 0)
			end
		end
	end
	local attr = tonumber(p.attribute)
	if attr and (attr < 1 or attr > 3) then error("params.attribute must be 1 (Strength), 2 (Dexterity) or 3 (Intelligence)", 0) end
	if attr then spec.attributeIndex = attr end
	withAllocMode(mode, spec.AllocNode, spec, target, nodes)
	spec:AddUndoState()
	refresh()
	return M.get_tree_state()
end

-- Node ids inside one jewel radius of a socket (tree-space precomputed map).
-- From Nothing and Impossible Escape reach the nodes in radius of the keystones
-- they name instead of the socket's own (PassiveSpec:NodeInKeystoneRadius).
M.socket_nodes = function(p)
	ensureBuild()
	local id = tonumber(p and p.id)
	local ri = tonumber(p and p.radiusIndex)
	local spec = build.spec
	local socket = spec.tree.sockets[id or -1]
	if not socket then error("unknown socket " .. tostring(p and p.id), 0) end
	local set = {}
	local ok, _, jewel = pcall(build.itemsTab.GetSocketAndJewelForNodeID, build.itemsTab, id)
	local names = ok and radiusKeystoneNames(jewel) or nil
	-- A tree that does not carry the named keystone falls back to the socket,
	-- so the ring and the highlight never simply vanish.
	local onKeystone = false
	if names and ri then
		for keystoneName in pairs(names) do
			local keystone = spec.tree.keystoneMap and spec.tree.keystoneMap[keystoneName]
			if keystone then
				onKeystone = true
				local map = keystone.nodesInRadius and keystone.nodesInRadius[ri]
				if map then
					for nid in pairs(map) do set[nid] = true end
				end
			end
		end
	end
	if not onKeystone then
		local map = socket.nodesInRadius and ri and socket.nodesInRadius[ri]
		if map then
			for nid in pairs(map) do set[nid] = true end
		end
	end
	local ids = array({})
	for nid in pairs(set) do ids[#ids + 1] = nid end
	table.sort(ids)
	return { id = id, radiusIndex = opt(ri), nodes = ids }
end

-- Hover preview: the allocation path for an unallocated node, or the nodes
-- that would be removed with an allocated one (PassiveTreeView's hoverPath /
-- hoverDep).
M.node_hover = function(p)
	ensureBuild()
	local node = requireNode(p)
	local mode = weaponSetParam(p)
	local blocked = weaponSetBlock(node, mode)
	local out = { id = node.id, allocated = node.alloc == true, path = array({}), depends = array({}), blocked = opt(blocked) }
	-- PoB shows the Unseen Path's nodes while its unallocated node is hovered, and keys that on node id 5571.
	if node.id == 5571 and not node.alloc then
		out.reveal = array({})
		for _, dep in ipairs(node.depends or {}) do
			if dep.unlockConstraint and dep.unlockConstraint.nodes[1] == 5571 then out.reveal[#out.reveal + 1] = dep.id end
		end
	end
	if node.alloc then
		for i, n in ipairs(node.depends or {}) do out.depends[i] = n.id end
	elseif node.path then
		local ok, path = pcall(withAllocMode, mode, build.spec.GetEffectiveAllocationPath, build.spec, node)
		if ok and not path then
			out.blocked = blocked or ("No path reaches this node in weapon set " .. mode)
			return out
		end
		path = (ok and path) or node.path or {}
		for i, n in ipairs(path) do out.path[i] = n.id end
		out.cost = node.isCampaignReward and 0 or #path
	end
	return out
end

-- PoB's "Mod differences" block from the node tooltip (PassiveTreeView), as
-- sized, colour-coded lines: what allocating or unallocating this node, and
-- then the whole path to it, does to the sidebar stats. `path` overrides the
-- engine's own path so a shift-traced route compares what the UI highlights.
M.node_compare = function(p)
	ensureBuild()
	local node = requireNode(p)
	local mode = weaponSetParam(p)
	local calcsTab = build.calcsTab
	local granted = (calcsTab.mainEnv.grantedPassives or {})[node.id] == true
	local path = {}
	if type(p.path) == "table" and #p.path > 0 then
		for _, pid in ipairs(p.path) do
			local pn = build.spec.nodes[tonumber(pid) or -1]
			if pn then path[#path + 1] = pn end
		end
	elseif node.alloc then
		for _, pn in pairs(node.depends or {}) do path[#path + 1] = pn end
	else
		local ok, eff = pcall(withAllocMode, mode, build.spec.GetEffectiveAllocationPath, build.spec, node)
		for _, pn in pairs((ok and eff) or node.path or {}) do path[#path + 1] = pn end
	end
	local pathNodes = {}
	for _, pn in ipairs(path) do pathNodes[pn] = true end

	local calcFunc, calcBase = calcsTab:GetMiscCalculator(build)
	local nodeOutput, pathOutput
	if node.alloc then
		nodeOutput = calcFunc({ removeNodes = { [node] = true } })
		if #path > 1 then pathOutput = calcFunc({ removeNodes = pathNodes }) end
	elseif granted then
		nodeOutput = calcFunc({ removeNodes = { [node.id] = true } })
	else
		nodeOutput = calcFunc({ addNodes = { [node] = true } })
		if #path > 1 then pathOutput = calcFunc({ addNodes = pathNodes }) end
	end

	local tt = new("Tooltip"):Tooltip()
	local heads = {}
	local function compare(output, header, nodeCount)
		local at = #tt.lines + 1
		local n = build:AddStatComparesToTooltip(tt, calcBase, output, header, nodeCount)
		if n > 0 then heads[at] = true end
		return n
	end
	local count = compare(nodeOutput,
		granted and "^7This node is granted by an item. Removing it will give you:"
		or node.alloc and "^7Unallocating this node will give you:"
		or "^7Allocating this node will give you:")
	if pathOutput and not granted and (#(node.intuitiveLeapLikesAffecting or {}) == 0 or node.alloc) then
		count = count + compare(pathOutput,
			node.alloc and "^7Unallocating this node and all nodes depending on it will give you:"
			or "^7Allocating this node and all nodes leading to it will give you:", #path)
	end

	-- A minion build puts the "Minion:" caption in the header line itself.
	local NL = string.char(10)
	local lines = array({})
	for i, l in ipairs(tooltipPayload(tt).lines) do
		if tostring(l.text):find(NL, 1, true) then
			for piece in tostring(l.text):gmatch("[^" .. NL .. "]+") do
				lines[#lines + 1] = { size = l.size, text = piece, center = l.center, sep = l.sep, font = l.font, head = heads[i] }
			end
		else
			l.head = heads[i]
			lines[#lines + 1] = l
		end
	end
	return {
		id = node.id,
		allocated = node.alloc == true,
		granted = granted,
		pathCount = #path,
		changes = count,
		lines = lines,
		rev = M._revision.now(),
	}
end

-- Left-click on a node, following PassiveTreeView:Draw's click handling:
-- deallocate, switch attribute, switch ascendancy (same class directly,
-- cross-class after confirmation), or allocate along the path.
-- params: { id, attribute = 1|2|3 (Str/Dex/Int), confirm = "reset"|"connect", weaponSet = 0|1|2|3 }
local function treeClick(p, node)
	local spec = build.spec
	local attr = tonumber(p.attribute)
	if attr and (attr < 1 or attr > 3) then error("params.attribute must be 1 (Strength), 2 (Dexterity) or 3 (Intelligence)", 0) end

	-- A PoE1 mastery is allocated with one of its effects; PoB opens a picker.
	if not IS_POE2 and node.type == "Mastery" and node.masteryEffects and not node.alloc then
		if p.effect then return M.select_mastery(p) end
		if node.path then
			return {
				needsMastery = true,
				id = node.id,
				name = opt(node.dn),
				effects = masteryOptions(node),
				selected = opt(spec.masterySelections and spec.masterySelections[node.id]),
			}
		end
	end

	if node.alloc then
		if node.isAttribute and attr then
			spec.attributeIndex = attr
			spec:SwitchAttributeNode(node.id, attr)
			spec:BuildAllDependsAndPaths()
		elseif node.isAttribute then
			spec.hashOverrides[node.id] = nil
			spec:DeallocNode(node)
		else
			spec:DeallocNode(node)
		end
		spec:AddUndoState()
		refresh()
		return M.get_tree_state()
	end

	if node.ascendancyName then
		local cur = spec.curAscendClass and (spec.curAscendClass.replace or spec.curAscendClassBaseName)
		local different = spec.curAscendClassId == 0 or node.ascendancyName ~= cur
		if different and not (spec.curSecondaryAscendClass and node.ascendancyName == spec.curSecondaryAscendClass.id) then
			local targetAscendClassId
			for ascendClassId, ascendClass in pairs(spec.curClass.classes) do
				if ascendClass.id == node.ascendancyName then targetAscendClassId = ascendClassId break end
			end
			if targetAscendClassId then
				spec:SelectAscendClass(targetAscendClassId)
			else
				local targetBaseClassId
				for classId, classData in pairs(spec.tree.classes) do
					for ascendClassId, ascendClass in pairs(classData.classes) do
						if ascendClass.id == node.ascendancyName then
							targetBaseClassId, targetAscendClassId = classId, ascendClassId
							break
						end
					end
					if targetBaseClassId then break end
				end
				if targetBaseClassId then
					local used = spec:CountAllocNodes()
					if used == 0 or spec:IsClassConnected(targetBaseClassId) or p.confirm == "reset" then
						spec:SelectClass(targetBaseClassId)
						spec:SelectAscendClass(targetAscendClassId)
					elseif p.confirm == "connect" then
						if not spec:ConnectToClass(targetBaseClassId) then
							error("no path connects the tree to that class", 0)
						end
						spec:SelectClass(targetBaseClassId)
						spec:SelectAscendClass(targetAscendClassId)
					else
						return {
							needsConfirm = "class_change",
							className = spec.tree.classes[targetBaseClassId].name,
							ascendClassName = node.ascendancyName,
							id = node.id,
						}
					end
				end
			end
			spec:SetWindowTitleWithBuildClass()
		end
	end

	local target = spec.nodes[node.id]
	if target and target.path then
		-- PoB gives attribute nodes along the path the held attribute too.
		if attr then spec.attributeIndex = attr end
		if target.isAttribute then
			if not attr then
				return { needsAttribute = true, id = target.id }
			end
			spec:SwitchAttributeNode(target.id, attr)
			target = spec.nodes[node.id]
		end
		if target.isMultipleChoiceVariant then
			if p.option == nil then
				local options, selected = nodeUtil.variantOptions(target)
				return { needsOption = true, id = target.id, name = opt(target.dn), options = options, selected = selected }
			end
			spec:SwitchVariantNode(target.id, nodeUtil.findVariant(target, p.option))
			target = spec.nodes[node.id]
		end
		spec:AllocNode(target)
	end
	spec:AddUndoState()
	refresh()
	return M.get_tree_state()
end

M.tree_click = function(p)
	ensureBuild()
	local node = requireNode(p)
	local mode = weaponSetParam(p)
	local blocked = weaponSetBlock(node, mode)
	if blocked then return { blocked = blocked, id = node.id } end
	return withAllocMode(mode, treeClick, p, node)
end

-- Allocate a PoE1 mastery with an effect, or change an allocated one's
-- effect. Mirrors TreeTab:SaveMasteryPopup.
M.select_mastery = function(p)
	ensureBuild()
	local node = requireNode(p)
	local spec = build.spec
	if node.type ~= "Mastery" or not node.masteryEffects then error("params.id must be a mastery node", 0) end
	local effect = spec.tree.masteryEffects and spec.tree.masteryEffects[tonumber(p.effect) or -1]
	if not effect then error("unknown mastery effect " .. tostring(p.effect), 0) end
	local own = false
	for _, option in ipairs(node.masteryEffects) do
		if option.effect == effect.id then own = true break end
	end
	if not own then error(string.format("effect %d belongs to another mastery; node_info lists mastery %d's own effects", effect.id, node.id), 0) end
	for nid, eid in pairs(spec.masterySelections) do
		if eid == effect.id and nid ~= node.id then error("that effect is already taken by mastery " .. tostring(nid), 0) end
	end
	node.sd = effect.sd
	node.allMasteryOptions = false
	node.reminderText = { "Tip: Right click to select a different effect" }
	spec.tree:ProcessStats(node)
	spec.masterySelections[node.id] = effect.id
	if not node.alloc then spec:AllocNode(node) end
	spec:AddUndoState()
	refresh()
	return M.get_tree_state()
end

-- Choose the option of a multiple-choice node, allocating it when it is not yet; mirrors TreeTab:ModifyVariantPopup.
M.select_node_option = function(p)
	ensureBuild()
	local node = requireNode(p)
	local spec = build.spec
	local effect = nodeUtil.findVariant(node, p.option)
	if not node.alloc and not node.path then error(string.format("%s has no path from the allocated tree", node.dn or node.id), 0) end
	spec:SwitchVariantNode(node.id, effect)
	if node.alloc then
		spec:BuildAllDependsAndPaths()
	else
		spec:AllocNode(spec.nodes[node.id])
	end
	spec:AddUndoState()
	refresh()
	return M.get_tree_state()
end

M.switch_attribute = function(p)
	ensureBuild()
	local node = requireNode(p)
	local attr = tonumber(p.attribute)
	if not node.isAttribute or not attr then error("params.id must be an attribute node and params.attribute 1..3", 0) end
	build.spec.attributeIndex = attr
	build.spec:SwitchAttributeNode(node.id, attr)
	build.spec:BuildAllDependsAndPaths()
	build.spec:AddUndoState()
	refresh()
	return M.get_tree_state()
end

nodeUtil.fixedRoutes = {
	on = false,
	setPairs = function(method, own)
		for i = 1, 255 do
			local name = debug.getupvalue(method, i)
			if not name then return end
			if name == "pairs" then
				debug.upvaluejoin(method, i, function() return own end, 1)
				return
			end
		end
	end,
	pairs = function(list)
		local first = next(list)
		if type(first) ~= "number" or list == nodeUtil.fixedRoutes.nodes then return pairs(list) end
		local ids = {}
		for id in pairs(list) do ids[#ids + 1] = id end
		table.sort(ids)
		local at = 0
		return function()
			while true do
				at = at + 1
				local id = ids[at]
				if id == nil then return nil end
				if list[id] ~= nil then return id, list[id] end
			end
		end
	end,
	byId = function(a, b) return a.id < b.id end,
	sortLinks = function(spec)
		for _, node in pairs(spec.nodes) do
			local linked = node.linked
			for i = 2, #linked do
				if linked[i].id < linked[i - 1].id then
					table.sort(linked, nodeUtil.fixedRoutes.byId)
					break
				end
			end
		end
	end,
}

M.fixed_routes = function(p)
	local fixed, class = nodeUtil.fixedRoutes, common.classes.PassiveSpec
	local on = p and p.on == true
	if on ~= fixed.on then
		fixed.on = on
		fixed.build = fixed.build or class.BuildAllDependsAndPaths
		local ordered = on and fixed.pairs or pairs
		fixed.setPairs(fixed.build, ordered)
		if class.GetAllocationPath then fixed.setPairs(class.GetAllocationPath, ordered) end
		-- Compiled code holds on to the old `pairs`.
		jit.flush()
		class.BuildAllDependsAndPaths = on and function(spec)
			fixed.nodes = spec.nodes
			fixed.sortLinks(spec)
			return fixed.build(spec)
		end or fixed.build
		if build and build.treeTab then
			for _, spec in ipairs(build.treeTab.specList) do spec:BuildAllDependsAndPaths() end
		end
	end
	return { on = fixed.on }
end

M.export_tree_url = function()
	ensureBuild()
	return { url = build.spec:EncodeURL("https://www.pathofexile.com/passive-skill-tree/") }
end

M.import_tree_url = function(p)
	ensureBuild()
	if not p or type(p.url) ~= "string" or p.url == "" then error("params.url is required", 0) end
	local err = build.spec:DecodeURL(p.url)
	if err then error(err, 0) end
	build.spec:BuildAllDependsAndPaths()
	build.spec:AddUndoState()
	refresh()
	return M.get_tree_state()
end

nodeUtil.IDENTITY_STAT = { stat = "Identity", label = "Identity (Offence + Defence)", requiresEHP = true, identity = true }

function nodeUtil.identityScore(out, base, ctx)
	if not (out and base) then return 0 end
	local keys = ctx and ctx.keys or {}
	local id = ctx and ctx.identity
	local bDps = math.max(base.CombinedDPS or 0, gearUtil.optMinionDps(base))
	local oDps = math.max(out.CombinedDPS or 0, gearUtil.optMinionDps(out))
	local dpsTerm = bDps > 0 and ((oDps - bDps) / bDps) or (oDps > 0 and 1 or 0)
	local defTerm = 0
	local bEhp, oEhp = base.TotalEHP or 0, out.TotalEHP or 0
	if bEhp > 0 then defTerm = defTerm + 0.55 * ((oEhp - bEhp) / bEhp) end
	local bWeak, oWeak = gearUtil.weakMaxHit(base), gearUtil.weakMaxHit(out)
	if bWeak > 0 then defTerm = defTerm + 0.35 * ((oWeak - bWeak) / bWeak) end
	if keys.ci or (id and id.pool == "es") then
		local bEs, oEs = base.EnergyShield or 0, out.EnergyShield or 0
		if bEs > 0 then defTerm = defTerm + 0.30 * ((oEs - bEs) / bEs) end
	elseif keys.mom or keys.eb then
		local bM, oM = base.ManaUnreserved or base.Mana or 0, out.ManaUnreserved or out.Mana or 0
		if bM > 0 then defTerm = defTerm + 0.25 * ((oM - bM) / bM) end
	else
		local bL, oL = base.LifeUnreserved or base.Life or 0, out.LifeUnreserved or out.Life or 0
		if bL > 0 then defTerm = defTerm + 0.25 * ((oL - bL) / bL) end
	end
	local stackTerm = 0
	if id and id.stacks then
		for _, st in ipairs(id.stacks) do
			local statKey = type(st) == "table" and st.stat or st
			local bv, ov = tonumber(base[statKey]) or 0, tonumber(out[statKey]) or 0
			if bv > 0 then stackTerm = stackTerm + 0.15 * ((ov - bv) / bv) end
		end
	end
	local pen = 0
	if keys.preciseTechnique and (base.Accuracy or 0) > (base.Life or 0) and (out.Accuracy or 0) <= (out.Life or 0) then
		pen = pen - 2.0
	end
	if keys.doryaniPrototype then
		local dLr = (out.LightningResist or 0) - (base.LightningResist or 0)
		pen = pen - 0.02 * dLr
	end
	if keys.ghostDance and (base.EnergyShield or 0) <= (base.Evasion or 0) and (out.EnergyShield or 0) > (out.Evasion or 0) then
		pen = pen - 0.5
	end
	if (keys.divineShield or keys.scarredFaith) and (base.EnergyShield or 0) <= (base.Armour or 0) and (out.EnergyShield or 0) > (out.Armour or 0) then
		pen = pen - 0.5
	end
	if keys.ci and (base.EnergyShield or 0) > 0 and (out.EnergyShield or 0) < (base.EnergyShield or 0) * 0.5 then
		pen = pen - 1.5
	end
	return (dpsTerm + defTerm + stackTerm + pen) * 100
end

function nodeUtil.calcPowerStat(calcsTab, powerStat, output, calcBase, idCtx)
	if powerStat and powerStat.identity then
		return nodeUtil.identityScore(output, calcBase, idCtx)
	end
	return calcsTab:CalculatePowerStat(powerStat, output, calcBase)
end

-- Numbers PoB calculates but leaves out of its own list.
function nodeUtil.addPowerStats()
	local extra = IS_POE2 and {
		{ after = "Speed", stat = "AreaOfEffectMod", label = "Area of Effect", relative = true },
		{ after = "ShockChance", stat = "HeavyStunBuildupAvg", label = "Stun Buildup", relative = true },
		{ after = "HeavyStunBuildupAvg", stat = "FreezeBuildupAvg", label = "Freeze Buildup", relative = true },
		{ after = "FreezeBuildupAvg", stat = "ElectrocuteBuildupAvg", label = "Electrocute Buildup", relative = true },
		{ after = "ElectrocuteBuildupAvg", stat = "PinBuildupAvg", label = "Pin Buildup", relative = true },
		{ after = "Spirit", stat = "StunThreshold", label = "Stun Threshold", requiresEHP = true },
		{ after = "StunThreshold", stat = "AilmentThreshold", label = "Ailment Threshold" },
	} or {
		{ after = "Speed", stat = "AreaOfEffectMod", label = "Area of Effect", relative = true },
		{ after = "ShockChance", stat = "EnemyStunDuration", label = "Enemy Stun Duration", relative = true },
	}
	for _, entry in ipairs(extra) do
		local at, known = #data.powerStatList, false
		for i, s in ipairs(data.powerStatList) do
			if s.stat == entry.after then at = i end
			known = known or s.stat == entry.stat
		end
		if not known then table.insert(data.powerStatList, at + 1, { stat = entry.stat, label = entry.label, relative = entry.relative, requiresEHP = entry.requiresEHP }) end
	end
end
nodeUtil.addPowerStats()

-- Stats selectable for the node power heat map (Data.lua powerStatList).
M.power_stats = function()
	local out = array({})
	for _, s in ipairs(data.powerStatList) do
		if not s.ignoreForNodes then
			out[#out + 1] = { stat = opt(s.stat), label = s.label }
		end
	end
	return { stats = out }
end

local function findPowerStat(stat)
	if stat == "Identity" then return nodeUtil.IDENTITY_STAT end
	if stat then
		for _, s in ipairs(data.powerStatList) do
			if s.stat == stat then return s end
		end
	end
	return data.powerStatList[1]
end

-- Untransformed, so a damage-taken stat reads as the damage taken.
M.power_stat_values = function(p)
	ensureBuild()
	local output = build.calcsTab.mainOutput
	local values = {}
	for _, stat in ipairs(type(p) == "table" and type(p.stats) == "table" and p.stats or {}) do
		local s = findPowerStat(stat)
		local v = s.stat == stat and tonumber(data.powerStatList.GetFromOutput(output, s, true)) or nil
		values[stat] = (v and v == v and v > -math.huge and v < math.huge) and v or null
	end
	return { values = values }
end

local powerProgress = 0
local powerStarted = 0

function nodeUtil.powerDone(calcsTab)
	return calcsTab.powerBuilder == nil and calcsTab.pathPowerQueue == nil
end

-- Chunked node-power build for a responsive UI: start, then step until done,
-- then result. Each step resumes CalcsTab's PowerBuilder coroutine (which
-- yields roughly every 100 ms of work) until the time budget is spent.
-- params: { stat = "Life"|nil (nil = Offence/Defence), maxDepth = 10|nil }
M.tree_power_start = function(p)
	ensureBuild()
	p = p or {}
	local calcsTab = build.calcsTab
	calcsTab.powerStat = findPowerStat(p.stat)
	calcsTab.nodePowerMaxDepth = tonumber(p.maxDepth)
	calcsTab.powerBuildFlag = true
	-- PoE2's PowerBuilder queues whole-path scores and runs them only while the report wants them
	calcsTab.pathPowerWanted = true
	powerProgress = 0
	powerStarted = GetTime()
	build.powerBuilderProgressCallback = function(percent, paths)
		percent = percent or 0
		powerProgress = IS_POE2 and (paths and 50 + percent / 2 or percent / 2) or percent
	end
	calcsTab:BuildPower()
	return { done = nodeUtil.powerDone(calcsTab), progress = powerProgress }
end

M.tree_power_step = function(p)
	ensureBuild()
	local calcsTab = build.calcsTab
	local budget = tonumber(p and p.budgetMs) or 150
	local t0 = GetTime()
	while not nodeUtil.powerDone(calcsTab) and GetTime() - t0 < budget do
		calcsTab:BuildPower()
	end
	return { done = nodeUtil.powerDone(calcsTab), progress = powerProgress }
end

-- These values are too small to read as plain differences, so they show as a share of the current value.
function nodeUtil.gainText(gain, base)
	local text = base and base > 0 and string.format("%+.1f%%", gain / base * 100) or string.format("%+.3g", gain)
	return gain == 0 and "0" or (gain > 0 and colorCodes.POSITIVE or colorCodes.NEGATIVE) .. text
end

local function powerResult()
	local calcsTab = build.calcsTab
	local powerStat = calcsTab.powerStat or data.powerStatList[1]
	local nodes = {}
	for id, node in pairs(build.spec.nodes) do
		local pw = node.power
		if pw and (pw.singleStat or pw.offence or pw.defence) and not nodeUtil.variantHidden(build.spec, node) then
			nodes[tostring(id)] = {
				s = opt(pw.singleStat),
				o = opt(pw.offence),
				d = opt(pw.defence),
				p = opt(pw.pathPower),
				dist = opt(pw.distance),
			}
		end
	end
	local baseOk, base = false, nil
	if not powerStat.identity then
		baseOk, base = pcall(data.powerStatList.GetFromOutput, calcsTab.mainOutput or {}, powerStat)
	end
	base = baseOk and type(base) == "number" and base or nil
	local report = array({})
	local ok, list = pcall(build.treeTab.BuildPowerReportList, build.treeTab, powerStat)
	if ok and type(list) == "table" then
		for i, r in ipairs(list) do
			report[i] = {
				id = r.id,
				name = r.name,
				power = r.power,
				powerStr = powerStat.relative and nodeUtil.gainText(r.power, base) or r.powerStr,
				pathPower = r.pathPower,
				pathPowerStr = powerStat.relative and nodeUtil.gainText(r.pathPower, base) or r.pathPowerStr,
				allocated = r.allocated == true,
				pathDist = opt(r.pathDist),
				type = opt(r.type),
				stats = r.type == "Keystone" and strArray(r.sd) or nil,
			}
		end
	end
	local max = calcsTab.powerMax or {}
	return {
		stat = opt(powerStat.stat),
		label = powerStat.label,
		base = opt(base),
		nodes = nodes,
		max = {
			singleStat = max.singleStat or 0,
			offence = max.offence or 0,
			defence = max.defence or 0,
			offencePerPoint = max.offencePerPoint or 0,
			defencePerPoint = max.defencePerPoint or 0,
		},
		report = report,
		ms = GetTime() - powerStarted,
		rev = M._revision.now(),
	}
end

M.tree_power_result = function()
	ensureBuild()
	return powerResult()
end

-- Blocking convenience for the CLI.
M.tree_power = function(p)
	if p and p.stat == "Identity" then
		local part = M.tree_power_partition(p)
		if #part.ids == 0 then
			return M.tree_power_apply({ nodes = {} })
		end
		local scored = M.score_nodes({ ids = part.ids, dists = part.dists, paths = part.paths, stat = part.stat })
		return M.tree_power_apply({ nodes = scored.nodes })
	end
	local r = M.tree_power_start(p)
	while not r.done do
		r = M.tree_power_step({ budgetMs = 1000 })
	end
	return powerResult()
end

-- ---------------------------------------------------------------------------
-- Parallel node power. The main engine lists the eligible nodes
-- (tree_power_partition), pooled worker engines score their share with the
-- same calc PowerBuilder runs (score_nodes), and the scores are written back
-- into node.power (tree_power_apply) so tree_power_result and the power
-- report are unchanged.
-- ---------------------------------------------------------------------------

local function num(v)
	if type(v) == "number" then return v end
	return nil
end

M.tree_power_partition = function(p)
	ensureBuild()
	p = p or {}
	local calcsTab = build.calcsTab
	calcsTab.powerStat = findPowerStat(p.stat)
	calcsTab.nodePowerMaxDepth = tonumber(p.maxDepth)
	powerStarted = GetTime()
	local grantedPassives = calcsTab.mainEnv and calcsTab.mainEnv.grantedPassives or {}
	local list = {}
	for nodeId, node in pairs(build.spec.nodes) do
		if node.power then wipeTable(node.power) else node.power = {} end
		if node.modKey ~= "" and not grantedPassives[nodeId] then
			local hidden = false
			if node.unlockConstraint then
				for _, unlockNodeId in ipairs(node.unlockConstraint.nodes) do
					local unlockNode = build.spec.nodes[unlockNodeId]
					if unlockNode and unlockNode.ascendancyName and not unlockNode.alloc then
						hidden = true
						break
					end
				end
			end
			if not hidden and nodeUtil.variantHidden(build.spec, node) then hidden = true end
			if not hidden then
				local dist = node.pathDist or 1000
				-- PoE1 PowerBuilder scores an open mastery at its plain path distance.
				if not nodeUtil.openMastery(node) then
					for _, leap in ipairs(node.intuitiveLeapLikesAffecting or {}) do
						if leap.alloc then dist = math.max(math.min(leap.pathDist or 1000, dist), 1) end
					end
				end
				node.power.distance = dist
				-- PoE2 PowerBuilder skips an ascendancy node with no path; PoE1's still scores it
				local unreachable = IS_POE2 and dist == 1000 and node.ascendancyName
				if not unreachable and ((not calcsTab.nodePowerMaxDepth) or dist <= calcsTab.nodePowerMaxDepth) then
					list[#list + 1] = { id = nodeId, dist = dist, modKey = nodeUtil.powerKey(node) }
				end
			end
		end
	end
	-- nodes with one cache key share one calc; keep them adjacent so a contiguous slice lands on one worker
	table.sort(list, function(a, b)
		if a.modKey ~= b.modKey then return a.modKey < b.modKey end
		return a.id < b.id
	end)
	-- shortest paths can tie; ship this engine's choice so workers score the
	-- same path PowerBuilder would here (pathPower depends on it)
	local ids, dists, paths, fresh, rules = array({}), array({}), array({}), array({}), array({})
	local needPaths = p.native or calcsTab.powerStat and calcsTab.powerStat.stat ~= nil
	for i, e in ipairs(list) do
		ids[i] = e.id
		dists[i] = e.dist
		fresh[i] = i == 1 or e.modKey ~= list[i - 1].modKey
		rules[i] = nodeUtil.changesRules(build.spec.nodes[e.id])
		if needPaths then
			local node = build.spec.nodes[e.id]
			local pathIds = array({})
			if node then
				local src = (not node.alloc) and node.path or node.depends
				for _, pn in pairs(src or {}) do
					if type(pn) == "table" and pn.id then pathIds[#pathIds + 1] = pn.id end
				end
			end
			paths[i] = pathIds
		end
	end
	return { ids = ids, dists = dists, paths = paths, fresh = fresh, rules = rules, stat = opt(calcsTab.powerStat.stat), rev = M._revision.now(), base = p.native and nodeUtil.powerBase(calcsTab) or nil }
end

-- Where each node hangs on the tree, for the point planner to score with another engine.
M.node_routes = function(p)
	ensureBuild()
	local calcsTab = build.calcsTab
	calcsTab.powerStat = findPowerStat(p and p.stat)
	local ids, dists, paths = array({}), array({}), array({})
	for _, id in ipairs(p and p.ids or {}) do
		local node = build.spec.nodes[id]
		if node and node.path and not node.alloc and select(2, nodeUtil.mainPath(node)) == 0 then
			local path = array({})
			for i, pn in ipairs(node.path) do path[i] = pn.id end
			ids[#ids + 1] = id
			dists[#dists + 1] = node.pathDist or 1000
			paths[#paths + 1] = path
		end
	end
	return { ids = ids, dists = dists, paths = paths, base = nodeUtil.powerBase(calcsTab) }
end

-- Worker side: PowerBuilder's per-node evaluation for a subset of nodes.
local function scoreNodes(p)
	local calcsTab = build.calcsTab
	local powerStat = findPowerStat(p and p.stat)
	local calcFunc, calcBase = nodeUtil.powerCalc(calcsTab, powerStat)
	local idCtx = powerStat and powerStat.identity and nodeUtil.identityContext() or nil
	local deferPaths = p.phase == "single"
	local cache = {}
	local out = array({})
	local function pathStat(r, i, node, effectNode)
		if deferPaths then
			r.wantPath = true
			return nil
		end
		return nodeUtil.calcPowerStat(calcsTab, powerStat, calcFunc(nodeUtil.powerPathChange(p, i, node, effectNode)), calcBase, idCtx)
	end
	for i, id in ipairs(p.ids or {}) do
		local node = build.spec.nodes[id]
		if node then
			local dist = num(p.dists and p.dists[i]) or node.pathDist or 1000
			local r = { id = id, dist = dist }
			if nodeUtil.openMastery(node) then
				-- PoE1 PowerBuilder: only one effect can be taken, so the mastery scores as its best one, floored at 0.
				for _, effectNode in ipairs(nodeUtil.masteryEffectNodes(node)) do
					if not cache[effectNode.modKey] then
						cache[effectNode.modKey] = calcFunc({ addNodes = { [effectNode] = true } })
					end
					local output = cache[effectNode.modKey]
					if powerStat and powerStat.stat and not powerStat.ignoreForNodes then
						local s = nodeUtil.calcPowerStat(calcsTab, powerStat, output, calcBase, idCtx)
						local pathPower = s
						if node.path and not node.ascendancyName then
							r.rank = true
							if dist > 1 then
								pathPower = pathStat(r, i, node, effectNode)
							end
						end
						r.s = math.max(r.s or 0, s)
						if pathPower then r.p = math.max(r.p or 0, pathPower) end
					elseif not powerStat or not powerStat.ignoreForNodes then
						local o, d = calcsTab:CalculateCombinedOffDefStat(output, calcBase)
						r.o = math.max(r.o or 0, o)
						r.d = math.max(r.d or 0, d)
						r.s = math.max(r.s or 0, o)
						if node.path and not node.ascendancyName then r.rank = true end
					end
				end
			elseif not node.alloc then
				if p.moves then
					local _, moved = nodeUtil.mainPath(node)
					if moved > 0 then r.moved = moved end
				end
				local key = nodeUtil.powerKey(node)
				if not cache[key] then
					cache[key] = calcFunc({ addNodes = { [node] = true } })
				end
				local output = cache[key]
				if powerStat and powerStat.stat and not powerStat.ignoreForNodes then
					r.s = nodeUtil.calcPowerStat(calcsTab, powerStat, output, calcBase, idCtx)
					if node.path and not node.ascendancyName then
						r.rank = true
						if dist <= 1 then
							r.p = r.s
						elseif not IS_POE2 or (r.s > 0 and nodeUtil.reportsPath(node)) then
							r.p = pathStat(r, i, node)
						end
					end
				elseif not powerStat or not powerStat.ignoreForNodes then
					r.o, r.d = calcsTab:CalculateCombinedOffDefStat(output, calcBase)
					r.s = r.o
					if node.path and not node.ascendancyName then r.rank = true end
				end
			else
				local key = nodeUtil.powerKey(node) .. "_remove"
				if not cache[key] then
					cache[key] = calcFunc({ removeNodes = { [node] = true } })
				end
				local output = cache[key]
				if powerStat and powerStat.stat and not powerStat.ignoreForNodes then
					r.s = nodeUtil.calcPowerStat(calcsTab, powerStat, output, calcBase, idCtx)
					if node.depends and nodeUtil.reportsPath(node) then
						r.p = r.s
						if #node.depends > 1 then
							r.p = pathStat(r, i, node)
						end
					end
				end
			end
			out[#out + 1] = r
		end
	end
	return { nodes = out }
end

local function scorePaths(p)
	local calcsTab = build.calcsTab
	local powerStat = findPowerStat(p and p.stat)
	local calcFunc, calcBase = nodeUtil.powerCalc(calcsTab, powerStat)
	local idCtx = powerStat and powerStat.identity and nodeUtil.identityContext() or nil
	local function stat(change)
		return nodeUtil.calcPowerStat(calcsTab, powerStat, calcFunc(change), calcBase, idCtx)
	end
	local out = array({})
	for i, id in ipairs(p.ids or {}) do
		local node = build.spec.nodes[id]
		if node then
			local r = { id = id }
			if nodeUtil.openMastery(node) then
				for _, effectNode in ipairs(nodeUtil.masteryEffectNodes(node)) do
					r.p = math.max(r.p or 0, stat(nodeUtil.powerPathChange(p, i, node, effectNode)))
				end
			else
				r.p = stat(nodeUtil.powerPathChange(p, i, node))
			end
			out[#out + 1] = r
		end
	end
	return { nodes = out }
end

M.score_nodes = function(p)
	ensureBuild()
	local score = p and p.phase == "path" and scorePaths or scoreNodes
	local powerStat = findPowerStat(p and p.stat)
	if powerStat and powerStat.stat == "FullDPS" then
		return score(p)
	end
	return withoutFullDPS(score, p)
end

-- Worker side of the point planner; the main engine's tree is never changed.
M.plan_alloc = function(p)
	ensureBuild()
	local node = requireNode(p)
	local before = {}
	for id in pairs(build.spec.allocNodes) do before[id] = true end
	build.spec:AllocNode(node)
	refresh()
	local added = array({})
	for id in pairs(build.spec.allocNodes) do
		if not before[id] then added[#added + 1] = id end
	end
	return { added = added }
end

M.tree_power_apply = function(p)
	ensureBuild()
	local calcsTab = build.calcsTab
	if p and p.phase == "path" then
		for _, r in ipairs(p.nodes or {}) do
			local node = build.spec.nodes[r.id]
			if node and node.power then node.power.pathPower = num(r.p) end
		end
		return powerResult()
	end
	local max = { singleStat = 0, offence = 0, defence = 0, offencePerPoint = 0, defencePerPoint = 0 }
	for _, r in ipairs(p and p.nodes or {}) do
		local node = build.spec.nodes[r.id]
		if node then
			node.power = node.power or {}
			node.power.singleStat = num(r.s)
			node.power.offence = num(r.o)
			node.power.defence = num(r.d)
			node.power.pathPower = num(r.p)
			node.power.distance = num(r.dist) or node.power.distance
			if r.rank == true then
				if node.power.singleStat then
					max.singleStat = math.max(max.singleStat, node.power.singleStat)
				end
				if node.power.offence then
					local d = node.power.distance or 1
					max.offence = math.max(max.offence, node.power.offence)
					max.defence = math.max(max.defence, node.power.defence or 0)
					max.offencePerPoint = math.max(max.offencePerPoint, node.power.offence / d)
					max.defencePerPoint = math.max(max.defencePerPoint, (node.power.defence or 0) / d)
				end
			end
		end
	end
	calcsTab.powerMax = max
	calcsTab.powerBuilderInitialized = true
	calcsTab.powerBuildFlag = false
	calcsTab.powerBuilder = nil
	calcsTab.pathPowerQueue = nil
	return powerResult()
end

-- Jewel radii for the socket hover rings (Data.lua jewelRadii, tree units).
M.jewel_radii = function()
	local out = array({})
	-- PoE1's Data.lua bakes the distance multiplier into the radii already.
	local mult = IS_POE2 and data.gameConstants and data.gameConstants["PassiveTreeJewelDistanceMultiplier"] or 1
	for i, r in ipairs(data.jewelRadius or {}) do
		out[i] = { inner = r.inner * mult, outer = r.outer * mult, color = r.col, label = r.label }
	end
	return { radii = out }
end

M.node_info = function(p)
	ensureBuild()
	local node = requireNode(p)
	local info = nodeSummary(node.id, node)
	local mods = array({})
	if node.modList then
		for _, mod in ipairs(node.modList) do
			mods[#mods + 1] = { name = mod.name, type = mod.type, value = isScalar(mod.value) and mod.value or tostring(mod.value) }
		end
	end
	info.mods = mods
	info.icon = opt(node.icon)
	info.masteryEffects = masteryOptions(node)
	info.masterySelected = opt(build.spec.masterySelections and build.spec.masterySelections[node.id])
	info.options, info.optionSelected = nodeUtil.variantOptions(node)
	return info
end

M.alloc_cost = function(p)
	ensureBuild()
	local mode = checkedWeaponSetParam(p)
	local ids = p and p.ids or {}
	local blocked = null
	if p and p.id then
		local node = requireNode(p)
		ids = {}
		blocked = weaponSetBlock(node, mode)
		if not blocked and mode > 0 and node.isCampaignReward then
			blocked = "Campaign reward nodes stay on the main tree"
		end
		if not blocked then
			blocked = wrongWeaponSetAlloc(node, mode)
		end
		if not blocked and not node.alloc and node.path then
			local path, _, pathErr = nodeUtil.weaponSetPath(node, mode)
			if pathErr then
				blocked = pathErr
			else
				for i, n in ipairs(path) do ids[i] = n.id end
			end
		end
		local spec = build.spec
		if not blocked and not node.alloc and node.ascendancyName and node.ascendancyName ~= spec.curAscendClassName and node.ascendancyName ~= spec.curSecondaryAscendClassName then
			local cur = spec.curAscendClassName
			blocked = string.format("%s belongs to the %s ascendancy, and the build %s", node.dn or node.id, node.ascendancyName,
				(cur and cur ~= "None") and ("is " .. cur) or "has no ascendancy yet (select_class sets one)")
		elseif not blocked and not node.alloc and not node.path then
			blocked = string.format("%s has no path from the allocated tree", node.dn or node.id)
		end
	elseif mode > 0 then
		for i, id in ipairs(ids) do
			local n = build.spec.nodes[tonumber(id)]
			if n then
				if i == #ids and n.isCampaignReward then
					blocked = "Campaign reward nodes stay on the main tree"
					break
				end
				if i == #ids then
					local reason = wrongWeaponSetAlloc(n, mode)
					if reason then blocked = reason break end
				end
				if i < #ids and n.alloc and (n.allocMode or 0) > 0 and n.allocMode ~= mode then
					blocked = string.format("Cannot path from weapon set %d into weapon set %d", n.allocMode, mode)
					break
				end
				if i == #ids or not n.alloc then
					local reason = weaponSetBlock(n, mode)
					if reason then blocked = reason break end
				end
			end
		end
	elseif IS_POE2 and #ids > 0 then
		local last = build.spec.nodes[tonumber(ids[#ids])]
		if last then
			local reason = wrongWeaponSetAlloc(last, 0)
			if reason then blocked = reason end
		end
	end
	local main, asc, ws = 0, 0, 0
	local prom = { 0, 0, 0 }
	local seen = {}
	for _, id in ipairs(ids) do
		local nid = tonumber(id)
		local n = nid and build.spec.nodes[nid]
		if n and not seen[nid] then
			seen[nid] = true
			if not n.alloc and n.type ~= "ClassStart" and n.type ~= "AscendClassStart" and not n.isCampaignReward then
				if n.ascendancyName then
					asc = asc + 1
				elseif mode > 0 then
					ws = ws + 1
				else
					main = main + 1
				end
			elseif IS_POE2 and mode == 0 and n.alloc and (n.allocMode or 0) > 0 and not n.ascendancyName and not n.isCampaignReward then
				local m = n.allocMode
				if m >= 1 and m <= 3 then prom[m] = prom[m] + 1 end
			end
		end
	end
	local out = { main = main, ascendancy = asc, weaponSet = ws, weaponSetMode = mode, blocked = blocked == nil and null or blocked }
	if IS_POE2 and mode == 0 and p and p.promote and (prom[1] + prom[2] + prom[3]) > 0 then
		local used, _, _, _, ws1, ws2, ws3 = countAllocNodes(build.spec)
		local before = nodeUtil.passivePointsSpent(used, ws1, ws2, ws3)
		local after = nodeUtil.passivePointsSpent(used + main, ws1 - prom[1], ws2 - prom[2], ws3 - prom[3])
		out.promoteDelta = after - before
		out.weaponSetPassivesMoved = prom[1] + prom[2] + prom[3]
	end
	return out
end

M.node_path = function(p)
	ensureBuild()
	local node = requireNode(p)
	local mode = checkedWeaponSetParam(p)
	local blocked = weaponSetBlock(node, mode)
	if not blocked and mode > 0 and node.isCampaignReward then
		blocked = "Campaign reward nodes stay on the main tree"
	end
	if not blocked then
		blocked = wrongWeaponSetAlloc(node, mode)
	end
	local path, moved = {}, 0
	if not (blocked and mode > 0) then
		local pathErr
		path, moved, pathErr = nodeUtil.weaponSetPath(node, mode)
		if pathErr then blocked = blocked or pathErr end
	end
	local ids = array({})
	for i, n in ipairs(path) do ids[i] = n.id end
	local out = { id = node.id, path = ids, cost = node.isCampaignReward and 0 or #ids, weaponSetPassivesMoved = moved, allocated = node.alloc == true }
	if mode > 0 then
		out.weaponSet = mode
		out.blocked = opt(blocked)
	elseif blocked then
		out.blocked = blocked
	end
	return out
end

-- Objectives for path_plan. Matched against a node's stat lines, so a route can
-- be judged by what it grants on the way rather than by length alone. Weights
-- separate what a category is really about from what merely correlates.
local PATH_OBJECTIVES = {
	defence = {
		{ "maximum life", 10 }, { "maximum energy shield", 10 }, { "%% increased life", 8 },
		{ "resistance", 8 }, { "armour", 6 }, { "evasion", 6 }, { "block", 6 },
		{ "suppress", 6 }, { "life regeneration", 4 }, { "recoup", 3 }, { "reduced damage taken", 10 },
		{ "stun threshold", 2 }, { "ailment", 2 },
	},
	damage = {
		{ "increased damage", 10 }, { "critical", 8 }, { "penetration", 8 },
		{ "attack speed", 7 }, { "cast speed", 7 }, { "damage over time", 7 },
		{ "accuracy", 4 }, { "%% increased.*damage", 8 }, { "added.*damage", 6 },
	},
	speed = {
		{ "movement speed", 10 }, { "attack speed", 6 }, { "cast speed", 6 },
	},
	attributes = {
		{ "strength", 8 }, { "dexterity", 8 }, { "intelligence", 8 }, { "all attributes", 12 },
	},
}

-- How much a node is worth for an objective. `objective` is a known category or
-- any substring to match against the node's stat lines.
local function nodeValue(node, objective)
	if not objective or objective == "short" then return 0 end
	local lines = node.sd
	if not lines or #lines == 0 then return 0 end
	local rules = PATH_OBJECTIVES[objective]
	local score = 0
	for _, line in ipairs(lines) do
		local text = line:lower()
		if rules then
			for _, rule in ipairs(rules) do
				if text:find(rule[1]) then score = score + rule[2] end
			end
		elseif text:find(objective:lower(), 1, true) then
			score = score + 10
		end
	end
	-- Notables carry the meaningful passives; keep them ahead of small nodes
	-- that happen to mention the same words.
	if score > 0 and node.type == "Notable" then score = score * 2 end
	return score
end

--- Cheapest route from the allocated tree to a node, preferring routes whose
--- intermediate nodes serve `objective`.
---
--- PoB's own `node.path` is shortest by node count and indifferent to what it
--- passes through. This walks the graph itself so a caller can ask for the
--- shortest route that also picks up life or damage on the way, and can spend
--- up to `max_extra` further points when that buys enough.
---
--- best[len][id] = highest objective score reachable at `id` using exactly
--- `len` unallocated nodes, so length stays a hard budget while score decides
--- between routes that cost the same.
M.path_plan = function(p)
	ensureBuild()
	local node = requireNode(p)
	local spec = build.spec
	local objective = p.objective and tostring(p.objective) or "short"
	local maxExtra = math.max(0, math.min(tonumber(p.max_extra) or 0, 12))

	if node.alloc then
		return { id = node.id, name = opt(node.dn or node.name), already_allocated = true,
			path = array({}), points = 0, shortest = 0, extra = 0, score = 0, attribute_nodes = 0 }
	end

	-- Anointing an amulet grants a notable outright ("Allocates <notable>"),
	-- which reaches the build as a GrantedPassive mod rather than a tree
	-- allocation. The calculation counts it, the spec does not, so pathing to
	-- one would spend points on something already held. Granted notables are
	-- still not walkable: nothing connects them to the tree.
	local granted = build.calcsTab and build.calcsTab.mainEnv and build.calcsTab.mainEnv.grantedPassives
	if granted and granted[node.id] then
		return { id = node.id, name = opt(node.dn or node.name), already_granted = true,
			granted_by = "an anointment or other item that allocates it",
			path = array({}), points = 0, shortest = 0, extra = 0, score = 0, attribute_nodes = 0 }
	end
	if not node.path then error("node " .. node.id .. " cannot be reached from the current tree", 0) end

	local shortest = #node.path
	local budget = shortest + maxExtra

	-- best[len] maps node id -> { score, prev }. Length 0 is the allocated tree.
	local best = { [0] = {} }
	for id in pairs(spec.allocNodes) do best[0][id] = { score = 0, prev = nil } end

	for len = 1, budget do
		best[len] = {}
		for id, entry in pairs(best[len - 1]) do
			local cur = spec.nodes[id]
			for _, other in ipairs(cur and cur.linked or {}) do
				-- Ascendancy and class-start nodes are not walkable filler.
				if not other.alloc and other.id and not other.isAscendancyStart and other.type ~= "ClassStart" then
					local score = entry.score + nodeValue(other, objective)
					local prevBest = best[len][other.id]
					if not prevBest or score > prevBest.score then
						best[len][other.id] = { score = score, prev = id, at = len - 1 }
					end
				end
			end
		end
	end

	-- Shortest wins; score only separates routes of equal length, unless the
	-- caller allowed extra points, in which case take the best score within it.
	local pickLen, pickScore
	for len = 1, budget do
		local hit = best[len] and best[len][node.id]
		if hit and (pickLen == nil or hit.score > pickScore) then
			pickLen, pickScore = len, hit.score
		end
	end
	if not pickLen then error("node " .. node.id .. " is unreachable within " .. budget .. " points", 0) end

	local ids, len, id = {}, pickLen, node.id
	while len > 0 and id do
		table.insert(ids, 1, id)
		local step = best[len][id]
		id, len = step and step.prev, len - 1
	end

	local steps, attrCount = array({}), 0
	for i, nid in ipairs(ids) do
		local n = spec.nodes[nid]
		steps[i] = nodeSummary(nid, n)
		steps[i].value = nodeValue(n, objective)
		steps[i].is_attribute = n.isAttribute == true
		if n.isAttribute then attrCount = attrCount + 1 end
	end

	return {
		id = node.id,
		name = opt(node.dn or node.name),
		objective = objective,
		path = steps,
		points = pickLen,
		shortest = shortest,
		extra = pickLen - shortest,
		score = pickScore,
		attribute_nodes = attrCount,
		attribute_index = spec.attributeIndex,
	}
end

--- What the tree's switchable attribute nodes grant: 1 Str, 2 Dex, 3 Int.
---
--- `attributeIndex` is the default applied to nodes allocated from now on, so
--- set this before pathing. Nodes already allocated keep whatever they were
--- given until `apply_to_allocated` rewrites them.
M.set_attribute_choice = function(p)
	ensureBuild()
	local attr = tonumber(p and p.attribute)
	if not attr or attr < 1 or attr > 3 then
		error("params.attribute must be 1 (Strength), 2 (Dexterity) or 3 (Intelligence)", 0)
	end
	local spec = build.spec
	spec.attributeIndex = attr
	local switched = 0
	if p.apply_to_allocated then
		for id, n in pairs(spec.allocNodes) do
			if n.isAttribute then
				spec:SwitchAttributeNode(id, attr)
				switched = switched + 1
			end
		end
	end
	spec:BuildAllDependsAndPaths()
	spec:AddUndoState()
	refresh()
	local state = M.get_tree_state()
	state.attribute_index = attr
	state.switched = switched
	return state
end

M.search_tree = function(p)
	ensureBuild()
	p = p or {}
	local query = p.query and tostring(p.query):lower() or nil
	local limit = tonumber(p.limit) or 200
	local results, matched = array({}), {}
	for id, node in pairs(build.spec.nodes) do
		local include = true
		if p.type and node.type ~= p.type then include = false end
		if include and p.ascendancyName ~= nil then
			if p.ascendancyName == false or p.ascendancyName == "" then
				include = node.ascendancyName == nil
			else
				include = node.ascendancyName == p.ascendancyName
			end
		end
		if include and query and query ~= "" then
			local hay = (node.dn or node.name or ""):lower()
			if not hay:find(query, 1, true) then
				include = false
				for _, line in ipairs(node.sd or {}) do
					if line:lower():find(query, 1, true) then include = true break end
				end
			end
		end
		if include then matched[#matched + 1] = id end
	end
	table.sort(matched)
	for i = 1, math.min(limit, #matched) do
		results[i] = nodeSummary(matched[i], build.spec.nodes[matched[i]])
	end
	return { nodes = results, truncated = (#matched > limit) }
end

M.mention_names = function()
	ensureBuild()
	itemUtil.ensureItemDb()
	local out, seen = array({}), {}
	local function add(kind, name, detail, node)
		if not name or name == "" or seen[kind .. name] then return end
		seen[kind .. name] = true
		out[#out + 1] = { kind = kind, name = name, detail = opt(detail), node = opt(node) }
	end
	for _, item in pairs(main.uniqueDB.list) do
		add("unique", item.title, item.baseName)
	end
	for _, gem in pairs(data.gems) do
		local ge = gem.grantedEffect
		if ge and not ge.hidden and not ge.legacy and not gem.mercenary and not ge.fromItem and not ge.fromTree then
			add(ge.support and "support" or "skill", gem.name)
		end
	end
	for id, node in pairs(build.spec.nodes) do
		if node.type == "Keystone" or node.type == "Notable" then
			add(node.type:lower(), node.dn, table.concat(node.sd or {}, " / "), id)
		end
	end
	return { names = out }
end

M.alloc_node = function(p)
	ensureBuild()
	local node = requireNode(p)
	if not IS_POE2 and node.type == "Mastery" and node.masteryEffects then
		if p.effect ~= nil then return M.select_mastery(p) end
		if not node.alloc then
			local options = {}
			for _, o in ipairs(masteryOptions(node)) do
				if o.takenBy == null then options[#options + 1] = string.format("%d (%s)", o.effect, table.concat(o.stats, " / ")) end
			end
			error(string.format("mastery %d needs an effect: pass effect as one of %s", node.id, table.concat(options, "; ")), 0)
		end
	end
	if node.isMultipleChoiceVariant then
		if p.option ~= nil then return M.select_node_option(p) end
		if p.requireOption and not node.alloc then
			local names = {}
			for _, o in ipairs((nodeUtil.variantOptions(node))) do names[#names + 1] = string.format("%d (%s)", o.effect, o.name ~= null and o.name or "?") end
			error(string.format("%s needs an option: pass option as one of %s", node.dn or node.id, table.concat(names, ", ")), 0)
		end
	end
	local mode = checkedWeaponSetParam(p)
	local blocked = weaponSetBlock(node, mode)
	if not blocked and mode > 0 and node.isCampaignReward then
		blocked = "Campaign reward nodes stay on the main tree"
	end
	if not blocked then
		blocked = wrongWeaponSetAlloc(node, mode)
	end
	if blocked then error(blocked, 0) end
	if not node.alloc then
		if mode == 0 and not p.promote then
			local path, moved = nodeUtil.weaponSetPath(node, 0)
			if moved > 0 then
				error(string.format(
					"%s is reached through %d weapon set passive%s. Allocating it in the main tree moves them into the main tree, so it costs %d main tree points, not %d. Pass promote to do that anyway.",
					node.dn or node.name or tostring(node.id), moved, moved == 1 and "" or "s", #path, #path - moved), 0)
			end
		elseif mode > 0 then
			local _, _, pathErr = nodeUtil.weaponSetPath(node, mode)
			if pathErr then error(pathErr, 0) end
		end
	end
	withAllocMode(mode, build.spec.AllocNode, build.spec, node)
	build.spec:AddUndoState()
	refresh()
	return M.get_tree_state()
end

M.dealloc_node = function(p)
	ensureBuild()
	local node = requireNode(p)
	build.spec:DeallocNode(node)
	build.spec:AddUndoState()
	refresh()
	return M.get_tree_state()
end

M.tree_undo = function()
	ensureBuild()
	build.spec:Undo()
	M._path.keep()
	refresh()
	return M.get_tree_state()
end

M.tree_redo = function()
	ensureBuild()
	build.spec:Redo()
	M._path.keep()
	refresh()
	return M.get_tree_state()
end

M.reset_tree = function()
	ensureBuild()
	build.spec:ResetNodes(true)
	build.spec:AddUndoState()
	refresh()
	return M.get_tree_state()
end

-- Convert the active tree (or every tree) to the latest tree version. PoB
-- inserts the converted copy after the original; passives that no longer
-- exist are dropped.
M.convert_tree = function(p)
	ensureBuild()
	local target = (p and p.version) or latestTreeVersion
	if not treeVersions[target] then error("unknown tree version " .. tostring(target), 0) end
	if p and p.all then
		build.treeTab:ConvertAllToVersion(target)
	else
		build.treeTab:ConvertToVersion(target, p and p.replace == true, false)
	end
	build.modFlag = true
	refresh()
	return M.list_specs()
end

M.list_specs = function()
	ensureBuild()
	local specs = array({})
	for index, spec in ipairs(build.treeTab.specList) do
		local asc = spec.curAscendClassName
		specs[#specs + 1] = {
			index = index,
			title = spec.title or "Default",
			className = spec.curClassName,
			ascendClassName = (asc and asc ~= "None") and asc or null,
			pointsUsed = (countAllocNodes(spec)),
			treeVersion = spec.treeVersion,
			active = (index == build.treeTab.activeSpec),
		}
	end
	return { specs = specs, activeSpec = build.treeTab.activeSpec }
end

-- PoB's tree list tooltip (TreeTab specSelect.tooltipFunc), read back from the lines PoB writes.
M.spec_compare = function(p)
	ensureBuild()
	local treeTab = build.treeTab
	local index = tonumber(p.index)
	if not (index and treeTab.specList[index]) then error("unknown tree index", 0) end
	local base = tonumber(p.base)
	local tt = new("Tooltip"):Tooltip()
	if base and treeTab.specList[base] and base ~= index then
		local calcFunc, calcBase = build.calcsTab:GetMiscCalculator()
		if calcFunc then
			local function outputOf(i) return i == treeTab.activeSpec and calcBase or calcFunc({ spec = treeTab.specList[i] }) end
			build:AddStatComparesToTooltip(tt, outputOf(base), outputOf(index), "^7Switching to this tree will give you:")
		end
	else
		treeTab.controls.specSelect.tooltipFunc(tt, "HOVER", index, nil)
	end
	local NL = string.char(10)
	local used, _, _, sockets = treeTab.specList[index]:CountAllocNodes()
	local out = { index = index, active = index == treeTab.activeSpec, points = used, sockets = sockets, gold = null, refund = 0, refundAscendancy = 0, lines = array({}), rev = M._revision.now() }
	local inCompare = false
	for _, l in ipairs(tooltipPayload(tt).lines) do
		local plain = tostring(l.text):gsub("%^x%x%x%x%x%x%x", ""):gsub("%^%d", "")
		local gold = plain:match("^(.-) Gold required to switch")
		local count, kind = plain:match("^%s*(%d+) (%a+) nodes? to be refunded")
		if gold then
			inCompare = false
			out.gold = tonumber((gold:gsub("%D", "")))
		elseif count then
			if kind == "Ascendancy" then out.refundAscendancy = tonumber(count) else out.refund = tonumber(count) end
		elseif plain:find("^Game Version:") then
			inCompare = false
		elseif inCompare or plain:find("^Switching to this tree will give you:") then
			inCompare = true
			for piece in tostring(l.text):gmatch("[^" .. NL .. "]+") do
				out.lines[#out.lines + 1] = { size = l.size, text = piece, center = l.center, sep = l.sep, font = l.font, head = #out.lines == 0 }
			end
		end
	end
	return out
end

function setUtil.tagList(title)
	local out = {}
	for id in ((title or "Default"):match("%{([%w,]+)%}") or ""):gmatch("[^,]+") do out[#out + 1] = id end
	return out
end

function setUtil.tags(title)
	local out = {}
	for _, id in ipairs(setUtil.tagList(title)) do out[id] = true end
	return out
end

function setUtil.withTags(title, list)
	local group = list[1] and "{" .. table.concat(list, ",") .. "}" or ""
	if next(setUtil.tags(title)) then
		return ((title:gsub("{[%w,]+}", function() return group end, 1)):match("^%s*(.-)%s*$"))
	end
	return group == "" and title or title .. " " .. group
end

function setUtil.retitle(old, name)
	if next(setUtil.tags(name)) then return name end
	local tag = old:match("%{[%w,]+%}")
	if not tag then return name end
	return old:match("^%s*%{") and tag .. " " .. name or name .. " " .. tag
end

-- PoB fills this dropdown while drawing, which never happens headless.
function setUtil.impaleSources()
	local control = build and build.configTab and build.configTab.varControls.impaleSource
	if not control or not build.configTab.UpdateImpaleSourceList or not (build.calcsTab and build.calcsTab.mainEnv) then return nil end
	M._later.cost.calculate()
	build.configTab:UpdateImpaleSourceList(true)
	local list = array({})
	for _, e in ipairs(control.list) do
		local label = e.label:gsub("%^x%x%x%x%x%x%x", ""):gsub("%^%d", "")
		if label ~= e.label and not label:find("^Unavailable") then label = label .. " (unavailable)" end
		list[#list + 1] = { val = e.val, label = label }
	end
	return list
end

function setUtil.kinds()
	local it, st, ct = build.itemsTab, build.skillsTab, build.configTab
	-- A copied skill set gets new group ids, which the copied config's Impale source has to follow.
	local groupIds = {}
	return {
		{ key = "items", label = "item set", order = it.itemSetOrderList, sets = it.itemSets,
			active = function() return it.activeItemSetId end, open = function(id) it:SetActiveItemSet(id, true) end,
			new = function(title) return it:NewItemSet(nil, title).id end, copy = function(id, title) return it:CopyItemSet(id, title).id end,
			rename = function(id, title) it:RenameItemSet(id, title) end, delete = function(id, index) it:DeleteItemSet(id, index) end },
		{ key = "skills", label = "skill set", order = st.skillSetOrderList, sets = st.skillSets,
			active = function() return st.activeSkillSetId end, open = function(id) st:SetActiveSkillSet(id, true) end,
			new = function(title) return st:NewSkillSet(nil, title).id end, copy = function(id, title)
				local set, ids = st:CopySkillSet(id, title)
				groupIds[title] = ids
				return set.id
			end,
			rename = function(id, title) st:RenameSkillSet(id, title) end, delete = function(id, index) st:DeleteSkillSet(id, index) end },
		{ key = "config", label = "config set", order = ct.configSetOrderList, sets = ct.configSets,
			active = function() return ct.activeConfigSetId end, open = function(id) ct:SetActiveConfigSet(id, false, true) end,
			new = function(title) return ct:NewConfigSet(nil, title).id end, copy = function(id, title) return ct:CopyConfigSet(id, title, groupIds[title]).id end,
			rename = function(id, title) ct:RenameConfigSet(id, title) end, delete = function(id, index) ct:DeleteConfigSet(id, index) end },
	}
end

-- Some exported builds list one set twice. PoB keeps the last under that id, and deleting it then breaks every save.
function setUtil.dropRepeats()
	local dropped = false
	for _, kind in ipairs(setUtil.kinds()) do
		local seen = {}
		for i = #kind.order, 1, -1 do
			local id = kind.order[i]
			if seen[id] then
				table.remove(kind.order, i)
				dropped = true
			end
			seen[id] = true
		end
	end
	if dropped then build:SyncLoadouts() end
end

-- PoB pairs a tree with sets by title alone: equal titles, a shared {id} tag (the last set wins), or a kind's only set, which every tree uses.
function setUtil.links(kinds)
	local links, all = {}, {}
	for _, k in ipairs(kinds) do
		if #k.order == 1 then all[k.key] = k.order[1] end
	end
	for i, spec in ipairs(build.treeTab.specList) do
		local title = spec.title or "Default"
		local tags = setUtil.tags(title)
		local tagged = next(tags) ~= nil
		local row = {}
		for _, k in ipairs(kinds) do
			local hit = all[k.key]
			if not hit then
				for _, id in ipairs(k.order) do
					local setTitle = k.sets[id].title or "Default"
					if tagged then
						for tag in pairs(setUtil.tags(setTitle)) do
							if tags[tag] then hit = id end
						end
					elseif not hit and setTitle == title then
						hit = id
					end
				end
			end
			row[k.key] = hit
		end
		links[i] = row
	end
	return links, all
end

-- The sets each tree uses, by tree object. A build's only tree uses the open sets when no title pairs it.
function setUtil.wanted()
	local kinds, specs, want = setUtil.kinds(), build.treeTab.specList, {}
	local links = setUtil.links(kinds)
	for i, spec in ipairs(specs) do
		want[spec] = links[i]
		for _, k in ipairs(#specs == 1 and kinds or {}) do links[i][k.key] = links[i][k.key] or k.active() end
	end
	return want
end

-- Adds {id} tags where PoB would no longer pair a tree with its sets in want, and to every tree sharing those sets.
function setUtil.keep(want, only)
	local specs, kinds = build.treeTab.specList, setUtil.kinds()
	if #specs < 2 and not only then return end
	local links, all = setUtil.links(kinds)
	local uses, users, queue, queued = {}, {}, {}, {}
	for _, k in ipairs(kinds) do users[k.key] = {} end
	for i, spec in ipairs(specs) do
		uses[i] = {}
		for _, k in ipairs(kinds) do
			local id = want[spec] and want[spec][k.key]
			if id and not k.sets[id] then id = k.active() end
			id = all[k.key] or id or links[i][k.key]
			uses[i][k.key] = id
			if id and not all[k.key] then
				users[k.key][id] = users[k.key][id] or {}
				table.insert(users[k.key][id], i)
			end
			if id ~= links[i][k.key] and not queued[i] then
				queue[#queue + 1], queued[i] = i, true
			end
		end
	end
	if not queue[1] then return end
	local head = 1
	while queue[head] do
		for _, k in ipairs(kinds) do
			for _, i in ipairs(users[k.key][uses[queue[head]][k.key] or 0] or {}) do
				if not queued[i] then queue[#queue + 1], queued[i] = i, true end
			end
		end
		head = head + 1
	end
	table.sort(queue)
	local owner, taken, tags = {}, {}, {}
	for i, spec in ipairs(specs) do
		for _, tag in ipairs(setUtil.tagList(spec.title)) do
			taken[tag] = true
			if not queued[i] then owner[tag] = i end
		end
	end
	for _, k in ipairs(kinds) do
		for _, id in ipairs(k.order) do
			for _, tag in ipairs(setUtil.tagList(k.sets[id].title)) do taken[tag] = true end
		end
	end
	for _, i in ipairs(queue) do
		local list = {}
		for _, tag in ipairs(setUtil.tagList(specs[i].title)) do
			if not owner[tag] then list[#list + 1], owner[tag] = tag, i end
		end
		if not list[1] then
			local n = 1
			while taken[tostring(n)] do n = n + 1 end
			list[1] = tostring(n)
			taken[list[1]], owner[list[1]] = true, i
		end
		tags[i] = list
		specs[i].title = setUtil.withTags(specs[i].title or "Default", list)
	end
	for _, k in ipairs(kinds) do
		for _, id in ipairs(all[k.key] and {} or k.order) do
			local title = k.sets[id].title or "Default"
			local list, has = {}, {}
			local function add(tag)
				if not has[tag] then list[#list + 1], has[tag] = tag, true end
			end
			for _, tag in ipairs(setUtil.tagList(title)) do
				if not queued[owner[tag] or 0] then add(tag) end
			end
			for _, i in ipairs(users[k.key][id] or {}) do
				for _, tag in ipairs(tags[i] or {}) do add(tag) end
			end
			local full = setUtil.withTags(title, list)
			if full ~= title then k.rename(id, full) end
		end
	end
	build.modFlag = true
end

-- Opening another loadout's set opens that loadout. A set the open tree uses, or no tree uses, changes nothing else.
function setUtil.follow(from)
	local tt, kinds = build.treeTab, setUtil.kinds()
	local links = setUtil.links(kinds)
	for _, k in ipairs(kinds) do
		local id = k.active()
		if k.key == from and links[tt.activeSpec][from] ~= id then
			for i, row in ipairs(links) do
				if row[from] == id then
					tt:SetActiveSpec(i, true)
					from = "tree"
					break
				end
			end
		end
	end
	if from == "tree" then
		for _, k in ipairs(kinds) do
			local id = links[tt.activeSpec][k.key]
			if id and id ~= k.active() then k.open(id) end
		end
	end
	build:SyncLoadouts()
end

-- The views reload on a new revision, which PoB only counts up when it recalculates.
function setUtil.changed(recalculate)
	if recalculate then return refresh() end
	build.modFlag = true
	build.outputRevision = build.outputRevision + 1
end

function setUtil.freeName(titles, name)
	local taken = {}
	for _, title in ipairs(titles) do taken[plannerUtil.bare(title)] = true end
	local out, n = name, 2
	while taken[out] do out, n = name .. " " .. n, n + 1 end
	return out
end

function setUtil.edit(key, op, p)
	ensureBuild()
	local k
	for _, kind in ipairs(setUtil.kinds()) do if kind.key == key then k = kind end end
	local id, title = tonumber(p and p.id), p and p.title
	if op == "copy" then id = id or k.active() end
	if op ~= "create" and not (id and k.sets[id]) then error("unknown " .. k.label .. " id " .. tostring(p and p.id), 0) end
	if op == "select" then
		k.open(id)
		setUtil.follow(key)
		refresh()
		return
	end
	local want, titles, index = setUtil.wanted(), {}, nil
	for i, sid in ipairs(k.order) do
		titles[i] = k.sets[sid].title or "Default"
		if sid == id then index = i end
	end
	if op == "create" then
		id = k.new(title or setUtil.freeName(titles, "New Set"))
		k.open(id)
	elseif op == "copy" then
		id = k.copy(id, title or setUtil.freeName(titles, plannerUtil.bare(titles[index]) .. " (Copy)"))
		k.open(id)
	elseif op == "rename" then
		if not title then error("params.title is required", 0) end
		k.rename(id, setUtil.retitle(titles[index], title))
	elseif op == "delete" then
		if #k.order <= 1 then error("cannot delete the only " .. k.label, 0) end
		if k.active() == id then
			local own = want[build.treeTab.specList[build.treeTab.activeSpec]][key]
			k.open(own and own ~= id and own or k.order[index > 1 and index - 1 or 2])
		end
		k.delete(id, index)
	end
	-- A {tag} in the given title pairs the set with the trees that have it.
	for tag in pairs(op ~= "delete" and setUtil.tags(title) or {}) do
		for spec, uses in pairs(want) do
			if setUtil.tags(spec.title)[tag] then uses[key] = id end
		end
	end
	setUtil.keep(want)
	build:SyncLoadouts()
	setUtil.changed(op ~= "rename")
end

-- Animate Guardian, Animate Weapon and Mercenaries wear an item set of their own.
function setUtil.worn()
	local out, st = {}, build.skillsTab
	for _, id in ipairs(st.skillSetOrderList) do
		for _, group in ipairs(st.skillSets[id].socketGroupList) do
			for _, gem in ipairs(group.gemList) do
				if gem.skillMinionItemSet then out[gem.skillMinionItemSet] = gem.nameSpec end
			end
		end
	end
	return out
end

-- ops: new|copy|rename|link|delete a tree's loadout, drop a tree, or add|renameSet|drop a set. Every op is checked before the first change.
function setUtil.apply(ops)
	local tt, kinds = build.treeTab, setUtil.kinds()
	local want, worn = setUtil.wanted(), setUtil.worn()
	local byKey, lists, byId, made, trees, rebuild, linked = {}, {}, {}, {}, {}, false, false
	local function given(v) if v ~= nil and v ~= null then return v end end
	for _, k in ipairs(kinds) do
		byKey[k.key], lists[k.key], byId[k.key] = k, {}, {}
		for i, id in ipairs(k.order) do
			lists[k.key][i] = { id = id, title = k.sets[id].title or "Default" }
			byId[k.key][id] = lists[k.key][i]
		end
	end
	for i, spec in ipairs(tt.specList) do
		trees[i] = { index = i, spec = spec, title = spec.title or "Default", uses = {} }
		for _, k in ipairs(kinds) do trees[i].uses[k.key] = byId[k.key][want[spec][k.key] or 0] end
	end
	local first = trees[tt.activeSpec]
	local open, openUses = first, copyTable(first.uses, true)

	local function live(list)
		local out = {}
		for _, x in ipairs(list) do if not x.gone then out[#out + 1] = x end end
		return out
	end
	local function kind(o)
		return byKey[o.kind] or error("unknown set kind " .. tostring(o.kind), 0)
	end
	local function tree(o)
		local t = trees[tonumber(o.tree) or 0]
		if not t or t.gone then error("unknown tree " .. tostring(o.tree), 0) end
		return t
	end
	local function setOf(k, v)
		local s = type(v) == "string" and made[k.key .. v] or byId[k.key][tonumber(v) or 0]
		if not s or s.gone then error("unknown " .. k.label .. " " .. tostring(v), 0) end
		return s
	end
	local function nameOf(o)
		local n = type(o.name) == "string" and o.name:match("^%s*(.-)%s*$") or ""
		if n == "" then error("a name is required", 0) end
		return n
	end
	local function addSet(k, title, from)
		local titles = {}
		for i, s in ipairs(live(lists[k.key])) do titles[i] = s.title end
		local s = { title = setUtil.freeName(titles, title), from = from }
		table.insert(lists[k.key], s)
		rebuild = true
		return s
	end
	local function choose(t, k, c)
		if given(c.set) then return setOf(k, c.set) end
		return addSet(k, plannerUtil.bare(t.title), given(c.from) and setOf(k, c.from) or nil)
	end
	local function addTree(o, from)
		local t = { title = nameOf(o), from = from, uses = {}, named = not o.any }
		for _, k in ipairs(kinds) do
			local sets = live(lists[k.key])
			local pick = type(o[k.key]) == "table" and o[k.key]
			if pick then
				t.uses[k.key] = choose(t, k, pick)
			elseif o.sets == "open" then
				for _, s in ipairs(sets) do
					if s.title == t.title then t.uses[k.key] = s break end
				end
				t.uses[k.key] = t.uses[k.key] or byId[k.key][k.active()]
			elseif o.sets ~= "own" and #sets == 1 then
				t.uses[k.key] = sets[1]
			elseif not from or from.uses[k.key] then
				t.uses[k.key] = addSet(k, t.title, from and from.uses[k.key])
			end
		end
		trees[#trees + 1] = t
		rebuild = true
		if o.open then open = t end
	end

	for _, o in ipairs(ops) do
		if o.op == "new" or o.op == "copy" then
			addTree(o, o.op == "copy" and tree(o) or nil)
		elseif o.op == "rename" then
			local t, name = tree(o), nameOf(o)
			for _, k in ipairs(o.only and {} or (#live(trees) > 1 or not o.any) and kinds or {}) do
				local s, n = t.uses[k.key], 0
				for _, x in ipairs(live(trees)) do if s and x.uses[k.key] == s then n = n + 1 end end
				if n == 1 and #live(lists[k.key]) > 1 and plannerUtil.bare(s.title) == plannerUtil.bare(t.title) then
					s.title = setUtil.retitle(s.title, name)
				end
			end
			t.title, t.named = setUtil.retitle(t.title, name), not o.any
		elseif o.op == "link" then
			local t, k = tree(o), kind(o)
			t.uses[k.key], linked = choose(t, k, o), true
		elseif o.op == "delete" then
			local t = tree(o)
			t.gone, rebuild = "all", true
		elseif o.op == "drop" and o.kind == "tree" then
			tree(o).gone, rebuild = "tree", true
		elseif o.op == "drop" then
			setOf(kind(o), o.set).gone, rebuild = true, true
		elseif o.op == "add" then
			local k = kind(o)
			local s = addSet(k, nameOf(o), given(o.from) and setOf(k, o.from) or nil)
			if type(o.key) == "string" then made[k.key .. o.key] = s end
		elseif o.op == "renameSet" then
			local s = setOf(kind(o), o.set)
			s.title = setUtil.retitle(s.title, nameOf(o))
		else
			error("unknown op " .. tostring(o.op), 0)
		end
	end

	local left = live(trees)
	if not left[1] then error("a build needs at least one tree", 0) end
	for _, k in ipairs(kinds) do
		local used = {}
		for _, t in ipairs(left) do
			local s = t.uses[k.key]
			if s and s.gone then error("that " .. k.label .. " is in a loadout", 0) end
			if s then used[s] = true end
		end
		for _, t in ipairs(trees) do
			local s = t.gone == "all" and t.uses[k.key]
			if s and not used[s] and not worn[s.id or 0] and #live(lists[k.key]) > 1 then s.gone = true end
		end
		if not live(lists[k.key])[1] then error("a build needs at least one " .. k.label, 0) end
	end
	for _, t in ipairs(left) do
		for _, x in ipairs(t.named and left or {}) do
			if x ~= t and plannerUtil.bare(x.title) == plannerUtil.bare(t.title) then
				error("a tree named " .. plannerUtil.bare(t.title) .. " already exists", 0)
			end
		end
	end

	for _, k in ipairs(kinds) do
		for _, s in ipairs(live(lists[k.key])) do
			if not s.id then
				s.id = s.from and k.copy(s.from.id, s.title) or k.new(s.title)
			elseif s.title ~= (k.sets[s.id].title or "Default") then
				k.rename(s.id, s.title)
			end
		end
	end
	for _, t in ipairs(left) do
		if not t.spec and t.from then
			t.spec = tt:CopyTree(t.from.index, t.title)
			t.spec:ResetUndo()
		elseif not t.spec then
			t.spec = new("PassiveSpec"):PassiveSpec(build, build.spec.treeVersion)
			t.spec:SelectClass(build.spec.curClassId)
			t.spec:SelectAscendClass(build.spec.curAscendClassId)
			M._rewards.start(t.spec)
			t.spec:ResetUndo()
			table.insert(tt.specList, t.spec)
		end
		if t.title ~= (t.spec.title or "Default") then t.spec.title = t.title end
	end
	for j = #trees, 1, -1 do
		if trees[j].gone then table.remove(tt.specList, trees[j].index) end
	end
	for _, k in ipairs(kinds) do
		for index = #k.order, 1, -1 do
			local id = k.order[index]
			if byId[k.key][id] and byId[k.key][id].gone then k.delete(id, index) end
		end
	end

	local target = open
	for _, t in ipairs(open.gone and left or {}) do
		if target == open or (t.index or 0) < open.index then target = t end
	end
	for _, k in ipairs(kinds) do
		if target.uses[k.key] ~= openUses[k.key] then rebuild = true end
	end
	want = {}
	local moved = array({})
	for _, t in ipairs(trees) do
		local to = null
		for i, spec in ipairs(tt.specList) do if spec == t.spec then to = i end end
		t.to = to
		if not t.gone then
			want[t.spec] = {}
			for _, k in ipairs(kinds) do want[t.spec][k.key] = t.uses[k.key] and t.uses[k.key].id end
		end
	end
	if rebuild then
		tt:SetActiveSpec(target.to, true)
		for _, k in ipairs(kinds) do
			local s, before, now = target.uses[k.key], openUses[k.key], k.active()
			-- A set open beside the loadout stays open until the loadout itself gets another one.
			local beside = target == first and s == before and before and before.id ~= now and k.sets[now]
			k.open(s and not beside and s.id or now)
		end
	end
	setUtil.keep(want, linked)
	for i, t in ipairs(trees) do
		if t.index then moved[i] = { from = i, to = t.to, title = t.spec.title or "Default" } end
	end
	build:SyncLoadouts(true)
	setUtil.changed(rebuild)
	return moved
end

M.select_spec = function(p)
	ensureBuild()
	local index = tonumber(p and p.index)
	if not index or not build.treeTab.specList[index] then error("unknown spec index", 0) end
	build.treeTab:SetActiveSpec(index)
	setUtil.follow("tree")
	refresh()
	return M.list_specs()
end

function setUtil.newTree(p, op, name)
	ensureBuild()
	local titles = {}
	for i, spec in ipairs(build.treeTab.specList) do titles[i] = spec.title or "Default" end
	setUtil.apply({ { op = op, tree = p and p.index or build.treeTab.activeSpec, name = p and p.title or setUtil.freeName(titles, name), sets = "open", open = true, any = true } })
	return M.list_specs()
end

M.create_spec = function(p)
	return setUtil.newTree(p, "new", "New Tree")
end

M.copy_spec = function(p)
	ensureBuild()
	local src = build.treeTab.specList[tonumber(p and p.index) or build.treeTab.activeSpec]
	return setUtil.newTree(p, "copy", plannerUtil.bare(src and src.title) .. " (Copy)")
end

M.rename_spec = function(p)
	ensureBuild()
	if not (p and p.title) then error("params.title is required", 0) end
	setUtil.apply({ { op = "rename", tree = p.index, name = p.title, any = true } })
	return M.list_specs()
end

M.delete_spec = function(p)
	ensureBuild()
	setUtil.apply({ { op = "drop", kind = "tree", tree = p and p.index } })
	return M.list_specs()
end

-- ---------------------------------------------------------------------------
-- Items
-- ---------------------------------------------------------------------------

itemUtil.PICK_FIELDS = { "variant", "variantAlt", "variantAlt2", "variantAlt3", "variantAlt4", "variantAlt5" }
itemUtil.PICK_FLAGS = { true, "hasAltVariant", "hasAltVariant2", "hasAltVariant3", "hasAltVariant4", "hasAltVariant5" }

-- PoE2's PoB numbers the active weapon set (1 to 3); PoE1's keeps a flag for set II.
function itemUtil.weaponSet(itemSet)
	return itemSet.weaponSet or (itemSet.useSecondWeaponSet and 2 or 1)
end

function itemUtil.setWeaponSet(itemSet, set)
	if itemSet.weaponSet ~= nil then
		itemSet.weaponSet = set
	else
		itemSet.useSecondWeaponSet = set == 2
	end
end

function itemUtil.usesGroups(item)
	return item.variantGroups ~= nil and next(item.variantGroups) ~= nil
end

function itemUtil.versionCount(item)
	local n = item.versionList and #item.versionList or 0
	return n > 1 and n or 0
end

function itemUtil.variantSlots(item)
	local slots = {}
	if itemUtil.usesGroups(item) then
		for id in pairs(item.variantGroups) do
			if #item:GetVariantGroupOptions(id, false) > 0 then slots[#slots + 1] = { group = id, value = item.variantGroupSelections[id] } end
		end
		table.sort(slots, function(a, b) return a.group < b.group end)
	elseif item.variantList then
		for i, flag in ipairs(itemUtil.PICK_FLAGS) do
			local field = itemUtil.PICK_FIELDS[i]
			if flag == true or item[flag] then slots[#slots + 1] = { field = field, value = item[field] or 1 } end
		end
	end
	return slots
end

-- Callers outside the bridge index this list: versions first, then variants.
function itemUtil.choiceNames(item, limit)
	local names = array({})
	for i = 1, itemUtil.versionCount(item) do names[i] = item.versionList[i] end
	for _, name in ipairs(item.variantList or {}) do
		if limit and #names >= limit then break end
		names[#names + 1] = name
	end
	return names
end

function itemUtil.choiceCount(item)
	return itemUtil.versionCount(item) + (item.variantList and #item.variantList or 0)
end

function itemUtil.pickCount(item)
	return #itemUtil.variantSlots(item) + (itemUtil.versionCount(item) > 0 and 1 or 0)
end

function itemUtil.pickNamesOf(item)
	local names = array({})
	if itemUtil.versionCount(item) > 0 then names[1] = item.versionList[item.selectedVersion] end
	for _, slot in ipairs(itemUtil.variantSlots(item)) do
		names[#names + 1] = slot.value and item.variantList[slot.value] or nil
	end
	return names
end

function itemUtil.itemSummary(item)
	local sockets, runes = array({}), array({})
	for _, sock in ipairs(item.sockets or {}) do
		if sock.color then sockets[#sockets + 1] = { colour = sock.color, group = sock.group or 0 } end
	end
	for i = 1, item.itemSocketCount or 0 do
		runes[i] = item.runes and item.runes[i] or "None"
	end
	return {
		id = item.id,
		name = item.name,
		title = opt(item.title),
		baseName = opt(item.baseName),
		sockets = sockets,
		runes = runes,
		type = opt(item.type),
		rarity = opt(item.rarity),
		raw = item.raw,
		corrupted = item.corrupted == true,
		quality = opt(item.quality),
		itemLevel = opt(item.itemLevel),
		variants = itemUtil.choiceCount(item),
		variantPicks = itemUtil.pickCount(item),
		variantNames = itemUtil.choiceNames(item, 40),
		selectedVariants = itemUtil.pickNamesOf(item),
		requirements = item.requirements and {
			level = opt(item.requirements.level),
			str = opt(item.requirements.str),
			dex = opt(item.requirements.dex),
			int = opt(item.requirements.int),
		} or null,
	}
end

M.list_slots = function()
	ensureBuild()
	-- PoB flags unallocated tree jewel sockets inactive (and relabels the
	-- active ones "Socket #n") only from its draw path; do it here instead
	pcall(build.itemsTab.UpdateSockets, build.itemsTab)
	-- Populate also decides which abyssal sub-sockets an item actually has,
	-- which PoB otherwise only works out while drawing the slot.
	for _, slot in pairs(build.itemsTab.slots or {}) do
		if slot.Populate then pcall(slot.Populate, slot) end
	end
	local slots = array({})
	local wickerman = build.itemsTab.controls.wickermanHeader
	for _, slot in ipairs(build.itemsTab.orderedSlots) do
		local item = slot.selItemId and slot.selItemId ~= 0 and build.itemsTab.items[slot.selItemId] or nil
		local shown = true
		if type(slot.shown) == "function" then
			local ok, s = pcall(slot.shown)
			shown = ok and s and true or false
		end
		local active = null
		if slot.controls and slot.controls.activate then active = slot.active == true end
		slots[#slots + 1] = {
			slot = slot.slotName,
			label = opt(slot.label),
			itemId = slot.selItemId or 0,
			itemName = item and item.name or null,
			itemRarity = item and opt(item.rarity) or null,
			nodeId = opt(slot.nodeId),
			weaponSet = opt(slot.weaponSet),
			-- PoB gives each Wickerman slot its header's visibility function; their names have changed before.
			group = wickerman and slot.shown == wickerman.shown and "wickerman" or null,
			shown = shown,
			inactive = slot.inactive == true,
			active = active,
		}
	end
	return {
		slots = slots,
		activeItemSet = build.itemsTab.activeItemSetId,
		weaponSet = itemUtil.weaponSet(build.itemsTab.activeItemSet),
		weaponSetCount = itemUtil.weaponSetCount(),
	}
end

M.get_items = function()
	ensureBuild()
	local items = array({})
	local squireSet = IS_POE2 and itemUtil.squireSet()
	for _, id in ipairs(build.itemsTab.itemOrderList) do
		local item = build.itemsTab.items[id]
		if item then
			local s = itemUtil.itemSummary(item)
			local ok, slot = pcall(item.GetPrimarySlot, item)
			s.primarySlot = ok and opt(slot) or null
			s.compatibleSlots = array({})
			for _, candidate in ipairs(build.itemsTab.orderedSlots) do
				if build.itemsTab:IsItemValidForSlot(item, candidate.slotName) then
					s.compatibleSlots[#s.compatibleSlots + 1] = candidate.slotName
				end
			end
			-- Returns the slot control object; only its name is serialisable.
			local ok2, equipped, otherSet = pcall(build.itemsTab.GetEquippedSlotForItem, build.itemsTab, item)
			if otherSet and otherSet == squireSet then equipped = nil end
			s.equippedSlot = (ok2 and type(equipped) == "table" and opt(equipped.slotName)) or null
			items[#items + 1] = s
		end
	end
	return { items = items }
end

M.parse_item = function(p)
	if not p or type(p.text) ~= "string" then error("params.text is required", 0) end
	local item = new("Item"):Item(p.text)
	if not item.base then
		return { ok = false, error = "unrecognised item text" }
	end
	local out = itemUtil.itemSummary(item)
	out.ok = true
	return out
end

-- Slot names as callers write them: "belt", "ring1", "Weapon1", "main hand",
-- "body". Resolved against the real slot names with case and spaces ignored,
-- plus a few common synonyms.
itemUtil.SLOT_SYNONYMS = {
	weapon = "Weapon 1", mainhand = "Weapon 1", weapon1 = "Weapon 1",
	offhand = "Weapon 2", shield = "Weapon 2", weapon2 = "Weapon 2",
	helm = "Helmet", head = "Helmet", chest = "Body Armour", body = "Body Armour", armour = "Body Armour", armor = "Body Armour", bodyarmor = "Body Armour",
	ring = "Ring 1", ring1 = "Ring 1", ring2 = "Ring 2", neck = "Amulet", flask = "Flask 1", charm = "Charm 1",
}
function itemUtil.slotShown(slot)
	if type(slot.shown) ~= "function" then return true end
	local ok, shown = pcall(slot.shown)
	return ok and shown and true or false
end
-- A weapon slot is hidden while its set is not in use, but the character still has it.
function itemUtil.slotAvailable(slot)
	return not slot.inactive and (slot.weaponSet ~= nil or itemUtil.slotShown(slot))
end
function itemUtil.resolveSlotName(name)
	if name == nil then return nil end
	local raw = tostring(name)
	if build.itemsTab.slots[raw] then return raw end
	local norm = raw:lower():gsub("[%s_%-]", "")
	if itemUtil.SLOT_SYNONYMS[norm] and build.itemsTab.slots[itemUtil.SLOT_SYNONYMS[norm]] then return itemUtil.SLOT_SYNONYMS[norm] end
	for slotName in pairs(build.itemsTab.slots) do
		if slotName:lower():gsub("[%s_%-]", "") == norm then return slotName end
	end
	local nodeId = raw:match("(%d+)%s*$")
	if nodeId and build.itemsTab.slots["Jewel " .. nodeId] then return "Jewel " .. nodeId end
	local names = {}
	for _, slot in ipairs(build.itemsTab.orderedSlots) do
		if not slot.inactive then names[#names + 1] = slot.slotName end
	end
	error("unknown slot " .. raw .. "; slots: " .. table.concat(names, ", "), 0)
end

-- The slot a tool call means. PoB's own pick is the first valid slot, even when an identical one is empty.
function itemUtil.strictSlot(item, requested)
	local itemsTab, spec = build.itemsTab, build.spec
	local family = requested and tostring(requested):lower():gsub("[%s_%-]", "") or nil
	local generic = requested == nil or family == "ring" or family == "flask" or family == "charm" or family == "jewel"
	if not generic then
		local slotName = itemUtil.resolveSlotName(requested)
		local slot = itemsTab.slots[slotName]
		if slot.nodeId and not spec.allocNodes[slot.nodeId] then
			error(string.format("%s is not allocated, so a jewel there would do nothing. Allocate node %d first.", slotName, slot.nodeId), 0)
		end
		return slotName
	end
	local fits, taken = {}, {}
	for _, slot in ipairs(itemsTab.orderedSlots) do
		local name = slot.slotName
		if (requested == nil or name:lower():find("^" .. family)) and not slot.inactive and itemUtil.slotShown(slot)
			and (not slot.nodeId or spec.allocNodes[slot.nodeId]) and itemsTab:IsItemValidForSlot(item, name) then
			if (slot.selItemId or 0) == 0 then return name end
			fits[#fits + 1] = name
			local held = itemsTab.items[slot.selItemId]
			taken[#taken + 1] = string.format("%s holds %s", name, held and held.name or "an item")
		end
	end
	if #fits > 1 then
		error(string.format("Every slot this item fits is taken (%s). Pass the slot to replace.", table.concat(taken, "; ")), 0)
	end
	return fits[1]
end

-- PoB marks unallocated sockets inactive only when it draws the slots.
function itemUtil.firstSlot(item)
	for _, slot in ipairs(build.itemsTab.orderedSlots) do
		if not slot.inactive and (not slot.nodeId or build.spec.allocNodes[slot.nodeId])
			and build.itemsTab:IsItemValidForSlot(item, slot.slotName) then
			return slot
		end
	end
end

M.equip_item_raw = function(p)
	ensureBuild(p)
	if not p or type(p.text) ~= "string" then error("params.text (raw item text) is required", 0) end
	local item = new("Item"):Item(p.text)
	if not item.base then error("could not parse item text (unrecognised base type or format)", 0) end
	if item.baseName == "Timeless Jewel" and not (item.jewelData and item.jewelData.conqueredBy) then
		error("this Timeless Jewel has no seed line, so it would change no passive"
			.. (IS_POE2 and "" or "; use itemText from search_timeless_seeds"), 0)
	end
	local slotName
	if p.strict then
		slotName = itemUtil.strictSlot(item, p.slot)
		if not slotName then
			error(string.format("No open slot fits %s%s.", item.name, item.type == "Jewel" and "; allocate a jewel socket first" or ""), 0)
		end
	else
		slotName = itemUtil.resolveSlotName(p.slot)
	end
	if slotName and not build.itemsTab:IsItemValidForSlot(item, slotName) then
		error(item.name .. " does not fit " .. slotName, 0)
	end
	if not slotName then
		local slot = itemUtil.firstSlot(item)
		if not slot and item.type == "Jewel" then
			error(string.format("No open slot fits %s; allocate a jewel socket first.", item.name), 0)
		end
		slotName = slot and slot.slotName
	end
	if not slotName or not build.itemsTab.slots[slotName] then
		error("no compatible slot found for this item; pass params.slot", 0)
	end
	local held = build.itemsTab.items[build.itemsTab.slots[slotName].selItemId or 0]
	build.itemsTab:AddItem(item, true)
	itemUtil.fillSlot(build.itemsTab.slots[slotName], item.id)
	build.itemsTab:PopulateSlots()
	build.itemsTab:AddUndoState()
	refresh()
	gemUtil.dropUnusableSets(true)
	local reqWarn = array({})
	local req = item.requirements
	local charLevel = build.characterLevel or 1
	local o = build.calcsTab and build.calcsTab.mainOutput or {}
	if req then
		if (tonumber(req.level) or 0) > charLevel then
			reqWarn[#reqWarn + 1] = string.format("requires character level %d (build is level %d)", tonumber(req.level), charLevel)
		end
		if (tonumber(req.str) or 0) > (o.Str or 0) then
			reqWarn[#reqWarn + 1] = string.format("requires %d Str (have %d)", tonumber(req.str), o.Str or 0)
		end
		if (tonumber(req.dex) or 0) > (o.Dex or 0) then
			reqWarn[#reqWarn + 1] = string.format("requires %d Dex (have %d)", tonumber(req.dex), o.Dex or 0)
		end
		if (tonumber(req.int) or 0) > (o.Int or 0) then
			reqWarn[#reqWarn + 1] = string.format("requires %d Int (have %d)", tonumber(req.int), o.Int or 0)
		end
	end
	return {
		ok = true, itemId = item.id, slot = slotName, itemName = item.name,
		replaced = held and held.name or null,
		notCounted = strArray(M._nc.itemLines(item)),
		requirementWarnings = #reqWarn > 0 and reqWarn or nil,
	}
end

M.equip_item = function(p)
	ensureBuild()
	local slot = build.itemsTab.slots[itemUtil.resolveSlotName(p and p.slot) or ""]
	if not slot then error("unknown slot", 0) end
	local id = tonumber(p.itemId) or 0
	if id ~= 0 and not build.itemsTab.items[id] then error("unknown item id", 0) end
	if id ~= 0 and not build.itemsTab:IsItemValidForSlot(build.itemsTab.items[id], slot.slotName) then
		error(build.itemsTab.items[id].name .. " does not fit " .. slot.slotName, 0)
	end
	if p.strict and id ~= 0 and slot.nodeId and not build.spec.allocNodes[slot.nodeId] then
		error(string.format("%s is not allocated, so a jewel there would do nothing. Allocate node %d first.", slot.slotName, slot.nodeId), 0)
	end
	itemUtil.fillSlot(slot, id)
	build.itemsTab:PopulateSlots()
	if IS_POE2 and id ~= 0 then itemUtil.squireRelease(id) end
	build.itemsTab:AddUndoState()
	refresh()
	gemUtil.dropUnusableSets(true)
	return M.list_slots()
end

M.unequip_item = function(p)
	return M.equip_item({ slot = p and p.slot, itemId = 0 })
end

M.move_item = function(p)
	ensureBuild()
	local tab = build.itemsTab
	local item = tab.items[tonumber(p and p.itemId) or -1]
	if not item then error("unknown item id", 0) end
	local to = tab.slots[itemUtil.resolveSlotName(p.to) or ""]
	if not to then error("unknown slot", 0) end
	if not tab:IsItemValidForSlot(item, to.slotName) then error(item.name .. " does not fit " .. to.slotName, 0) end
	if p.copy then
		local copy = new("Item"):Item(item:BuildRaw())
		if not copy.base then error("could not copy " .. item.name, 0) end
		tab:AddItem(copy, true)
		itemUtil.fillSlot(to, copy.id)
	else
		local from = type(p.from) == "string" and tab.slots[itemUtil.resolveSlotName(p.from) or ""] or nil
		local held = tab.items[to.selItemId or 0]
		itemUtil.fillSlot(to, item.id)
		if from and from ~= to and from.selItemId == item.id then
			local back = held and held ~= item and tab:IsItemValidForSlot(held, from.slotName) and held.id or 0
			itemUtil.fillSlot(from, back)
		end
	end
	tab:PopulateSlots()
	tab:AddUndoState()
	refresh()
	gemUtil.dropUnusableSets(true)
	return M.list_slots()
end

M.set_slot_active = function(p)
	ensureBuild()
	local slot = build.itemsTab.slots[itemUtil.resolveSlotName(p and p.slot) or ""]
	if not slot or not (slot.controls and slot.controls.activate) then
		error(tostring(p and p.slot) .. " is not a flask or charm slot", 0)
	end
	if type(p.active) ~= "boolean" then error("params.active (true or false) is required", 0) end
	if not slot.selItemId or slot.selItemId == 0 then error(slot.slotName .. " is empty", 0) end
	slot.active = p.active
	slot.controls.activate.state = p.active
	build.itemsTab.activeItemSet[slot.slotName].active = p.active
	build.itemsTab:AddUndoState()
	refresh()
	return M.list_slots()
end

M.delete_item = function(p)
	ensureBuild()
	local item = build.itemsTab.items[tonumber(p and p.itemId) or -1]
	if not item then error("unknown item id", 0) end
	build.itemsTab:DeleteItem(item)
	build.itemsTab:AddUndoState()
	refresh()
	gemUtil.dropUnusableSets(true)
	return M.get_items()
end

-- PoB (PR #3009) models the Squire as the minion of Summon Squire: an item set is its gear and the socketed gems are its skills.
itemUtil.SQUIRE_ID = "SquireCompanionPlayer"
itemUtil.SQUIRE_SLOTS = { "Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots" }
itemUtil.SQUIRE_STATS = { "Life", "Toughness", "EnergyShield", "Armour", "Evasion", "BlockChance", "FireResist", "ColdResist", "LightningResist", "ChaosResist", "Str", "Dex", "Int", "TotalDPS", "CombinedDPS", "AverageDamage", "Speed", "CritChance", "HitChance" }

function itemUtil.squireFits(item, slotName)
	if not item or not item.base then return false end
	if slotName == "Weapon 2" and item.base.tags and item.base.tags.shield then return true end
	if slotName == "Weapon 1" or slotName == "Weapon 2" then
		local info = item.base.weapon and data.weaponTypeInfo[item.type]
		return info ~= nil and info ~= false and info.melee == true and item.type ~= "Talisman"
	end
	return item.type == slotName
end

function itemUtil.squireKey(set, slotName)
	return slotName:find("^Weapon") and weaponSetSlotName(slotName, itemUtil.weaponSet(set)) or slotName
end

function itemUtil.squireGems()
	local gems, index, group = {}, nil, nil
	for i, g in ipairs(build.skillsTab.socketGroupList) do
		for _, gem in ipairs(g.gemList or {}) do
			local effect = gem.grantedEffect or gem.gemData and gem.gemData.grantedEffect
			if gem.skillId == itemUtil.SQUIRE_ID or effect and effect.id == itemUtil.SQUIRE_ID then
				gems[#gems + 1] = gem
				if not index then index, group = i, g end
			end
		end
	end
	return gems, index, group
end

function itemUtil.squireState()
	local state = build.__reduxSquire
	-- PoB reuses the build table across loads; Build:Init gives each load a new xmlSectionList.
	if not state or state.sections ~= build.xmlSectionList then
		state = { sections = build.xmlSectionList, opened = true }
		-- Builds saved before PoB modelled the Squire keep its gear in a <Squire> section.
		for _, node in ipairs(build.xmlSectionList or {}) do
			if type(node) == "table" and node.elem == "Squire" then
				for _, child in ipairs(node) do
					local id = type(child) == "table" and child.elem == "Slot" and child.attrib and tonumber(child.attrib.itemId)
					if id and build.itemsTab.items[id] and isValueInArray(itemUtil.SQUIRE_SLOTS, child.attrib.name) then
						state.legacy = state.legacy or {}
						state.legacy[child.attrib.name] = id
					end
				end
			end
		end
		build.__reduxSquire = state
	end
	return state
end

function itemUtil.squireSet(create)
	local itemsTab, state = build.itemsTab, itemUtil.squireState()
	if itemsTab.itemSets[state.id or 0] then return itemsTab.itemSets[state.id] end
	local used = itemUtil.characterSets()
	state.id = nil
	for _, id in ipairs(itemsTab.itemSetOrderList) do
		if not used[id] and tostring(itemsTab.itemSets[id].title):find("^Squire") then
			state.id = id
			break
		end
	end
	if not state.id and create then
		local want = setUtil.wanted()
		local set = itemsTab:NewItemSet(nil, "Squire")
		itemUtil.setWeaponSet(set, 1)
		state.id, state.made = set.id, set.id
		setUtil.keep(want)
	end
	return itemsTab.itemSets[state.id or 0]
end

-- PoB dresses a Squire with no set of its own in the build's first item set, which is the character's gear.
function itemUtil.squireRelease(id)
	local set = itemUtil.squireSet()
	if not set or set.id == build.itemsTab.activeItemSetId then return end
	for _, name in ipairs(itemUtil.SQUIRE_SLOTS) do
		local entry = set[itemUtil.squireKey(set, name)]
		if entry.selItemId == id then entry.selItemId = 0 end
	end
end
function itemUtil.squireOwnSet()
	local itemsTab, state = build.itemsTab, itemUtil.squireState()
	local gems, changed = itemUtil.squireGems(), false
	local first, opened, stale = itemsTab.itemSetOrderList[1], state.opened, {}
	state.opened = nil
	for _, gem in ipairs(gems) do
		local id = gem.skillMinionItemSet
		if not itemsTab.itemSets[id or 0] or (id == first and id ~= state.id and (not opened or itemUtil.characterSets()[id])) then
			stale[#stale + 1] = gem
		else
			state.id = id
		end
	end
	if state.legacy then
		local set = itemUtil.squireSet(true)
		for slotName, id in pairs(state.legacy) do
			local entry = set[itemUtil.squireKey(set, slotName)]
			if (entry.selItemId or 0) == 0 then entry.selItemId = id end
		end
		state.legacy = nil
		changed = true
	end
	if not gems[1] then
		local set = itemsTab.itemSets[state.made or 0]
		if set and itemUtil.emptySet(set) and not setUtil.worn()[set.id] and not itemUtil.characterSets()[set.id] then
			itemsTab:DeleteItemSet(set.id, isValueInArray(itemsTab.itemSetOrderList, set.id))
			state.id, state.made = nil, nil
		end
		return changed
	end
	if not stale[1] then return changed end
	local set = itemUtil.squireSet(true)
	for _, gem in ipairs(stale) do gem.skillMinionItemSet, gem.skillMinionItemSetCalcs = set.id, set.id end
	return true
end

function itemUtil.minionOwnSet()
	if IS_POE2 then return itemUtil.squireOwnSet() end
	return itemUtil.mercOwnSet()
end

function itemUtil.squireStats()
	local env = build.calcsTab.mainEnv
	local minion = env and env.minion
	local summon = minion and minion.mainSkill and minion.mainSkill.summonSkill
	if not summon or summon.activeEffect.grantedEffect.id ~= itemUtil.SQUIRE_ID then return null end
	local o, stats = build.calcsTab.mainOutput.Minion or {}, {}
	for _, key in ipairs(itemUtil.SQUIRE_STATS) do stats[key] = isScalar(o[key]) and o[key] or null end
	stats.level = minion.level
	local skill = minion.mainSkill
	stats.skill = not skill.disableReason and skill.activeEffect.grantedEffect.name or null
	stats.problem = opt(skill.disableReason)
	return stats
end

M.get_squire = function()
	ensureBuild()
	local itemsTab = build.itemsTab
	local set = itemUtil.squireSet()
	local held = {}
	for _, slotName in ipairs(set and itemUtil.SQUIRE_SLOTS or {}) do
		held[set[itemUtil.squireKey(set, slotName)].selItemId or 0] = slotName
	end
	local slots = array({})
	for _, slotName in ipairs(itemUtil.SQUIRE_SLOTS) do
		local item = set and itemsTab.items[set[itemUtil.squireKey(set, slotName)].selItemId or 0]
		local options = array({})
		for _, id in ipairs(itemsTab.itemOrderList) do
			local candidate = itemsTab.items[id]
			local own = held[id] == slotName
			if candidate and (own or not held[id] and itemUtil.mercFree(candidate) and itemUtil.squireFits(candidate, slotName)) then options[#options + 1] = id end
		end
		slots[#slots + 1] = {
			slot = slotName,
			label = null,
			itemId = item and item.id or 0,
			itemName = item and item.name or null,
			itemRarity = item and opt(item.rarity) or null,
			nodeId = null,
			weaponSet = null,
			shown = true,
			inactive = false,
			active = null,
			options = options,
		}
	end
	local gems, index, group = itemUtil.squireGems()
	local gem = gems[1]
	return {
		present = index ~= nil,
		group = opt(index),
		level = gem and opt(gem.level) or null,
		grantedBy = group and gemUtil.grantedBy(group) or null,
		slots = slots,
		itemSet = set and { id = set.id, title = set.title or "Default" } or null,
		isMainSkill = index ~= nil and build.mainSocketGroup == index,
		stats = itemUtil.squireStats(),
	}
end

M.set_squire_item = function(p)
	ensureBuild()
	local slotName = p and p.slot
	if not isValueInArray(itemUtil.SQUIRE_SLOTS, slotName) then
		error("unknown Squire slot; slots: " .. table.concat(itemUtil.SQUIRE_SLOTS, ", "), 0)
	end
	local id = tonumber(p.itemId) or 0
	local item = build.itemsTab.items[id]
	if id ~= 0 then
		if not item then error("unknown item id", 0) end
		if not itemUtil.squireFits(item, slotName) then error(item.name .. " does not fit the Squire's " .. slotName, 0) end
		if not itemUtil.mercFree(item) then error(item.name .. " is equipped on the character; unequip it first", 0) end
	end
	local set = itemUtil.squireSet(id ~= 0)
	if set then
		for _, name in ipairs(itemUtil.SQUIRE_SLOTS) do
			local entry = set[itemUtil.squireKey(set, name)]
			if id ~= 0 and entry.selItemId == id then entry.selItemId = 0 end
		end
		set[itemUtil.squireKey(set, slotName)].selItemId = id
		if set.id == build.itemsTab.activeItemSetId then
			for _, name in ipairs(itemUtil.SQUIRE_SLOTS) do
				local key = itemUtil.squireKey(set, name)
				itemUtil.fillSlot(build.itemsTab.slots[key], set[key].selItemId)
			end
			build.itemsTab:PopulateSlots()
		end
		build.itemsTab:AddUndoState()
	end
	refresh()
	return M.get_squire()
end

M.list_item_sets = function()
	ensureBuild()
	local sets = array({})
	for _, id in ipairs(build.itemsTab.itemSetOrderList) do
		local set = build.itemsTab.itemSets[id]
		sets[#sets + 1] = { id = id, title = set.title or "Default", active = (id == build.itemsTab.activeItemSetId) }
	end
	return { itemSets = sets, activeItemSet = build.itemsTab.activeItemSetId }
end

M.select_item_set = function(p)
	setUtil.edit("items", "select", p)
	return M.list_item_sets()
end

M.create_item_set = function(p)
	setUtil.edit("items", "create", p)
	return M.list_item_sets()
end

M.copy_item_set = function(p)
	setUtil.edit("items", "copy", p)
	return M.list_item_sets()
end

M.rename_item_set = function(p)
	setUtil.edit("items", "rename", p)
	return M.list_item_sets()
end

M.delete_item_set = function(p)
	setUtil.edit("items", "delete", p)
	return M.list_item_sets()
end

-- ---------------------------------------------------------------------------
-- Skills
-- ---------------------------------------------------------------------------

-- A group by index, or by the name of its skill (case-insensitive, the first
-- active gem or the group label). Callers that guess an index without looking
-- delete the wrong group; a name is what they actually know.
local function findGroupByName(name)
	local want = tostring(name):lower():gsub("^%s+", ""):gsub("%s+$", "")
	if want == "" then return nil end
	local labels = {}
	for i, group in ipairs(build.skillsTab.socketGroupList) do
		local first
		for _, gem in ipairs(group.gemList) do
			local gd = gem.gemData
			if gd and not (gd.grantedEffect and gd.grantedEffect.support) then first = gd.name break end
		end
		local label = first or group.displayLabel or group.label or ""
		labels[#labels + 1] = string.format("%d: %s", i, label)
		if label:lower() == want or (group.displayLabel or ""):lower() == want then return i, group end
	end
	for i, group in ipairs(build.skillsTab.socketGroupList) do
		for _, gem in ipairs(group.gemList) do
			if gem.gemData and (gem.gemData.name or ""):lower() == want then return i, group end
		end
	end
	return nil, nil, labels
end

local function requireGroup(index, name)
	local n = tonumber(index)
	if not n and name ~= nil then
		local i, group, labels = findGroupByName(name)
		if not group then error("no socket group with skill " .. tostring(name) .. "; groups: " .. table.concat(labels or {}, ", "), 0) end
		return group, i
	end
	local group = build.skillsTab.socketGroupList[n or -1]
	if not group then error("unknown socket group index " .. tostring(index), 0) end
	return group, n
end

-- One entry per skill the group grants, with the extra selectors PoB shows on
-- the build screen for the chosen skill (RefreshSkillSelectControls).
local function groupSkills(group)
	local skills = array({})
	for i, activeSkill in ipairs(M._later.uninspected(group) or group.displaySkillList or {}) do
		local ae = activeSkill.activeEffect
		local ge = ae and ae.grantedEffect
		local entry = { index = i }
		entry.name = gemUtil.skillDisplayName(activeSkill) or "?"
		if i == (group.mainActiveSkill or 1) and ge and ae.srcInstance then
			local src = ae.srcInstance
			if ge.parts and #ge.parts > 1 then
				local parts = array({})
				for pi, part in ipairs(ge.parts) do
					parts[pi] = { name = tostring(part.name), stages = part.stages and true or false }
				end
				entry.parts = parts
				entry.part = src.skillPart or 1
			end
			if ge.statSets and #ge.statSets > 1 then
				local sets = array({})
				for _, s in ipairs(ge.statSets) do sets[#sets + 1] = tostring(s.label) end
				entry.statSets = sets
				entry.statSet = src.statSet and src.statSet[ge.id] or gemUtil.defaultStatSet(ge)
			end
			local flags = ae.statSet and ae.statSet.skillFlags or {}
			local partStages = ge.parts and #ge.parts > 1 and ge.parts[src.skillPart or 1] and ge.parts[src.skillPart or 1].stages
			if flags.multiStage or partStages then
				entry.hasStages = true
				entry.stageCount = src.skillStageCount or (activeSkill.skillData and activeSkill.skillData.stagesMin) or 1
			end
			if flags.mine then
				entry.hasMines = true
				entry.mineCount = opt(src.skillMineCount)
			end
			local minionList = activeSkill.minionList or ge.minionList
			-- Animate Guardian and Animate Weapon wear an item set instead of picking a minion (Build.lua).
			if not flags.disable and ge.minionHasItemSet then
				local itemsTab = build.itemsTab
				local sets = array({})
				for _, id in ipairs(itemsTab.itemSetOrderList) do
					local set = itemsTab.itemSets[id]
					if set then sets[#sets + 1] = { id = id, title = set.title or "Default" } end
				end
				entry.minionItemSets = src.skillId == "CallMercenary" and itemUtil.mercSets() or sets
				entry.minionItemSet = opt(src.skillMinionItemSet or itemsTab.itemSetOrderList[1])
			elseif not flags.disable and minionList and minionList[1] then
				local minions = array({})
				for _, mid in ipairs(minionList) do
					local m = data.minions[mid]
					if m then minions[#minions + 1] = { id = mid, name = m.name } end
				end
				if #minions > 0 then
					entry.minions = minions
					entry.minion = opt(src.skillMinion)
				end
			end
			-- Raise Spectre and Companion take their minion from the player's
			-- library rather than a fixed list, which upstream spots by the
			-- granted effect carrying an empty one. Only those skills get the
			-- library button beside the minion dropdown (Build.lua).
			if not flags.disable and ge and ge.minionList and not ge.minionList[1] then
				local name = ge.name or ""
				if not IS_POE2 then
					entry.minionLibrary = "spectre"
				elseif name:match("^Spectre:") then
					entry.minionLibrary = "spectre"
				elseif name:match("^Companion:") then
					entry.minionLibrary = "beast"
				end
			end
			if activeSkill.minion and activeSkill.minion.activeSkillList and activeSkill.minion.activeSkillList[1] then
				local ms = array({})
				for _, msk in ipairs(activeSkill.minion.activeSkillList) do
					ms[#ms + 1] = msk.activeEffect.grantedEffect.name
				end
				entry.minionSkills = ms
				entry.minionSkill = src.skillMinionSkill or 1
			end
			-- Only the main skill's trigger is calculated, and on the main calc's own copy of the skill
			local mainSkill = build.calcsTab.mainEnv and build.calcsTab.mainEnv.player.mainSkill
			local triggerSources = mainSkill and mainSkill.socketGroup == group and mainSkill.triggerSources
			if triggerSources and triggerSources[1] then
				local sources = array({})
				for _, source in ipairs(triggerSources) do
					sources[#sources + 1] = { id = source.id, name = source.name }
				end
				entry.triggerSources = sources
				entry.triggerSource = opt(group.triggerSource)
			end
		end
		skills[#skills + 1] = entry
	end
	return skills
end

function gemUtil.slotItem(slotName)
	local slot = slotName and build.itemsTab.slots[slotName]
	return slot and build.itemsTab.items[slot.selItemId] or nil
end

-- SkillsTab's "Socketed in" list; PoE2 has no item-socketed gems and no such control.
function gemUtil.socketSlots()
	local control = not IS_POE2 and build.skillsTab.controls.groupSlot
	if not control then return null end
	local out = array({})
	for _, entry in ipairs(control.list) do
		if entry.slotName then
			local item = gemUtil.slotItem(entry.slotName)
			out[#out + 1] = { slot = entry.slotName, label = entry.label, item = opt(item and item.name) }
		end
	end
	return out
end

function gemUtil.socketLimits(item)
	local abyssal = 0
	for _, socket in ipairs(item.sockets or {}) do
		if socket.color == "A" then abyssal = abyssal + 1 end
	end
	return (item.base.socketLimit or 0) - abyssal, abyssal
end

-- SkillsTab's socketsLabel and optimiseSockets.enabled for the group's item.
function gemUtil.itemSockets(group)
	if IS_POE2 or group.source then return null end
	local item = gemUtil.slotItem(group.slot)
	if not item or not item.base then return null end
	if not item.base.socketLimit then return { text = null, socketable = false, canOptimise = false } end
	local free = gemUtil.socketLimits(item)
	local canOptimise = false
	for _, other in ipairs(build.skillsTab.socketGroupList) do
		if other.slot == group.slot then
			for _, gem in ipairs(other.gemList) do
				if (gem.grantedEffect or (gem.gemData and gem.gemData.grantedEffect)) and free > 0 then
					if not gem.matchesSocket then canOptimise = true end
					free = free - 1
				end
			end
		end
	end
	return { text = build.itemsTab:GetSocketDescriptionLine(item), socketable = true, canOptimise = canOptimise }
end

-- GemSelectControl:PopulateGemList with imbuedSelect.
function gemUtil.imbuable(gemData)
	local ge = gemData and gemData.grantedEffect
	if not ge or ge.hideFromGemList or not ge.support then return false end
	if (gemData.tagString or ""):match("Exceptional") or (ge.legacy and ge.plusVersionOf) then return false end
	return not gemData.secondaryGrantedEffect or gemData.secondaryGrantedEffect.support == true
end

-- A Squire's supports act on the skills socketed in it, as in PoB's GemSelectControl.
function gemUtil.canSupport(ge, activeSkill, imbued)
	local ok, fits = pcall(calcLib.canGrantedEffectSupportActiveSkill, ge, activeSkill, imbued)
	if ok and fits then return true end
	if not (activeSkill.minionSkillGroup and activeSkill.minion) then return false end
	for _, skill in ipairs(activeSkill.minion.activeSkillList or {}) do
		if skill.socketGroup then
			ok, fits = pcall(calcLib.canGrantedEffectSupportActiveSkill, ge, skill, imbued)
			if ok and fits then return true end
		end
	end
	return false
end

-- A meta skill holds the other skills of its group through the hidden support it adds (CalcSetup's additionalGrantedEffects).
function gemUtil.metaSupports(group)
	local out = {}
	for _, gem in ipairs(group and group.gemList or {}) do
		local gd = gem.gemData or (gem.skillId and data.skills[gem.skillId] and data.gems[data.gemForSkill[data.skills[gem.skillId]]])
		local ge = gd and gd.grantedEffect
		if ge and ge.skillTypes and ge.skillTypes[SkillType.Meta] then
			for _, extra in ipairs(gd.additionalGrantedEffects or {}) do
				if extra.support then out[#out + 1] = extra end
			end
		end
	end
	return out
end

function gemUtil.metaHolds(supports, ge)
	if ge.cannotBeSupported then return false end
	local types = ge.skillTypes or {}
	for _, s in ipairs(supports) do
		if not (s.excludeSkillTypes[1] and calcLib.doesTypeExpressionMatch(s.excludeSkillTypes, types))
			and (not s.requireSkillTypes[1] or calcLib.doesTypeExpressionMatch(s.requireSkillTypes, types, not s.ignoreMinionTypes and ge.minionSkillTypes or nil)) then
			return true
		end
	end
	return false
end

-- The 1.0 patch notes remove these, but the game tables still give them a tier or the Lineage flag.
gemUtil.removedSupports = {
	SupportAlignmentPlayer = true,
	SupportAlignmentPlayerTwo = true,
	["Brutus' Brain"] = true,
	["Catha's Brilliance"] = true,
}
-- Kalguuran supports have no tier because gemcutting does not make them.
gemUtil.untieredSupports = {
	["Concussive Runes"] = true,
	["Fist Of Kalguur"] = true,
	["Healing Runes"] = true,
	["Runeforged Blades"] = true,
	["Runic Extraction"] = true,
	["Runic Infusion"] = true,
	["Scouring Flame"] = true,
}

function gemUtil.markLegacySupports()
	for _, gemData in pairs(data.gems) do
		local ge = gemData.grantedEffect
		if ge and ge.support then
			local untiered = gemData.Tier == 0 and not ge.isLineage and not gemUtil.untieredSupports[gemData.name]
			if untiered or gemUtil.removedSupports[gemData.grantedEffectId] or gemUtil.removedSupports[gemData.name] then ge.legacy = true end
		end
	end
end
if IS_POE2 then gemUtil.markLegacySupports() end

-- The skill's main hit is its last part, and the data names no part to display.
gemUtil.mainStatSets = { RollingSlamPlayer = 3 }
gemUtil.damageStats = {
	"_minimum_.*damage",
	"damage_to_deal_per_minute",
	"^corpse_explosion_monster_life",
	"of_current_life_consumed$",
}

function gemUtil.statSetDealsDamage(statSet)
	local deals = statSet.baseFlags and statSet.baseFlags.attack or false
	local function read(stat)
		if stat == "base_deal_no_damage" then return false end
		for _, pattern in ipairs(gemUtil.damageStats) do
			if stat:find(pattern) then deals = true end
		end
		return true
	end
	for _, stat in ipairs(statSet.stats or {}) do
		if not read(type(stat) == "table" and stat[1] or stat) then return false end
	end
	for _, stat in ipairs(statSet.constantStats or {}) do
		if not read(stat[1]) then return false end
	end
	return deals
end

gemUtil.defaultStatSets = setmetatable({}, { __mode = "k" })

function gemUtil.defaultStatSet(grantedEffect)
	local known = gemUtil.defaultStatSets[grantedEffect]
	if known then return known end
	local sets, index = grantedEffect.statSets or {}, 1
	if #sets > 1 and not gemUtil.statSetDealsDamage(sets[1]) then
		index = gemUtil.mainStatSets[grantedEffect.id]
		for _, stat in ipairs(not index and sets[1].constantStats or {}) do
			local shown = stat[1] == "dps_display_statset_index" and sets[stat[2]]
			if shown and gemUtil.statSetDealsDamage(shown) then index = stat[2] end
		end
		for i = 2, index and 0 or #sets do
			if gemUtil.statSetDealsDamage(sets[i]) then index = i break end
		end
	end
	gemUtil.defaultStatSets[grantedEffect] = index or 1
	return index or 1
end

if IS_POE2 then
	local calcs = require("Modules.CalcBase")
	local resolve = calcs.resolveStatSetIndex
	calcs.resolveStatSetIndex = function(grantedEffect, selections, key)
		if selections and selections[key] then return resolve(grantedEffect, selections, key) end
		return gemUtil.defaultStatSet(grantedEffect)
	end
end

-- GemSelectControl:FilterSupport: the Skills tab's legacy and support type options.
function gemUtil.passesTypeFilter(gemData, tab, legacyOnly)
	local ge = gemData.grantedEffect
	if ge.legacy and not tab.showLegacyGems then return false end
	local show = tab.showSupportGemTypes or "ALL"
	if legacyOnly or not ge.support or show == "ALL" then return true end
	local special
	if IS_POE2 then
		special = ge.isLineage == true
	else
		special = (ge.legacy and ge.plusVersionOf) or (gemData.tagString or ""):match("Exceptional") ~= nil
	end
	if show == "NORMAL" then return not special end
	return special and true or false
end

gemUtil.tagAliases = { active = "grants_active_skill", int = "intelligence", str = "strength", dex = "dexterity", aoe = "area" }

--- PoB's gem search syntax: "name:tag:-tag", where a tag filter keeps (or with "-" drops) gems carrying that tag.
function gemUtil.parseQuery(query)
	local parts = {}
	for part in (query:lower() .. ":"):gmatch("(.-):") do parts[#parts + 1] = part end
	local filters = {}
	for i = 2, #parts do
		local tag = parts[i]:gsub("%s+", "")
		local negate = tag:sub(1, 1) == "-"
		if negate then tag = tag:sub(2) end
		if tag ~= "" then filters[#filters + 1] = { tag = gemUtil.tagAliases[tag] or tag, negate = negate } end
	end
	return parts[1]:match("^%s*(.-)%s*$"), filters
end

function gemUtil.queryMatches(gemData, term, filters)
	local tags = gemData.tags or {}
	for _, f in ipairs(filters) do
		if (tags[f.tag] == true) == f.negate then return false end
	end
	return term == ""
		or gemData.name:lower():find(term, 1, true) ~= nil
		or (gemData.tagString or ""):lower():find(term, 1, true) ~= nil
		or tags[gemUtil.tagAliases[term] or term] == true
end

-- PoB adopts an imported group as the granted one only when the levels match, and an item grants its own level.
function gemUtil.mergeGranted()
	build.buildFlag = true
	frame()
	local list, used, kept = build.skillsTab.socketGroupList, {}, {}
	local mainGroup = list[build.mainSocketGroup]
	for _, group in ipairs(list) do
		local first = group.gemList[1]
		local ge = first and first.gemData and first.gemData.grantedEffect
		local target
		if not group.source and ge and (ge.fromItem or ge.fromTree) then
			for _, t in ipairs(list) do
				if not used[t] and t.source and t.source ~= "Default Attack" and #t.gemList == 1 and t.gemList[1].skillId == first.skillId then
					target = t
					break
				end
			end
		end
		if target then
			used[target] = true
			for j = 2, #group.gemList do target.gemList[#target.gemList + 1] = group.gemList[j] end
			build.skillsTab:ProcessSocketGroup(target)
			if mainGroup == group then mainGroup = target end
		else
			kept[#kept + 1] = group
		end
	end
	if #kept < #list then
		for i = #list, 1, -1 do list[i] = nil end
		for i, group in ipairs(kept) do
			list[i] = group
			if group == mainGroup then build.mainSocketGroup = i end
		end
		build.buildFlag = true
	end
end

function gemUtil.imbuedFor(group)
	if IS_POE2 or group.source then return null end
	local tab = build.skillsTab
	local name = group.imbuedSupport
	local gem = name and tab:FindImbuedSupport(name)
	local owned = group.slot and tab.imbuedSupportBySlot[group.slot]
	return {
		name = opt(gem and gem.name or name),
		gemId = opt(gem and gem.id),
		color = opt(gem and data.skillColorMap[gem.grantedEffect.color]),
		editable = group.slot ~= nil and (not owned or name ~= nil),
	}
end

-- One imbued support per item: the slot's flagged groups share it, so a reload rebuilds the same table.
function gemUtil.setImbued(group, name)
	for _, other in ipairs(build.skillsTab.socketGroupList) do
		if other == group or (other.slot == group.slot and other.imbuedSupport and not other.source) then
			other.imbuedSupport = name
		end
	end
	build.skillsTab:RebuildImbuedSupportBySlot()
end

-- SkillsTab's groupSlot dropdown: the imbued support moves with the group unless the new item has one.
function gemUtil.setGroupSlot(group, slotName)
	if slotName == null or slotName == "" then slotName = nil end
	if slotName then slotName = itemUtil.resolveSlotName(slotName) end
	if slotName == group.slot then return end
	if group.source then error("this group is granted by an item; its slot follows the item", 0) end
	local slots = gemUtil.socketSlots()
	if slotName and slots ~= null then
		local listed = false
		for _, entry in ipairs(slots) do
			if entry.slot == slotName then listed = true end
		end
		if not listed then error(slotName .. " cannot hold socketed gems", 0) end
	end
	local tab = build.skillsTab
	if group.imbuedSupport and (not slotName or tab.imbuedSupportBySlot[slotName]) then
		group.imbuedSupport = nil
	end
	group.slot = slotName
	if not IS_POE2 then tab:RebuildImbuedSupportBySlot() end
end

M.get_skills = function()
	ensureBuild()
	-- SkillsTab's slot.count.shown; local here because the main chunk is at LuaJIT's 200-local limit.
	local function gemCountable(group, gi, gem)
		if IS_POE2 and gi == 1 and (group.source or group.sourceItem or group.sourceNode) then return false end
		local list = gem.gemData and gem.gemData.grantedEffectList or { gem.grantedEffect }
		for n, ge in ipairs(list) do
			local hidden = IS_POE2 and ge.hideFromSideBar or (not IS_POE2 and ge.unsupported)
			if not ge.support and not hidden and (not ge.hasGlobalEffect or gem["enableGlobal" .. n]) then
				return true
			end
		end
		return false
	end
	-- SkillsTab's enableGlobal1/2 checkboxes, shown only for PoE1 Vaal gems.
	local function gemGlobalEffects(gem)
		local gd = gem.gemData
		if IS_POE2 or not (gd and gd.vaalGem) then return null end
		local list = array({})
		for n = 1, 2 do
			local ge = gd.grantedEffectList[n]
			if ge and not ge.support then
				list[#list + 1] = { index = n, name = ge.name, enabled = gem["enableGlobal" .. n] == true }
			end
		end
		return #list > 0 and list or null
	end
	local groups = array({})
	local pickups = M._path.pickups()
	for i, group in ipairs(build.skillsTab.socketGroupList) do
		local gems = array({})
		for gi, gem in ipairs(group.gemList) do
			local gd = gem.gemData
			gems[#gems + 1] = {
				index = gi,
				pickup = opt(pickups[gem]),
				nameSpec = opt(gem.nameSpec),
				name = gd and gd.name or opt(gem.nameSpec ~= "" and gem.nameSpec or (gem.grantedEffect and gem.grantedEffect.name)),
				gemId = opt(gem.gemId),
				skillId = opt(gem.skillId),
				level = opt(gem.level),
				levelCap = gi == 1 and gemUtil.levelCap(gem) or null,
				maxLevel = gd and gd.naturalMaxLevel or 20,
				quality = opt(gem.quality),
				enabled = gem.enabled ~= false,
				support = (gd and gd.grantedEffect and gd.grantedEffect.support) and true or false,
				color = opt(gem.color),
				socketColour = opt(gd and gd.grantedEffect and ({ "R", "G", "B", "W" })[gd.grantedEffect.color]),
				count = opt(gem.count),
				countable = gemCountable(group, gi, gem),
				globalEffects = gemGlobalEffects(gem),
				corrupted = gem.corrupted == true,
				corruptLevel = tonumber(gem.corruptLevel) or 0,
				corruptible = gemUtil.corruptible(gem),
				errMsg = opt(gem.errMsg),
				-- Set for skills the game grants (default weapon attacks, Raise
				-- Shield, unique-granted skills): not a socket the player filled.
				granted = opt(gemUtil.grantedGemNote(gd)),
			}
		end
		groups[#groups + 1] = {
			index = i,
			label = opt(group.label),
			displayLabel = opt(group.displayLabel),
			enabled = group.enabled ~= false,
			includeInFullDPS = group.includeInFullDPS == true,
			slot = opt(group.slot),
			slotEnabled = group.slotEnabled ~= false,
			itemSockets = gemUtil.itemSockets(group),
			imbued = gemUtil.imbuedFor(group),
			source = opt(group.source),
			groupCount = group.source and math.max(tonumber(group.groupCount) or 1, 1) or null,
			-- Set on groups a weapon, shield or other item grants: the skill
			-- comes with the item and is not a socket the player filled.
			grantedBy = gemUtil.grantedBy(group),
			mercenary = group.mercenary == true,
			weaponSets = gemUtil.weaponSets(group),
			attackForms = gemUtil.attackForms(group),
			mainActiveSkill = opt(group.mainActiveSkill),
			gems = gems,
			skills = groupSkills(group),
			isMainSkill = (build.mainSocketGroup == i),
		}
	end
	-- An item's granted copy of a skill the player also has socketed (the
	-- game lists Raise Shield and Mace Strike as skills so supports can go on
	-- them, and PoB adds a support-less copy for the item): point each at the
	-- other so a reader sees one skill, not two.
	local function firstSkillName(group)
		for _, gem in ipairs(group.gemList) do
			local gd = gem.gemData
			if gd and gd.grantedEffect and not gd.grantedEffect.support then return gd.name end
		end
		return nil
	end
	for i, group in ipairs(build.skillsTab.socketGroupList) do
		if group.source and group.sourceItem then
			local name = firstSkillName(group)
			for j, other in ipairs(build.skillsTab.socketGroupList) do
				if j ~= i and not other.source and name and firstSkillName(other) == name then
					groups[i].duplicateOf = j
					groups[j].grantedCopy = i
					break
				end
			end
		end
	end
	local sets = M.list_skill_sets()
	return {
		socketGroups = groups,
		mainSocketGroup = opt(build.mainSocketGroup),
		skillSets = sets.skillSets,
		activeSkillSet = sets.activeSkillSet,
		socketSlots = gemUtil.socketSlots(),
		weaponSetMains = calcsSelection.setMains(),
	}
end

M.list_skill_sets = function()
	ensureBuild()
	local sets = array({})
	for _, id in ipairs(build.skillsTab.skillSetOrderList) do
		local set = build.skillsTab.skillSets[id]
		if set then
			sets[#sets + 1] = { id = id, title = set.title or "Default", active = (id == build.skillsTab.activeSkillSetId) }
		end
	end
	return { skillSets = sets, activeSkillSet = opt(build.skillsTab.activeSkillSetId) }
end

-- Selectors for the chosen skill of a group (part, stat set, stages, minion…).
M.set_main_skill_options = function(p)
	ensureBuild()
	p = p or {}
	local group = requireGroup(p.groupIndex or build.mainSocketGroup)
	if p.mainActiveSkill ~= nil then calcsSelection.setMainActiveSkill(group, tonumber(p.mainActiveSkill)) end
	if p.triggerSource ~= nil then
		group.triggerSource = type(p.triggerSource) == "string" and p.triggerSource ~= "" and p.triggerSource or nil
	end
	local activeSkill = group.displaySkillList and group.displaySkillList[group.mainActiveSkill or 1]
	local ae = activeSkill and activeSkill.activeEffect
	local src = ae and ae.srcInstance
	local function choice(value, list, what)
		local n, count = tonumber(value), math.max(type(list) == "table" and #list or 0, 1)
		if not n or n % 1 ~= 0 or n < 1 or n > count then
			error(string.format("%s must be a whole number from 1 to %d for %s", what, count, gemUtil.skillDisplayName(activeSkill) or "this skill"), 0)
		end
		return n
	end
	if src then
		if p.part ~= nil then src.skillPart = choice(p.part, ae.grantedEffect and ae.grantedEffect.parts, "part") end
		if p.statSet ~= nil and ae.grantedEffect then
			src.statSet = src.statSet or {}
			src.statSet[ae.grantedEffect.id] = choice(p.statSet, ae.grantedEffect.statSets, "stat set")
		end
		if p.stageCount ~= nil then src.skillStageCount = tonumber(p.stageCount) end
		if p.mineCount ~= nil then src.skillMineCount = tonumber(p.mineCount) end
		if p.minionId ~= nil then
			src.skillMinion = p.minionId
			src.skillMinionCalcs = p.minionId
		end
		if p.minionSkill ~= nil then src.skillMinionSkill = tonumber(p.minionSkill) end
		if p.minionItemSet ~= nil then
			local id = tonumber(p.minionItemSet)
			if not build.itemsTab.itemSets[id] then error("no item set " .. tostring(p.minionItemSet)) end
			if src.skillId == "CallMercenary" then itemUtil.mercWear(id) end
			src.skillMinionItemSet = id
		end
	end
	build.modFlag = true
	refresh()
	gemUtil.dropUnusableSets(group)
	return M.get_skills()
end

M.move_socket_group = function(p)
	ensureBuild()
	local list = build.skillsTab.socketGroupList
	local from = tonumber(p and p.from)
	local to = tonumber(p and p.to)
	if not from or not to or not list[from] or to < 1 or to > #list then error("bad from/to", 0) end
	local group = table.remove(list, from)
	table.insert(list, to, group)
	local m = build.mainSocketGroup or 1
	if m == from then
		build.mainSocketGroup = to
	elseif from < m and to >= m then
		build.mainSocketGroup = m - 1
	elseif from > m and to <= m then
		build.mainSocketGroup = m + 1
	end
	local calcsInput = build.calcsTab and build.calcsTab.input
	if calcsInput then
		local c = calcsInput.skill_number or 1
		if c == from then
			calcsInput.skill_number = to
		elseif from < c and to >= c then
			calcsInput.skill_number = c - 1
		elseif from > c and to <= c then
			calcsInput.skill_number = c + 1
		end
	end
	build.skillsTab:AddUndoState()
	refresh()
	return M.get_skills()
end

M.move_gem = function(p)
	ensureBuild()
	local group = requireGroup(p and p.groupIndex)
	local from = tonumber(p and p.from)
	local to = tonumber(p and p.to)
	if not from or not to or not group.gemList[from] or to < 1 or to > #group.gemList then error("bad from/to", 0) end
	local gem = table.remove(group.gemList, from)
	table.insert(group.gemList, to, gem)
	build.skillsTab:ProcessSocketGroup(group)
	build.skillsTab:AddUndoState()
	refresh()
	gemUtil.dropUnusableSets(group)
	return M.get_skills()
end

-- params: { order = [{ group, gem }] }; the whole pickup order of the open skill set, empty to clear it
M.set_gem_order = function(p)
	ensureBuild()
	if type(p) ~= "table" or type(p.order) ~= "table" then error("params.order is required", 0) end
	local list, seen = {}, {}
	for i, entry in ipairs(p.order) do
		local group = requireGroup(entry.group)
		local gem = group.gemList[tonumber(entry.gem)]
		if not gem or gemUtil.isGenerated(group, tonumber(entry.gem)) then error("order[" .. i .. "] is not a gem you socketed", 0) end
		if seen[gem] then error("order[" .. i .. "] is listed twice", 0) end
		seen[gem] = true
		list[i] = gem
	end
	for _, group in ipairs(build.skillsTab.socketGroupList) do
		for _, gem in ipairs(group.gemList) do gem.reduxPickup = nil end
	end
	for i, gem in ipairs(list) do gem.reduxPickup = i end
	build.skillsTab:AddUndoState()
	M._path.keep()
	frame()
	return M.get_skills()
end

gemUtil.gemDpsCache = nil

-- PoB sockets any support anywhere; the calculation then ignores one that fits none of the group's skills.
function gemUtil.unsupported(group, gem)
	local ge = gem.gemData and gem.gemData.grantedEffect
	if not (ge and ge.support) then return nil end
	local names = {}
	for _, activeSkill in ipairs(group.displaySkillList or {}) do
		if gemUtil.canSupport(ge, activeSkill) then return nil end
		local active = activeSkill.activeEffect and activeSkill.activeEffect.grantedEffect
		names[#names + 1] = active and active.name or "?"
	end
	if #names == 0 then return nil end
	local rule = type(ge.description) == "string" and ge.description:match("Cannot support[^%.]*%.")
	return string.format("%s cannot support %s.%s", gem.gemData.name or ge.name or "This support", table.concat(names, ", "), rule and (" " .. rule) or "")
end

-- What a tool call may not do that PoB's own Skills tab leaves to the player; nil when the gem is fine.
function gemUtil.strictProblem(group, gem, p, swapped)
	local gd = gem.gemData
	if not gd then return string.format("No gem matches %s. list_gems gives the ids.", tostring(p.gemId or p.skillId or p.nameSpec or gem.nameSpec)) end
	if (gd.mercenary == true) ~= (group.mercenary == true) then
		return group.mercenary and "This is a Mercenary skill group; add_mercenary_gem adds the supports its skill can take."
			or (gd.name or "This gem") .. " is a Mercenary gem; add_mercenary_gem gives it to the Mercenary."
	end
	local maxLevel = (gd.naturalMaxLevel or 20) + (gem.corrupted and 1 or 0)
	if p.level ~= nil and (tonumber(p.level) or 1) > maxLevel then
		return string.format("%s goes to level %d at most, not %s.", gd.name or "This gem", maxLevel, tostring(p.level))
	end
	local maxQuality = (not IS_POE2 and gem.corrupted) and 23 or 20
	local quality = tonumber(gem.quality) or 0
	if p.quality ~= nil and (quality < 0 or quality > maxQuality) then
		return string.format("Quality must be 0 to %d, not %s.", maxQuality, tostring(p.quality))
	end
	local charLevel = build.characterLevel or 1
	local reqLevel, tierReq, lvlReq = gemUtil.effectiveGemReqLevel(gem)
	if reqLevel > charLevel then
		local detail
		if gemUtil.isLineageSupport(gd) then
			detail = "lineage support, endgame drop"
		elseif tierReq >= lvlReq and gd.Tier and gd.Tier > 0 then
			detail = string.format("tier %d", gd.Tier)
		else
			detail = string.format("gem level %d", gem.level or 1)
		end
		return string.format(
			"%s requires character level %d (%s), but the build is level %d. Use list_gems or list_valid_supports for gems obtainable at level %d, or call set_level first.",
			gd.name or "This gem", reqLevel, detail, charLevel, charLevel
		)
	end
	local why = swapped and gemUtil.unsupported(group, gem)
	return why and (why .. " list_valid_supports lists the supports this group can use.") or nil
end

-- Gems worth scoring for a group: supports valid for one of its active
-- skills, plus actives with a global effect.
function gemUtil.gemDpsCandidates(group)
	local displaySkills = group.displaySkillList or {}
	local ids = {}
	for gemId, gemData in pairs(data.gems) do
		local ge = gemData.grantedEffect
		if ge and not ge.hidden then
			local score = false
			if ge.support then
				for _, activeSkill in ipairs(displaySkills) do
					if gemUtil.canSupport(ge, activeSkill) then score = true break end
				end
			elseif ge.hasGlobalEffect then
				score = true
			end
			if score then ids[#ids + 1] = gemId end
		end
	end
	table.sort(ids)
	return ids
end

function gemUtil.dpsOf(output, dpsField)
	return (dpsField == "FullDPS" and output[dpsField] ~= nil and output[dpsField])
		or (output.Minion and output.Minion.CombinedDPS)
		or (output[dpsField] ~= nil and output[dpsField])
		or 0
end

-- Score gems for a group the way GemSelectControl does: a hypothetical gem
-- instance is appended, the misc calculator runs, the instance is removed.
function gemUtil.scoreGems(group, gemIds, dpsField)
	local useFullDPS = dpsField == "FullDPS"
	local fastCalcOptions = { nodeAlloc = true, requirementsItems = true, requirementsGems = true, skipEHP = dpsField ~= "TotalEHP", fullDPSOnly = useFullDPS }
	local calcFunc, calcBase = build.calcsTab:GetMiscCalculator(build)
	local function fieldOf(output)
		return gemUtil.dpsOf(output, dpsField)
	end
	local dps = {}
	local gemList = group.gemList
	local slotIndex = #gemList + 1
	for _, gemId in ipairs(gemIds) do
		local gemData = data.gems[gemId]
		if gemData then
			gemList[slotIndex] = {
				level = 1,
				quality = build.skillsTab.defaultGemQuality or 0,
				count = 1,
				enabled = true,
				enableGlobal1 = true,
				enableGlobal2 = true,
				gemId = gemData.id,
				nameSpec = gemData.name,
				skillId = gemData.grantedEffectId,
			}
			gemList[slotIndex].level = build.skillsTab:ProcessGemLevel(gemData)
			gemList[slotIndex].gemData = gemData
			local ok, output
			if useFullDPS then
				ok, output = pcall(calcFunc, nil, useFullDPS, fastCalcOptions)
			else
				ok, output = pcall(withoutFullDPS, calcFunc, nil, useFullDPS, fastCalcOptions)
			end
			gemList[slotIndex] = nil
			if ok and output then
				dps[gemId] = fieldOf(output)
			end
		end
	end
	return dps, fieldOf(calcBase)
end

function gemUtil.gemDpsKey(groupIndex, dpsField)
	return string.format("%d:%d:%s", M._revision.now(), groupIndex, dpsField)
end

-- Cached per (revision, group, field): ~0.7s cold single-threaded, free
-- afterwards; the pool path (gem_dps_candidates / score_gems /
-- gem_dps_apply) fills the same cache from worker engines.
function gemUtil.gemDpsFor(group, groupIndex, field)
	local dpsField = field or build.skillsTab.sortGemsByDPSField or "FullDPS"
	local key = gemUtil.gemDpsKey(groupIndex, dpsField)
	if gemUtil.gemDpsCache and gemUtil.gemDpsCache.key == key then
		return gemUtil.gemDpsCache
	end
	local dps, base = gemUtil.scoreGems(group, gemUtil.gemDpsCandidates(group), dpsField)
	gemUtil.gemDpsCache = { key = key, base = base, dps = dps }
	return gemUtil.gemDpsCache
end

M.gem_dps_candidates = function(p)
	ensureBuild()
	local groupIndex = tonumber(p and p.groupIndex)
	local group = groupIndex and build.skillsTab.socketGroupList[groupIndex]
	if not group then error("unknown socket group", 0) end
	local dpsField = build.skillsTab.sortGemsByDPSField or "FullDPS"
	local key = gemUtil.gemDpsKey(groupIndex, dpsField)
	if gemUtil.gemDpsCache and gemUtil.gemDpsCache.key == key then
		return { cached = true, key = key, gemIds = array({}), dpsField = dpsField }
	end
	return { cached = false, key = key, gemIds = strArray(gemUtil.gemDpsCandidates(group)), dpsField = dpsField }
end

-- Worker side.
M.score_gems = function(p)
	ensureBuild()
	local groupIndex = tonumber(p and p.groupIndex)
	local group = groupIndex and build.skillsTab.socketGroupList[groupIndex]
	if not group then error("unknown socket group", 0) end
	local dps, base = gemUtil.scoreGems(group, p.gemIds or {}, p.dpsField or "FullDPS")
	return { dps = dps, base = base }
end

M.gem_dps_apply = function(p)
	ensureBuild()
	if not p or not p.key then error("params.key is required", 0) end
	local dps = {}
	for gemId, v in pairs(p.dps or {}) do
		if type(v) == "number" then dps[gemId] = v end
	end
	gemUtil.gemDpsCache = { key = p.key, base = num(p.base) or 0, dps = dps }
	return { ok = true, count = (function() local n = 0 for _ in pairs(dps) do n = n + 1 end return n end)() }
end

-- Gem picker: name/tag search plus per-group support validity, PoB's colours,
-- optional DPS-impact scoring and ordering.
M.gem_search = function(p)
	ensureBuild()
	p = p or {}
	local limit = tonumber(p.limit) or 100
	local term, filters = gemUtil.parseQuery(p.query or "")
	local groupIndex = tonumber(p.groupIndex)
	local group = groupIndex and build.skillsTab.socketGroupList[groupIndex]
	local activeSkill = group and group.displaySkillList and group.displaySkillList[group.mainActiveSkill or 1]
	local gemColor = { [1] = colorCodes.STRENGTH, [2] = colorCodes.DEXTERITY, [3] = colorCodes.INTELLIGENCE }
	local dpsCache = (p.sortByDps and group) and gemUtil.gemDpsFor(group, groupIndex) or nil
	local mercSupports = group and group.mercenary and (activeSkill and activeSkill.activeEffect.grantedEffect.mercenarySupports or {})
	local granted = group and group.source ~= nil
	local metaSupports = gemUtil.metaSupports(group)
	local holdsSkills = #metaSupports > 0
	local out = array({})
	local needed = {}
	local total = 0
	for gemId, gemData in pairs(data.gems) do
		local ge = gemData.grantedEffect
		local offered
		if mercSupports then
			offered = ge and gemData.mercenary and (not ge.support or isValueInArray(mercSupports, gemData.grantedEffectId) ~= nil)
		else
			offered = ge and not ge.hidden and (ge.support or not (ge.fromItem or ge.fromTree or (granted and not holdsSkills)))
				and gemUtil.passesTypeFilter(gemData, build.skillsTab, p.imbued and not IS_POE2)
		end
		if offered then
			local match = gemUtil.queryMatches(gemData, term, filters)
			local support = ge.support == true
			local valid = true
			if match and support and activeSkill then
				valid = gemUtil.canSupport(ge, activeSkill, p.imbued == true)
			elseif match and not support and holdsSkills then
				valid = gemUtil.metaHolds(metaSupports, ge)
			end
			if match and (p.onlySupports == nil or support == p.onlySupports) and (not p.imbued or gemUtil.imbuable(gemData))
				and (valid or not p.validOnly) then
				total = total + 1
				local row = {
					gemId = gemId,
					name = gemData.name or gemId,
					support = support,
					valid = valid,
					color = gemColor[ge.color] or "^7",
					tags = opt(gemData.tagString),
					family = opt(gemData.gemFamily),
					gemType = opt(gemData.gemType),
					maxLevel = gemData.naturalMaxLevel or 20,
					tier = opt(gemData.Tier),
					uncut = opt(gemUtil.uncutGem(gemData)),
					lineage = gemUtil.isLineageSupport(gemData),
					legacy = ge.legacy and true or false,
				}
				if p.sortByUncut and row.uncut ~= null then needed[row] = gemUtil.gemReqLevel(gemData.Tier, gemData) end
				if dpsCache and dpsCache.dps[gemId] then
					row.dps = dpsCache.dps[gemId]
					row.dpsDiff = dpsCache.dps[gemId] - dpsCache.base
				end
				out[#out + 1] = row
			end
		end
	end
	local function rank(row)
		if not activeSkill then return row.support and 2 or 1 end
		if row.support or holdsSkills then return row.valid and 1 or 3 end
		return 2
	end
	table.sort(out, function(a, b)
		local ra, rb = rank(a), rank(b)
		if ra ~= rb then return ra < rb end
		if dpsCache then
			local da, db = a.dpsDiff, b.dpsDiff
			if (da ~= nil) ~= (db ~= nil) then return da ~= nil end
			if da and db and da ~= db then return da > db end
		end
		local na, nb = needed[a] or math.huge, needed[b] or math.huge
		if na ~= nb then return na < nb end
		return a.name < b.name
	end)
	while #out > limit do table.remove(out) end
	return { gems = out, total = total, truncated = (total > #out), baseDps = dpsCache and dpsCache.base or null }
end

-- Per-build gem defaults; SkillsTab persists them in the build file.
M.get_skills_options = function()
	ensureBuild()
	local tab = build.skillsTab
	return {
		defaultGemLevel = tab.defaultGemLevel or "normalMaximum",
		defaultGemQuality = tab.defaultGemQuality or 0,
		sortGemsByDPS = tab.sortGemsByDPS ~= false,
		sortGemsByDPSField = tab.sortGemsByDPSField or "FullDPS",
		showSupportGemTypes = tab.showSupportGemTypes or "ALL",
		showLegacyGems = tab.showLegacyGems == true,
		sortFields = array({ "FullDPS", "CombinedDPS", "TotalDPS", "AverageDamage", "TotalDot", "BleedDPS", "IgniteDPS", "TotalPoisonDPS", "TotalEHP" }),
		supportTypes = array(IS_POE2 and { "ALL", "LINEAGE", "NORMAL" } or { "ALL", "NORMAL", "EXCEPTIONAL" }),
	}
end

M.set_skills_options = function(p)
	ensureBuild()
	p = p or {}
	if p.defaultGemLevel ~= nil then
		build.skillsTab.defaultGemLevel = p.defaultGemLevel
		pcall(function() build.skillsTab.controls.defaultLevel:SelByValue(p.defaultGemLevel, "gemLevel") end)
	end
	if p.defaultGemQuality ~= nil then
		build.skillsTab.defaultGemQuality = math.max(math.min(tonumber(p.defaultGemQuality) or 0, 23), 0)
		pcall(function() build.skillsTab.controls.defaultQuality:SetText(tostring(build.skillsTab.defaultGemQuality)) end)
	end
	if p.sortGemsByDPSField ~= nil then build.skillsTab.sortGemsByDPSField = p.sortGemsByDPSField end
	if p.sortGemsByDPS ~= nil then build.skillsTab.sortGemsByDPS = p.sortGemsByDPS == true end
	if p.showSupportGemTypes ~= nil then build.skillsTab.showSupportGemTypes = tostring(p.showSupportGemTypes) end
	if p.showLegacyGems ~= nil then build.skillsTab.showLegacyGems = p.showLegacyGems == true end
	build.modFlag = true
	return M.get_skills_options()
end

M.copy_socket_group = function(p)
	ensureBuild()
	local group = requireGroup(p and p.index)
	build.skillsTab:CopySocketGroup(group)
	local text = __clipboard
	__clipboard = nil
	return { text = text or "" }
end

M.paste_socket_group = function(p)
	ensureBuild()
	if not p or type(p.text) ~= "string" or p.text == "" then error("params.text is required", 0) end
	local before = #build.skillsTab.socketGroupList
	build.skillsTab:PasteSocketGroup(p.text)
	if #build.skillsTab.socketGroupList == before then
		error("no valid socket group found in the pasted text", 0)
	end
	local group = build.skillsTab.socketGroupList[before + 1]
	refresh()
	gemUtil.dropUnusableSets(group)
	return M.get_skills()
end

gemUtil.gemTooltipModule = nil

-- A gem instance for tooltips: the socketed one, or a temporary instance of
-- any gem id at the build's default level, for a gem not in the build.
function gemUtil.gemInstanceFor(p)
	p = p or {}
	if p.gemId then
		local gemData = data.gems[p.gemId]
		if not gemData then
			-- A display name works too; the id is what list_gems returns, the
			-- name is what the user said.
			local want = tostring(p.gemId):lower()
			for _, gd in pairs(data.gems) do
				if gd.name and gd.name:lower() == want and gd.grantedEffect and not gd.grantedEffect.hidden then gemData = gd break end
			end
		end
		if not gemData then error("unknown gem " .. tostring(p.gemId) .. "; see list_gems", 0) end
		return {
			level = build.skillsTab:ProcessGemLevel(gemData),
			quality = build.skillsTab.defaultGemQuality or 0,
			count = 1,
			enabled = true,
			enableGlobal1 = true,
			enableGlobal2 = true,
			gemId = gemData.id,
			gemData = gemData,
			nameSpec = gemData.name,
			skillId = gemData.grantedEffectId,
		}
	end
	if p.groupIndex == nil and p.skill == nil then error("group_index, skill or gem_id is required", 0) end
	local group = requireGroup(p.groupIndex, p.skill)
	local gemIndex = tonumber(p.gemIndex)
	if not gemIndex then
		for i, g in ipairs(group.gemList) do
			if g.gemData and not (g.gemData.grantedEffect and g.gemData.grantedEffect.support) then gemIndex = i break end
		end
	end
	local gem = group.gemList[gemIndex or -1]
	if not gem then error("unknown gem index", 0) end
	if not gem.gemData then error("gem is not resolved to any gem data", 0) end
	return gem
end

-- PoB's own gem tooltip (GemTooltip.lua), returned as sized, colour-coded lines.
-- PoB's gem enable-checkbox tooltip (SkillsTab): the sidebar stats that switching this gem would change.
function gemUtil.addCompare(tt, header, change)
	local calcFunc, calcBase = build.calcsTab:GetMiscCalculator(build)
	if not calcFunc then return end
	local undo = change()
	local ok, output = pcall(calcFunc)
	undo()
	if not ok or not output then return end
	local at = #tt.lines
	tt:AddSeparator(10)
	if build:AddStatComparesToTooltip(tt, calcBase, output, header) == 0 then
		while #tt.lines > at do table.remove(tt.lines) end
	end
end

function gemUtil.addToggleCompare(tt, gem)
	local enabled = gem.enabled
	gemUtil.addCompare(tt, enabled == false and "^7Enabling this gem will give you:" or "^7Disabling this gem will give you:", function()
		gem.enabled = enabled == false
		return function() gem.enabled = enabled end
	end)
end

function gemUtil.addCandidateCompare(tt, group, gem)
	gemUtil.addCompare(tt, "^7Selecting this gem will give you:", function()
		local slot = #group.gemList + 1
		group.gemList[slot] = copyTable(gem, true)
		return function() group.gemList[slot] = nil end
	end)
end

M.gem_tooltip = function(p)
	ensureBuild()
	local gem = gemUtil.gemInstanceFor(p)
	gemUtil.gemTooltipModule = gemUtil.gemTooltipModule or LoadModule("Classes/GemTooltip")
	local tt = new("Tooltip"):Tooltip()
	local ok, err = pcall(gemUtil.gemTooltipModule.AddGemTooltip, tt, build, gem)
	if not ok then error("tooltip failed: " .. tostring(err), 0) end
	if p.compare and not p.gemId then
		gemUtil.addToggleCompare(tt, gem)
	elseif p.compare and p.groupIndex then
		gemUtil.addCandidateCompare(tt, requireGroup(p.groupIndex), gem)
	end
	local out = tooltipPayload(tt)
	-- A minion build puts the "Minion:" caption in the compare header line itself.
	local NL = string.char(10)
	local lines = array({})
	local uncut = gemUtil.uncutGem(gem.gemData)
	for _, l in ipairs(out.lines) do
		if uncut and tostring(l.text):find("Tier: ", 1, true) then
			local function add(label, value)
				lines[#lines + 1] = { size = l.size, text = colorCodes.GEMINFO .. "   " .. label .. ": ^7" .. value, center = l.center, sep = l.sep, font = l.font }
			end
			add("Cut from", uncut)
			if gem.gemData.grantedEffect.support then
				add("Drops from", "Level " .. gemUtil.gemReqLevel(gem.gemData.Tier, gem.gemData))
			else
				local req = gemUtil.gemRequirements(gem.gemData, gem.gemData.Tier)
				local parts = req.level > 1 and { "Level " .. req.level } or {}
				for _, attr in ipairs({ "Str", "Dex", "Int" }) do
					local value = req[attr:lower()]
					if value > 0 then parts[#parts + 1] = value .. " " .. attr end
				end
				if #parts > 0 then add("Minimum to use", table.concat(parts, ", ")) end
			end
		elseif tostring(l.text):find(NL, 1, true) then
			for piece in tostring(l.text):gmatch("[^" .. NL .. "]+") do
				lines[#lines + 1] = { size = l.size, text = piece, center = l.center, sep = l.sep, font = l.font }
			end
		else
			lines[#lines + 1] = l
		end
	end
	out.lines = lines
	return out
end

-- What the main skill deals as the build is set up now, and whether that is per hit rather than per second.
function gemUtil.mainSkillDamage(calcFunc)
	-- PoB's cache key leaves out the choice, so each one needs an empty cache.
	GlobalCache.cachedData.CALCULATOR = {}
	-- No fast options: they keep the main skill's weapon set, which this group may not use.
	local output = withoutFullDPS(calcFunc, nil, false, nil, true)
	local skill = itemUtil.calculatedSkill(output)
	local shown = output.Minion and skill and skill.minion and skill.minion.mainSkill or skill
	return num(gemUtil.dpsOf(output, "CombinedDPS")) or 0, shown and shown.skillData and shown.skillData.showAverage and true or false
end

-- The group and skill that deal the most among `indices`, or nil when none deals damage.
function gemUtil.strongestSkill(indices)
	local calcFunc = build.calcsTab:GetMiscCalculator(build)
	local list = build.skillsTab.socketGroupList
	local mainGroup, cache = build.mainSocketGroup, GlobalCache.cachedData.CALCULATOR
	local best
	for _, index in ipairs(indices) do
		local group = list[index]
		local picked = group.mainActiveSkill
		build.mainSocketGroup = index
		for active = 1, #(group.displaySkillList or {}) do
			group.mainActiveSkill = active
			local ok, damage, perHit = pcall(gemUtil.mainSkillDamage, calcFunc)
			-- Damage per hit does not compare with DPS, so it only wins when no skill has DPS.
			if ok and damage > 0 and (not best or (best.perHit and not perHit) or (best.perHit == perHit and damage > best.damage)) then
				best = { group = index, active = active, damage = damage, perHit = perHit }
			end
		end
		group.mainActiveSkill = picked
	end
	build.mainSocketGroup, GlobalCache.cachedData.CALCULATOR = mainGroup, cache
	return best
end

-- What a group's skill deals on each of its stat sets and parts; the build keeps its own choices.
M.skill_choice_damage = function(p)
	ensureBuild()
	local groupIndex = tonumber(p and p.groupIndex)
	local group = requireGroup(groupIndex)
	local activeSkill = group.displaySkillList and group.displaySkillList[group.mainActiveSkill or 1]
	local ae = activeSkill and activeSkill.activeEffect
	local ge, src = ae and ae.grantedEffect, ae and ae.srcInstance
	local result = { statSets = array({}), parts = array({}), rev = M._revision.now() }
	local statSets, parts = src and ge.statSets or {}, src and ge.parts or {}
	if #statSets < 2 and #parts < 2 then return result end
	local calcFunc = build.calcsTab:GetMiscCalculator(build)
	local mainGroup, cache, pickedSet, pickedPart = build.mainSocketGroup, GlobalCache.cachedData.CALCULATOR, src.statSet, src.skillPart
	local function measure(index)
		local damage, perHit = gemUtil.mainSkillDamage(calcFunc)
		return { index = index, damage = damage, perHit = perHit }
	end
	build.mainSocketGroup = groupIndex
	local ok, err = pcall(function()
		for index = 1, #statSets > 1 and #statSets or 0 do
			src.statSet = setmetatable({ [ge.id] = index }, { __index = pickedSet })
			result.statSets[index] = measure(index)
		end
		src.statSet = pickedSet
		for index = 1, #parts > 1 and #parts or 0 do
			src.skillPart = index
			result.parts[index] = measure(index)
		end
	end)
	build.mainSocketGroup, GlobalCache.cachedData.CALCULATOR, src.statSet, src.skillPart = mainGroup, cache, pickedSet, pickedPart
	if not ok then error(err, 0) end
	return result
end

-- Each socketed gem's worth in the picker's sort stat: the change from switching it, signed so a gem that helps is positive.
M.gem_toggle_dps = function(p)
	ensureBuild()
	local group = requireGroup(p and p.groupIndex)
	local dpsField = build.skillsTab.sortGemsByDPSField or "FullDPS"
	local useFullDPS = dpsField == "FullDPS"
	local fastCalcOptions = { nodeAlloc = true, requirementsItems = true, requirementsGems = true, skipEHP = dpsField ~= "TotalEHP", fullDPSOnly = useFullDPS }
	local calcFunc, calcBase = build.calcsTab:GetMiscCalculator(build)
	local base = gemUtil.dpsOf(calcBase, dpsField)
	local gems = array({})
	for i, gem in ipairs(group.gemList) do
		if gem.gemData then
			local enabled = gem.enabled
			gem.enabled = enabled == false
			local ok, output
			if useFullDPS then
				ok, output = pcall(calcFunc, nil, useFullDPS, fastCalcOptions)
			else
				ok, output = pcall(withoutFullDPS, calcFunc, nil, useFullDPS, fastCalcOptions)
			end
			gem.enabled = enabled
			if ok and output then
				local diff = gemUtil.dpsOf(output, dpsField) - base
				gems[#gems + 1] = { index = i, worth = enabled == false and diff or -diff }
			end
		end
	end
	return { field = dpsField, base = base, gems = gems, rev = M._revision.now() }
end

-- Every gem name with what kind of thing it is, for highlighting names in
-- prose. `spirit` covers the gems that are switched on once and reserve:
-- persistent buffs and meta gems.
M.gem_names = function()
	local out = array({})
	for gemId, gemData in pairs(data.gems) do
		local ge = gemData.grantedEffect
		if ge and not ge.hidden and gemData.name and gemData.name ~= "" then
			local kind = "skill"
			if ge.support then
				kind = "support"
			else
				local press = gemUtil.gemPressClass(gemData)
				if IS_POE2 and (press == "persistent" or press == "meta") then kind = "spirit" end
			end
			out[#out + 1] = { name = gemData.name, gemId = gemId, kind = kind }
		end
	end
	table.sort(out, function(a, b) return a.name < b.name end)
	return { gems = out }
end

-- What a skill does, in PoB's own words: the gem tooltip as plain text. Takes a
-- socketed gem (group and gem index) or any gem id, which is rendered at the
-- build's default gem level so a candidate can be read before it is added.
M.skill_info = function(p)
	ensureBuild()
	local gem = gemUtil.gemInstanceFor(p)
	gemUtil.gemTooltipModule = gemUtil.gemTooltipModule or LoadModule("Classes/GemTooltip")
	local tt = new("Tooltip"):Tooltip()
	local ok, err = pcall(gemUtil.gemTooltipModule.AddGemTooltip, tt, build, gem)
	if not ok then error("tooltip failed: " .. tostring(err), 0) end
	local lines = array({})
	for _, l in ipairs(tt.lines) do
		if l.text then
			local text = l.text:gsub("%^x%x%x%x%x%x%x", ""):gsub("%^%d", ""):gsub("^%s+", "")
			if text ~= "" then lines[#lines + 1] = text end
		end
	end
	local gd = gem.gemData
	local tags = {}
	for k, v in pairs(gd.tags or {}) do if v then tags[#tags + 1] = k end end
	table.sort(tags)
	local calculated
	local env = build.calcsTab.mainEnv
	for _, activeSkill in ipairs(env and env.player and env.player.activeSkillList or {}) do
		if activeSkill.activeEffect and activeSkill.activeEffect.srcInstance == gem then calculated = activeSkill break end
	end
	return {
		name = gd.name,
		gemId = gd.id,
		level = gem.level,
		support = (gd.grantedEffect and gd.grantedEffect.support) and true or false,
		press = gemUtil.gemPressClass(gd, calculated),
		tags = tags,
		lines = lines,
	}
end

M.select_skill_set = function(p)
	setUtil.edit("skills", "select", p)
	return M.get_skills()
end

M.create_skill_set = function(p)
	setUtil.edit("skills", "create", p)
	return M.get_skills()
end

M.copy_skill_set = function(p)
	setUtil.edit("skills", "copy", p)
	return M.get_skills()
end

M.rename_skill_set = function(p)
	setUtil.edit("skills", "rename", p)
	return M.get_skills()
end

M.delete_skill_set = function(p)
	setUtil.edit("skills", "delete", p)
	return M.get_skills()
end

M.add_socket_group = function(p)
	ensureBuild()
	local group = { label = (p and p.label) or "", enabled = true, gemList = {} }
	if p and p.slot then gemUtil.setGroupSlot(group, p.slot) end
	table.insert(build.skillsTab.socketGroupList, group)
	local index = #build.skillsTab.socketGroupList
	if not build.mainSocketGroup or build.mainSocketGroup == 0 or index == 2 and gemUtil.isBarePunch(build.skillsTab.socketGroupList[1]) then
		build.mainSocketGroup = index
	end
	build.skillsTab:ProcessSocketGroup(group)
	build.skillsTab:AddUndoState()
	refresh()
	local result = M.get_skills()
	result.ok = true
	result.groupIndex = index
	return result
end

M.remove_socket_group = function(p)
	ensureBuild()
	p = p or {}
	local group, index = requireGroup(p.index, p.skill)
	if group.source then error("socket group " .. index .. " is granted by an item; unequip the item instead", 0) end
	table.remove(build.skillsTab.socketGroupList, index)
	-- Same bookkeeping as SkillListControl:OnSelDelete: the main skill and the
	-- calcs tab both hold a group index, and the groups after the removed one
	-- have all moved up.
	if build.mainSocketGroup and build.mainSocketGroup > index then
		build.mainSocketGroup = build.mainSocketGroup - 1
	end
	if build.mainSocketGroup and build.mainSocketGroup > #build.skillsTab.socketGroupList then
		build.mainSocketGroup = math.max(1, #build.skillsTab.socketGroupList)
	end
	local calcsInput = build.calcsTab and build.calcsTab.input
	if calcsInput and calcsInput.skill_number and calcsInput.skill_number > index then
		calcsInput.skill_number = calcsInput.skill_number - 1
	end
	build.skillsTab:AddUndoState()
	refresh()
	return M.get_skills()
end

M.set_socket_group = function(p)
	ensureBuild()
	p = p or {}
	local group = requireGroup(p.index, p.skill)
	if p.weaponSets ~= nil and p.weaponSets ~= null then gemUtil.setWeaponSets(group, p.weaponSets) end
	if p.attackForm ~= nil and p.attackForm ~= null then gemUtil.setAttackForm(group, p.attackForm) end
	if p.enabled ~= nil then group.enabled = p.enabled end
	if p.includeInFullDPS ~= nil then group.includeInFullDPS = p.includeInFullDPS end
	if p.label ~= nil then group.label = p.label end
	if p.slot ~= nil then gemUtil.setGroupSlot(group, p.slot) end
	if p.mainActiveSkill ~= nil then calcsSelection.setMainActiveSkill(group, tonumber(p.mainActiveSkill)) end
	if p.groupCount ~= nil then group.groupCount = math.max(tonumber(p.groupCount) or 1, 1) end
	build.skillsTab:ProcessSocketGroup(group)
	build.skillsTab:AddUndoState()
	refresh()
	gemUtil.dropUnusableSets(group)
	return M.get_skills()
end

M.set_imbued_support = function(p)
	ensureBuild()
	if IS_POE2 then error("imbued supports are a PoE1 mechanic", 0) end
	p = p or {}
	local group = requireGroup(p.index, p.skill)
	local info = gemUtil.imbuedFor(group)
	if info == null then error("this group is granted by an item and cannot take an imbued support", 0) end
	if not group.slot then error("choose the item this group is socketed in first", 0) end
	if not info.editable then error(group.slot .. " already has an imbued support; an item holds only one", 0) end
	local name
	if p.gemId ~= nil and p.gemId ~= null and p.gemId ~= "" then
		local gem = data.gems[p.gemId] or build.skillsTab:FindImbuedSupport(tostring(p.gemId))
		if not gemUtil.imbuable(gem) then error(tostring(p.gemId) .. " cannot be an imbued support", 0) end
		name = gem.name
	end
	gemUtil.setImbued(group, name)
	build.skillsTab:AddUndoState()
	refresh()
	return M.get_skills()
end

-- SkillsTab's optimiseSockets button.
M.optimise_sockets = function(p)
	ensureBuild()
	if IS_POE2 then error("PoE2 items have no gem sockets", 0) end
	p = p or {}
	local group = requireGroup(p.index, p.skill)
	local item = gemUtil.slotItem(group.slot)
	if not item or not item.base or not item.base.socketLimit then error("this group's item cannot have sockets", 0) end
	build.itemsTab:AddUndoState()
	local free, abyssal = gemUtil.socketLimits(item)
	local colours = { "R", "G", "B" }
	local groupCount = 0
	item.sockets = {}
	for _, other in ipairs(build.skillsTab.socketGroupList) do
		if other.slot == group.slot then
			for _, gem in ipairs(other.gemList) do
				local ge = gem.grantedEffect or (gem.gemData and gem.gemData.grantedEffect)
				if ge and free > 0 then
					table.insert(item.sockets, { color = ge.color and colours[ge.color] or "W", group = groupCount })
					free = free - 1
				end
			end
			groupCount = groupCount + 1
		end
	end
	for _ = 1, abyssal do
		groupCount = groupCount + 1
		table.insert(item.sockets, { color = "A", group = groupCount })
	end
	item:BuildAndParseRaw()
	refresh()
	return M.get_skills()
end

M.set_main_skill = function(p)
	ensureBuild()
	p = p or {}
	local _, index = requireGroup(p.index, p.skill)
	calcsSelection.setMainSocketGroup(index)
	refresh()
	return M.get_skills()
end

M.add_gem = function(p)
	ensureBuild()
	if not p or not p.groupIndex or not (p.gemId or p.skillId or p.nameSpec) then
		error("params.groupIndex and params.gemId (or skillId/nameSpec) are required", 0)
	end
	local group = requireGroup(p.groupIndex)
	local gemData = p.gemId and data.gems[p.gemId]
	local level = tonumber(p.level)
	if not level then
		-- The level the character can use, so a new gem never arrives at level
		-- 20 in a level 30 build with a requirement to match.
		level = gemData and gemUtil.usableGemLevel(gemData, build.characterLevel) or 1
	end
	local gem = {
		nameSpec = p.nameSpec or "",
		gemId = p.gemId,
		skillId = p.skillId,
		level = level,
		quality = tonumber(p.quality) or build.skillsTab.defaultGemQuality or 0,
		enabled = true,
		count = 1,
		enableGlobal1 = true,
		enableGlobal2 = true,
		corrupted = build.skillsTab.defaultCorruptionState or false,
		corruptLevel = build.skillsTab.defaultCorruptionLevel or 0,
	}
	local warnedBefore = {}
	for _, l in ipairs(build.controls.warnings and build.controls.warnings.lines or {}) do warnedBefore[l] = true end
	table.insert(group.gemList, gem)
	build.skillsTab:ProcessSocketGroup(group)
	-- A gem named by nameSpec is only resolved by ProcessSocketGroup; give it
	-- the usable level now that its data is known.
	if not tonumber(p.level) and not gemData and gem.gemData then
		gem.level = gemUtil.usableGemLevel(gem.gemData, build.characterLevel)
		build.skillsTab:ProcessSocketGroup(group)
	end
	refresh()
	local why = p.strict and gemUtil.strictProblem(group, gem, p, true)
	if p.strict and not why then
		for _, l in ipairs(build.controls.warnings and build.controls.warnings.lines or {}) do
			if not warnedBefore[l] and l:find("too many", 1, true) then
				why = (l:gsub("%^x%x%x%x%x%x%x", ""):gsub("%^%d", "")) .. ". Remove a gem from the group first, or put this one in another group."
				break
			end
		end
	end
	if why then
		for i, g in ipairs(group.gemList) do
			if g == gem then table.remove(group.gemList, i) break end
		end
		build.skillsTab:ProcessSocketGroup(group)
		refresh()
		error("Nothing was added. " .. why, 0)
	end
	gemUtil.dropUnusableSets(group)
	build.skillsTab:AddUndoState()
	return M.get_skills()
end

M.set_gem = function(p)
	ensureBuild()
	if not p or not p.groupIndex or not p.gemIndex then
		error("params.groupIndex and params.gemIndex are required", 0)
	end
	local group = requireGroup(p.groupIndex)
	local gem = group.gemList[tonumber(p.gemIndex)]
	if not gem then error("unknown gem index", 0) end
	if (p.level ~= nil or p.quality ~= nil) and gemUtil.isGenerated(group, tonumber(p.gemIndex)) then
		local by = gemUtil.grantedBy(group)
		local from = by ~= null and (by.item ~= null and by.item or by.node ~= null and by.node) or "its source"
		error(string.format("%s comes from %s, which sets its level and quality.",
			(gem.nameSpec or "") ~= "" and gem.nameSpec or "This skill", from), 0)
	end
	local was = copyTable(gem, true)
	if p.level ~= nil then gem.level = tonumber(p.level) end
	if p.quality ~= nil then gem.quality = tonumber(p.quality) end
	if p.enabled ~= nil then gem.enabled = p.enabled end
	if p.enableGlobal1 ~= nil then gem.enableGlobal1 = p.enableGlobal1 == true end
	if p.enableGlobal2 ~= nil then gem.enableGlobal2 = p.enableGlobal2 == true end
	if p.corrupted ~= nil or p.corruptLevel ~= nil then
		if not gemUtil.corruptible(gem) then
			error(IS_POE2 and "only an active skill gem you socketed can be corrupted" or "gem corruption is a PoE2 option", 0)
		end
		local level = tonumber(p.corruptLevel)
		if p.corruptLevel ~= nil and level ~= -1 and level ~= 0 and level ~= 1 then
			error("corruptLevel must be -1, 0 or 1", 0)
		end
		local corrupted = p.corrupted == true or p.corrupted == nil and (level ~= 0 or gem.corrupted == true)
		gem.corrupted = corrupted
		gem.corruptLevel = corrupted and (level or tonumber(gem.corruptLevel) or 0) or 0
	end
	if p.count ~= nil then
		local count = math.max(0, tonumber(p.count) or 1)
		gem.count = IS_POE2 and count or math.floor(count)
	end
	if p.gemId ~= nil then gem.gemId = p.gemId; gem.skillId = nil end
	if p.nameSpec ~= nil then gem.nameSpec = p.nameSpec end
	build.skillsTab:ProcessSocketGroup(group)
	refresh()
	local why = p.strict and gemUtil.strictProblem(group, gem, p, p.gemId ~= nil or p.nameSpec ~= nil)
	if why then
		for k in pairs(gem) do gem[k] = nil end
		for k, v in pairs(was) do gem[k] = v end
		build.skillsTab:ProcessSocketGroup(group)
		refresh()
		error("The gem was not changed. " .. why, 0)
	end
	gemUtil.dropUnusableSets(group)
	build.skillsTab:AddUndoState()
	return M.get_skills()
end

M.remove_gem = function(p)
	ensureBuild()
	local group = requireGroup(p and p.groupIndex)
	if not group.gemList[tonumber(p.gemIndex) or -1] then error("unknown gem index", 0) end
	table.remove(group.gemList, tonumber(p.gemIndex))
	build.skillsTab:ProcessSocketGroup(group)
	build.skillsTab:AddUndoState()
	refresh()
	gemUtil.dropUnusableSets(group)
	return M.get_skills()
end

-- PoB (PR #10501) models the Mercenary as the minion of Order: To me!: an item set is its gear and mercenary socket groups are its skills.
itemUtil.MERC_GEM = "Metadata/Items/Gems/SkillGemCallMercenary"
itemUtil.MERC_STATS = { "Life", "EnergyShield", "Mana", "Armour", "Evasion", "FireResist", "ColdResist", "LightningResist", "ChaosResist", "TotalDPS", "CombinedDPS", "Speed", "CritChance", "HitChance" }

function itemUtil.mercReady()
	ensureBuild()
	if IS_POE2 then error("Mercenaries are a PoE1 mechanic", 0) end
end

function itemUtil.mercCalls()
	local calls = build.skillsTab:FindCallMercenaryGems()
	if not calls[1] then error("this build has no Order: To me! skill to summon a Mercenary; set_mercenary with hire adds it", 0) end
	return calls
end

function itemUtil.mercType()
	return data.mercenaryBuildById[build.configTab.input.mercenaryBuild or ""]
end

function itemUtil.mercSetId()
	local env = build.calcsTab.mainEnv
	local call = env and env.callMercenarySkill
	local src = call and call.activeEffect.srcInstance or build.skillsTab:FindCallMercenaryGems()[1]
	local id = src and src.skillMinionItemSet
	return build.itemsTab.itemSets[id or 0] and id or build.itemsTab.itemSetOrderList[1]
end

function itemUtil.characterSets()
	local used = { [build.itemsTab.activeItemSetId] = true }
	if #build.treeTab.specList > 1 then
		for _, uses in pairs(setUtil.wanted()) do used[uses.items or 0] = true end
	end
	return used
end

-- The item sets a Mercenary can wear: its own, and any that no loadout's character uses.
function itemUtil.mercSets()
	local itemsTab, used, current = build.itemsTab, itemUtil.characterSets(), itemUtil.mercSetId()
	local out = array({})
	for _, id in ipairs(itemsTab.itemSetOrderList) do
		if id == current or not used[id] then out[#out + 1] = { id = id, title = itemsTab.itemSets[id].title or "Default" } end
	end
	return out
end

function itemUtil.mercWear(id)
	if itemUtil.characterSets()[id] then error("a character wears that item set; a Mercenary needs a set of its own", 0) end
	build.__reduxMerc.id = id
end

function itemUtil.emptySet(set)
	for _, entry in pairs(set) do
		if type(entry) == "table" and (entry.selItemId or 0) ~= 0 then return false end
	end
	return true
end

-- PoB starts a Mercenary on the build's first item set, which is the character's gear; in the game it only wears its own.
function itemUtil.mercOwnSet()
	local itemsTab, state = build.itemsTab, build.__reduxMerc
	local opened = not state or state.sections ~= build.xmlSectionList
	if opened then
		state = { sections = build.xmlSectionList }
		build.__reduxMerc = state
	end
	local calls, stale = build.skillsTab:FindCallMercenaryGems(), {}
	if not calls[1] then
		local set = itemsTab.itemSets[state.made or 0]
		if set and itemUtil.emptySet(set) and not setUtil.worn()[set.id] and not itemUtil.characterSets()[set.id] then
			itemsTab:DeleteItemSet(set.id, isValueInArray(itemsTab.itemSetOrderList, set.id))
			state.id, state.made = nil, nil
		end
		return false
	end
	local first = itemsTab.itemSetOrderList[1]
	for _, gem in ipairs(calls) do
		local id = gem.skillMinionItemSet
		-- A build file does not say whether its first set was chosen or is PoB's default, so only a character's set counts there.
		if not itemsTab.itemSets[id or 0] or (id == first and id ~= state.id and (not opened or itemUtil.characterSets()[id])) then
			stale[#stale + 1] = gem
		else
			state.id = id
		end
	end
	if not stale[1] then return false end
	if not itemsTab.itemSets[state.id or 0] then
		local used, worn = itemUtil.characterSets(), setUtil.worn()
		state.id = nil
		for _, id in ipairs(itemsTab.itemSetOrderList) do
			if not used[id] and not worn[id] and tostring(itemsTab.itemSets[id].title):find("^Mercenary") then state.id = id end
		end
	end
	if not state.id then
		local want = setUtil.wanted()
		state.id = itemsTab:NewItemSet(nil, "Mercenary").id
		state.made = state.id
		setUtil.keep(want)
	end
	for _, gem in ipairs(stale) do gem.skillMinionItemSet, gem.skillMinionItemSetCalcs = state.id, state.id end
	return true
end

function itemUtil.mercUniqueSlots()
	local env = build.calcsTab.mainEnv
	local list, allowed = array({}), {}
	for _, slotName in ipairs(env and env.player.modDB:List(nil, "MercenaryUniqueSlot") or {}) do
		if not allowed[slotName] then
			allowed[slotName] = true
			list[#list + 1] = slotName
		end
	end
	return list, allowed
end

function itemUtil.mercCanEquip(item, slotName, allowed)
	if item.rarity ~= "UNIQUE" and item.rarity ~= "RELIC" then return true end
	local minion = data.minions.Mercenary
	for _, title in ipairs(minion and minion.disabledUniques or {}) do
		if item.title == title then return false, title .. " cannot be worn by a Mercenary" end
	end
	if not allowed[slotName] then return false, "your Mercenary needs a Luminary passive to wear a unique item in " .. slotName end
	return true
end

-- Only the active set is what the character wears; PoB's own check also counts every other set.
function itemUtil.mercFree(item)
	for _, slot in pairs(build.itemsTab.slots) do
		if slot.selItemId == item.id then return false end
	end
	return true
end

function itemUtil.mercSlots(set, allowed)
	local itemsTab = build.itemsTab
	local uses = data.skills.CallMercenary.minionUses
	local rows, held = {}, {}
	for _, slot in ipairs(itemsTab.orderedSlots) do
		local parent = slot.parentSlot
		local main = not parent and uses[slot.slotName]
		local child = parent and uses[parent.slotName]
		if main or child then
			local key = (main and slot.weaponSet == 1 and set.useSecondWeaponSet) and (slot.slotName .. " Swap") or slot.slotName
			local item = itemsTab.items[set[key] and set[key].selItemId or 0]
			local shown = true
			if child then
				local parentItem = itemsTab.items[set[parent.slotName] and set[parent.slotName].selItemId or 0]
				shown = parentItem ~= nil and (parentItem.abyssalSocketCount or 0) >= (slot.slotNum or 1)
			end
			rows[#rows + 1] = { slot = slot, key = key, item = item, child = child, shown = shown }
			if item then held[item.id] = key end
		end
	end
	local ownSet = set.id ~= itemsTab.activeItemSetId
	local out = array({})
	for _, row in ipairs(rows) do
		local ignored = null
		if row.item and not row.child then
			local ok, why = itemUtil.mercCanEquip(row.item, row.slot.slotName, allowed)
			if not ok then ignored = why end
		end
		local options, worn = array({}), array({})
		if ownSet and row.shown then
			for _, id in ipairs(itemsTab.itemOrderList) do
				local c = itemsTab.items[id]
				if c and (not held[id] or held[id] == row.key)
					and itemsTab:IsItemValidForSlot(c, row.slot.slotName, set)
					and (row.child or itemUtil.mercCanEquip(c, row.slot.slotName, allowed)) then
					if itemUtil.mercFree(c) then
						options[#options + 1] = id
					elseif not held[id] then
						worn[#worn + 1] = id
					end
				end
			end
		end
		out[#out + 1] = {
			slot = row.key,
			label = opt(row.slot.label),
			itemId = row.item and row.item.id or 0,
			itemName = row.item and row.item.name or null,
			itemRarity = row.item and opt(row.item.rarity) or null,
			nodeId = null,
			weaponSet = null,
			parent = row.child and row.slot.parentSlot.slotName or null,
			shown = row.shown,
			inactive = false,
			active = null,
			ignored = ignored,
			options = options,
			worn = worn,
		}
	end
	return out
end

function itemUtil.mercGem(key, within)
	key = tostring(key or "")
	local gd = data.gems[key] or data.gems["Mercenary/" .. key]
	if gd and gd.mercenary then return gd end
	for _, id in ipairs(within or {}) do
		local g = data.gems["Mercenary/" .. id]
		if g and g.name:lower() == key:lower() then return g end
	end
	return nil
end

function itemUtil.mercGroup(index)
	local group, i = requireGroup(index)
	if not group.mercenary then error("socket group " .. tostring(index) .. " is not a Mercenary skill", 0) end
	local skill
	for _, gem in ipairs(group.gemList) do
		local ge = gem.gemData and gem.gemData.grantedEffect
		if ge and not ge.support then skill = ge break end
	end
	return group, i, skill
end

function itemUtil.mercGemEntry(gd)
	return { nameSpec = "", gemId = gd.id, level = 1, quality = 0, enabled = true, count = 1, enableGlobal1 = true, enableGlobal2 = true }
end

-- Lesser, plain and Greater tiers of one Mercenary support share an id stem.
function itemUtil.mercSupportStem(id)
	return (tostring(id):gsub("Low$", ""):gsub("Mid$", ""):gsub("High$", ""))
end

M.get_mercenary = function()
	itemUtil.mercReady()
	local itemsTab, skillsTab = build.itemsTab, build.skillsTab
	local env = build.calcsTab.mainEnv
	local call = env and env.callMercenarySkill
	local callSrc = call and call.activeEffect.srcInstance
	local srcGroup, srcIndex
	for i, group in ipairs(skillsTab.socketGroupList) do
		for _, gem in ipairs(group.gemList) do
			if gem.skillId == "CallMercenary" and (gem == callSrc or not srcGroup) then srcGroup, srcIndex = group, i end
		end
	end
	local mtype = itemUtil.mercType()
	local types = array({})
	for _, b in ipairs(data.mercenaryBuilds) do types[#types + 1] = { id = b.id, name = b.name } end
	local added, groups = {}, array({})
	for i, group in ipairs(skillsTab.socketGroupList) do
		if group.mercenary then
			local gems, present, skill = array({}), {}, nil
			for gi, gem in ipairs(group.gemList) do
				local gd = gem.gemData
				local ge = gd and gd.grantedEffect
				if gd then present[gd.id] = true end
				if ge and not ge.support and not skill then
					skill = ge
					added[gd.id] = true
				end
				gems[#gems + 1] = {
					index = gi,
					gemId = opt(gd and gd.id),
					name = opt(gd and gd.name or gem.nameSpec),
					support = (ge and ge.support) == true,
					errMsg = opt(gem.errMsg),
				}
			end
			local supportOptions = array({})
			for _, id in ipairs(skill and skill.mercenarySupports or {}) do
				local gd = data.gems["Mercenary/" .. id]
				if gd and not present[gd.id] then supportOptions[#supportOptions + 1] = { gemId = gd.id, name = gd.name } end
			end
			local usable = true
			if mtype and skill then usable = isValueInArray(mtype.skills, skill.id) ~= nil end
			groups[#groups + 1] = {
				index = i,
				enabled = group.enabled ~= false,
				isMainSkill = build.mainSocketGroup == i,
				usable = usable,
				gems = gems,
				supportOptions = supportOptions,
			}
		end
	end
	local skills = array({})
	for _, id in ipairs(mtype and mtype.skills or {}) do
		local gd = data.gems["Mercenary/" .. id]
		if gd then
			skills[#skills + 1] = { gemId = gd.id, name = gd.name, primary = isValueInArray(mtype.primarySkills or {}, id) ~= nil, added = added[gd.id] == true }
		end
	end
	local warnings = array({})
	for _, line in ipairs(build.controls.warnings and build.controls.warnings.lines or {}) do
		if tostring(line):find("Mercenary", 1, true) then
			warnings[#warnings + 1] = (tostring(line):gsub("%^x%x%x%x%x%x%x", ""):gsub("%^%d", ""))
		end
	end
	local stats = null
	if env and env.minion and env.minion.minionData.mercenary then
		local o = build.calcsTab.mainOutput.Minion or {}
		stats = {}
		for _, key in ipairs(itemUtil.MERC_STATS) do stats[key] = isScalar(o[key]) and o[key] or null end
		local skill = env.minion.mainSkill
		stats.skill = opt(skill and skill.activeEffect.grantedEffect.name)
	end
	local setId = itemUtil.mercSetId()
	local set = srcGroup and itemsTab.itemSets[setId]
	local uniqueSlots, allowed = itemUtil.mercUniqueSlots()
	return {
		available = srcGroup ~= nil,
		active = call ~= nil and not (call.skillFlags and call.skillFlags.disable),
		sourceGroup = opt(srcIndex),
		grantedBy = srcGroup and gemUtil.grantedBy(srcGroup) or null,
		type = mtype and mtype.id or null,
		types = types,
		level = opt(tonumber(build.configTab.input.mercenaryLevel)),
		effectiveLevel = opt(call and call.minion and call.minion.level),
		itemSet = set and { id = setId, title = set.title or "Default" } or null,
		itemSets = set and itemUtil.mercSets() or array({}),
		sharesItemSet = set ~= nil and setId == itemsTab.activeItemSetId,
		uniqueSlots = uniqueSlots,
		slots = set and itemUtil.mercSlots(set, allowed) or array({}),
		skills = skills,
		groups = groups,
		stats = stats,
		warnings = warnings,
	}
end

M.add_mercenary = function()
	itemUtil.mercReady()
	if build.skillsTab:FindCallMercenaryGems()[1] then error("this build already has Order: To me!", 0) end
	local group = { label = "", enabled = true, gemList = { itemUtil.mercGemEntry(data.gems[itemUtil.MERC_GEM]) } }
	table.insert(build.skillsTab.socketGroupList, group)
	build.skillsTab:ProcessSocketGroup(group)
	build.skillsTab:AddUndoState()
	refresh()
	return M.get_mercenary()
end

M.set_mercenary = function(p)
	itemUtil.mercReady()
	p = p or {}
	local calls = itemUtil.mercCalls()
	local configTab = build.configTab
	local input = configTab.configSets[configTab.activeConfigSetId].input
	if p.type ~= nil then
		local key = p.type ~= null and tostring(p.type) or ""
		if key == "" or key == "NONE" then
			input.mercenaryBuild = nil
		else
			local found = data.mercenaryBuildById[key]
			for _, b in ipairs(data.mercenaryBuilds) do
				if not found and b.name:lower() == key:lower() then found = b end
			end
			if not found then error("unknown Mercenary type " .. key .. "; get_mercenary lists the types", 0) end
			input.mercenaryBuild = found.id
		end
	end
	if p.level ~= nil then
		local level = p.level ~= null and tonumber(p.level) or nil
		if p.level ~= null and not (level and level >= 1 and level <= 100) then error("level takes a number from 1 to 100", 0) end
		input.mercenaryLevel = level and math.floor(level) or nil
	end
	local setId
	if p.newItemSet ~= nil and p.newItemSet ~= null then
		local want = setUtil.wanted()
		setId = build.itemsTab:NewItemSet(nil, tostring(p.newItemSet)).id
		setUtil.keep(want)
		build.itemsTab:AddUndoState()
	elseif p.itemSetId ~= nil then
		setId = tonumber(p.itemSetId)
		if not setId or not build.itemsTab.itemSets[setId] then error("unknown item set id", 0) end
	end
	if setId then
		itemUtil.mercWear(setId)
		for _, gem in ipairs(calls) do
			gem.skillMinionItemSet = setId
			gem.skillMinionItemSetCalcs = setId
		end
		build.skillsTab:AddUndoState()
	end
	if p.type ~= nil or p.level ~= nil then
		configTab:BuildModList()
		configTab.modFlag = true
		configTab:AddUndoState()
	end
	refresh()
	return M.get_mercenary()
end

M.set_mercenary_item = function(p)
	itemUtil.mercReady()
	p = p or {}
	local itemsTab = build.itemsTab
	local setId = itemUtil.mercSetId()
	if setId == itemsTab.activeItemSetId then
		error("your Mercenary wears your own item set; give it its own set first (set_mercenary new_item_set)", 0)
	end
	local set = itemsTab.itemSets[setId]
	local _, allowed = itemUtil.mercUniqueSlots()
	local row, rows = nil, itemUtil.mercSlots(set, allowed)
	for _, r in ipairs(rows) do
		if r.slot == p.slot then row = r end
	end
	if not row then error("unknown Mercenary slot " .. tostring(p.slot), 0) end
	local slotName = (row.slot:gsub(" Swap$", ""))
	local id, item = tonumber(p.itemId) or 0, nil
	if type(p.text) == "string" then
		item = new("Item"):Item(p.text)
		if not item.base then error("could not parse item text (unrecognised base type or format)", 0) end
	elseif id ~= 0 then
		item = itemsTab.items[id]
		if not item then error("unknown item id", 0) end
	end
	if item and not (item.id and isValueInArray(row.options, item.id)) then
		if not row.shown then error(row.parent .. " has no socket for " .. row.slot, 0) end
		for _, r in ipairs(rows) do
			if item.id and r.itemId == item.id then error(item.name .. " is already in the Mercenary's " .. r.slot, 0) end
		end
		if item.id and not itemUtil.mercFree(item) then error(item.name .. " is equipped on the character; unequip it first", 0) end
		local fits, why = itemUtil.mercCanEquip(item, slotName, allowed)
		if row.parent == null and not fits then error(why, 0) end
		if item.id or not itemsTab:IsItemValidForSlot(item, slotName, set) then
			error(item.name .. " does not fit the Mercenary's " .. row.slot, 0)
		end
		itemsTab:AddItem(item, true)
	end
	id = item and item.id or 0
	if id ~= 0 then
		for _, entry in pairs(set) do
			if type(entry) == "table" and entry.selItemId == id then entry.selItemId = 0 end
		end
	end
	set[row.slot] = set[row.slot] or {}
	set[row.slot].selItemId = id
	itemsTab:AddUndoState()
	refresh()
	return M.get_mercenary()
end

M.add_mercenary_skill = function(p)
	itemUtil.mercReady()
	p = p or {}
	itemUtil.mercCalls()
	local mtype = itemUtil.mercType()
	if not mtype then error("choose a Mercenary type first; the type decides which skills it can use", 0) end
	local gd = itemUtil.mercGem(p.gemId, mtype.skills)
	if not gd then
		for _, g in pairs(data.gems) do
			if g.mercenary and not g.grantedEffect.support and g.name:lower() == tostring(p.gemId):lower() then gd = g break end
		end
	end
	if not gd or gd.grantedEffect.support then
		error("unknown Mercenary skill " .. tostring(p.gemId) .. "; get_mercenary lists the skills its type can use", 0)
	end
	if not isValueInArray(mtype.skills, gd.grantedEffectId) then error("the " .. mtype.name .. " Mercenary cannot use " .. gd.name, 0) end
	for _, group in ipairs(build.skillsTab.socketGroupList) do
		for _, gem in ipairs(group.mercenary and group.gemList or {}) do
			if gem.gemData == gd then error("your Mercenary already has " .. gd.name, 0) end
		end
	end
	local group = { label = "", enabled = true, mercenary = true, gemList = { itemUtil.mercGemEntry(gd) } }
	table.insert(build.skillsTab.socketGroupList, group)
	build.skillsTab:ProcessSocketGroup(group)
	build.skillsTab:AddUndoState()
	refresh()
	return M.get_mercenary()
end

M.add_mercenary_support = function(p)
	itemUtil.mercReady()
	p = p or {}
	local group, _, skill = itemUtil.mercGroup(p.group)
	if not skill then error("this Mercenary group has no skill", 0) end
	local gd = itemUtil.mercGem(p.gemId, skill.mercenarySupports)
	if not gd or not gd.grantedEffect.support or not isValueInArray(skill.mercenarySupports or {}, gd.grantedEffectId) then
		error(skill.name .. " cannot take " .. tostring(p.gemId) .. "; get_mercenary lists its supports", 0)
	end
	local stem, at = itemUtil.mercSupportStem(gd.grantedEffectId), nil
	for gi, gem in ipairs(group.gemList) do
		if gem.gemData == gd then error(skill.name .. " already has " .. gd.name, 0) end
		if gem.gemData and itemUtil.mercSupportStem(gem.gemData.grantedEffectId) == stem then at = gi end
	end
	if at then
		group.gemList[at] = itemUtil.mercGemEntry(gd)
	else
		table.insert(group.gemList, itemUtil.mercGemEntry(gd))
	end
	build.skillsTab:ProcessSocketGroup(group)
	build.skillsTab:AddUndoState()
	refresh()
	return M.get_mercenary()
end

M.remove_mercenary_support = function(p)
	itemUtil.mercReady()
	p = p or {}
	local group = itemUtil.mercGroup(p.group)
	local gi = tonumber(p.gemIndex)
	local gem = group.gemList[gi or -1]
	if not gem then error("unknown gem index", 0) end
	if not (gem.gemData and gem.gemData.grantedEffect.support) then error("gem " .. gi .. " is the skill; remove_mercenary_skill removes it", 0) end
	table.remove(group.gemList, gi)
	build.skillsTab:ProcessSocketGroup(group)
	build.skillsTab:AddUndoState()
	refresh()
	return M.get_mercenary()
end

M.remove_mercenary_skill = function(p)
	itemUtil.mercReady()
	local _, index = itemUtil.mercGroup(p and p.group)
	M.remove_socket_group({ index = index })
	return M.get_mercenary()
end

M.set_mercenary_group = function(p)
	itemUtil.mercReady()
	p = p or {}
	local group, index = itemUtil.mercGroup(p.group)
	if p.enabled ~= nil then group.enabled = p.enabled == true end
	if p.main == true then calcsSelection.setMainSocketGroup(index) end
	build.skillsTab:ProcessSocketGroup(group)
	build.skillsTab:AddUndoState()
	refresh()
	return M.get_mercenary()
end

M.list_gems = function(p)
	p = p or {}
	local query = p.query and tostring(p.query):lower() or nil
	local limit = tonumber(p.limit) or 100
	-- Default the level cap to the open build so a caller cannot be handed gems
	-- the character has no way to socket. `maxLevel = 0` lifts the cap.
	local maxLevel = tonumber(p.maxLevel)
	if maxLevel == nil and build and build.characterLevel then maxLevel = build.characterLevel end
	if maxLevel == 0 then maxLevel = nil end
	local attrs = nil
	if build and build.calcsTab and build.calcsTab.mainOutput then
		local o = build.calcsTab.mainOutput
		attrs = { str = o.Str or 0, dex = o.Dex or 0, int = o.Int or 0 }
	end
	local out = array({})
	local cands = {}
	local total, hiddenByLevel = 0, 0
	for gemId, gemData in pairs(data.gems) do
		local isSupport = (gemData.grantedEffect and gemData.grantedEffect.support) and true or false
		local include = not gemData.mercenary
		if include and p.onlySupports ~= nil then include = (isSupport == p.onlySupports) end
		if include and query and query ~= "" then
			include = (gemData.name and gemData.name:lower():find(query, 1, true)) ~= nil
				or gemId:lower():find(query, 1, true) ~= nil
		end
		-- PoB's gem picker hides legacy gems unless the Skills tab asks for them.
		if include and gemData.grantedEffect and gemData.grantedEffect.legacy
			and not (build and build.skillsTab and build.skillsTab.showLegacyGems) then
			include = false
		end
		local tier = gemData.Tier and gemData.Tier > 0 and gemData.Tier or nil
		local reqLevel = gemUtil.gemReqLevel(tier, gemData)
		if include and maxLevel and reqLevel and reqLevel > maxLevel then
			hiddenByLevel = hiddenByLevel + 1
			include = false
		end
		if include then
			total = total + 1
			cands[#cands + 1] = { gemId = gemId, gemData = gemData, isSupport = isSupport, tier = tier, reqLevel = reqLevel }
		end
	end
	-- Earliest gems first, cut only after sorting, or a capped call returns an arbitrary set.
	local function rankOf(c)
		if IS_POE2 then return c.tier or 999 end
		return c.reqLevel or 999
	end
	table.sort(cands, function(a, b)
		local at, bt = rankOf(a), rankOf(b)
		if at ~= bt then return at < bt end
		return (a.gemData.name or a.gemId) < (b.gemData.name or b.gemId)
	end)
	for i = 1, math.min(limit, #cands) do
		local gemId, gemData, isSupport, tier, reqLevel = cands[i].gemId, cands[i].gemData, cands[i].isSupport, cands[i].tier, cands[i].reqLevel
		do
				local gemLevel = gemUtil.usableGemLevel(gemData, maxLevel or (build and build.characterLevel) or 100)
				local req = gemUtil.gemRequirements(gemData, gemLevel)
				local rs = req.str > 0 and req.str or nil
				local rd = req.dex > 0 and req.dex or nil
				local ri = req.int > 0 and req.int or nil
				local shortBy = null
				if attrs then
					local miss = {}
					if rs and attrs.str < rs then miss[#miss + 1] = string.format("Str %d/%d", attrs.str, rs) end
					if rd and attrs.dex < rd then miss[#miss + 1] = string.format("Dex %d/%d", attrs.dex, rd) end
					if ri and attrs.int < ri then miss[#miss + 1] = string.format("Int %d/%d", attrs.int, ri) end
					if #miss > 0 then shortBy = table.concat(miss, ", ") end
				end
				out[#out + 1] = {
					gemId = gemId,
					name = gemData.name or gemId,
					support = isSupport,
					-- Damage type and mechanics live here (e.g. "AoE, Projectile,
					-- Lightning, Chaining"), which is what makes a set coherent.
					tags = gemData.tagString and opt(gemData.tagString) or null,
					color = opt(gemData.color),
					tier = opt(tier),
					-- The character level the gem needs: PoE2 derives it from the tier
					-- ladder, PoE1 reads the gem's own level-1 requirement.
					req_level = opt(reqLevel),
					lineage = gemUtil.isLineageSupport(gemData) or nil,
					granted = opt(gemUtil.grantedGemNote(gemData)),
					-- Support sockets the gem has before Jeweller's Orbs. Scales with
					-- tier, so a low-tier gem cannot hold five supports.
					base_sockets = opt(gemUtil.gemBaseSockets(tier)),
					-- Nil means any weapon; "Bow" means the skill is dead without one.
					weapon = opt(gemData.weaponRequirements),
					attr = opt(gemUtil.gemAttr(gemData)),
					-- The gem level the character level allows, and what that level
					-- asks of the character. Supports have no requirement of their own.
					gem_level = gemLevel,
					req_str = opt(rs),
					req_dex = opt(rd),
					req_int = opt(ri),
					-- Set when the open build does not meet the attribute cost.
					short_by = shortBy,
				}
		end
	end
	return {
		gems = out,
		total = total,
		truncated = (total > #out),
		levelCap = opt(maxLevel),
		hiddenByLevel = hiddenByLevel,
		-- Each support socketed adds 5 to one build-wide requirement source for
		-- its colour, compared against the other sources rather than added.
		supportAttributeCost = IS_POE2 and 5 or nil,
	}
end

M.list_valid_supports = function(p)
	ensureBuild()
	p = p or {}
	local group, groupIndex = requireGroup(p.groupIndex, p.skill)
	local activeSkill = group.displaySkillList and group.displaySkillList[group.mainActiveSkill or 1]
	local results = array({})
	if not activeSkill then
		return { supports = results }
	end
	local level = build.characterLevel or 1
	local imbued = p.imbued == true
	if imbued and IS_POE2 then error("imbued supports are a PoE1 mechanic", 0) end
	if imbued and p.sortByDps then error("sort_by_dps scores socketed supports; try an imbued support with set_imbued_support and read its delta", 0) end
	-- Scoring appends each candidate to the group and reruns the calc, so the
	-- delta is what that support would add on top of what is socketed now. The
	-- calc reports the main skill's damage, so the group is made main for the
	-- duration when it is not already.
	local dpsCache, dpsField = nil, nil
	if p.sortByDps then
		dpsField = "CombinedDPS"
		local prevMain = build.mainSocketGroup
		if groupIndex ~= prevMain then
			build.mainSocketGroup = groupIndex
			refresh()
		end
		local ok, res = pcall(gemUtil.gemDpsFor, group, groupIndex, dpsField)
		if groupIndex ~= prevMain then
			build.mainSocketGroup = prevMain
			refresh()
		end
		if not ok then error(res, 0) end
		dpsCache = res
	end
	local socketed = {}
	for _, gem in ipairs(group.gemList) do
		if gem.gemData then socketed[gem.gemData.id] = true end
	end
	local limit = tonumber(p.limit) or 0
	for gemId, gemData in pairs(data.gems) do
		local hidden = gemData.grantedEffect and gemData.grantedEffect.legacy and not build.skillsTab.showLegacyGems
			or (gemData.mercenary == true) ~= (group.mercenary == true)
			or group.mercenary and not isValueInArray(activeSkill.activeEffect.grantedEffect.mercenarySupports or {}, gemData.grantedEffectId)
		if gemData.grantedEffect and gemData.grantedEffect.support and not hidden and (not imbued or gemUtil.imbuable(gemData)) then
			if gemUtil.canSupport(gemData.grantedEffect, activeSkill, imbued) then
				local tier = gemData.Tier and gemData.Tier > 0 and gemData.Tier or nil
				local reqLevel = gemUtil.gemReqLevel(tier, gemData)
				if not (reqLevel and reqLevel > level) then
					local row = {
						gemId = gemId,
						name = gemData.name or gemId,
						tier = opt(tier),
						req_level = opt(reqLevel),
						-- A support has no requirement of its own; its colour adds 5
						-- to the build-wide "Support Gems" source for that attribute.
						attr = opt(gemUtil.gemAttr(gemData)),
						socketed = socketed[gemId] == true,
					}
					if dpsCache and dpsCache.dps[gemId] then
						row.dps_delta = dpsCache.dps[gemId] - dpsCache.base
					end
					results[#results + 1] = row
				end
			end
		end
	end
	table.sort(results, function(a, b)
		if dpsCache then
			local da, db = a.dps_delta, b.dps_delta
			if (da ~= nil) ~= (db ~= nil) then return da ~= nil end
			if da and db and da ~= db then return da > db end
		end
		return a.name < b.name
	end)
	if limit > 0 then
		while #results > limit do table.remove(results) end
	end
	-- Requirements are the highest single source, never a sum: all supports of
	-- one colour across the build form one source of 5 each, which only binds
	-- when it exceeds every item and skill gem requirement for that attribute.
	return {
		supports = results,
		attributeCostPerSupport = IS_POE2 and 5 or nil,
		requirements = gemUtil.requirementSummary(),
		characterLevel = level,
		dpsField = opt(dpsField),
		baseDps = dpsCache and dpsCache.base or null,
	}
end

-- ---------------------------------------------------------------------------
-- Item database, tooltips, editing, weapon sets
-- ---------------------------------------------------------------------------

-- PoB parses the unique/rare DBs a slice per frame; holding the loader here stops frames paying for it.
function itemUtil.holdItemDb()
	itemUtil.loader = itemUtil.loader or main.onFrameFuncs.LoadItems
	main.onFrameFuncs.LoadItems = nil
	return itemUtil.loader ~= nil
end

local detachUniqueIndex
function itemUtil.stepItemDb()
	if not itemUtil.holdItemDb() then return false end
	local ok, err = pcall(itemUtil.loader)
	if not main.uniqueDB.loading and detachUniqueIndex then detachUniqueIndex() end
	if ok and itemUtil.itemDbLoading() then return true end
	itemUtil.loader = nil
	if not ok then native.log("warn", "item database: " .. tostring(err)) end
	return false
end

function itemUtil.itemDbLoading()
	return main.uniqueDB.loading or main.rareDB.loading or (main.visceraDB and main.visceraDB.loading)
end

function itemUtil.ensureItemDb()
	while itemUtil.stepItemDb() do end
	if not main.uniqueDB.loading and detachUniqueIndex then detachUniqueIndex() end
	if itemUtil.itemDbLoading() then
		error("item databases are still loading", 0)
	end
end

-- PoB reads a unique's natural level from the DB as it parses one; until the DB loads, the entry asked for is built the way Main.lua's loader builds it.
if IS_POE2 then
	local rawsByTitle, busy
	detachUniqueIndex = function()
		rawsByTitle = nil
		setmetatable(main.uniqueDB.list, nil)
		detachUniqueIndex = nil
	end
	setmetatable(main.uniqueDB.list, { __index = function(list, name)
		if not main.uniqueDB.loading then
			if detachUniqueIndex then detachUniqueIndex() end
			return nil
		end
		if busy or type(name) ~= "string" then return nil end
		-- PoB's own loader runs on a coroutine and must find nothing here, as it would without this.
		local co, isMain = coroutine.running()
		if co and not isMain then return nil end
		if not rawsByTitle then
			rawsByTitle = {}
			for _, typeList in pairs(data.uniques) do
				for _, raw in pairs(typeList) do
					local title = type(raw) == "string" and raw:match("^%s*([^\r\n]+)")
					if title then
						rawsByTitle[title] = rawsByTitle[title] or {}
						table.insert(rawsByTitle[title], raw)
					end
				end
			end
		end
		local title = name:match("^(.*), ") or name
		local raws = rawsByTitle[title]
		if not raws then return nil end
		rawsByTitle[title] = nil
		busy = true
		local ok, err = pcall(function()
			for _, raw in ipairs(raws) do
				local item = new("Item"):Item(raw, "UNIQUE", true)
				if item.base then
					itemLib.addRuneforgingBaseVariants(item)
					rawset(list, item.name, item)
				end
			end
		end)
		busy = false
		if not ok then native.log("warn", "item database: " .. tostring(err)) end
		return rawget(list, name)
	end })
end

function itemUtil.dbFor(name)
	if name == "rare" then return main.rareDB end
	if name == "viscera" and main.visceraDB then return main.visceraDB end
	return main.uniqueDB
end

-- Picks index variantList. Missing legacy picks repeat the first, so the chosen lines appear once.
function itemUtil.setPicks(item, picks)
	local slots = itemUtil.variantSlots(item)
	if #picks > #slots then return false end
	if itemUtil.usesGroups(item) then
		local function fits(slot, idx) return item:IsVariantGroupOptionEligible(slot.group, idx) end
		local chosen, used = {}, {}
		local function place(i)
			if i > #picks then return true end
			for _, slot in ipairs(slots) do
				if not chosen[slot.group] and not used[picks[i]] and fits(slot, picks[i]) then
					chosen[slot.group], used[picks[i]] = picks[i], true
					if place(i + 1) then return true end
					chosen[slot.group], used[picks[i]] = nil, nil
				end
			end
			return false
		end
		if not place(1) then return false end
		for _, slot in ipairs(slots) do
			if not chosen[slot.group] and slot.value and not used[slot.value] then
				chosen[slot.group], used[slot.value] = slot.value, true
			end
		end
		item.variantGroupSelections = chosen
		item:NormaliseVariantSelections()
	elseif item.variantList then
		local n = #item.variantList
		local first = math.max(1, math.min(n, picks[1] or item.variant or n))
		for i, slot in ipairs(slots) do item[slot.field] = math.max(1, math.min(n, picks[i] or first)) end
	end
	return true
end

function itemUtil.applyChoices(item, specs, keep)
	local versions, version, picks = itemUtil.versionCount(item), nil, {}
	for _, spec in ipairs(specs) do
		local idx = itemUtil.resolveVariant(item, spec)
		if idx <= versions then version = idx else picks[#picks + 1] = idx - versions end
	end
	if version then
		item.selectedVersion = version
		item:NormaliseVariantSelections()
	end
	local slots = itemUtil.variantSlots(item)
	if #picks > #slots then error(item.name .. " takes " .. #slots .. " variant pick" .. (#slots == 1 and "" or "s") .. ", not " .. #picks, 0) end
	if keep and not itemUtil.usesGroups(item) then
		for i = #picks + 1, #slots do picks[i] = slots[i].value end
	end
	if #picks > 0 and not itemUtil.setPicks(item, picks) then
		local names = {}
		for i, idx in ipairs(picks) do names[i] = item.variantList[idx] end
		error(item.name .. " cannot have " .. table.concat(names, " with ") .. (versions > 0 and " on version " .. item.versionList[item.selectedVersion] or ""), 0)
	end
end

-- A choice given as its index in choiceNames, its exact name, or a substring of the name.
function itemUtil.resolveVariant(item, spec)
	local list = itemUtil.choiceNames(item)
	if #list == 0 then error(item.name .. " has no variants", 0) end
	local n = tonumber(spec)
	if n then
		if n < 1 or n > #list then error(item.name .. " has " .. #list .. " variants; " .. n .. " is out of range", 0) end
		return n
	end
	local q = tostring(spec):lower():gsub("^%s+", ""):gsub("%s+$", "")
	for i, name in ipairs(list) do
		if name:lower() == q then return i end
	end
	local hits = {}
	for i, name in ipairs(list) do
		if name:lower():find(q, 1, true) then hits[#hits + 1] = i end
	end
	if #hits == 1 then return hits[1] end
	if #hits == 0 then error("no variant of " .. item.name .. " matches " .. tostring(spec), 0) end
	local names = {}
	for i = 1, math.min(8, #hits) do names[#names + 1] = list[hits[i]] end
	error(tostring(spec) .. " matches " .. #hits .. " variants of " .. item.name .. ": " .. table.concat(names, "; "), 0)
end

function itemUtil.activeModLines(item)
	local lines = array({})
	for _, ml in ipairs(item.explicitModLines or {}) do
		if item:CheckModLineVariant(ml) then lines[#lines + 1] = ml.line end
	end
	return lines
end

M.item_detail = function(p)
	ensureBuild()
	local slotName = itemUtil.resolveSlotName(p and p.slot)
	local slot = slotName and build.itemsTab.slots[slotName]
	local item = slot and build.itemsTab.items[slot.selItemId or 0]
	if not item then error(tostring(slotName or (p and p.slot)) .. " is empty", 0) end
	local function lines(key)
		local out = array({})
		for _, ml in ipairs(item[key] or {}) do
			if not item.CheckModLineVariant or item:CheckModLineVariant(ml) then out[#out + 1] = ml.line end
		end
		return out
	end
	local req = item.requirements or {}
	return {
		slot = slotName,
		name = item.name,
		baseName = opt(item.baseName),
		rarity = opt(item.rarity),
		itemLevel = opt(item.itemLevel),
		corrupted = item.corrupted == true,
		enchants = lines("enchantModLines"),
		implicits = lines("implicitModLines"),
		explicits = lines("explicitModLines"),
		runes = lines("runeModLines"),
		requirements = { level = opt(req.level), str = opt(req.str), dex = opt(req.dex), int = opt(req.int) },
		notCounted = strArray(M._nc.itemLines(item)),
	}
end

function itemUtil.othersShort(before, after, skipSlot)
	-- The misc calculator returns only its output, so these flags come from the build as it stands.
	local modDB = build.calcsTab.mainEnv and build.calcsTab.mainEnv.modDB
	if modDB and modDB:Flag(nil, "IgnoreAttributeRequirements") then return array({}) end
	local strMelee = modDB and modDB:Flag(nil, "StrengthSatisfiesMeleeWeaponsAndSkills")
	local function short(out, slotName, attr, item)
		local req = out[attr .. "RequirementsOn" .. slotName]
		if type(req) ~= "number" or req <= 0 then return false end
		local have = out[attr] or 0
		local info = item and item.base and item.base.weapon and data.weaponTypeInfo[item.base.type]
		if strMelee and attr ~= "Str" and info and info.melee then have = math.max(have, out.Str or 0) end
		return req > have, req, have
	end
	local rows = {}
	local native = M._compare.results[after] ~= nil
	for key in pairs(native and build.calcsTab.mainOutput or after) do
		local attr, slotName
		if type(key) == "string" then attr, slotName = key:match("^(%u%l%l)RequirementsOn(.+)$") end
		if (attr == "Str" or attr == "Dex" or attr == "Int") and slotName ~= skipSlot then
			local slot = build.itemsTab.slots[slotName]
			local item = slot and build.itemsTab.items[slot.selItemId or 0]
			local now, req, have = short(after, slotName, attr, item)
			if now and native and slotName:find("^Weapon") and skipSlot:find("^Weapon") then now, req, have = short(M._compare.results[after].pobOutput(), slotName, attr, item) end
			if now and not short(before, slotName, attr, item) then
				rows[#rows + 1] = { slot = slotName, item = item and item.name or null, attribute = attr, required = req, have = have }
			end
		end
	end
	table.sort(rows, function(a, b)
		if a.slot ~= b.slot then return a.slot < b.slot end
		return a.attribute < b.attribute
	end)
	return array(rows)
end

-- The misc calculator returns only its output; PoB's cache still holds the skill it came from.
function itemUtil.calculatedSkill(output)
	local own = itemUtil.overlaid[output] or output
	for _, entry in pairs(GlobalCache.cachedData.CALCULATOR) do
		if entry.Env and entry.Env.player.output == own then return entry.ActiveSkill end
	end
end

function itemUtil.showsAverage(output)
	local change = M._compare.results[output]
	if change and change.showAverage ~= nil then return change.showAverage end
	return cmpUtil.skillFlags(itemUtil.calculatedSkill(output)).showAverage
end

-- PoB's own output behind one written from native numbers.
itemUtil.overlaid = setmetatable({}, { __mode = "k" })

function itemUtil.calcRequest(override)
	local item = override.repItem or override.toggleFlask or override.toggleCharm or override.toggleTincture
	local toggle = item ~= nil and item ~= override.repItem
	local slotName = override.repSlotName
	if toggle then
		for name, slot in pairs(build.itemsTab.slots) do
			if item.id and slot.selItemId == item.id and build.itemsTab.items[item.id] == item then slotName = name end
		end
	end
	if override.repRune or override.addNodes or override.removeNodes then error("not an item change", 0) end
	return { slot = opt(slotName), raw = item and item:BuildRaw() or null, toggle = toggle }
end

-- For the native engine: PoB's answers written from native numbers. `asked` counts the stats PoB had to calculate.
M._compare = { asked = {}, calculations = 0, changes = 0, refused = 0 }

-- PoB's own number and the one the native engine started from: "same", "near" when both may be right, or nil.
function M._compare.agrees(own, from)
	if from == false then return (own == nil or own == false or own == 0) and "same" or nil end
	if from == true then return own == true and "same" or nil end
	from = tonumber(from)
	if own == nil then return from == 0 and "same" or nil end
	if type(own) ~= "number" or not from then return nil end
	if own == from then return "same" end
	local gap, size = math.abs(own - from), math.max(math.abs(own), math.abs(from))
	return gap <= 1e-6 * size and "same" or gap <= 0.01 * size and "near" or nil
end

-- PoB's output with the native number where the two are near, so that a difference comes from one engine.
function M._compare.start(own, from)
	return setmetatable({}, { __index = function(_, stat)
		local had, start = own[stat], from[stat]
		if start ~= nil and M._compare.agrees(had, start) == "near" then return tonumber(start) end
		return had
	end })
end

function M._compare.usesFullDps(output) return output.SkillDPS ~= nil and #output.SkillDPS > 0 end

function M._compare.run(calcFunc, method, params, native)
	local tab = build.calcsTab
	local own, waits = rawget(tab, "GetMiscCalculator"), M._later.tab == tab
	local output = tab.mainOutput
	-- PoB's calculator leaves these out; only its own pass for the sidebar has them.
	local minion = native and native.minion
	local summoned = output.Minion and type(minion) == "table" and M._compare.start(output.Minion, minion) or output.Minion
	local start = M._compare.start(output, native and native.player or {})
	local base = setmetatable({}, { __index = function(_, stat)
		if type(stat) == "string" and (stat:find("^Spec:") or stat:find("^Combo")) then return nil end
		if (stat == "FullDPS" or stat == "FullDotDPS") and not M._compare.usesFullDps(output) then return nil end
		if stat == "Minion" then return summoned end
		return start[stat]
	end })
	tab.GetMiscCalculator = function() return calcFunc, base end
	M._compare.bases[base] = output
	local ok, result = pcall(M[method], params)
	M._compare.equalling = {}
	if waits and M._later.tab ~= tab then own = nil end
	tab.GetMiscCalculator = own
	if not ok then error(result, 0) end
	return result
end

M._compare.bases = setmetatable({}, { __mode = "k" })

-- PoB takes these from what it calculated before the change, so its calculator needs that first.
function M._compare.readsOldOutput(env)
	for _, skill in ipairs(env.player.activeSkillList) do
		if skill.activeEffect.grantedEffect.name == "Reflection" or skill.skillData.triggeredByManaforged then return true end
	end
	return false
end

M._compare.only = setmetatable({}, { __mode = "k" })

-- PoB's calculator without its calculation of the unchanged build, which only its own item tooltips read.
function M._compare.calculatorOnly(tab)
	local kept = M._compare.only[tab.mainEnv]
	if kept then return kept end
	local calcs, skills = tab.calcs, tab.mainOutput.SkillDPS or {}
	if M._compare.readsOldOutput(tab.mainEnv) then
		kept = calcs.getMiscCalculator(build)
		M._compare.only[tab.mainEnv] = kept
		return kept
	end
	local initEnv, perform, calcFullDPS = calcs.initEnv, calcs.perform, calcs.calcFullDPS
	calcs.initEnv = function() return { player = { output = {} } } end
	calcs.perform = function() end
	calcs.calcFullDPS = function() return { skills = skills } end
	local ok, calcFunc = pcall(calcs.getMiscCalculator, build)
	calcs.initEnv, calcs.perform, calcs.calcFullDPS = initEnv, perform, calcFullDPS
	if not ok then error(calcFunc, 0) end
	M._compare.only[tab.mainEnv] = calcFunc
	return calcFunc
end

M._compare.whole = setmetatable({}, { __mode = "k" })

-- params: { method, params }; PoB's own answer to a comparison soon after an edit, with the Calcs pass still put off.
M.compare_before_finish = function(p)
	local tab, C = build and build.calcsTab, M._compare
	if not tab or M._later.tab ~= tab then return M[p.method](p.params) end
	local own = rawget(tab, "GetMiscCalculator")
	tab.GetMiscCalculator = function()
		local env = tab.mainEnv
		C.whole[env] = C.whole[env] or { tab.calcs.getMiscCalculator(build) }
		return unpack(C.whole[env], 1, 2)
	end
	local ok, result = pcall(M[p.method], p.params)
	if M._later.tab ~= tab then own = nil end
	tab.GetMiscCalculator = own
	if not ok then error(result, 0) end
	return result
end

function M._compare.pobCalculator()
	local tab = build.calcsTab
	local native = tab.GetMiscCalculator
	if M._later.tab == tab then return M._compare.calculatorOnly(tab) end
	tab.GetMiscCalculator = nil
	local calcFunc = tab:GetMiscCalculator()
	tab.GetMiscCalculator = native
	return calcFunc
end

-- The item of a text. The second reading of one question takes the items of the first.
function M._compare.item(raw)
	local read, items = M._compare.read, M._compare.items
	if read and read[raw] and read[raw][1] then return table.remove(read[raw], 1) end
	local item = new("Item"):Item(raw)
	if items then
		items[raw] = items[raw] or {}
		table.insert(items[raw], item)
	end
	return item
end

function M._compare.reading(from, into, run)
	M._compare.read, M._compare.items = from, into
	local ok, answer = pcall(run)
	M._compare.read, M._compare.items = nil, nil
	if not ok then error(answer, 0) end
	return answer
end

M.compare_requests = function(p)
	ensureBuild()
	local requests, base, items = array({}), build.calcsTab.mainOutput, {}
	local usesFullDps = M._compare.usesFullDps(base)
	local answer = M._compare.reading(nil, items, function() return M._compare.run(function(override, useFullDPS)
		local request = itemUtil.calcRequest(override or {})
		request.fullDps = usesFullDps and useFullDPS ~= false
		requests[#requests + 1] = request
		return setmetatable({}, { __index = base })
	end, p.method, p.params) end)
	M._compare.kept = #requests > 0 and items or nil
	return { requests = requests, answer = #requests == 0 and answer or null }
end


M._compare.NET = { "TotalBuildDegen", "TotalNetRegen", "NetLifeRegen", "NetManaRegen", "NetEnergyShieldRegen", "NetWardRegen" }

-- What the native engine may not read from an item, and the stats that PoB must calculate then.
M._compare.UNREAD = {
	{ "^Active.*Limit$", { "ActiveMinionLimit" } },
	{ "RegenerationRecovers", { "LifeRecovery", "ManaRecovery", "EnergyShieldRecovery", "WardRecovery" } },
	{ "Flask", { "LifeRecovery", "ManaRecovery", "EnergyShieldRecovery", "WardRecovery" } },
	{ "RangeMetre$", { "AreaOfEffectRadiusMetres" } },
	{ "^ProjectileCount", { "KineticFusilladeMaxEffectiveAPS" } },
}

function M._compare.unread(slotName, item, lists, summoned)
	local slot = build.itemsTab.slots[slotName]
	for _, it in pairs({ item, slot and build.itemsTab.items[slot.selItemId] }) do
		for _, mods in ipairs({ it.modList or false, it.slotModList and it.slotModList[slot and slot.slotNum or 1] or false, it.baseModList or false }) do
			for _, mod in ipairs(mods or {}) do
				if summoned and (mod.name == "MinionModifier" or mod.name == "GrantedPassive") then return true end
				for _, rule in ipairs(M._compare.UNREAD) do
					if mod.name:find(rule[1]) then
						for _, stat in ipairs(rule[2]) do for _, list in ipairs(lists) do list[stat] = nil end end
					end
				end
			end
		end
	end
end

-- Whether PoB drops the off hand item when the main hand takes this one, or nil when a rule outside the items decides.
function M._compare.dropsOffHand(slotName, item)
	if not item or not slotName:find("^Weapon 1") then return false end
	local type = item.base.type
	if not IS_POE2 then return type == "Staff" or type == "Two Handed Sword" or type == "Two Handed Axe" or type == "Two Handed Mace" end
	if slotName:find("Socket", 1, true) or (build.data.weaponTypeInfo[type] or {}).oneHand then return false end
	local env = build.calcsTab.mainEnv
	for _, flag in ipairs({ "GiantsBlood", "InstrumentsOfPower", "LordOfTheWilds", "ArcaneArchery" }) do
		if env.modDB:Flag(nil, flag) then return nil end
	end
	for _, row in ipairs(env.requirementsTable) do
		if row.sourceSlot == "Weapon 2" then return type ~= "Bow" or row.sourceItem.base.type ~= "Quiver" end
	end
	return false
end

-- Whether an item or passive keeps PoB from using what is worn in some slot.
function M._compare.disablesItems(item)
	local env = build.calcsTab.mainEnv
	for name in pairs(env.modDB.mods) do
		if type(name) == "string" and name:find("^CanNotUse") then return true end
	end
	for _, it in ipairs({ item }) do
		for _, mods in ipairs({ it.modList or false, it.slotModList and it.slotModList[1] or false }) do
			for _, mod in ipairs(mods or {}) do
				if mod.name:find("^CanNotUse") then return true end
			end
		end
	end
	return false
end

-- What PoB requires of an attribute with another item in a slot, or false when a rule outside the items decides.
function M._compare.required(attr, had, slotName, item, own, result)
	local env = build.calcsTab.mainEnv
	local modDB = env.modDB
	if modDB:Flag(nil, "OmniscienceRequirements") then return false end
	if slotName == "Gloves" and modDB:Flag(nil, "WayOfTheStonefist") or M._compare.disablesItems(item) then return false end
	if IS_POE2 and item and item.type == "Wand" and slotName:find("^Weapon 2") then return false end
	if modDB:Flag(nil, "IgnoreAttributeRequirements") then return had == nil, nil end
	local slot = build.itemsTab.slots[slotName]
	local active = IS_POE2 and env.weaponSet or build.itemsTab.activeItemSet.useSecondWeaponSet and 2 or 1
	local worn = not (slot and slot.weaponSet) or slot.weaponSet == active
	local drops = (worn or not IS_POE2) and M._compare.dropsOffHand(slotName, item)
	if drops == nil then return false end
	if slot and slot.weaponSet then slotName = slotName:gsub(" Swap", ""):gsub(" Set 3", "") end
	local function scale(row)
		if not IS_POE2 then
			local skill = row.sourceSkill
			return skill and calcLib.mod(skill.skillModList, skill.skillCfg, "GlobalAttributeRequirements") or calcLib.mod(modDB, nil, "GlobalAttributeRequirements")
		end
		if row.source == "Gem" then return calcLib.mod(modDB, nil, "GlobalAttributeRequirements", "GlobalGemAttributeRequirements") end
		if row.source ~= "Item" then return 1 end
		if row.sourceItem.base.weapon then return calcLib.mod(modDB, nil, "GlobalAttributeRequirements", "GlobalItemAttributeRequirements", "GlobalWeaponAttributeRequirements") end
		return calcLib.mod(modDB, nil, "GlobalAttributeRequirements", "GlobalItemAttributeRequirements")
	end
	local strengthServes = modDB:Flag(nil, "StrengthSatisfiesMeleeWeaponsAndSkills") and attr ~= "Str"
	local highestServes = modDB:Flag(nil, "GemAttributeRequirementsSatisfiedByHighestAttribute")
	local strengthNotNeeded = modDB:Flag(nil, "IgnoreMainHandStrRequirement") and attr == "Str"
	local function isMelee(row)
		if row.source == "Gem" then return row.sourceGem.gemData.tags.melee end
		local weapon = row.source == "Item" and row.sourceItem.base.weapon
		return weapon and build.data.weaponTypeInfo[row.sourceItem.base.type].melee
	end
	local function most(before, row, stats)
		local needs = tonumber(row[attr]) or 0
		if needs <= 0 or strengthNotNeeded and row.sourceSlot == "Weapon 1" and row.sourceItem.base.weapon then return before end
		needs = math.floor(needs * scale(row))
		local covered = before
		if highestServes and row.source == "Gem" then covered = math.max(stats.Str or 0, stats.Dex or 0, stats.Int or 0) end
		if strengthServes and isMelee(row) then covered = math.max(covered, stats.Str or 0) end
		return needs > covered and needs or before
	end
	local before, after = 0, 0
	if worn and item and item.requirements then
		after = most(after, { source = "Item", sourceItem = item, sourceSlot = slotName, [attr] = item.requirements[attr:lower() .. "Mod"] }, result)
	end
	for _, row in ipairs(env.requirementsTable) do
		before = most(before, row, own)
		local leaves = worn and row.sourceSlot == slotName or drops and row.sourceSlot == "Weapon 2"
		if row.source ~= "Item" or not leaves then after = most(after, row, result) end
	end
	if before ~= (had or 0) then return false end
	return true, after > 0 and after or nil
end

M._compare.ATTRIBUTES = { ReqStr = "Str", ReqDex = "Dex", ReqInt = "Int" }

-- Uptimes of buffs move with stats the native engine does not list for the area.
function M._compare.areaFollowsUptime()
	local skill = build.calcsTab.mainEnv.player.mainSkill
	for _, entry in ipairs(skill.skillModList:Tabulate("INC", skill.skillCfg, "AreaOfEffect", "AreaOfEffectPrimary")) do
		local source = tostring(entry.mod.source)
		if source:find("Uptime", 1, true) or source:find("^Avg") then return true end
	end
	return false
end

-- Skills on the item leaving or arriving reserve Spirit and inflict Decay outside the build's gems.
function M._compare.grantsSkill(slotName, item)
	local function grants(it) return it and it.grantedSkills and #it.grantedSkills > 0 end
	if grants(item) then return true end
	local names = slotName:find("^Weapon") and { "Weapon 1", "Weapon 2", "Weapon 1 Swap", "Weapon 2 Swap" } or { slotName }
	for _, name in ipairs(names) do
		local slot = build.itemsTab.slots[name]
		if slot and grants(build.itemsTab.items[slot.selItemId]) then return true end
	end
	return false
end

M._compare.LEECH = {}
for _, pool in ipairs({ "Life", "Mana", "EnergyShield" }) do
	for _, stat in ipairs({ "LeechAmountPerHit", "LeechAmountTotal", "LeechGainPerHit", "LeechGainRate", "LeechRateTotal" }) do
		M._compare.LEECH[#M._compare.LEECH + 1] = pool .. stat
	end
end

function M._compare.offHandCounts(slotName)
	if slotName:find("^Weapon 2") then return true end
	local slot = build.itemsTab.slots[(slotName:gsub("^Weapon 1", "Weapon 2"))]
	local item = slot and build.itemsTab.items[slot.selItemId]
	return item and item.base and item.base.weapon and true or false
end

-- The item can change the level of the area skill's gem, or of a buff that grows its area.
function M._compare.holdsAreaGems(slotName)
	local skill = build.calcsTab.mainEnv.player.mainSkill
	if skill.socketGroup and skill.socketGroup.slot == slotName then return true end
	local buffs = {}
	for _, entry in ipairs(skill.skillModList:Tabulate("INC", skill.skillCfg, "AreaOfEffect", "AreaOfEffectPrimary")) do
		local id = tostring(entry.mod.source):match("^Skill:(.+)")
		if id then buffs[id] = true end
	end
	if next(buffs) == nil then return false end
	for _, group in ipairs(build.skillsTab.socketGroupList) do
		for _, gem in ipairs(group.slot == slotName and group.gemList or {}) do
			local effect = gem.gemData and gem.gemData.grantedEffect or gem.grantedEffect
			if effect and buffs[effect.id] then return true end
		end
	end
	return false
end

-- Stats whose agreement on the open build proves too little about the changed one.
function M._compare.unproven(own, from, changed, slotName)
	local stats = {}
	-- Each hand leeches by its own hits, and a change of the off hand changes how the two are weighed.
	local reweighed = IS_POE2 and slotName:find("^Weapon") and M._compare.offHandCounts(slotName)
	for _, stat in ipairs(M._compare.LEECH) do
		local had, value = own[stat], tonumber(changed[stat])
		if value and value ~= 0 and (reweighed or had == nil or had == 0 or M._compare.agrees(had, from[stat]) == "near") then stats[#stats + 1] = stat end
	end
	if IS_POE2 and own.TotemPlacementTime and (slotName:find("^Charm") or slotName == "Flask") then
		stats[#stats + 1] = "TotemPlacementTime"
		stats[#stats + 1] = "ManaPerSecondCost"
	end
	local group = build.calcsTab.mainEnv.player.mainSkill.socketGroup
	if group and group.slot == slotName then stats[#stats + 1] = "HitSpeed" end
	if own.AreaOfEffectRadiusMetres and (M._compare.areaFollowsUptime() or M._compare.holdsAreaGems(slotName)) then
		stats[#stats + 1] = "AreaOfEffectRadiusMetres"
	end
	return stats
end

-- PoB ties the supports of a granted skill to the item that grants it, so another item with that skill arrives without them.
function M._compare.losesSupports(slotName, item)
	if not IS_POE2 or not item or not item.grantedSkills then return false end
	local slot = build.itemsTab.slots[slotName]
	local worn = slot and build.itemsTab.items[slot.selItemId]
	if not worn or worn.id == item.id then return false end
	for _, group in ipairs(build.skillsTab.socketGroupList) do
		if group.slot == slotName and #group.gemList > 1 and tostring(group.source):find("Item:" .. worn.id .. ":", 1, true) == 1 then
			for _, granted in ipairs(item.grantedSkills) do
				if granted.skillId == group.gemList[1].skillId then return true end
			end
		end
	end
	return false
end

M._compare.EQUAL_TO = {
	AverageDamage = { "TotalDPS" },
	CombinedAvg = { "AverageDamage", "WithPoisonDPS", "WithIgniteDPS", "WithBleedDPS" },
	CombinedDPS = { "WithPoisonDPS", "WithIgniteDPS", "WithBleedDPS", "WithImpaleDPS" },
	TotalDotDPS = { "TotalDot", "TotalPoisonDPS", "CausticGroundDPS", "TotalIgniteDPS", "IgniteDPS", "BurningGroundDPS", "BleedDPS" },
	WithBleedDPS = { "TotalDPS" },
	WithIgniteDPS = { "TotalDPS" },
	WithImpaleDPS = { "TotalDPS" },
	WithPoisonDPS = { "TotalDPS" },
}

-- PoB hides a row whose stat equals another, so stats that are equal in the native numbers stay equal beside PoB's.
function M._compare.equal(output, from, to, stat, value)
	local reading = M._compare.equalling
	if reading[stat] or not M._compare.EQUAL_TO[stat] then return value end
	reading[stat] = true
	value = M._compare.matched(output, from, to, stat, value)
	reading[stat] = nil
	return value
end

M._compare.equalling = {}

function M._compare.matched(output, from, to, stat, value)
	local function native(name) return tonumber(to.changed[name]) or tonumber(from[name]) end
	local function beside(other) return type(other) == "number" and math.abs(other - value) <= math.abs(value) * 1e-3 and other end
	local hit, dot = native("TotalDPS"), native("TotalDot")
	if stat == "CombinedDPS" and hit and dot and hit + dot == value then return beside((output.TotalDPS or 0) + (output.TotalDot or 0)) or value end
	for _, name in ipairs(M._compare.EQUAL_TO[stat]) do
		if native(name) == value then return beside(output[name]) or value end
	end
	return value
end

-- An output that reads as PoB's after the change; `ask` has PoB calculate it for a stat the native numbers cannot settle.
function M._compare.output(own, from, to, ask, special, slotName, grants, item)
	local lost, same, leftOut, gone = {}, {}, {}, {}
	for _, stat in ipairs(to.lost) do lost[stat] = true end
	for _, stat in ipairs(to.same) do same[stat] = true end
	for _, stat in ipairs(to.leftOut) do leftOut[stat] = true end
	for _, stat in ipairs(to.gone) do gone[stat] = true end
	if grants or slotName:find("Coin", 1, true) then
		same.SpiritUnreserved, same.SpiritUnreservedPercent, same.SpiritReservations, leftOut.DecayInflictedTotal = nil, nil, nil, nil
	end
	if M._compare.unread(slotName, item, { same, leftOut }, own ~= build.calcsTab.mainOutput) then
		local kept = {}
		for _, stat in ipairs(to.fixedOut or {}) do kept[stat] = leftOut[stat] end
		same, leftOut = {}, kept
	end
	if slotName:find("^Flask") then leftOut.LifeRecovery, leftOut.ManaRecovery, leftOut.EnergyShieldRecovery = nil, nil, nil end
	if own.TotalBuildDegen then
		for _, stat in ipairs(M._compare.NET) do same[stat], leftOut[stat] = nil, nil end
	end
	for _, stat in ipairs(M._compare.unproven(own, from, to.changed, slotName)) do
		lost[stat], same[stat], leftOut[stat], to.scaled[stat] = true, nil, nil, nil
	end
	return setmetatable({}, { __index = function(output, stat)
		if gone[stat] then return nil end
		local had, start = own[stat], from[stat]
		local agrees = start ~= nil and not lost[stat] and M._compare.agrees(had, start)
		if agrees then
			local value = to.changed[stat]
			if value == nil then return agrees == "near" and tonumber(start) or had end
			if value == false then return nil end
			if value == true then return true end
			return M._compare.equal(output, from, to, stat, tonumber(value))
		end
		if same[stat] or leftOut[stat] and (had == nil or had == 0 or had == false) then return had end
		if to.scaled[stat] and type(had) == "number" then return had * to.scaled[stat] end
		local known, value = special(stat, had)
		if known then return value end
		return ask(stat, start == nil and "unnamed" or lost[stat] and "lost" or "differs")
	end })
end

function M._compare.after(override, useFullDPS, base, change)
	local own, result = build.calcsTab.mainOutput, nil
	local slotName = override.repSlotName or "Flask"
	local raw
	local function pobOutput()
		if not raw then
			M._compare.calculations = M._compare.calculations + 1
			raw = M._compare.pobCalculator()(override, useFullDPS)
			if result then itemUtil.overlaid[result] = raw end
		end
		return raw
	end
	local refused = type(change) ~= "table" or M._compare.losesSupports(slotName, override.repItem)
	if refused then change = { refused = true } end
	local minion
	local function asker(part, own, from)
		return function(stat, why)
			local name = (part or "") .. stat .. " " .. why
			M._compare.asked[name] = (M._compare.asked[name] or 0) + 1
			local out = pobOutput()
			if part then out = out.Minion or {} end
			local value, reads = out[stat], part and minion or result
			-- PoB hides a row whose stat equals another, so equal stats stay equal.
			if type(value) == "number" and value ~= 0 then
				for _, name in ipairs(itemUtil.EQUAL_DPS) do
					if name == stat then break end
					if out[name] == value then return reads[name] end
				end
			end
			local had, start = own[stat], from[stat]
			if type(value) == "number" and start ~= nil and M._compare.agrees(had, start) == "near" then return value - had + tonumber(start) end
			return value
		end
	end
	local grants = M._compare.grantsSkill(slotName, override.repItem)
	local function spiritStays()
		if grants or slotName:find("Coin", 1, true) then return false end
		for _, name in ipairs(change.player.same) do
			if name == "SpiritReservations" then return true end
		end
		return false
	end
	local function special(stat, had)
		if stat == "FullDPS" or stat == "FullDotDPS" then
			if useFullDPS == false or not M._compare.usesFullDps(own) then return true, nil end
			return false
		end
		if stat == "Minion" then
			if not own.Minion then return true, nil end
			if minion then return true, minion end
			if change.minion == false then return true, nil end
			if type(base.minion) ~= "table" or type(change.minion) ~= "table" then return false end
			minion = M._compare.output(own.Minion, base.minion, change.minion, asker("Minion.", own.Minion, base.minion), function() return false end, slotName, grants, override.repItem)
			return true, minion
		end
		if type(stat) == "string" and (stat:find("^Spec:") or stat:find("^Combo")) then return true, nil end
		if stat == (IS_POE2 and "ImpaleDPS" or "Spirit") then return true, nil end
		if stat == "SpiritUnreserved" and spiritStays() then
			local player = build.calcsTab.mainEnv.player
			local reserved = (player.reserved_SpiritBase or 0) + math.ceil(result.Spirit * (player.reserved_SpiritPercent or 0) / 100)
			return true, result.Spirit - reserved
		end
		if stat == "SpiritUnreservedPercent" and (own.Spirit or 0) > 0 and result.Spirit > 0 and spiritStays() then
			return true, result.SpiritUnreserved / result.Spirit * 100
		end
		if stat == "AverageBurstDamage" and own.AverageBurstHits == 1 and result.AverageBurstHits == 1 and (own.AverageDamage or 0) > 0 then
			return true, (had or 0) * result.AverageDamage / own.AverageDamage
		end
		if stat == "AverageBurstDamage" and had == 0 and own.AverageDamage == 0 and result.AverageDamage == 0 then return true, had end
		if stat == "WithDotDPS" and had and own.TotalDot == 0 then
			local dealt = result[change.showAverage and "AverageDamage" or "TotalDPS"]
			if dealt then return true, dealt + (result.TotalDot or 0) end
		end
		if stat == "CombinedAvgToMonsterLife" and had and (own.CombinedAvg or 0) > 0 then return true, had * result.CombinedAvg / own.CombinedAvg end
		if not change.sameRequirements then return false end
		local attr = M._compare.ATTRIBUTES[stat]
		if attr then
			if grants and not IS_POE2 then return false end
			return M._compare.required(attr, had, slotName, override.repItem, own, result)
		end
		if type(stat) == "string" and stat:find("RequirementsOn", 1, true) then return true, had end
		return false
	end
	if refused then
		M._compare.refused = M._compare.refused + 1
		local ask = asker(nil, own, base.player)
		local askMinion = own.Minion and asker("Minion.", own.Minion, type(base.minion) == "table" and base.minion or {})
		local summoned = pobOutput().Minion
		minion = summoned and (askMinion and setmetatable({}, { __index = function(_, stat) return askMinion(stat, "refused") end }) or summoned)
		result = setmetatable({}, { __index = function(_, stat)
			if stat == "Minion" then return minion end
			return ask(stat, "refused")
		end })
		itemUtil.overlaid[result] = raw
	else
		result = M._compare.output(own, base.player, change.player, asker(nil, own, base.player), special, slotName, grants, override.repItem)
	end
	change.pobOutput = pobOutput
	M._compare.results[result] = change
	return result
end

M._compare.results = setmetatable({}, { __mode = "k" })

M.compare_with = function(p)
	ensureBuild()
	local count, kept = 0, M._compare.kept
	M._compare.kept = nil
	return M._compare.reading(kept, nil, function() return M._compare.run(function(override, useFullDPS)
		count = count + 1
		M._compare.changes = M._compare.changes + 1
		return M._compare.after(override or {}, useFullDPS, p.base, p.changes[count])
	end, p.method, p.params, p.base) end)
end

-- For checks: an answer from the outputs in `__swaps`, one for each change in the order they are asked for.
M.compare_with_outputs = function(p)
	ensureBuild()
	local count, usesFullDps = 0, M._compare.usesFullDps(build.calcsTab.mainOutput)
	local calculator = M._compare.pobCalculator()
	return M._compare.run(function(override, useFullDPS)
		count = count + 1
		-- Turning a flask on or off moves no item, so PoB's calculator makes the whole change.
		local output = __swaps[count] or calculator(override, useFullDPS)
		return setmetatable({}, { __index = function(_, stat)
			if type(stat) == "string" and stat:find("^Spec:") then return nil end
			if (stat == "FullDPS" or stat == "FullDotDPS") and (useFullDPS == false or not usesFullDps) then return nil end
			return output[stat]
		end })
	end, p.method, p.params)
end

itemUtil.EQUAL_DPS = { "TotalDPS", "TotalDotDPS", "BleedDPS", "IgniteDPS", "PoisonDPS", "CombinedDPS" }

itemUtil.OUTPUT_STATS = { "TotalDPS", "Speed", "CritChance", "CritMultiplier", "HitChance", "BleedDPS", "IgniteDPS", "TotalDotDPS",
	"CombinedDPS", "FullDPS", "FullDotDPS", "ManaCost", "LifeCost", "Str", "Dex", "Int", "TotalEHP", "PhysicalMaximumHitTaken",
	"FireMaximumHitTaken", "ColdMaximumHitTaken", "LightningMaximumHitTaken", "ChaosMaximumHitTaken", "Life", "LifeUnreserved",
	"LifeRegenRecovery", "Mana", "ManaUnreserved", "ManaRegenRecovery", "EnergyShield", "EnergyShieldRegenRecovery", "Ward", "Evasion",
	"Armour", "EffectiveMovementSpeedMod", "FireResist", "ColdResist", "LightningResist", "ChaosResist", "ImpaleDPS", "AverageHit",
	"PoisonDPS", "Spirit" }

-- PoE1's tooltip rebuilds the passive tree for a jewel that changes it; the functions are local to its item tab.
function itemUtil.jewelSpec(slot, item)
	if IS_POE2 or not slot.nodeId then return nil end
	local found = {}
	for i = 1, 200 do
		local name, value = debug.getupvalue(build.itemsTab.AddItemStatDifferences, i)
		if not name then break end
		found[name] = value
	end
	local changes = found.itemChangesPassiveTree
	if not changes or not (changes(item) or changes(build.itemsTab.items[slot.selItemId])) then return nil end
	return found.buildSpecForJewelComparison(build.itemsTab, slot, item)
end

-- The build's stats with one slot's item removed or replaced. params: { swaps = { { slot, raw } } }; without swaps, every worn item removed.
M.item_outputs = function(p)
	ensureBuild()
	local tab = build.itemsTab
	local calcFunc, base = build.calcsTab:GetMiscCalculator()
	local swaps = p and p.swaps
	if type(swaps) ~= "table" then
		swaps = {}
		for _, slot in ipairs(tab.orderedSlots) do
			if (slot.selItemId or 0) ~= 0 and itemUtil.slotAvailable(slot) then swaps[#swaps + 1] = { slot = slot.slotName } end
		end
	end
	local function stats(output)
		local out = {}
		for _, stat in ipairs(itemUtil.OUTPUT_STATS) do out[stat] = opt(tonumber(output[stat])) end
		return out
	end
	local function both(output) return { player = stats(output), minion = output.Minion and stats(output.Minion) or null } end
	local outputs, skipped = array({}), array({})
	for _, swap in ipairs(swaps) do
		local slot = tab.slots[swap.slot]
		local item = type(swap.raw) == "string" and M._compare.item(swap.raw) or nil
		if not slot or not itemUtil.slotAvailable(slot) or type(swap.raw) == "string" and not (item.base and tab:IsItemValidForSlot(item, swap.slot)) then
			skipped[#skipped + 1] = swap.slot
		else
			local output = calcFunc({ repSlotName = swap.slot, repItem = item, spec = itemUtil.jewelSpec(slot, item) })
			local change = M._compare.results[output]
			outputs[#outputs + 1] = { slot = swap.slot, raw = item and item:BuildRaw() or null, stats = both(output), native = change and not change.refused or nil }
		end
	end
	return { base = both(base), outputs = outputs, skipped = skipped, fullDps = base.FullDPS ~= nil }
end

-- Scores an item in a slot with PoB's misc calculator; the build keeps none of it.
M.preview_item = function(p)
	ensureBuild()
	p = p or {}
	local item
	if type(p.text) == "string" and p.text ~= "" then
		item = M._compare.item(p.text)
	elseif p.name then
		itemUtil.ensureItemDb()
		local dbItem = itemUtil.dbFor(p.db).list[p.name]
		if not dbItem then error("unknown database item " .. tostring(p.name) .. "; search_item_db gives the names", 0) end
		item = new("Item"):Item(dbItem:BuildRaw())
		if type(p.variants) == "table" and #p.variants > 0 then
			itemUtil.applyChoices(item, p.variants)
			item:BuildAndParseRaw()
		end
	else
		error("item_text or name is required", 0)
	end
	if not item.base then error("could not parse the item (unrecognised base type or format)", 0) end
	local slotName = itemUtil.strictSlot(item, p.slot)
	if not slotName then error(string.format("No open slot fits %s.", item.name), 0) end
	if not build.itemsTab:IsItemValidForSlot(item, slotName) then error(item.name .. " does not fit " .. slotName, 0) end
	local slot = build.itemsTab.slots[slotName]
	local calcFunc, calcBase = build.calcsTab:GetMiscCalculator()
	local before = M._compare.bases[calcBase] and calcBase or build.calcsTab.mainOutput or {}
	local after = withoutFullDPS(calcFunc, { repSlotName = slotName, repItem = item }, false)
	local delta = {}
	local function compare(k, a, b)
		if type(a) == "number" and type(b) == "number" and math.abs(b - a) > 1e-6 then delta[k] = { from = a, to = b } end
	end
	for _, k in ipairs({ "Life", "EnergyShield", "Mana", "Spirit", "TotalEHP", "CombinedDPS", "TotalDPS", "Armour", "Evasion",
		"FireResist", "ColdResist", "LightningResist", "ChaosResist", "Str", "Dex", "Int", "EffectiveMovementSpeedMod" }) do
		compare(k, before[k], after[k])
	end
	compare("TotalDotDPS", before.TotalDotDPS or 0, after.TotalDotDPS or 0)
	-- PoE2 sets TotalPoisonDPS only when poisons can stack; PoB's TotalDotDPS falls back to PoisonDPS the same way.
	compare("TotalPoisonDPS", before.TotalPoisonDPS or before.PoisonDPS or 0, after.TotalPoisonDPS or after.PoisonDPS or 0)
	if cmpUtil.skillFlags(build.calcsTab.mainEnv.player.mainSkill).showAverage or itemUtil.showsAverage(after) then
		compare("CombinedAvg", before.CombinedAvg or 0, after.CombinedAvg or 0)
	end
	local req = item.requirements or {}
	local short = {}
	if (tonumber(req.level) or 0) > (build.characterLevel or 1) then short[#short + 1] = "level " .. req.level end
	for key, stat in pairs({ str = "Str", dex = "Dex", int = "Int" }) do
		if (tonumber(req[key]) or 0) > (after[stat] or 0) then short[#short + 1] = string.format("%s %d", stat, req[key]) end
	end
	local held = build.itemsTab.items[slot.selItemId or 0]
	return {
		slot = slotName,
		item = item.name,
		replaces = held and held.name or null,
		delta = delta,
		requirementsShort = strArray(short),
		othersShort = itemUtil.othersShort(before, after, slotName),
		notCounted = strArray(M._nc.itemLines(item)),
	}
end

M.item_db_list = function(p)
	ensureBuild()
	p = p or {}
	itemUtil.ensureItemDb()
	local db = itemUtil.dbFor(p.db)
	local q = (p.query or ""):lower()
	local wantType = p.type
	local wantSlot = p.slot
	if wantSlot and not build.itemsTab.slots[wantSlot] then error("unknown slot " .. tostring(wantSlot), 0) end
	local maxLevel = tonumber(p.maxLevel)
	if maxLevel == 0 then maxLevel = nil end
	local attrs = nil
	if build and build.calcsTab and build.calcsTab.mainOutput then
		local o = build.calcsTab.mainOutput
		attrs = { str = o.Str or 0, dex = o.Dex or 0, int = o.Int or 0 }
	end
	local matched = {}
	local types = {}
	local hiddenByLevel = 0
	for name, item in pairs(db.list) do
		local itype = item.type or "?"
		local fits = not wantSlot or (item.base and build.itemsTab:IsItemValidForSlot(item, wantSlot))
		local req = item.requirements
		local reqLevel = req and tonumber(req.level) or 0
		if fits and maxLevel and reqLevel > maxLevel then
			hiddenByLevel = hiddenByLevel + 1
			fits = false
		end
		if fits then types[itype] = (types[itype] or 0) + 1 end
		local match = fits and (q == "" or name:lower():find(q, 1, true) ~= nil or (item.baseName or ""):lower():find(q, 1, true) ~= nil)
			and (not wantType or itype == wantType)
		if match then
			matched[#matched + 1] = { name = name, item = item, itype = itype }
		end
	end
	table.sort(matched, function(a, b) return a.name < b.name end)
	local total = #matched
	local offset = tonumber(p.offset) or 0
	local limit = tonumber(p.limit) or 100
	local page = array({})
	for i = offset + 1, math.min(offset + limit, total) do
		local entry = matched[i]
		local name, item, itype = entry.name, entry.item, entry.itype
		local req = item.requirements
		local implicits = array({})
		for _, ml in ipairs(item.implicitModLines or {}) do
			if item:CheckModLineVariant(ml) then implicits[#implicits + 1] = ml.line end
		end
		local shortBy = null
		if attrs and req then
			local miss = {}
			if (tonumber(req.str) or 0) > attrs.str then miss[#miss + 1] = string.format("Str %d/%d", attrs.str, tonumber(req.str)) end
			if (tonumber(req.dex) or 0) > attrs.dex then miss[#miss + 1] = string.format("Dex %d/%d", attrs.dex, tonumber(req.dex)) end
			if (tonumber(req.int) or 0) > attrs.int then miss[#miss + 1] = string.format("Int %d/%d", attrs.int, tonumber(req.int)) end
			if #miss > 0 then shortBy = table.concat(miss, ", ") end
		end
		page[#page + 1] = {
			name = name,
			rarity = opt(item.rarity),
			type = itype,
			baseName = opt(item.baseName),
			slot = opt(item:GetPrimarySlot()),
			league = opt(item.league),
			req = req and { level = opt(tonumber(req.level)), str = opt(tonumber(req.str)), dex = opt(tonumber(req.dex)), int = opt(tonumber(req.int)) } or null,
			short_by = shortBy,
			implicits = implicits,
			mods = itemUtil.activeModLines(item),
			notCounted = strArray(M._nc.itemLines(item)),
			variants = itemUtil.choiceCount(item),
			variantPicks = itemUtil.pickCount(item),
			variantNames = itemUtil.choiceNames(item, 40),
			selectedVariants = itemUtil.pickNamesOf(item),
			upgrade = item.upgradePaths and true or false,
		}
	end
	local typeList = array({})
	for t, n in pairs(types) do typeList[#typeList + 1] = { type = t, count = n } end
	table.sort(typeList, function(a, b) return a.type < b.type end)
	return { items = page, total = total, offset = offset, types = typeList, levelCap = opt(maxLevel), hiddenByLevel = hiddenByLevel }
end

function itemUtil.resolveItem(p)
	if p.itemId then
		local item = build.itemsTab.items[tonumber(p.itemId)]
		if not item then error("unknown item id " .. tostring(p.itemId), 0) end
		return item, false
	end
	if p.db and p.name then
		itemUtil.ensureItemDb()
		local item = itemUtil.dbFor(p.db).list[p.name]
		if not item then error("unknown database item " .. tostring(p.name), 0) end
		return item, true
	end
	if p.raw then
		local item = M._compare.item(p.raw)
		if not item.base then error("unrecognised item text", 0) end
		return item, true
	end
	if type(p.craft) == "table" then
		return itemUtil.newCraftedItem(p.craft), true
	end
	error("params.itemId, params.db+name, params.raw or params.craft is required", 0)
end

-- PoB's full item tooltip, including the "Equipping this item in X will give
-- you" comparison sections for the given slot, or for every slot the item fits.
M.item_tooltip = function(p)
	ensureBuild()
	p = p or {}
	local item, dbMode = itemUtil.resolveItem(p)
	local slot
	if p.slotName then slot = build.itemsTab.slots[p.slotName] end
	local tt = new("Tooltip"):Tooltip()
	local prevDiff = build.itemsTab.showStatDifferences
	if p.statDifferences ~= nil then
		build.itemsTab.showStatDifferences = p.statDifferences == true
	end
	local ok, err = pcall(build.itemsTab.AddItemTooltip, build.itemsTab, tt, item, slot, dbMode and p.itemId == nil and p.dbMode ~= false)
	build.itemsTab.showStatDifferences = prevDiff
	if not ok then error(err, 0) end
	local r = tooltipPayload(tt)
	-- PoB's Shift-hover tip describes its own window; there is no such hover here.
	local kept = array({})
	for _, l in ipairs(r.lines) do
		if not (type(l.text) == "string" and l.text:find("Tip: Hold Shift", 1, true)) then kept[#kept + 1] = l end
	end
	r.lines = kept
	r.rarity = opt(item.rarity)
	r.itemArt = { game = GAME, name = opt(item.title or item.name), baseName = opt(item.baseName), rarity = opt(item.rarity) }
	return r
end

M.item_prepare_preview = function(p)
	ensureBuild(p)
	if not p or type(p.raw) ~= "string" then
		error("item text is required", 0)
	end
	local item
	-- Capture PoB's candidate without updating the legacy display controls.
	local tab = setmetatable({ SetDisplayItem = function(_, candidate) item = candidate end }, { __index = build.itemsTab })
	tab:CreateDisplayItemFromRaw(p.raw, p.normalise ~= false)
	return { raw = item and item:BuildRaw() }
end

M.item_preview = function(p)
	ensureBuild(p)
	if not p or type(p.raw) ~= "string" or not p.raw:match("%S") then
		error("item text is required", 0)
	end
	local item = itemUtil.resolveItem({ raw = p.raw })
	local slots = array({})
	local tab = build.itemsTab
	-- Jewel/socket availability is normally updated by the legacy draw path.
	M.list_slots()
	local main = build.skillsTab.socketGroupList[build.mainSocketGroup or 1]
	local weaponSet = not (main and gemUtil.isBarePunch(main)) and build.calcsTab.mainEnv.weaponSet or itemUtil.weaponSet(tab.activeItemSet)
	for _, slot in ipairs(tab.orderedSlots) do
		if not slot.inactive and (not slot.weaponSet or slot.weaponSet == weaponSet)
			and (slot.weaponSet or slot.shown()) and tab:IsItemValidForSlot(item, slot.slotName) then
			slots[#slots + 1] = { slot = slot.slotName, label = slot.label or slot.slotName }
		end
	end
	return { tooltip = M.item_tooltip({ raw = p.raw, slotName = false, dbMode = false }), slots = slots,
		generation = main.__reduxBuildGeneration, rev = M._revision.now() }
end

-- PoB's Ctrl+D: whether item tooltips carry the "removing this item" lines.
-- With no `show` it only reports the current state.
M.stat_differences = function(p)
	ensureBuild()
	if p and p.show ~= nil then
		build.itemsTab.showStatDifferences = p.show == true
	end
	return { show = build.itemsTab.showStatDifferences == true }
end

M.item_db_equip = function(p)
	ensureBuild()
	if not p or not p.name then error("params.db and params.name are required", 0) end
	itemUtil.ensureItemDb()
	local dbItem = itemUtil.dbFor(p.db).list[p.name]
	if not dbItem then error("unknown database item " .. tostring(p.name), 0) end
	local item = new("Item"):Item(dbItem:BuildRaw())
	local choices = type(p.variants) == "table" and #p.variants > 0 and p.variants or { p.variant }
	if #choices > 0 then
		itemUtil.applyChoices(item, choices)
		item:BuildAndParseRaw()
	end
	local charLevel = build.characterLevel or 1
	local reqLevel = item.requirements and tonumber(item.requirements.level) or 0
	if p.strict and reqLevel > charLevel then
		error(string.format("%s requires character level %d, but the build is level %d. Pick an item at or below level %d, or call set_level first.", item.name or p.name, reqLevel, charLevel, charLevel), 0)
	end
	local r = M.equip_item_raw({ text = item.raw, slot = p.slotName, strict = p.strict })
	local equipped = build.itemsTab.items[r.itemId]
	r.variants = equipped and itemUtil.pickNamesOf(equipped) or array({})
	r.mods = equipped and itemUtil.activeModLines(equipped) or array({})
	return r
end

M.item_db_raw = function(p)
	ensureBuild()
	if not p or not p.name then error("params.db and params.name are required", 0) end
	itemUtil.ensureItemDb()
	local dbItem = itemUtil.dbFor(p.db).list[p.name]
	if not dbItem then error("unknown database item " .. tostring(p.name), 0) end
	return { raw = dbItem.raw or dbItem:BuildRaw() }
end

-- Canonical raw text for the edit dialog.
M.item_raw = function(p)
	ensureBuild()
	local item = build.itemsTab.items[tonumber(p and p.itemId) or -1]
	if not item then error("unknown item id", 0) end
	return { raw = item:BuildRaw() }
end

-- Create a new item from raw text, or replace an existing one (same id keeps
-- every slot assignment pointing at the edited item).
M.item_edit = function(p)
	ensureBuild(p)
	if not p or type(p.text) ~= "string" or p.text == "" then error("params.text is required", 0) end
	local item = new("Item"):Item(p.text)
	if not item.base then error("unrecognised item text (check the base type line)", 0) end
	if p.itemId then
		if not build.itemsTab.items[tonumber(p.itemId)] then error("unknown item id", 0) end
		item.id = tonumber(p.itemId)
	end
	build.itemsTab:AddItem(item, true)
	build.itemsTab:PopulateSlots()
	build.itemsTab:AddUndoState()
	refresh()
	gemUtil.dropUnusableSets(true)
	return { ok = true, itemId = item.id, name = item.name }
end

itemUtil.requireItem, itemUtil.commitItemEdit = nil, nil
do
	local requests = setmetatable({}, { __mode = "k" })
	local drafts = setmetatable({}, { __mode = "k" })
	itemUtil.requireItem = function(p)
		ensureBuild(p)
		if p and p.raw ~= nil then
			if p.itemId ~= nil then error("provide raw or itemId, not both", 0) end
			if not requests[p] then
				if type(p.raw) ~= "string" then error("raw item text is required", 0) end
				requests[p] = itemUtil.resolveItem({ raw = p.raw })
				drafts[requests[p]] = true
			end
			return requests[p]
		end
		local item = build.itemsTab.items[tonumber(p and p.itemId) or -1]
		if not item then error("unknown item id " .. tostring(p and p.itemId), 0) end
		return item
	end
	itemUtil.commitItemEdit = function(item)
		item:BuildAndParseRaw()
		if drafts[item] then return end
		build.itemsTab:PopulateSlots()
		build.itemsTab:AddUndoState()
		refresh()
	end
end

-- ---------------------------------------------------------------------------
-- Crafting: bases, affixes, runes (ItemsTab:CraftItem / UpdateAffixControl)
-- ---------------------------------------------------------------------------

M.craft_bases = function(p)
	local slot = p and p.slot
	if slot then
		ensureBuild()
		if not build.itemsTab.slots[slot] then error("unknown slot " .. tostring(slot), 0) end
	end
	local types, noRare = array({}), array({})
	local bases = {}
	for _, t in ipairs(data.itemBaseTypeList) do
		local list = array({})
		for _, e in ipairs(data.itemBaseLists[t] or {}) do
			-- IsItemValidForSlot reads only these fields, so no full Item is built per base.
			if not slot or build.itemsTab:IsItemValidForSlot({ type = e.base.type, base = e.base, baseName = e.name, rarity = "NORMAL" }, slot) then
				list[#list + 1] = {
					id = e.id or e.name,
					name = e.name,
					label = opt(e.label),
					subType = e.base and opt(e.base.subType) or null,
				}
			end
		end
		if #list > 0 then
			types[#types + 1] = t
			bases[t] = list
			if itemUtil.magicAtMost(data.itemBaseLists[t][1].base) then noRare[#noRare + 1] = t end
		end
	end
	return { types = types, bases = bases, noRare = noRare }
end

-- `itemType` may be a typed list ("Boots: Armour") or its family ("Boots"),
-- which searches every typed list of that family. `baseName` may be a base id, which tells same-named bases apart.
function itemUtil.findBase(itemType, baseName)
	if not itemType or not baseName then error("params.type and params.baseName are required", 0) end
	local want = tostring(baseName):lower()
	local known, named, namedType = false
	for _, t in ipairs(data.itemBaseTypeList) do
		if t == itemType or t:match("^(.-):") == itemType then
			known = true
			for _, e in ipairs(data.itemBaseLists[t] or {}) do
				if e.id == baseName then return e, t end
				if not named and e.name:lower() == want then named, namedType = e, t end
			end
		end
	end
	if named then return named, namedType end
	if not known then error("unknown item type " .. tostring(itemType) .. "; see list_bases", 0) end
	error("unknown base " .. tostring(baseName) .. " in type " .. tostring(itemType) .. "; see list_bases", 0)
end

-- CraftItem's makeItem turns a Rare pick into Magic for these bases.
function itemUtil.magicAtMost(base)
	return base.flask or base.type == "Charm" or base.type == "Tincture" or (base.type == "Jewel" and base.subType == "Charm") or false
end

-- Same construction as CraftItem's makeItem. The item is not added to the
-- build; callers do that, or drop it after reading its affix pool.
-- `range` also sets the roll of ranged implicits (a belt's charm slots), so a
-- perfect item is perfect throughout.
function itemUtil.makeCraftedItem(base, rarity, title, range)
	rarity = rarity or "RARE"
	local item = new("Item"):Item()
	item.name = base.name
	item.base = base.base
	item.baseName = base.name
	item.charmLimit = base.charmLimit
	item.spiritValue = base.spiritValue
	item.buffModLines = {}
	item.enchantModLines = {}
	item.runeModLines = {}
	item.classRequirementModLines = {}
	item.implicitModLines = {}
	item.explicitModLines = {}
	item.scourgeModLines = {}
	item.crucibleModLines = {}
	item.sockets = {}
	item.runes = {}
	item.quality = base.base.quality and 0 or nil
	-- PoE2 sockets hold runes and have no colour; PoE1's come from the socket editor.
	if IS_POE2 and base.base.socketLimit and (base.base.weapon or base.base.armour or base.base.tags.wand or base.base.tags.staff or base.base.tags.sceptre) then
		for _ = 1, base.base.socketLimit do
			table.insert(item.sockets, { group = 0 })
		end
		item.itemSocketCount = #item.sockets
	end
	if itemUtil.magicAtMost(base.base) and rarity == "RARE" then
		rarity = "MAGIC"
	end
	if base.base.type == "Transcendent Limb" then
		rarity = "NORMAL"
	end
	if rarity == "MAGIC" or rarity == "RARE" then
		item.crafted = true
	end
	item.rarity = rarity
	if rarity == "RARE" or rarity == "UNIQUE" then
		item.title = (title and title:match("%S")) and title or "New Item"
	end
	if base.base.implicit then
		local implicitIndex = 1
		for line in base.base.implicit:gmatch("[^\n]+") do
			local modList, extra = modLib.parseMod(line)
			table.insert(item.implicitModLines, { line = line, extra = extra, modList = modList or {}, range = range, modTags = base.base.implicitModTypes and base.base.implicitModTypes[implicitIndex] or {} })
			implicitIndex = implicitIndex + 1
		end
	end
	if base.base.variantList then
		item.variantList = copyTable(base.base.variantList, true)
		item.variant = 1
		item.baseLines = {}
	end
	if base.base.type == "Jewel" and base.base.subType == "Radius" then
		item.jewelRadiusLabel = "Small"
	end
	item:NormaliseQuality()
	item:BuildAndParseRaw()
	return item
end

itemUtil.UNCRAFTABLE_CLUSTER_SKILLS = { affliction_strength = true, affliction_dexterity = true, affliction_intelligence = true }

-- ItemsTab:CraftClusterJewel. The tree reads the skill and node count from these enchants.
function itemUtil.craftClusterJewel(item)
	local cluster = item.clusterJewel
	if not (item.clusterJewelSkill and cluster.skills[item.clusterJewelSkill]) then
		local best
		for id, skill in pairs(cluster.skills) do
			if not itemUtil.UNCRAFTABLE_CLUSTER_SKILLS[id] and (not best or skill.name < cluster.skills[best].name) then best = id end
		end
		item.clusterJewelSkill = best
	end
	item.clusterJewelNodeCount = math.min(math.max(item.clusterJewelNodeCount or cluster.minNodes, cluster.minNodes), cluster.maxNodes)
	wipeTable(item.enchantModLines)
	table.insert(item.enchantModLines, { line = "Adds " .. item.clusterJewelNodeCount .. " Passive Skills", crafted = true })
	if cluster.size == "Large" then
		table.insert(item.enchantModLines, { line = "2 Added Passive Skills are Jewel Sockets", crafted = true })
	elseif cluster.size == "Medium" then
		table.insert(item.enchantModLines, { line = "1 Added Passive Skill is a Jewel Socket", crafted = true })
	end
	table.insert(item.enchantModLines, { line = table.concat(cluster.skills[item.clusterJewelSkill].enchant, "\n"), crafted = true })
	item:BuildAndParseRaw()
end

function itemUtil.clusterTags(item)
	local skill = item.clusterJewel and item.clusterJewelSkill and item.clusterJewel.skills[item.clusterJewelSkill]
	return skill and { [skill.tag] = true } or nil
end

function itemUtil.clusterSkills(item)
	local out = array({})
	for id, skill in pairs(item.clusterJewel.skills) do
		if not itemUtil.UNCRAFTABLE_CLUSTER_SKILLS[id] then out[#out + 1] = { id = id, name = skill.name } end
	end
	table.sort(out, function(a, b) return a.name < b.name end)
	return out
end

function itemUtil.applyClusterChoice(item, skill, passives)
	if not item.clusterJewel then
		if skill ~= nil or passives ~= nil then error(item.baseName .. " is not a cluster jewel", 0) end
		return
	end
	if skill ~= nil then
		local want = tostring(skill):lower()
		local found
		for _, s in ipairs(itemUtil.clusterSkills(item)) do
			if s.id:lower() == want or s.name:lower() == want then found = s.id end
		end
		if not found then
			local names = {}
			for _, s in ipairs(itemUtil.clusterSkills(item)) do names[#names + 1] = s.name end
			error(string.format("no cluster skill %q on %s. Skills: %s", tostring(skill), item.baseName, table.concat(names, ", ")), 0)
		end
		item.clusterJewelSkill = found
	end
	if passives ~= nil then item.clusterJewelNodeCount = tonumber(passives) end
	itemUtil.craftClusterJewel(item)
end

function itemUtil.clusterSummary(item)
	if not item.clusterJewel then return null end
	local ench = array({})
	for _, m in ipairs(item.enchantModLines) do ench[#ench + 1] = m.line end
	return {
		skill = item.clusterJewelSkill,
		skillName = item.clusterJewel.skills[item.clusterJewelSkill].name,
		passives = item.clusterJewelNodeCount,
		minPassives = item.clusterJewel.minNodes,
		maxPassives = item.clusterJewel.maxNodes,
		enchants = ench,
		skills = itemUtil.clusterSkills(item),
	}
end

-- For user equips only: PoB leaves a filled flask or charm slot off, the app switches an empty one on.
function itemUtil.fillSlot(slot, itemId)
	local wasEmpty = (slot.selItemId or 0) == 0
	slot:SetSelItemId(itemId)
	if wasEmpty and itemId ~= 0 and slot.controls and slot.controls.activate then
		slot.active = true
		slot.controls.activate.state = true
		build.itemsTab.activeItemSet[slot.slotName].active = true
	end
end

function itemUtil.equipFirstValid(item, slotName, strict)
	if strict then
		local name = itemUtil.strictSlot(item, slotName)
		if not name then error(string.format("No open slot fits %s%s.", item.name, item.type == "Jewel" and "; allocate a jewel socket first" or ""), 0) end
		if not build.itemsTab:IsItemValidForSlot(item, name) then error(item.baseName .. " does not fit slot " .. name, 0) end
		itemUtil.fillSlot(build.itemsTab.slots[name], item.id)
		return name
	end
	slotName = itemUtil.resolveSlotName(slotName)
	if slotName then
		local slot = build.itemsTab.slots[slotName]
		if not slot then error("unknown slot " .. tostring(slotName), 0) end
		if not build.itemsTab:IsItemValidForSlot(item, slotName) then
			error(item.baseName .. " does not fit slot " .. slotName, 0)
		end
		itemUtil.fillSlot(slot, item.id)
		return slotName
	end
	local slot = itemUtil.firstSlot(item)
	if not slot then return nil end
	itemUtil.fillSlot(slot, item.id)
	return slot.slotName
end

function itemUtil.newCraftedItem(p)
	local item = itemUtil.makeCraftedItem(itemUtil.findBase(p.type, p.baseName), p.rarity, p.title)
	if item.clusterJewel then itemUtil.craftClusterJewel(item) end
	return item
end

M.craft_item = function(p)
	ensureBuild()
	if not p or not p.type or not p.baseName then error("params.type and params.baseName are required", 0) end
	local item = itemUtil.newCraftedItem(p)
	build.itemsTab:AddItem(item, true)
	if p.equip or p.slotName then itemUtil.equipFirstValid(item, p.slotName, p.strict) end
	build.itemsTab:PopulateSlots()
	build.itemsTab:AddUndoState()
	refresh()
	gemUtil.dropUnusableSets(true)
	return { ok = true, itemId = item.id, name = item.name, crafted = item.crafted == true }
end

-- Bases with the numbers that decide between them. `type` may be a typed list
-- ("Boots: Armour") or a family ("Boots"), which covers every typed list of it.
M.list_bases = function(p)
	p = p or {}
	local want = p.type and tostring(p.type) or nil
	local query = p.query and tostring(p.query):lower() or nil
	local limit = tonumber(p.limit) or 60
	local maxLevel = tonumber(p.maxLevel)
	if maxLevel == 0 then maxLevel = nil end
	if not want then
		return { types = strArray(data.itemBaseTypeList), bases = array({}), total = 0 }
	end
	local attrs = nil
	if build and build.calcsTab and build.calcsTab.mainOutput then
		local o = build.calcsTab.mainOutput
		attrs = { str = o.Str or 0, dex = o.Dex or 0, int = o.Int or 0 }
	end
	local out, total, hiddenByLevel = array({}), 0, 0
	for _, t in ipairs(data.itemBaseTypeList) do
		if t == want or t:match("^(.-):") == want then
			for _, e in ipairs(data.itemBaseLists[t] or {}) do
				if not query or e.name:lower():find(query, 1, true) then
					local b = e.base
					local reqLevel = b.req and tonumber(b.req.level) or 0
					if maxLevel and reqLevel > maxLevel then
						hiddenByLevel = hiddenByLevel + 1
					else
						total = total + 1
						if #out < limit then
							local shortBy = null
							if attrs and b.req then
								local miss = {}
								if (tonumber(b.req.str) or 0) > attrs.str then miss[#miss + 1] = string.format("Str %d/%d", attrs.str, tonumber(b.req.str)) end
								if (tonumber(b.req.dex) or 0) > attrs.dex then miss[#miss + 1] = string.format("Dex %d/%d", attrs.dex, tonumber(b.req.dex)) end
								if (tonumber(b.req.int) or 0) > attrs.int then miss[#miss + 1] = string.format("Int %d/%d", attrs.int, tonumber(b.req.int)) end
								if #miss > 0 then shortBy = table.concat(miss, ", ") end
							end
							local row = {
								type = t,
								name = e.name,
								req = b.req and { level = opt(b.req.level), str = opt(b.req.str), dex = opt(b.req.dex), int = opt(b.req.int) } or null,
								short_by = shortBy,
								implicit = opt(b.implicit),
								sockets = opt(b.socketLimit),
							}
							if b.weapon then
								row.weapon = {
									physMin = b.weapon.PhysicalMin,
									physMax = b.weapon.PhysicalMax,
									attackRate = b.weapon.AttackRateBase,
									critChance = b.weapon.CritChanceBase,
									range = opt(b.weapon.Range),
								}
							end
							if b.armour then
								row.armour = { armour = opt(b.armour.Armour), evasion = opt(b.armour.Evasion), energyShield = opt(b.armour.EnergyShield) }
							end
							if e.charmLimit then row.charmSlots = e.charmLimit end
							if e.spiritValue then row.spirit = e.spiritValue end
							out[#out + 1] = row
						end
					end
				end
			end
		end
	end
	if total == 0 and hiddenByLevel == 0 and not data.itemBaseLists[want] then
		error("unknown item type " .. want .. "; valid types: " .. table.concat(data.itemBaseTypeList, ", "), 0)
	end
	return { bases = out, total = total, truncated = total > #out, levelCap = opt(maxLevel), hiddenByLevel = hiddenByLevel }
end

M._affix = {}
M._affix.familyOf = (__mod_families or {})[IS_POE2 and "poe2" or "poe1"] or {}

-- The game rolls one mod per family; PoB's group is only the mod type.
function M._affix.families(mod, modId)
	local g = mod.group or modId
	return M._affix.familyOf[g] or { "group:" .. g }
end

function M._affix.blocked(used, mod, modId)
	for _, f in ipairs(M._affix.families(mod, modId)) do
		if used[f] then return true end
	end
	return false
end

function M._affix.use(used, mod, modId)
	for _, f in ipairs(M._affix.families(mod, modId)) do used[f] = true end
end

-- The affix pool for a base at an item level, one row per mod family with the
-- best tier that can roll. Built on a throwaway item so the spawn-weight and
-- level rules are PoB's own. PoE1's pool also holds Delve, Mercenary and other
-- mods that normal crafting cannot roll; only its Explicit table can.
function itemUtil.affixPool(item, itemLevel, affixType, query)
	local best = {}
	local clusterTags = itemUtil.clusterTags(item)
	for modId, mod in pairs(item.affixes) do
		if mod.type == affixType and (IS_POE2 or item.affixes ~= data.itemMods.Item or data.itemMods.Explicit[modId]) and item:GetModSpawnWeight(mod, clusterTags) > 0 and (mod.level or 1) <= itemLevel then
			local label = table.concat(mod, "/")
			if not query or label:lower():find(query, 1, true) or (mod.group or ""):lower():find(query, 1, true) then
				local g = mod.group or modId
				local cur = best[g]
				if not cur or (mod.level or 0) > cur.level then
					best[g] = { group = g, modId = modId, affix = mod.affix, label = label, level = mod.level or 0, tiers = (cur and cur.tiers or 0) + 1 }
				else
					cur.tiers = cur.tiers + 1
				end
			end
		end
	end
	local out = array({})
	for _, v in pairs(best) do out[#out + 1] = v end
	table.sort(out, function(a, b) return a.group < b.group end)
	return out
end

M.list_affixes = function(p)
	p = p or {}
	local entry = itemUtil.findBase(p.type, p.baseName)
	local item = itemUtil.makeCraftedItem(entry, "RARE", "Pool")
	itemUtil.applyClusterChoice(item, p.clusterSkill, nil)
	local itemLevel = tonumber(p.itemLevel) or (IS_POE2 and 82 or 86)
	item.itemLevel = itemLevel
	local query = p.query and tostring(p.query):lower() or nil
	if not item.affixes then
		return { base = entry.name, itemLevel = itemLevel, prefixes = array({}), suffixes = array({}), prefixLimit = 0, suffixLimit = 0 }
	end
	local prefixes = itemUtil.affixPool(item, itemLevel, "Prefix", query)
	local suffixes = itemUtil.affixPool(item, itemLevel, "Suffix", query)
	-- A filtered view says so, with the full family counts, so a short list is
	-- not mistaken for a small pool.
	return {
		base = entry.name,
		type = entry.base.type,
		itemLevel = itemLevel,
		query = opt(query),
		prefixLimit = item.prefixes and item.prefixes.limit or (item.affixLimit or 6) / 2,
		suffixLimit = item.suffixes and item.suffixes.limit or (item.affixLimit or 6) / 2,
		prefixFamiliesTotal = query and #itemUtil.affixPool(item, itemLevel, "Prefix", nil) or #prefixes,
		suffixFamiliesTotal = query and #itemUtil.affixPool(item, itemLevel, "Suffix", nil) or #suffixes,
		prefixes = prefixes,
		suffixes = suffixes,
		cluster = itemUtil.clusterSummary(item),
	}
end

local function regexNormKey(line)
	return tostring(line or ""):gsub("%(%-?[%d%.]+%-%-?[%d%.]+%)", "#"):gsub("%-?%d+%.?%d*", "#"):lower()
end

local function regexDisplayLine(line, multiTier)
	local s = tostring(line or ""):gsub("%(%-?[%d%.]+%-%-?[%d%.]+%)", "#")
	if multiTier then s = s:gsub("%-?%d+%.?%d*", "#") end
	return s
end

local function regexFirstMax(line)
	local lo, hi = tostring(line or ""):match("%((%-?[%d%.]+)%-(%-?[%d%.]+)%)")
	if hi then return tonumber(hi) or tonumber(lo) or 0 end
	local n = tostring(line or ""):match("%-?%d+%.?%d*")
	return tonumber(n) or 0
end

local function regexExtractNumbers(line)
	local out = array({})
	for num in tostring(line or ""):gmatch("%-?%d+%.?%d*") do
		local v = tonumber(num)
		if v then out[#out + 1] = v end
	end
	return out
end

local function findCraftBase(item, slot)
	local ok, exact, exactType = pcall(itemUtil.findBase, item.base and item.base.type, item.base and item.base.id)
	if ok then return exact, exactType end
	local want = tostring(item.baseName or ""):lower()
	local fallbackEntry, fallbackType
	for _, t in ipairs(data.itemBaseTypeList) do
		for _, e in ipairs(data.itemBaseLists[t] or {}) do
			if e.name:lower() == want then
				if not slot or build.itemsTab:IsItemValidForSlot({ type = e.base.type, base = e.base, baseName = e.name, rarity = "NORMAL" }, slot) then
					return e, t
				end
				if not fallbackEntry then fallbackEntry, fallbackType = e, t end
			end
		end
	end
	return fallbackEntry, fallbackType
end

local function firstBaseForSlot(slot)
	local fallbackEntry, fallbackType
	for _, t in ipairs(data.itemBaseTypeList) do
		for _, e in ipairs(data.itemBaseLists[t] or {}) do
			if build.itemsTab:IsItemValidForSlot({ type = e.base.type, base = e.base, baseName = e.name, rarity = "NORMAL" }, slot) then
				if t:find(":", 1, true) then return e, t end
				if not fallbackEntry then fallbackEntry, fallbackType = e, t end
			end
		end
	end
	return fallbackEntry, fallbackType
end

M.item_regex_pool = function(p)
	ensureBuild()
	p = p or {}
	local slot = p.slot and itemUtil.resolveSlotName(p.slot) or nil
	local equippedItem
	if p.itemId then
		equippedItem = build.itemsTab.items[tonumber(p.itemId)]
	elseif slot and build.itemsTab.slots[slot] then
		local sid = build.itemsTab.slots[slot].selItemId or 0
		if sid ~= 0 then equippedItem = build.itemsTab.items[sid] end
	end

	local entry, itemType
	if p.type and p.baseName then
		entry, itemType = itemUtil.findBase(p.type, p.baseName)
	elseif equippedItem and equippedItem.baseName then
		entry, itemType = findCraftBase(equippedItem, slot)
		if not entry and equippedItem.base then
			entry = { name = equippedItem.baseName, base = equippedItem.base }
			itemType = equippedItem.base.type or equippedItem.type or ""
		end
	elseif slot then
		entry, itemType = firstBaseForSlot(slot)
	end
	if not entry then error("no craftable base found for this slot", 0) end

	local probe = itemUtil.makeCraftedItem(entry, "RARE", "RegexPool")
	if equippedItem and equippedItem.clusterJewel and equippedItem.clusterJewelSkill then
		itemUtil.applyClusterChoice(probe, equippedItem.clusterJewelSkill, nil)
	end
	probe.itemLevel = 100
	local defaultIlvl = IS_POE2 and 82 or 86
	local itemLevel = tonumber(p.itemLevel) or (equippedItem and equippedItem.itemLevel and equippedItem.itemLevel > 0 and equippedItem.itemLevel) or defaultIlvl

	local clusterTags = itemUtil.clusterTags(probe)
	local byKey = {}
	local order = {}
	local seenExplicitModIds = {}

	local function addModToPool(modId, mod, affixType, sourceId, sourceLabel, affixOverride)
		if not mod or #mod == 0 then return end
		local so = {}
		for i, v in ipairs(mod.statOrder or {}) do so[i] = tostring(v) end
		local key = affixType .. ":" .. sourceId .. ":" .. (mod.group or modId) .. ":" .. table.concat(so, ",")
		local fam = byKey[key]
		if not fam then
			fam = {
				id = key,
				affixType = affixType,
				sourceId = sourceId,
				source = sourceLabel,
				group = mod.group or modId,
				sortOrder = (mod.statOrder and mod.statOrder[1]) or 999999,
				tiers = {},
				seenLines = {},
			}
			byKey[key] = fam
			order[#order + 1] = fam
		end
		local lines = strArray(mod)
		local sig = table.concat(lines, "|") .. "@" .. tostring(mod.level or 1)
		if fam.seenLines[sig] then return end
		fam.seenLines[sig] = true
		fam.tiers[#fam.tiers + 1] = {
			modId = modId,
			affix = affixOverride or mod.affix or "",
			level = mod.level or 1,
			lines = lines,
			modTags = mod.modTags,
		}
	end

	for modId, mod in pairs(probe.affixes or {}) do
		if (mod.type == "Prefix" or mod.type == "Suffix")
			and (IS_POE2 or probe.affixes ~= data.itemMods.Item or data.itemMods.Explicit[modId])
			and probe:GetModSpawnWeight(mod, clusterTags) > 0
			and #mod > 0
		then
			seenExplicitModIds[modId] = true
			addModToPool(modId, mod, mod.type, "EXPLICIT", "Explicit")
		end
	end

	-- Discover extra non-explicit pools from PoB's own modifier & implicit sources for this base.
	local availableSources = array({})
	local availableById = {}
	local function registerSource(id, label, kind, rawId)
		if availableById[id] then return end
		local entryInfo = { id = id, label = label, kind = kind, rawId = rawId }
		availableById[id] = entryInfo
		availableSources[#availableSources + 1] = { id = id, label = label }
	end

	if not IS_POE2 and probe.canBeInfluenced then
		registerSource("INFLUENCED", "Influenced", "influenced")
	end

	local popupSources = M._modifierSources(probe, false)
	if type(popupSources) == "table" then
		for _, s in ipairs(popupSources) do
			if s.id ~= "PREFIX" and s.id ~= "SUFFIX" and s.id ~= "CUSTOM" then
				registerSource(s.id, s.label, "popup", s.id)
			end
		end
	end

	local hasCorrupted = false
	for _, mod in pairs(itemUtil.corruptionMods() or {}) do
		if mod.type == "Corrupted" and probe:GetModSpawnWeight(mod) > 0 and #mod > 0 then
			hasCorrupted = true
			break
		end
	end
	if hasCorrupted then
		registerSource("CORRUPTED", "Corrupted", "corrupted")
	end

	local impSources = M._modifierSources(probe, true)
	if type(impSources) == "table" then
		for _, s in ipairs(impSources) do
			if s.id ~= "CUSTOM" and s.id ~= "CORRUPTED" then
				registerSource("IMP:" .. s.id, s.label, "implicit_popup", s.id)
			end
		end
	end

	local requestedSources = {}
	local activeSources = array({})
	if type(p.sources) == "table" then
		for _, sid in ipairs(p.sources) do
			if type(sid) == "string" and availableById[sid] and not requestedSources[sid] then
				requestedSources[sid] = true
				activeSources[#activeSources + 1] = sid
			end
		end
	end

	local EXPLICIT_INFLUENCES = {
		{ key = "shaper", name = "Shaper" },
		{ key = "elder", name = "Elder" },
		{ key = "adjudicator", name = "Warlord" },
		{ key = "basilisk", name = "Hunter" },
		{ key = "crusader", name = "Crusader" },
		{ key = "eyrie", name = "Redeemer" },
	}

	for _, sid in ipairs(activeSources) do
		local src = availableById[sid]
		if src.kind == "influenced" then
			for _, inf in ipairs(EXPLICIT_INFLUENCES) do
				local infProbe = itemUtil.makeCraftedItem(entry, "RARE", "RegexInf")
				infProbe.itemLevel = 100
				infProbe[inf.key] = true
				for modId, mod in pairs(infProbe.affixes or {}) do
					if not seenExplicitModIds[modId]
						and (mod.type == "Prefix" or mod.type == "Suffix")
						and (IS_POE2 or infProbe.affixes ~= data.itemMods.Item or data.itemMods.Explicit[modId])
						and infProbe:GetModSpawnWeight(mod, clusterTags) > 0
						and #mod > 0
					then
						addModToPool(inf.key .. ":" .. modId, mod, mod.type, "INF:" .. inf.key, inf.name)
					end
				end
			end
		elseif src.kind == "corrupted" then
			for modId, mod in pairs(itemUtil.corruptionMods() or {}) do
				if mod.type == "Corrupted" and probe:GetModSpawnWeight(mod) > 0 and #mod > 0 then
					addModToPool(modId, mod, "Implicit", "CORRUPTED", "Corrupted")
				end
			end
		elseif src.kind == "popup" then
			pcall(M._modifierPopup, probe, function(c)
				for idx, modEntry in ipairs(M._modifierList(c, src.rawId, false) or {}) do
					local mod = modEntry.mod
					if mod and #mod > 0 and (src.rawId ~= "DESECRATED" or modEntry.desecratedSpecific) then
						local aType = (mod.type == "Prefix" or mod.type == "Suffix") and mod.type
							or (modEntry.affixType == "Prefix" or modEntry.affixType == "Suffix") and modEntry.affixType
							or "Suffix"
						local affixName = mod.affix
						if modEntry.essence and (not affixName or affixName == "" or affixName == "Essences" or affixName == "of the Essence") then
							affixName = modEntry.essence.name
						end
						local modId = src.rawId .. ":" .. tostring(idx) .. ":" .. tostring(mod.group or "")
						addModToPool(modId, mod, aType, src.id, src.label, affixName)
					end
				end
			end, false)
		elseif src.kind == "implicit_popup" then
			pcall(M._modifierPopup, probe, function(c)
				for idx, modEntry in ipairs(M._modifierList(c, src.rawId, true) or {}) do
					local mod = modEntry.mod
					if mod and #mod > 0 then
						local modId = src.id .. ":" .. tostring(idx) .. ":" .. tostring(mod.group or "")
						addModToPool(modId, mod, "Implicit", src.id, src.label)
					end
				end
			end, true)
		end
	end

	local typeRank = { Prefix = 1, Suffix = 2, Implicit = 3 }
	table.sort(order, function(a, b)
		if a.affixType ~= b.affixType then return (typeRank[a.affixType] or 9) < (typeRank[b.affixType] or 9) end
		local aExp = a.sourceId == "EXPLICIT"
		local bExp = b.sourceId == "EXPLICIT"
		if aExp ~= bExp then return aExp end
		if a.sortOrder ~= b.sortOrder then return a.sortOrder < b.sortOrder end
		if a.source ~= b.source then return a.source < b.source end
		return a.group < b.group
	end)

	local families = array({})
	local modToFamily = {}
	local singleLineIndex = {}
	local multiLineIndex = {}
	for _, fam in ipairs(order) do
		table.sort(fam.tiers, function(a, b)
			if a.level ~= b.level then return a.level > b.level end
			local ma, mb = regexFirstMax(a.lines[1]), regexFirstMax(b.lines[1])
			if ma ~= mb then return ma > mb end
			return a.modId > b.modId
		end)
		local multiTier = #fam.tiers > 1
		local top = fam.tiers[1]
		local normLines = array({})
		for _, l in ipairs(top.lines) do
			normLines[#normLines + 1] = regexDisplayLine(l, multiTier)
		end
		local tiersOut = array({})
		for idx, t in ipairs(fam.tiers) do
			tiersOut[#tiersOut + 1] = {
				modId = t.modId,
				tier = idx,
				affix = t.affix,
				level = t.level,
				lines = t.lines,
			}
			modToFamily[t.modId] = { familyId = fam.id, tier = idx }
		end
		local outFam = {
			id = fam.id,
			affixType = fam.affixType,
			source = fam.source,
			group = fam.group,
			template = table.concat(normLines, " / "),
			lines = normLines,
			tags = strArray(top.modTags or {}),
			tiers = tiersOut,
		}
		families[#families + 1] = outFam
		if #top.lines == 1 then
			local nk = regexNormKey(top.lines[1])
			if not singleLineIndex[nk] then singleLineIndex[nk] = outFam end
		else
			for _, l in ipairs(top.lines) do
				local nk = regexNormKey(l)
				if not multiLineIndex[nk] then multiLineIndex[nk] = outFam end
			end
		end
	end

	local implicits = array({})
	if entry.base and entry.base.implicit then
		for line in entry.base.implicit:gmatch("[^\n]+") do
			if line:match("%S") then implicits[#implicits + 1] = line end
		end
	end

	local equippedOut = null
	if equippedItem then
		local matchedMods = array({})
		local seenFam = {}
		if equippedItem.crafted and equippedItem.affixes then
			for _, tbl in ipairs({ "prefixes", "suffixes" }) do
				for _, slotMod in ipairs(equippedItem[tbl] or {}) do
					if slotMod.modId and slotMod.modId ~= "None" and modToFamily[slotMod.modId] then
						local info = modToFamily[slotMod.modId]
						local modObj = equippedItem.affixes[slotMod.modId]
						local rendered = modObj and M._affix.render(modObj, slotMod.range or 0.5) or slotMod.modId
						seenFam[info.familyId] = true
						matchedMods[#matchedMods + 1] = {
							line = rendered,
							familyId = info.familyId,
							modId = slotMod.modId,
							tier = info.tier,
							values = regexExtractNumbers(rendered),
						}
					end
				end
			end
		end
		local function scanEquippedLines(lineList, includeUnmatched)
			for _, ml in ipairs(lineList or {}) do
				local text = ml.line or ""
				if text ~= "" then
					local nk = regexNormKey(text)
					local fam = singleLineIndex[nk] or multiLineIndex[nk]
					if fam and not seenFam[fam.id] then
						seenFam[fam.id] = true
						local vals = regexExtractNumbers(text)
						local matchedModId, matchedTier = null, null
						if #vals > 0 then
							for _, t in ipairs(fam.tiers) do
								local lo, hi = (t.lines[1] or ""):match("%((%-?[%d%.]+)%-(%-?[%d%.]+)%)")
								if lo and hi then
									local nlo, nhi = tonumber(lo), tonumber(hi)
									if nlo and nhi and vals[1] >= nlo and vals[1] <= nhi then
										matchedModId, matchedTier = t.modId, t.tier
										break
									end
								end
							end
						end
						matchedMods[#matchedMods + 1] = {
							line = text,
							familyId = fam.id,
							modId = matchedModId,
							tier = matchedTier,
							values = vals,
						}
					elseif not fam and includeUnmatched then
						matchedMods[#matchedMods + 1] = {
							line = text,
							familyId = null,
							modId = null,
							tier = null,
							values = regexExtractNumbers(text),
						}
					end
				end
			end
		end
		scanEquippedLines(equippedItem.explicitModLines, true)
		scanEquippedLines(equippedItem.implicitModLines, false)
		equippedOut = {
			itemId = equippedItem.id,
			name = equippedItem.name or "",
			rarity = equippedItem.rarity or "NORMAL",
			baseName = equippedItem.baseName or "",
			itemLevel = equippedItem.itemLevel and equippedItem.itemLevel > 0 and equippedItem.itemLevel or null,
			raw = equippedItem.raw or "",
			mods = matchedMods,
		}
	end

	return {
		game = IS_POE2 and "poe2" or "poe1",
		baseName = entry.name,
		baseId = entry.id or entry.base.id or entry.name,
		itemType = itemType or (entry.base and entry.base.type) or "",
		itemClass = (entry.base and entry.base.type) or "",
		itemLevel = itemLevel,
		magicOnly = itemUtil.magicAtMost(entry.base) and true or false,
		availableSources = availableSources,
		activeSources = activeSources,
		implicits = implicits,
		families = families,
		equipped = equippedOut,
	}
end

-- Resolve one requested affix to a mod id: an exact id, a family name
-- (Strength, IncreasedLife, LocalIncreasedPhysicalDamagePercent), or a
-- substring of the mod text. Family and text matches take the best tier the
-- item level allows.
function itemUtil.resolveAffix(item, itemLevel, affixType, want, usedFamilies, usedTags)
	want = tostring(want)
	local exact = item.affixes[want]
	if exact and exact.type == affixType then
		if M._affix.blocked(usedFamilies, exact, want) then
			error(string.format("%s cannot roll beside a mod of the same family already on the item", want), 0)
		end
		return want, exact
	end
	local lw = want:lower()
	-- An affix name ("Merciless", "of the Vampire") names a tier; the family
	-- it belongs to is what the caller wants, at the best tier that rolls.
	local wantGroup
	for _, mod in pairs(item.affixes) do
		if mod.type == affixType and (mod.affix or ""):lower() == lw then wantGroup = mod.group break end
	end
	local bestId, bestMod, blockedHit
	local families = {}
	local clusterTags = itemUtil.clusterTags(item)
	for modId, mod in pairs(item.affixes) do
		if mod.type == affixType and (IS_POE2 or item.affixes ~= data.itemMods.Item or data.itemMods.Explicit[modId]) and item:GetModSpawnWeight(mod, clusterTags) > 0 and (mod.level or 1) <= itemLevel then
			local g = mod.group or modId
			families[g] = true
			local label = table.concat(mod, "/")
			local hit = g:lower() == lw or g == wantGroup or label:lower():find(lw, 1, true) ~= nil
			if hit and (M._affix.blocked(usedFamilies, mod, modId) or item:GetModSpawnWeight(mod, usedTags) <= 0) then
				blockedHit = true
			elseif hit and (not bestMod or (mod.level or 0) > (bestMod.level or 0)) then
				bestId, bestMod = modId, mod
			end
		end
	end
	if not bestMod then
		local names = {}
		for g in pairs(families) do names[#names + 1] = g end
		table.sort(names)
		local used = blockedHit and " (a mod already on the item excludes it)" or ""
		error(string.format("no %s matching %q rolls on %s at item level %d%s. %s families that do: %s",
			affixType:lower(), want, item.baseName, itemLevel, used, affixType, table.concat(names, ", ")), 0)
	end
	return bestId, bestMod
end

-- One call builds a rare from a base and a list of wanted mods, using PoB's
-- own affix tables so every line is a real mod at a real tier. `range` is the
-- roll within each tier: 1 is perfect, 0.5 is the middle.
M.craft_rare = function(p)
	ensureBuild()
	p = p or {}
	local entry = itemUtil.findBase(p.type, p.baseName)
	local range = tonumber(p.range)
	if range == nil then range = 1 end
	range = math.max(0, math.min(1, range))
	local item = itemUtil.makeCraftedItem(entry, "RARE", p.title, range)
	if not item.affixes then error(entry.name .. " cannot carry affixes", 0) end
	itemUtil.applyClusterChoice(item, p.clusterSkill, p.clusterPassives)
	local itemLevel = tonumber(p.itemLevel) or (IS_POE2 and 82 or 86)
	item.itemLevel = itemLevel
	local chosen = array({})
	local usedFamilies, usedTags = {}, itemUtil.clusterTags(item) or {}
	for _, spec in ipairs({ { "prefixes", "Prefix" }, { "suffixes", "Suffix" } }) do
		local tableName, affixType = spec[1], spec[2]
		local wants = p[tableName] or {}
		local limit = item[tableName].limit or (item.affixLimit / 2)
		if #wants > limit then
			error(string.format("%s takes at most %d %s", entry.name, limit, tableName), 0)
		end
		for i, want in ipairs(wants) do
			local modId, mod = itemUtil.resolveAffix(item, itemLevel, affixType, want, usedFamilies, usedTags)
			M._affix.use(usedFamilies, mod, modId)
			for _, tag in ipairs(mod.tags or {}) do usedTags[tag] = true end
			item[tableName][i] = { modId = modId, range = range }
			chosen[#chosen + 1] = { slot = affixType, modId = modId, group = opt(mod.group), level = opt(mod.level), text = table.concat(mod, "/") }
		end
	end
	item:Craft()
	if type(p.runes) == "table" and item.itemSocketCount and item.itemSocketCount > 0 then
		local valid = {}
		for _, r in ipairs(build.itemsTab:GetValidRunesForItem(item)) do valid[r.name:lower()] = r.name end
		for i, name in ipairs(p.runes) do
			if i > item.itemSocketCount then break end
			local real = valid[tostring(name):lower()]
			if not real then error("rune " .. tostring(name) .. " does not fit " .. entry.name, 0) end
			item.runes[i] = real
		end
		item:UpdateRunes()
	end
	item:BuildAndParseRaw()
	local charLevel = build.characterLevel or 1
	local reqLevel = item.requirements and tonumber(item.requirements.level) or 0
	if p.strict and p.equip ~= false and reqLevel > charLevel then
		error(string.format("%s requires character level %d (base %s, ilvl %d), but the build is level %d. Pick a lower-level base from list_bases or a lower item_level.", item.name or entry.name, reqLevel, entry.name, itemLevel, charLevel), 0)
	end
	build.itemsTab:AddItem(item, true)
	local slotName
	if p.equip ~= false then slotName = itemUtil.equipFirstValid(item, p.slot, p.strict) end
	build.itemsTab:PopulateSlots()
	build.itemsTab:AddUndoState()
	refresh()
	gemUtil.dropUnusableSets(true)
	local reqWarn = array({})
	local o = build.calcsTab and build.calcsTab.mainOutput or {}
	if item.requirements then
		if (tonumber(item.requirements.str) or 0) > (o.Str or 0) then
			reqWarn[#reqWarn + 1] = string.format("requires %d Str (have %d)", tonumber(item.requirements.str), o.Str or 0)
		end
		if (tonumber(item.requirements.dex) or 0) > (o.Dex or 0) then
			reqWarn[#reqWarn + 1] = string.format("requires %d Dex (have %d)", tonumber(item.requirements.dex), o.Dex or 0)
		end
		if (tonumber(item.requirements.int) or 0) > (o.Int or 0) then
			reqWarn[#reqWarn + 1] = string.format("requires %d Int (have %d)", tonumber(item.requirements.int), o.Int or 0)
		end
	end
	local lines = array({})
	for _, m in ipairs(item.explicitModLines) do lines[#lines + 1] = m.line end
	return {
		ok = true,
		itemId = item.id,
		name = item.name,
		base = entry.name,
		slot = opt(slotName),
		itemLevel = itemLevel,
		requirements = { level = opt(item.requirements.level), str = opt(item.requirements.str), dex = opt(item.requirements.dex), int = opt(item.requirements.int) },
		requirementWarnings = #reqWarn > 0 and reqWarn or nil,
		affixes = chosen,
		mods = lines,
		cluster = itemUtil.clusterSummary(item),
		raw = item.raw,
	}
end

function itemUtil.affixSlotOptions(item, affixType, tableName, outputIndex)
	local extraTags, excludeFamilies = {}, {}
	local rareLikeUnique = not IS_POE2 and item.rareLikeUnique
	local allowDuplicateGroups = rareLikeUnique and rareLikeUnique.allowDuplicateGroups
	if rareLikeUnique and rareLikeUnique.ignoreModType and tableName == "prefixes" then affixType = nil end
	for _, tbl in ipairs({ "prefixes", "suffixes" }) do
		for index = 1, (item[tbl].limit or (item.affixLimit / 2)) do
			if index ~= outputIndex or tbl ~= tableName then
				local modId = item[tbl][index] and item[tbl][index].modId
				local mod = item.affixes[modId]
				if mod then
					if mod.group and not allowDuplicateGroups then M._affix.use(excludeFamilies, mod, modId) end
					for _, tag in ipairs(mod.tags or {}) do extraTags[tag] = true end
				end
			end
		end
	end
	if item.clusterJewel and item.clusterJewelSkill then
		local skill = item.clusterJewel.skills[item.clusterJewelSkill]
		if skill then extraTags[skill.tag] = true end
	end
	local affixList = {}
	local retainedAffixes = {}
	local selected = item[tableName][outputIndex] and item[tableName][outputIndex].modId
	for modId, mod in pairs(item.affixes) do
		if (not affixType or mod.type == affixType) and not M._affix.blocked(excludeFamilies, mod, modId) then
			if IS_POE2 then
				if item:GetModSpawnWeight(mod, extraTags) > 0 then affixList[#affixList + 1] = modId end
			elseif not item:CheckIfModIsDelve(mod) then
				if item:CanHaveMod(mod, extraTags) then
					affixList[#affixList + 1] = modId
				elseif modId == selected then
					affixList[#affixList + 1] = modId
					retainedAffixes[modId] = true
				end
			end
		end
	end
	table.sort(affixList, function(a, b)
		local modA = item.affixes[a]
		local modB = item.affixes[b]
		for i = 1, math.max(#modA, #modB) do
			if not modA[i] then
				return true
			elseif not modB[i] then
				return false
			elseif modA.statOrder[i] ~= modB.statOrder[i] then
				return modA.statOrder[i] < modB.statOrder[i]
			end
		end
		if IS_POE2 then return modA.level > modB.level end
		if modA.level ~= modB.level then return modA.level < modB.level end
		return a < b
	end)
	local opts = array({})
	local lastSeries
	local separateJewels = IS_POE2 and item.type == "Jewel" and item.base.subType ~= "Abyss"
	for _, modId in ipairs(affixList) do
		local mod = item.affixes[modId]
		if separateJewels or not lastSeries or not tableDeepEquals(lastSeries.statOrder, mod.statOrder) then
			local label = table.concat(mod, "/")
			if separateJewels and item.baseName:find("Time%-Lost") then
				label = label:gsub(" Passive Skills in Radius also grant", ":")
			end
			lastSeries = { id = modId, label = label, modIds = array({}), statOrder = mod.statOrder }
			opts[#opts + 1] = lastSeries
		end
		if retainedAffixes[modId] and item.clusterJewel then lastSeries.label = "[Retained] " .. lastSeries.label end
		if IS_POE2 and not separateJewels then
			table.insert(lastSeries.modIds, 1, modId)
		else
			lastSeries.modIds[#lastSeries.modIds + 1] = modId
		end
		if #lastSeries.modIds == 2 then
			lastSeries.label = lastSeries.label:gsub("%(%-?[%d%.]+%-%-?[%d%.]+%)", "#"):gsub("%-?%d+%.?%d*", "#")
		end
	end
	for _, series in ipairs(opts) do
		series.statOrder = nil
	end
	return opts
end

function M._affix.render(mod, range)
	local lines = {}
	local ranges = itemLib.getModLineRanges and itemLib.getModLineRanges(mod, range)
	for i, line in ipairs(mod) do lines[#lines + 1] = itemLib.applyRange(line, ranges and ranges[i] or range) end
	return table.concat(lines, "/")
end

function M._affix.resolveSlot(item, p)
	if not item.crafted or not item.affixes then error("only crafted magic/rare items expose affixes", 0) end
	local tableName = p.table == "suffixes" and "suffixes" or "prefixes"
	local index = tonumber(p.index) or 1
	local limit = item[tableName].limit or (item.affixLimit / 2)
	if index % 1 ~= 0 or index < 1 or index > limit then error("affix index out of range", 0) end
	return tableName, index
end

M.item_affixes = function(p, selectedRolls)
	ensureBuild()
	local item = itemUtil.requireItem(p)
	if not item.crafted or not item.affixes then
		return { crafted = false, prefixes = array({}), suffixes = array({}) }
	end
	local function slots(tableName, affixType)
		local limit = item[tableName].limit or (item.affixLimit / 2)
		local out = array({})
		for i = 1, limit do
			local cur = item[tableName][i] or { modId = "None" }
			local curMod = item.affixes[cur.modId]
			local defaultRange = main.defaultItemAffixQuality or 0.5
			local rollRange = cur.range or defaultRange
			local sliderRange = type(rollRange) == "table" and (rollRange[1] or defaultRange) or rollRange
			local options = itemUtil.affixSlotOptions(item, affixType, tableName, i)
			local rolls
			for _, series in ipairs(options) do
				for _, modId in ipairs(series.modIds) do
					if modId == cur.modId then
						local cached = selectedRolls and selectedRolls.table == tableName and selectedRolls.index == i
							and selectedRolls.seriesId == series.id and selectedRolls.tiers
						rolls = { seriesId = series.id, tiers = cached or M._affix.rollTiers(item, tableName, i, series.id, options) }
						break
					end
				end
				if rolls then break end
			end
			out[#out + 1] = {
				index = i,
				modId = cur.modId,
				range = sliderRange,
				rangeIsTable = type(rollRange) == "table",
				label = curMod and table.concat(curMod, "/") or null,
				value = curMod and M._affix.render(curMod, rollRange) or null,
				affix = curMod and opt(curMod.affix) or null,
				options = options,
				rolls = rolls or null,
			}
		end
		return out
	end
	return {
		crafted = true,
		affixLimit = item.affixLimit,
		prefixes = slots("prefixes", "Prefix"),
		suffixes = slots("suffixes", "Suffix"),
	}
end

function M._affix.rollTiers(item, tableName, index, seriesId, options)
	if type(seriesId) ~= "string" or seriesId == "" then error("affix series required", 0) end
	options = options or itemUtil.affixSlotOptions(item, tableName == "suffixes" and "Suffix" or "Prefix", tableName, index)
	local series
	for _, option in ipairs(options) do
		if option.id == seriesId then series = option; break end
	end
	if not series then error("affix series is not compatible with this item", 0) end
	local tiers = series.modIds
	local out = array({})
	local function flipRange(modA, modB)
		local function bounds(mod)
			for _, line in ipairs(mod) do
				local min, max = line:match("%((%d[%d%.]*)%-(%d[%d%.]*)%)")
				if min then return tonumber(min), tonumber(max) end
			end
		end
		local minA, maxA = bounds(modA)
		local minB, maxB = bounds(modB)
		if not minA or not minB then return false end
		if minA % 1 ~= 0 or maxA % 1 ~= 0 or minB % 1 ~= 0 or maxB % 1 ~= 0 then return false end
		return minA < minB and minA + 1 == maxB or minA >= minB and minA - 1 == maxB
	end
	for tierIndex, modId in ipairs(tiers) do
		local mod = item.affixes[modId]
		local steps = array({})
		local hasRange = table.concat(mod, "/"):match("%(%-?[%d%.]+%-%-?[%d%.]+%)") ~= nil
		local lastValue
		local prior, nextTier = tiers[tierIndex - 1], tierIndex + 1 < #tiers and tiers[tierIndex + 1] or nil
		local flip = prior and flipRange(item.affixes[prior], mod)
			or not prior and nextTier and flipRange(mod, item.affixes[nextTier]) or false
		for percent = 0, hasRange and 100 or 0 do
			local range = hasRange and (flip and 1 - percent / 100 or percent / 100) or 0.5
			local value = M._affix.render(mod, range)
			if value ~= lastValue then
				steps[#steps + 1] = { position = hasRange and percent or 50, range = range, value = value }
				lastValue = value
			end
		end
		if hasRange then
			for stepIndex, step in ipairs(steps) do
				local nextStart = steps[stepIndex + 1] and steps[stepIndex + 1].position or 101
				step.position = math.floor((step.position + nextStart - 1) / 2)
			end
		end
		out[#out + 1] = { modId = modId, affix = opt(mod.affix), tier = #tiers - tierIndex + 1, flipped = flip, steps = steps }
	end
	return out, series
end

function M._affix.chooseRoll(tiers, fraction)
	if type(fraction) ~= "number" or fraction ~= fraction or fraction < 0 or fraction > 1 then
		error("invalid affix position", 0)
	end
	if #tiers == 0 then error("affix series has no tiers", 0) end
	local position = fraction * #tiers
	local tierIndex = math.min(#tiers, math.max(1, math.ceil(position)))
	local tier = tiers[tierIndex]
	local range = position - tierIndex + 1
	return tier.modId, tier.flipped and 1 - range or range
end

M.item_affix_rolls = function(p)
	ensureBuild()
	local item = itemUtil.requireItem(p)
	local tableName, index = M._affix.resolveSlot(item, p)
	local tiers = M._affix.rollTiers(item, tableName, index, p.seriesId)
	return { tiers = tiers }
end

function M._affix.applyEdit(item, tableName, index, modId, range, series)
	modId = modId or "None"
	local valid = modId == "None"
	local options = series and { series } or itemUtil.affixSlotOptions(item, tableName == "suffixes" and "Suffix" or "Prefix", tableName, index)
	for _, option in ipairs(options) do
		for _, optionId in ipairs(option.modIds) do
			if optionId == modId then valid = true; break end
		end
		if valid then break end
	end
	if not valid then error("affix is not compatible with this item", 0) end
	if range ~= nil and (type(range) ~= "number" or range < 0 or range > 1) then error("invalid affix roll", 0) end
	local old = item[tableName][index] or {}
	local affix = { modId = modId, range = tonumber(range) or (main.defaultItemAffixQuality or 0.5) }
	for _, flag in ipairs(itemLib.affixFlags or { "fractured" }) do affix[flag] = old[flag] end
	item[tableName][index] = affix
	itemUtil.recraft(item)
	itemUtil.commitItemEdit(item)
end

M.item_runes = function(p)
	ensureBuild()
	local item = itemUtil.requireItem(p)
	local sockets = item.itemSocketCount or 0
	local runes = array({})
	for i = 1, sockets do
		runes[i] = item.runes and item.runes[i] or "None"
	end
	local options = array({})
	if sockets > 0 then
		for _, r in ipairs(build.itemsTab:GetValidRunesForItem(item)) do
			options[#options + 1] = {
				name = r.name,
				label = opt(r.label),
				lines = strArray(r.lines),
				req = opt(r.req),
				type = opt(r.type),
				limit = opt(r.limit),
			}
		end
	end
	return { socketCount = sockets, runes = runes, options = options }
end

M.set_item_rune = function(p)
	ensureBuild()
	local item = itemUtil.requireItem(p)
	local index = tonumber(p and p.index)
	if not index or index % 1 ~= 0 or index < 1 or index > (item.itemSocketCount or 0) then error("rune index out of range", 0) end
	local valid = false
	for _, rune in ipairs(build.itemsTab:GetValidRunesForItem(item)) do
		if rune.name == (p.name or "None") then valid = true; break end
	end
	if not valid then error("rune is not compatible with this item", 0) end
	item.runes[index] = p.name or "None"
	item:UpdateRunes()
	itemUtil.commitItemEdit(item)
	return M.item_runes(p)
end

function itemUtil.bodyRune(p)
	local slot = IS_POE2 and build.itemsTab.runeSlots[p and p.slot or ""]
	if not slot or not itemUtil.slotShown(slot) then error("no body rune socket called " .. tostring(p and p.slot) .. "; the sockets need Runic Meridians allocated", 0) end
	for _, rune in ipairs(slot.list) do
		if rune.name == (p.name or "None") then return slot, rune end
	end
	error("rune does not fit this socket", 0)
end

M.body_runes = function()
	ensureBuild()
	local slots = array({})
	for _, name in ipairs(IS_POE2 and build.itemsTab.runeSlotOrder or {}) do
		local slot = build.itemsTab.runeSlots[name]
		if itemUtil.slotShown(slot) then
			local options = array({})
			for _, rune in ipairs(slot.list) do
				local lines = array({})
				for _, line in ipairs(rune.lines) do
					if not line:find("^Bonded:") then lines[#lines + 1] = line end
				end
				options[#options + 1] = { name = rune.name, lines = lines }
			end
			local gear, index = name:match("^(.-) Rune #(%d+)$")
			slots[#slots + 1] = { slot = name, gear = gear, index = tonumber(index), rune = slot:GetSelValue().name, options = options }
		end
	end
	return { slots = slots }
end

M.set_body_rune = function(p)
	ensureBuild()
	local slot, rune = itemUtil.bodyRune(p)
	slot:SelByValue(rune.name, "name")
	build.itemsTab.activeItemSet[p.slot].runeName = rune.name
	build.itemsTab:AddUndoState()
	refresh()
	return M.body_runes()
end

M.body_rune_tooltip = function(p)
	ensureBuild()
	local slot, rune = itemUtil.bodyRune(p)
	local tt = new("Tooltip"):Tooltip()
	slot.tooltipFunc(tt, "HOVER", nil, rune)
	return tooltipPayload(tt)
end

-- Catalysts (rings/amulets): same list and defaults as ItemsTab's dropdown.
itemUtil.catalystNames = {
	"Flesh (Life)", "Neural (Mana)", "Carapace (Defense)", "Uul-Netol's (Physical)",
	"Xoph's (Fire)", "Tul's (Cold)", "Esh's (Lightning)", "Chayula's (Chaos)",
	"Reaver (Attack)", "Sibilant (Caster)", "Skittering (Speed)", "Adaptive (Attribute)",
	"Necrotic (Minion)",
}

M.set_item_props = function(p)
	ensureBuild()
	local item = itemUtil.requireItem(p)
	if p.quality ~= nil and item.base and (item.base.quality or (not IS_POE2 and (item.base.weapon or item.base.armour or item.base.flask or item.base.tincture))) then
		item.quality = math.max(0, math.min(tonumber(p.quality) or 0, 50))
	end
	if p.itemLevel ~= nil then
		item.itemLevel = math.max(1, math.min(tonumber(p.itemLevel) or 1, 100))
	end
	if p.corrupted ~= nil then
		item.corrupted = p.corrupted == true
	end
	if p.catalyst ~= nil then
		item.catalyst = math.max(0, math.min(tonumber(p.catalyst) or 0, #itemUtil.catalystNames))
		if item.catalyst > 0 and not item.catalystQuality then
			item.catalystQuality = item.name:match("Breach Ring") and 50 or 20
		end
	end
	if p.catalystQuality ~= nil then
		item.catalystQuality = math.max(0, math.min(tonumber(p.catalystQuality) or 0, 100))
	end
	itemUtil.commitItemEdit(item)
	return { ok = true }
end

function itemUtil.variantInfo(item)
	local picks, versions = array({}), itemUtil.versionCount(item)
	local function range(from, to)
		local out = array({})
		for i = from, to do out[#out + 1] = i end
		return out
	end
	if versions > 0 then picks[1] = { value = item.selectedVersion, options = range(1, versions) } end
	for _, slot in ipairs(itemUtil.variantSlots(item)) do
		local options
		if slot.group then
			options = array({})
			for i, idx in ipairs(item:GetVariantGroupOptions(slot.group, true)) do options[i] = idx + versions end
		else
			options = range(versions + 1, versions + #item.variantList)
		end
		picks[#picks + 1] = { value = slot.value and slot.value + versions or null, options = options }
	end
	return { names = strArray(itemUtil.choiceNames(item)), picks = picks, bases = itemUtil.baseChoices(item) }
end

-- Only database uniques carry the list, so a pasted or imported one gets it from PoB's crafts here.
function itemUtil.baseChoices(item)
	local source = item
	if not (item.baseList and #item.baseList > 1) then
		if not (IS_POE2 and item.rarity == "UNIQUE" and data.runeforgingCrafts[item.baseName]) then return null end
		source = new("Item"):Item(item:BuildRaw())
		itemLib.addRuneforgingBaseVariants(source)
	end
	if not (source.baseList and #source.baseList > 1) then return null end
	return { value = source.selectedBase or 1, names = strArray(source.baseList) }
end

M.set_item_base_choice = function(p)
	local item = itemUtil.requireItem(p)
	local choices, value = itemUtil.baseChoices(item), tonumber(p.value)
	if choices == null or not choices.names[value] then error("unknown base", 0) end
	if not (item.baseList and #item.baseList > 1) then itemLib.addRuneforgingBaseVariants(item) end
	item.selectedBase = value
	item:NormaliseVariantSelections()
	itemUtil.commitItemEdit(item)
	return itemUtil.variantInfo(item)
end

function itemUtil.sanctifyInfo(item)
	local lines = array({})
	for _, section in ipairs({ "implicit", "explicit" }) do
		for index, mod in ipairs(item[section .. "ModLines"]) do
			local range = mod.range or main.defaultItemAffixQuality or 1
			local rolled = itemLib.applyRange(mod.line, range, mod.valueScalar or 1)
			if not mod.enchant and not mod.rune and not mod.line:find("^Grants Skill") and itemLib.applyRange(mod.line, range, mod.valueScalar or 1, 2) ~= rolled then
				lines[#lines + 1] = { section = section, index = index, line = rolled, current = mod.corruptedRange or 1 }
			end
		end
	end
	return { available = IS_POE2 and item.rarity == "RARE" and not item.corrupted and not item.mirrored,
		sanctified = item.sanctified == true, lines = lines }
end

M.sanctify_item = function(p)
	local item = itemUtil.requireItem(p)
	local info = itemUtil.sanctifyInfo(item)
	if not info.available then error("only a rare item that is not corrupted or mirrored can be sanctified", 0) end
	local known = {}
	for _, line in ipairs(info.lines) do known[line.section .. line.index] = item[line.section .. "ModLines"][line.index] end
	for _, roll in ipairs(p.rolls or {}) do
		if not known[tostring(roll.section) .. tostring(roll.index)] or type(roll.value) ~= "number" or roll.value < 0.78 or roll.value > 1.22 then
			error("invalid sanctified roll", 0)
		end
	end
	for _, line in pairs(known) do line.corruptedRange = nil end
	item.sanctified = not p.remove or nil
	if not p.remove then
		for _, roll in ipairs(p.rolls or {}) do
			known[roll.section .. roll.index].corruptedRange = roll.value ~= 1 and roll.value or nil
		end
	end
	itemUtil.commitItemEdit(item)
	return { ok = true }
end

-- PoB's Craft() rebuilds the affix lines and drops their sanctified or corrupted rolls.
function itemUtil.recraft(item)
	local rolls = {}
	local function key(line) return (line:gsub("[%d%.]+", "#")) end
	for _, mod in ipairs(item.explicitModLines) do
		if mod.corruptedRange then rolls[key(mod.line)] = mod.corruptedRange end
	end
	item:Craft()
	for _, mod in ipairs(item.explicitModLines) do mod.corruptedRange = mod.corruptedRange or rolls[key(mod.line)] end
end

function itemUtil.vaalMods()
	local out = {}
	for modId, mod in pairs(data.itemMods.Exclusive or {}) do
		if isValueInArray(mod.modTags or {}, "mutatedunique_vaal") and #mod > 0 and mod[1]:find("%a") then out[modId] = mod end
	end
	return out
end

M.item_variants = function(p)
	ensureBuild()
	return itemUtil.variantInfo(itemUtil.requireItem(p))
end

-- params: { itemId, picks = { versions or variants: index, name or a substring } } or { itemId, pick, value } to change one pick.
M.set_item_variant = function(p)
	ensureBuild()
	local item = itemUtil.requireItem(p)
	if p.pick ~= nil then
		local versions, value = itemUtil.versionCount(item), tonumber(p.value)
		local at = tonumber(p.pick) - (versions > 0 and 1 or 0)
		local slot = itemUtil.variantSlots(item)[at]
		if not value or value < 1 or value > itemUtil.choiceCount(item) or (at > 0 and value <= versions) then error("unknown variant", 0) end
		if at == 0 then item.selectedVersion = value
		elseif not slot then error("unknown variant pick", 0)
		elseif slot.group then item.variantGroupSelections[slot.group] = value - versions
		else item[slot.field] = value - versions end
		if versions > 0 or itemUtil.usesGroups(item) then item:NormaliseVariantSelections() end
	else
		itemUtil.applyChoices(item, type(p.picks) == "table" and p.picks or {}, true)
	end
	itemUtil.commitItemEdit(item)
	return itemUtil.variantInfo(item)
end

-- ---------------------------------------------------------------------------
-- PoE1 item shape: influence, sockets and links, and cluster jewel crafting.
-- PoE2 items have none of these, so every reader reports what the item can
-- take and the UI shows only what comes back.
-- ---------------------------------------------------------------------------

itemUtil.INFLUENCES = {
	{ key = "shaper", name = "Shaper" },
	{ key = "elder", name = "Elder" },
	{ key = "adjudicator", name = "Warlord" },
	{ key = "basilisk", name = "Hunter" },
	{ key = "crusader", name = "Crusader" },
	{ key = "eyrie", name = "Redeemer" },
	{ key = "cleansing", name = "Searing Exarch" },
	{ key = "tangle", name = "Eater of Worlds" },
}

itemUtil.SOCKET_COLOURS = { "R", "G", "B", "W", "A" }

M.item_shape = function(p)
	ensureBuild()
	local item = itemUtil.requireItem(p)
	local influences = array({})
	for _, inf in ipairs(itemUtil.INFLUENCES) do
		influences[#influences + 1] = { key = inf.key, name = inf.name, on = item[inf.key] == true }
	end
	local sockets = array({})
	for _, sock in ipairs(item.sockets or {}) do
		sockets[#sockets + 1] = { colour = sock.color, group = sock.group or 0 }
	end
	local cluster = null
	if item.clusterJewel then
		local skills = array({})
		for id, skill in pairs(item.clusterJewel.skills or {}) do
			skills[#skills + 1] = { id = id, name = skill.name or id }
		end
		table.sort(skills, function(a, b) return a.name < b.name end)
		cluster = {
			skills = skills,
			skill = opt(item.clusterJewelSkill),
			nodeCount = item.clusterJewelNodeCount or item.clusterJewel.maxNodes,
			minNodes = item.clusterJewel.minNodes,
			maxNodes = item.clusterJewel.maxNodes,
		}
	end
	return {
		canBeInfluenced = item.canBeInfluenced == true,
		influences = influences,
		sockets = sockets,
		socketLimit = not IS_POE2 and (item.base and item.base.socketLimit) or 0,
		colours = strArray(itemUtil.SOCKET_COLOURS),
		abyssalSocketCount = item.abyssalSocketCount or 0,
		cluster = cluster,
	}
end

M.set_item_shape = function(p)
	ensureBuild()
	local item = itemUtil.requireItem(p)
	if p.influences ~= nil then
		if item.ResetInfluence then item:ResetInfluence() end
		local byKey = {}
		for _, inf in ipairs(itemUtil.INFLUENCES) do byKey[inf.key] = true end
		local applied = 0
		for _, key in ipairs(p.influences) do
			-- PoB allows two, the same as its pair of dropdowns.
			if byKey[key] and applied < 2 then
				item[key] = true
				applied = applied + 1
			end
		end
	end
	if p.sockets ~= nil then
		local limit = (item.base and item.base.socketLimit) or 0
		local ok = {}
		for _, c in ipairs(itemUtil.SOCKET_COLOURS) do ok[c] = true end
		local next_ = {}
		for _, sock in ipairs(p.sockets) do
			if #next_ >= limit then break end
			local colour = tostring(sock.colour or "W"):upper()
			if not ok[colour] then colour = "W" end
			next_[#next_ + 1] = { color = colour, group = math.max(tonumber(sock.group) or 0, 0) }
		end
		item.sockets = next_
	end
	if p.clusterSkill ~= nil and item.clusterJewel then
		local skill = tostring(p.clusterSkill)
		item.clusterJewelSkill = (skill ~= "" and item.clusterJewel.skills[skill]) and skill or nil
	end
	if p.clusterNodeCount ~= nil and item.clusterJewel then
		local n = tonumber(p.clusterNodeCount) or item.clusterJewel.maxNodes
		item.clusterJewelNodeCount = math.max(math.min(n, item.clusterJewel.maxNodes), item.clusterJewel.minNodes)
	end
	if (p.clusterSkill ~= nil or p.clusterNodeCount ~= nil) and item.clusterJewel and item.rarity ~= "UNIQUE" and item.rarity ~= "RELIC" then
		itemUtil.craftClusterJewel(item)
	end
	itemUtil.commitItemEdit(item)
	return M.item_shape(p)
end

-- ---------------------------------------------------------------------------
-- Enchantments (PoE1): ItemsTab:EnchantDisplayItem. An item's enchantments
-- table is keyed either by source (lab, Heist, Harvest) or, for helmets, by
-- skill and then by source.
-- ---------------------------------------------------------------------------

M.item_enchants = function(p)
	ensureBuild()
	local item = itemUtil.requireItem(p)
	local ench = item.enchantments
	if not ench then
		return { available = false, bySkill = false, skills = array({}), sources = array({}), lines = array({}), current = array({}), slots = 1 }
	end
	-- If any top-level key is a known source then this item is not per-skill.
	local bySkill = true
	for _, source in ipairs(build.data.enchantmentSource or {}) do
		if ench[source.name] then
			bySkill = false
			break
		end
	end
	local skills = array({})
	if bySkill then
		for name in pairs(ench) do skills[#skills + 1] = name end
		table.sort(skills)
	end
	local skill = p and p.skill
	if bySkill and (skill == nil or ench[skill] == nil) then skill = skills[1] end
	local scope = bySkill and (skill and ench[skill] or {}) or ench
	local sources = array({})
	for _, source in ipairs(build.data.enchantmentSource or {}) do
		if scope[source.name] then sources[#sources + 1] = source.name end
	end
	local source = p and p.source
	if source == nil or scope[source] == nil then source = sources[1] end
	local lines = array({})
	for _, line in ipairs((source and scope[source]) or {}) do lines[#lines + 1] = line end
	local current = array({})
	for _, mod in ipairs(item.enchantModLines or {}) do current[#current + 1] = mod.line end
	local slots = 1
	if item.canHaveTwoEnchants then slots = 2 end
	if item.canHaveThreeEnchants then slots = 3 end
	if item.canHaveFourEnchants then slots = 4 end
	return {
		available = #sources > 0 or #skills > 0,
		bySkill = bySkill,
		skills = skills,
		skill = opt(skill),
		sources = sources,
		source = opt(source),
		lines = lines,
		current = current,
		slots = slots,
	}
end

M.set_item_enchant = function(p)
	ensureBuild()
	local item = itemUtil.requireItem(p)
	local info = M.item_enchants(p)
	if not info.available then error("this item has no enchantments", 0) end
	local slot = tonumber(p.slot) or 1
	if slot % 1 ~= 0 or slot < 1 or slot > (p.remove and #item.enchantModLines or info.slots) then
		error("invalid enchantment slot", 0)
	end
	if not p.remove then
		local allowed = false
		for _, line in ipairs(info.lines) do if line == p.line then allowed = true; break end end
		if not allowed then error("invalid enchantment", 0) end
		slot = math.min(slot, #item.enchantModLines + 1)
	end
	item.enchantModLines = item.enchantModLines or {}
	if p.remove then
		table.remove(item.enchantModLines, slot)
	elseif p.line ~= nil then
		local line = tostring(p.line)
		-- PoB writes a pair when the entry carries two lines separated by "/".
		local first, second = line:match("([^/]+)/([^/]+)")
		if first then
			item.enchantModLines = { { crafted = true, line = first }, { crafted = true, line = second } }
		else
			if info.slots == 1 and #item.enchantModLines > 1 then
				item.enchantModLines = { item.enchantModLines[1] }
			end
			if #item.enchantModLines >= slot then table.remove(item.enchantModLines, slot) end
			table.insert(item.enchantModLines, slot, { crafted = true, line = line })
		end
	else
		error("params.line or params.remove is required", 0)
	end
	itemUtil.commitItemEdit(item)
	return M.item_enchants(p)
end

-- ---------------------------------------------------------------------------
-- Crucible trees (PoE1): ItemsTab:AddCrucibleModifierToDisplayItem. A weapon
-- carries up to five nodes, each holding one mod from the crucible pool that
-- can sit in that position.
-- ---------------------------------------------------------------------------

itemUtil.CRUCIBLE_NODES = 5

-- "Allocates 12345" reads as the node's name once the tree is known.
function itemUtil.crucibleLine(line)
	if line and line:match("Allocates") then
		local nodeId = tonumber(line:match("%d+"))
		local node = nodeId and build.spec.nodes[nodeId]
		if node then return "Allocates " .. node.name end
	end
	return line
end

function itemUtil.crucibleLabel(mod)
	local parts = {}
	for _, line in ipairs(mod) do parts[#parts + 1] = itemUtil.crucibleLine(line) end
	return table.concat(parts, " / ")
end

M.item_crucible = function(p)
	ensureBuild()
	local item = itemUtil.requireItem(p)
	local pool = build.data.crucible
	if not pool then
		return { available = false, nodes = array({}), selected = array({}) }
	end
	local nodes = array({})
	for i = 1, itemUtil.CRUCIBLE_NODES do nodes[i] = array({}) end
	for order, mod in pairs(pool) do
		if item:CanHaveMod(mod) then
			for _, location in ipairs(mod.nodeLocation or {}) do
				if nodes[location] then
					nodes[location][#nodes[location] + 1] = {
						id = order,
						label = itemUtil.crucibleLabel(mod),
						tier = mod.tier,
						type = opt(mod.type),
					}
				end
			end
		end
	end
	for _, list in ipairs(nodes) do
		table.sort(list, function(a, b)
			if a.type ~= b.type then return a.type == "Spawn" end
			return a.id < b.id
		end)
	end
	-- Work out which option each node is showing by matching the lines already
	-- on the item, the way PoB seeds its dropdowns.
	local onItem = {}
	for _, mod in ipairs(item.crucibleModLines or {}) do onItem[mod.line] = true end
	-- An empty string means the node is clear, so the array keeps its shape.
	local selected = array({})
	for i = 1, itemUtil.CRUCIBLE_NODES do selected[i] = "" end
	for order, mod in pairs(pool) do
		if item:CanHaveMod(mod) and onItem[itemUtil.crucibleLine(mod[1])] and (not mod[2] or onItem[itemUtil.crucibleLine(mod[2])]) then
			local loc = mod.nodeLocation or {}
			if loc[1] and selected[loc[1]] ~= "" and loc[2] then
				selected[loc[2]] = order
			elseif loc[1] then
				selected[loc[1]] = order
			end
		end
	end
	return {
		available = item.base ~= nil and item.base.weapon ~= nil,
		nodes = nodes,
		selected = selected,
		count = itemUtil.CRUCIBLE_NODES,
	}
end

M.set_item_crucible = function(p)
	ensureBuild()
	local item = itemUtil.requireItem(p)
	local pool = build.data.crucible
	if not pool then error("this game has no crucible mods", 0) end
	if type(p.selected) ~= "table" then error("params.selected is required", 0) end
	if not item.base.weapon or #p.selected > itemUtil.CRUCIBLE_NODES then error("invalid crucible tree", 0) end
	for i, id in ipairs(p.selected) do
		if id ~= "" then
			local mod = pool[id]
			local allowed = false
			if mod and item:CanHaveMod(mod) then
				for _, location in ipairs(mod.nodeLocation or {}) do if location == i then allowed = true end end
			end
			if not allowed then error("invalid crucible node", 0) end
		end
	end
	item.crucibleModLines = {}
	for i = 1, itemUtil.CRUCIBLE_NODES do
		local order = p.selected[i]
		if order == "" then order = nil end
		local mod = order ~= nil and pool[order] or nil
		if mod then
			for _, line in ipairs(mod) do
				-- The line is tagged {crucible} on the way out, which is how a
				-- re-parse knows to put it back on the crucible tree.
				local entry = { line = itemUtil.crucibleLine(line), modTags = mod.modTags, crucible = true }
				item.crucibleModLines[#item.crucibleModLines + 1] = entry
			end
		end
	end
	itemUtil.commitItemEdit(item)
	return M.item_crucible(p)
end

M.catalyst_info = function(p)
	ensureBuild()
	local item = itemUtil.requireItem(p)
	local kind = item.base and item.base.type
	local usable = (item.crafted or item.hasModTags) and (kind == "Amulet" or kind == "Ring" or (IS_POE2 and (kind == "Jewel" or item.canHaveCatalyst)))
	return {
		usable = usable and true or false,
		names = strArray(itemUtil.catalystNames),
		catalyst = item.catalyst or 0,
		quality = item.catalystQuality or 0,
	}
end

do
	local lineTables = { explicit = "explicitModLines", implicit = "implicitModLines", enchant = "enchantModLines" }
	local function editableModifier(item, section, line)
		-- Craft() overwrites explicit lines from affix definitions, keeping custom lines and PoE1's bench lines.
		return not line.rune and not (item.crafted and section == "explicit" and not line.custom and (IS_POE2 or not line.crafted))
	end
	local function ranged(line)
		return not line.extra and type(line.range) ~= "table" and line.line:match("%(%-?[%d%.]+%-%-?[%d%.]+%)") ~= nil
	end
	local function singleLine(text)
		if type(text) ~= "string" or not text:match("%S") or text:find("[\r\n{}]") then
			error("enter one modifier line without item-text metadata", 0)
		end
		return text
	end

	M.item_customization = function(p, selectedRolls)
		local item = itemUtil.requireItem(p)
		local lines = array({})
		for _, section in ipairs({ "implicit", "enchant", "explicit" }) do
			for index, line in ipairs(item[lineTables[section]] or {}) do
				if editableModifier(item, section, line) then
					lines[#lines + 1] = { section = section, index = index, text = line.line,
						disabled = line.disabled == true, range = ranged(line) and (line.range or main.defaultItemAffixQuality or 1) or null,
						parsed = not line.extra and line.modList and #line.modList > 0 or false }
				end
			end
		end
		return { raw = item:BuildRaw(), quality = item.quality or 0,
			canQuality = not not (item.base.quality or (not IS_POE2 and (item.base.weapon or item.base.armour or item.base.flask or item.base.tincture))),
			itemLevel = item.itemLevel or 1, corrupted = item.corrupted == true,
			runeSocketLimit = IS_POE2 and (item.base.socketLimit or 0) or 0,
			affixes = M.item_affixes(p, selectedRolls), runes = M.item_runes(p), variants = M.item_variants(p),
			catalyst = M.catalyst_info(p), modifiers = lines,
			shape = M.item_shape(p), crucible = M.item_crucible(p),
			anoints = M.item_anoints(p), corruptions = M.item_corruptions(p),
			sanctify = itemUtil.sanctifyInfo(item), vaalModifiers = IS_POE2 and item.rarity == "UNIQUE",
			enchantable = M.item_enchants(p).available,
			canCopyAnoints = item.canBeAnointed == true or item.base.type == "Amulet",
			canCopyAugments = IS_POE2 and (item.base.socketLimit or 0) > 0,
			modifierSources = M._modifierSources(item), implicitSources = M._modifierSources(item, true) }
	end

	-- PoB's own "Add modifier" and "Add Implicit" popups, opened headless on the item, so every source and its list match PoB.
	M._modifierPopup = function(item, fn, implicit)
		local tab = build.itemsTab
		local shown, depth = tab.displayItem, #main.popups
		tab.displayItem = item
		local ok, res = pcall(function()
			if implicit then
				local button = tab.controls.displayItemAddImplicit
				if not (button and button:GetProperty("shown")) then error("this item takes no implicit modifiers", 0) end
				button.onClick()
			else
				tab:AddCustomModifierToDisplayItem()
			end
			return fn(main.popups[1].controls)
		end)
		while #main.popups > depth do main:ClosePopup() end
		tab.displayItem = shown
		if not ok then error(res, 0) end
		return res
	end
	M._modifierList = function(c, source, implicit)
		for i, s in ipairs(c.source.list) do
			if s.sourceId == source then
				if c.source.selIndex ~= i then c.source:SetSel(i) end
				if not implicit then return c.modSelect.list end
				local list = {}
				for g, group in ipairs(c.modGroupSelect.list) do
					c.modGroupSelect.selFunc(g, group)
					for _, entry in ipairs(c.modSelect.list) do list[#list + 1] = entry end
				end
				return list
			end
		end
		error("this item takes no " .. tostring(source) .. " modifiers", 0)
	end
	M._modifierLabel = function(label)
		return (tostring(label):gsub("%^x%x%x%x%x%x%x", ""):gsub("%^%d", ""):gsub("%s%s+", " · "))
	end
	M._modifierSources = function(item, implicit)
		local ok, list = pcall(M._modifierPopup, item, function(c)
			local out = array({})
			for _, s in ipairs(c.source.list) do
				if s.sourceId ~= "CUSTOM" then out[#out + 1] = { id = s.sourceId, label = s.label } end
			end
			return out
		end, implicit)
		if ok then return list end
		return implicit and null or array({})
	end

	M.item_modifier_options = function(p)
		local item = itemUtil.requireItem(p)
		local words = {}
		for word in tostring(p.query or ""):lower():gmatch("%S+") do words[#words + 1] = word end
		if p.source == "VAAL" then
			local result = array({})
			for modId, mod in pairs(itemUtil.vaalMods()) do result[#result + 1] = { id = modId, label = table.concat(mod, " / "), level = null } end
			local function words(o) return (o.label:gsub("^%A+", "")) .. "\0" .. o.id end
			table.sort(result, function(a, b) return words(a) < words(b) end)
			return { options = result, total = #result }
		end
		return M._modifierPopup(item, function(c)
			local result = array({})
			for i, entry in ipairs(M._modifierList(c, p.source, p.implicit == true)) do
				local label = M._modifierLabel(entry.label)
				local lower, match = label:lower(), true
				for _, word in ipairs(words) do
					if not lower:find(word, 1, true) then match = false break end
				end
				if match then result[#result + 1] = { id = tostring(i), label = label, level = opt(entry.mod and entry.mod.level) } end
			end
			return { options = result, total = #result }
		end, p.implicit == true)
	end

	M.item_customize = function(p)
		local item = itemUtil.requireItem(p)
		local setters = { props = M.set_item_props, rune = M.set_item_rune, variant = M.set_item_variant,
			shape = M.set_item_shape, crucible = M.set_item_crucible, enchant = M.set_item_enchant,
			anoint = M.set_item_anoint, corruption = M.corrupt_item, sanctify = M.sanctify_item, base = M.set_item_base_choice }
		local selectedRolls
		if p.operation == "affix" then
			local tableName, index = M._affix.resolveSlot(item, p)
			if p.seriesId ~= nil then
				local tiers, series = M._affix.rollTiers(item, tableName, index, p.seriesId)
				local modId, range = M._affix.chooseRoll(tiers, p.relativePosition)
				M._affix.applyEdit(item, tableName, index, modId, range, series)
				selectedRolls = { table = tableName, index = index, seriesId = p.seriesId, tiers = tiers }
			else
				M._affix.applyEdit(item, tableName, index, p.modId, p.range)
			end
		elseif setters[p.operation] then
			setters[p.operation](p)
		else
			if p.operation == "normalize" then
				item:NormaliseQuality()
			elseif p.operation == "copy_anoints" or p.operation == "copy_augments" then
				local copy = build.itemsTab.CopyAnointsAndAugments or build.itemsTab.CopyAnointsAndEldritchImplicits
				if not copy or (p.operation == "copy_augments" and not IS_POE2) then error("copy is not available for this game", 0) end
				local slotName = p.sourceSlot or item:GetPrimarySlot()
				local slot = build.itemsTab.slots[slotName]
				if not slot or not build.itemsTab.items[slot.selItemId] then error("no equipped item in the source slot", 0) end
				if not build.itemsTab:IsItemValidForSlot(item, slotName) then error("source slot is not compatible with this item", 0) end
				local enchants = copyTable(item.enchantModLines, true)
				copy(build.itemsTab, item, p.operation == "copy_augments", true, slotName)
				if p.operation == "copy_augments" then item.enchantModLines = enchants end
			elseif p.operation == "rune_sockets" then
				local limit = IS_POE2 and (item.base.socketLimit or 0) or 0
				local count = tonumber(p.count)
				if not count or count % 1 ~= 0 or count < 0 or count > limit then error("invalid rune socket count", 0) end
				item.itemSocketCount = count
				item:UpdateRunes()
			elseif p.operation == "add_modifier" and p.implicit == true then
				local text = not p.source and singleLine(p.text)
				local entry = M._modifierPopup(item, function(c)
					if p.source then return M._modifierList(c, p.source, true)[tonumber(p.modId) or 0] end
				end, true)
				if text then
					table.insert(item.implicitModLines, { line = text, custom = true })
				else
					if not entry or (p.label and M._modifierLabel(entry.label) ~= p.label) then error("the modifier list changed; pick it again", 0) end
					-- As PoB's applyCandidateMod writes them: an Eldritch implicit replaces its own kind, a Vestigial one replaces all.
					local kind, at = entry.type, nil
					if kind == "exarch" or kind == "eater" then
						for i, line in ipairs(item.implicitModLines) do
							if line[kind] then at = i break end
						end
					elseif kind == "vestigial" then
						item.implicitModLines = {}
					end
					for i, line in ipairs(entry.mod) do
						local modLine = { line = line, modTags = entry.mod.modTags }
						if kind then modLine[kind] = true end
						if at then item.implicitModLines[at + i - 1] = modLine else table.insert(item.implicitModLines, modLine) end
					end
				end
			elseif p.operation == "vaal_modifier" then
				local mod = itemUtil.vaalMods()[p.modId]
				if not mod or item.rarity ~= "UNIQUE" then error("unknown Vaal modifier", 0) end
				local at = #item.explicitModLines + 1
				if p.replaces ~= nil then
					at = tonumber(p.replaces)
					if not item.explicitModLines[at] then error("unknown modifier", 0) end
					table.remove(item.explicitModLines, at)
				end
				for i, line in ipairs(mod) do
					local range = main.defaultItemAffixQuality or 0.5
					-- A roll from minus to plus has 0 in the middle, which PoB reads as no modifier.
					if line:find("(-", 1, true) then range = (line:find("reduced") or line:find("slower")) and 0 or 1 end
					table.insert(item.explicitModLines, at + i - 1, { line = line, modTags = mod.modTags, mutated = true, range = range })
				end
				item.corrupted = true
			elseif p.operation == "add_modifier" then
				if p.source then
					local entry = M._modifierPopup(item, function(c) return M._modifierList(c, p.source)[tonumber(p.modId) or 0] end)
					if not entry or (p.label and M._modifierLabel(entry.label) ~= p.label) then error("the modifier list changed; pick it again", 0) end
					-- As PoB's addModifier writes them; desecrated and Bloodmarked lines are also custom.
					for _, line in ipairs(entry.mod) do
						table.insert(item.explicitModLines, { line = line, modTags = entry.mod.modTags, [entry.type] = true,
							custom = (p.source == "DESECRATED" or p.source == "BLOODMARKED") or nil, range = main.defaultItemAffixQuality or 0.5 })
					end
				else
					table.insert(item.explicitModLines, { line = singleLine(p.text), custom = true, range = main.defaultItemAffixQuality or 0.5 })
				end
			elseif p.operation == "modifier" then
				local list = item[lineTables[p.section] or ""]
				local index = tonumber(p.index)
				local line = list and index and list[index]
				if not line or line.rune then error("unknown modifier", 0) end
				if not editableModifier(item, p.section, line) then error("edit generated modifiers through the affix controls", 0) end
				if p.text ~= nil then singleLine(p.text) end
				if p.range ~= nil and (not ranged(line) or type(p.range) ~= "number" or p.range < 0 or p.range > 1) then error("invalid modifier roll", 0) end
				if p.remove then table.remove(list, index)
				else
					if p.text ~= nil then line.line = p.text end
					if p.disabled ~= nil then line.disabled = p.disabled == true end
					if p.range ~= nil then line.range = p.range end
				end
			else error("unknown customization operation", 0) end
			itemUtil.commitItemEdit(item)
		end
		return M.item_customization(p, selectedRolls)
	end
end

-- ---------------------------------------------------------------------------
-- Anoints: Distilled Emotion recipes allocating a notable (enchant line
-- "Allocates <name>"), mirroring ItemsTab:AnointDisplayItem/anointItem.
-- ---------------------------------------------------------------------------

M.item_anoints = function(p)
	ensureBuild()
	local item = itemUtil.requireItem(p)
	local anointable = item.canBeAnointed or (item.base and item.base.type == "Amulet")
	local current = strArray(build.itemsTab:getAnoint(item) or {})
	local nodes = array({})
	if anointable and p and p.withNodes then
		for _, node in pairs(build.spec.tree.nodes) do
			if node.recipe and #node.recipe >= 1 then
				nodes[#nodes + 1] = {
					id = node.id,
					name = node.dn or "?",
					stats = strArray(node.sd or {}),
					recipe = strArray(node.recipe),
					allocated = build.spec.allocNodes[node.id] ~= nil,
				}
			end
		end
		table.sort(nodes, function(a, b) return a.name < b.name end)
	end
	local slots = 1
	if item.canHaveTwoEnchants and #item.enchantModLines > 0 then slots = 2 end
	if item.canHaveThreeEnchants and #item.enchantModLines > 1 then slots = 3 end
	if item.canHaveFourEnchants and #item.enchantModLines > 2 then slots = 4 end
	return { anointable = anointable and true or false, current = current, slots = slots, nodes = nodes }
end

M.set_item_anoint = function(p)
	ensureBuild()
	local item = itemUtil.requireItem(p)
	local info = M.item_anoints(p)
	if not info.anointable then error("this item cannot be anointed", 0) end
	local node
	if p.nodeId ~= nil and p.nodeId ~= null then
		node = build.spec.tree.nodes[tonumber(p.nodeId)]
		if not node or not node.recipe then error("unknown anoint node " .. tostring(p.nodeId), 0) end
	end
	local slot = tonumber(p.slot) or 1
	if slot % 1 ~= 0 or slot < 1 or slot > info.slots then error("invalid anoint slot", 0) end
	if #item.enchantModLines >= slot then table.remove(item.enchantModLines, slot) end
	if node then table.insert(item.enchantModLines, slot, { enchant = true, line = "Allocates " .. node.dn }) end
	itemUtil.commitItemEdit(item)
	return M.item_anoints(p)
end

-- ---------------------------------------------------------------------------
-- Corruptions, mirroring ItemsTab:CorruptDisplayItem: corrupted implicits
-- from data.itemMods.Corruption, and roll-range corruption for uniques.
-- ---------------------------------------------------------------------------

-- PoE2 names the pool Corruption, PoE1 Corrupted.
function itemUtil.corruptionMods()
	return data.itemMods.Corruption or data.itemMods.Corrupted or {}
end

M.item_corruptions = function(p)
	ensureBuild()
	local item = itemUtil.requireItem(p)
	local isGlimpse = item.base and item.base.type == "Helmet" and item.title == "Glimpse of Chaos"
	local function modList(modType)
		local out = {}
		for modId, mod in pairs(itemUtil.corruptionMods()) do
			if mod.type == modType and (modType == "SpecialCorrupted" or item:GetModSpawnWeight(mod) > 0) then
				out[#out + 1] = { id = modId, label = table.concat(mod, "/"), group = opt(mod.group) }
			end
		end
		table.sort(out, function(a, b) return a.label < b.label end)
		return array(out)
	end
	local ranges = array({})
	if item.rarity == "UNIQUE" or item.rarity == "RELIC" then
		for i, mod in ipairs(item.explicitModLines) do
			local scaled = itemLib.applyRange(mod.line, mod.range or main.defaultItemAffixQuality or 1, mod.valueScalar or 1, 2)
			if scaled ~= mod.line and item:CheckModLineVariant(mod) then
				ranges[#ranges + 1] = { index = i, line = mod.line, current = mod.corruptedRange or 1 }
			end
		end
	end
	return {
		corruptible = item.corruptible and true or false,
		corrupted = item.corrupted and true or false,
		enchantNum = isGlimpse and 8 or 2,
		mods = modList("Corrupted"),
		specialMods = isGlimpse and modList("SpecialCorrupted") or array({}),
		ranges = ranges,
	}
end

M.corrupt_item = function(p)
	ensureBuild()
	local item = itemUtil.requireItem(p)
	local info = M.item_corruptions(p)
	if not info.corruptible and not info.corrupted then error("this item cannot be corrupted", 0) end
	local allowed, groups = {}, {}
	for _, list in ipairs({ info.mods, info.specialMods }) do
		for _, mod in ipairs(list) do allowed[mod.id] = true end
	end
	if p.modIds and #p.modIds > info.enchantNum then error("too many corruption implicits", 0) end
	for _, id in ipairs(p.modIds or {}) do
		local mod = itemUtil.corruptionMods()[id]
		if not allowed[id] then error("invalid corruption modifier", 0) end
		if mod.group and groups[mod.group] then error("duplicate corruption group", 0) end
		if mod.group then groups[mod.group] = true end
	end
	local ranges = {}
	for _, r in ipairs(info.ranges) do ranges[r.index] = true end
	for _, r in ipairs(p.ranges or {}) do
		if not ranges[r.index] or type(r.value) ~= "number" or r.value < 0.78 or r.value > 1.22 then
			error("invalid corruption roll", 0)
		end
	end
	item.corrupted = true
	if p and p.modIds and #p.modIds > 0 then
		local newEnchant = {}
		for _, id in ipairs(p.modIds) do
			local mod = itemUtil.corruptionMods()[id]
			if not mod then error("unknown corruption mod " .. tostring(id), 0) end
			for i, modLine in ipairs(mod) do
				if mod.modTags[1] then
					newEnchant[#newEnchant + 1] = { line = "{tags:" .. table.concat(mod.modTags, ",") .. "}" .. modLine, enchant = true, order = mod.statOrder[i] }
				else
					newEnchant[#newEnchant + 1] = { line = modLine, enchant = true, order = mod.statOrder[i] }
				end
			end
		end
		-- keep anoints; corruption implicits replace any other enchants
		local keep = {}
		for _, m in ipairs(item.enchantModLines) do
			if m.line:match("Allocates .*") then keep[#keep + 1] = m end
		end
		item.enchantModLines = keep
		table.sort(newEnchant, function(a, b) return a.order < b.order end)
		for i, e in ipairs(newEnchant) do
			e.order = nil
			table.insert(item.enchantModLines, i, e)
		end
	end
	if p and p.ranges then
		for _, r in ipairs(p.ranges) do
			local ml = item.explicitModLines[tonumber(r.index) or -1]
			if ml then
				local v = tonumber(r.value) or 1
				ml.corruptedRange = v ~= 1 and v or nil
			end
		end
	end
	itemUtil.commitItemEdit(item)
	return { ok = true }
end

-- ---------------------------------------------------------------------------
-- Shared items (main.sharedItemList): PoB stores these in its own settings
-- file, which this app never writes — the list read from the user's real
-- PoB settings is available here, and additions are restored app-side.
-- ---------------------------------------------------------------------------

M.get_shared_items = function()
	local items = array({})
	for i, item in ipairs(main.sharedItemList) do
		items[#items + 1] = {
			index = i,
			name = item.name or "?",
			baseName = opt(item.baseName),
			rarity = opt(item.rarity),
			raw = item:BuildRaw(),
		}
	end
	return { items = items }
end

M.add_shared_item = function(p)
	ensureBuild()
	local raw
	if p and p.itemId then
		raw = itemUtil.requireItem(p):BuildRaw()
	elseif p and p.raw then
		raw = p.raw
	else
		error("params.itemId or params.raw is required", 0)
	end
	local item = new("Item"):Item(raw)
	if not item.base then error("unrecognised item text", 0) end
	table.insert(main.sharedItemList, item)
	return M.get_shared_items()
end

M.remove_shared_item = function(p)
	local index = tonumber(p and p.index)
	if not index or not main.sharedItemList[index] then error("unknown shared item index", 0) end
	table.remove(main.sharedItemList, index)
	return M.get_shared_items()
end

M.equip_shared_item = function(p)
	ensureBuild()
	local index = tonumber(p and p.index)
	local shared = main.sharedItemList[index or -1]
	if not shared then error("unknown shared item index", 0) end
	return M.equip_item_raw({ text = shared:BuildRaw(), slot = p and p.slotName })
end

-- ---------------------------------------------------------------------------
-- Trade search generation: PoB's TradeQueryGenerator driven headless. The
-- weight scan is a coroutine, pumped in chunks like the tree power builder.
-- First use builds Data/QueryMods.lua (downloading GGG's trade stats via the
-- host's HTTP shim); it lands in the user cache overlay and is reused.
-- ---------------------------------------------------------------------------

local tradeGen, tradeState

-- The trade site's listing filter, in the order TradeQueryGenerator indexes it.
local TRADE_STATUS = { "securable", "available", "onlineleague", "online", "any" }

M.trade_status_options = function()
	local out = array({})
	local labels = {
		securable = "Instant buyout",
		available = "Buyout or fixed price",
		onlineleague = "Online in this league",
		online = "Online anywhere",
		any = "Any listing",
	}
	for i, id in ipairs(TRADE_STATUS) do
		out[i] = { id = id, label = labels[id] }
	end
	return { options = out }
end

function itemUtil.tradeGenerator()
	if not tradeGen then
		tradeGen = new("TradeQueryGenerator"):TradeQueryGenerator({ itemsTab = build.itemsTab })
	end
	tradeGen.itemsTab = build.itemsTab
	return tradeGen
end

function itemUtil.tradeHelpers()
	if not itemUtil.tradeHelperModule then
		itemUtil.tradeHelperModule = IS_POE2 and LoadModule("Classes/TradeHelpers") or require("Classes.TradeHelpers")
	end
	return itemUtil.tradeHelperModule
end

-- With no list, the weights saved in the build, or PoB's defaults for a build that has none.
function itemUtil.tradeWeights(list)
	if type(list) ~= "table" or not list[1] then
		local saved = build.itemsTab.tradeQuery.statSortSelectionList
		list = saved and saved[1] and saved or { { stat = "FullDPS", weightMult = 1 }, { stat = "TotalEHP", weightMult = 0.5 } }
	end
	local weights = {}
	for _, w in ipairs(list) do
		local found
		for _, s in ipairs(data.powerStatList) do
			if s.stat == w.stat then found = s break end
		end
		weights[#weights + 1] = {
			label = (found and found.label) or w.stat,
			stat = w.stat,
			transform = found and found.transform or nil,
			weightMult = tonumber(w.weightMult) or 1,
		}
	end
	return weights
end

M.trade_weights_get = function()
	ensureBuild()
	local weights = array({})
	for _, w in ipairs(build.itemsTab.tradeQuery.statSortSelectionList or {}) do
		weights[#weights + 1] = { stat = w.stat, weightMult = w.weightMult }
	end
	return { weights = weights }
end

-- PoB saves these with the build, as TradeSearchWeights.
M.trade_weights_set = function(p)
	ensureBuild()
	if type(p) ~= "table" or type(p.weights) ~= "table" or not p.weights[1] then
		error("params.weights needs at least one stat", 0)
	end
	build.itemsTab.tradeQuery.statSortSelectionList = itemUtil.tradeWeights(p.weights)
	build.itemsTab.modFlag = true
	build.modFlag = true
	return M.trade_weights_get()
end

function itemUtil.tradeRealm(realm)
	if IS_POE2 then return "poe2" end
	return (realm == "xbox" or realm == "sony") and realm or "pc"
end

-- PoB's "other trades" rows: unique items searched by name and weighed by their own mods.
function itemUtil.tradeSpecials()
	if IS_POE2 then
		return { { name = "Megalomaniac", needs = "socket", corrupted = true }, { name = "Heart of the Well", needs = "socket" }, { name = "Against the Darkness", needs = "socket" },
			{ name = "Pale Sovereign's Demand", needs = "socket", corrupted = true } }
	end
	return { { name = "Megalomaniac", corrupted = true }, { name = "Watcher's Eye", needs = "socket" }, { name = "Pearl of Tsoatha", needs = "ring" } }
end

function itemUtil.tradeSockets()
	pcall(build.itemsTab.UpdateSockets, build.itemsTab)
	local sockets = array({})
	for nodeId, slot in pairs(build.itemsTab.sockets or {}) do
		local node = build.spec.nodes[nodeId]
		if not slot.inactive and not (node and node.containJewelSocket) then
			sockets[#sockets + 1] = { nodeId = nodeId, label = slot.label or slot.slotName, slot = slot.slotName }
		end
	end
	table.sort(sockets, function(a, b) return a.label < b.label end)
	return sockets
end

-- A row is a slot, or a special row with the socket or ring its item would go in.
function itemUtil.tradeTarget(p)
	local itemsTab = build.itemsTab
	if p and p.special then
		local def
		for _, special in ipairs(itemUtil.tradeSpecials()) do
			if special.name == p.special then def = special end
		end
		if not def then error("unknown trade row " .. tostring(p.special), 0) end
		local slotTbl = { slotName = def.name, unique = true, alreadyCorrupted = def.corrupted }
		local slot
		if def.needs == "ring" then
			slot = itemsTab.slots[tostring(p.ringSlot or "Ring 1")]
			if not slot or not slot.slotName:find("^Ring %d") then error("choose a ring slot for " .. def.name, 0) end
			slotTbl.selectedSlotName = slot.slotName
		elseif def.needs == "socket" then
			local first = itemUtil.tradeSockets()[1]
			local nodeId = tonumber(p.nodeId) or (first and first.nodeId)
			slot = nodeId and itemsTab.sockets[nodeId] or nil
			if slot and slot.inactive then slot = nil end
			if not slot then error(def.name .. " needs an allocated jewel socket", 0) end
			slotTbl.selectedJewelNodeId = slot.nodeId
		end
		return { key = "special:" .. def.name, special = def.name, slot = slot, slotTbl = slotTbl }
	end
	local slot = itemsTab.slots[p and p.slotName or ""]
	if not slot then error("unknown slot " .. tostring(p and p.slotName), 0) end
	return { key = slot.slotName, slot = slot, slotTbl = { slotName = slot.slotName, nodeId = slot.nodeId } }
end

M.trade_rows = function()
	local rows = array({})
	for _, s in ipairs(M.list_slots().slots) do
		-- PoB's trade generator has no search category for Wickerman parts.
		if s.shown and not s.inactive and s.group ~= "wickerman" then
			rows[#rows + 1] = {
				key = s.slot, slot = s.slot, label = s.label ~= null and s.label or s.slot,
				itemName = s.itemName, itemRarity = s.itemRarity, special = null, needs = null,
			}
		end
	end
	local sockets = itemUtil.tradeSockets()
	local rings = array({})
	for i = 1, 3 do
		local slot = build.itemsTab.slots["Ring " .. i]
		if slot and (type(slot.shown) ~= "function" or slot.shown()) then
			rings[#rings + 1] = { slot = slot.slotName, label = slot.label or slot.slotName }
		end
	end
	local function itemMatchesName(item, name)
		if not item then return false end
		local want = name:lower()
		return (item.title and item.title:lower() == want) or (item.name and item.name:lower() == want)
	end
	for _, def in ipairs(itemUtil.tradeSpecials()) do
		local defaultNodeId, defaultRingSlot
		if def.needs == "socket" then
			local emptyNodeId
			for _, sk in ipairs(sockets) do
				local s = build.itemsTab.sockets[sk.nodeId]
				local item = s and s.selItemId and s.selItemId ~= 0 and build.itemsTab.items[s.selItemId] or nil
				if itemMatchesName(item, def.name) then
					defaultNodeId = sk.nodeId
					break
				elseif not item and not emptyNodeId then
					emptyNodeId = sk.nodeId
				end
			end
			defaultNodeId = defaultNodeId or emptyNodeId
		elseif def.needs == "ring" then
			local emptyRing
			for _, rg in ipairs(rings) do
				local s = build.itemsTab.slots[rg.slot]
				local item = s and s.selItemId and s.selItemId ~= 0 and build.itemsTab.items[s.selItemId] or nil
				if itemMatchesName(item, def.name) then
					defaultRingSlot = rg.slot
					break
				elseif not item and not emptyRing then
					emptyRing = rg.slot
				end
			end
			defaultRingSlot = defaultRingSlot or emptyRing
		end
		rows[#rows + 1] = {
			key = "special:" .. def.name, slot = null, label = def.name,
			itemName = null, itemRarity = "UNIQUE", special = def.name, needs = opt(def.needs),
			defaultNodeId = opt(defaultNodeId), defaultRingSlot = opt(defaultRingSlot),
		}
	end
	return { rows = rows, sockets = sockets, rings = rings }
end

-- What the Trader offers in this game. The option values are the strings PoB's own code compares against.
function itemUtil.tradeCurrencies(gen)
	local currencies = array({})
	local i = 1
	while true do
		-- The currency list is a local of the generator's file, reachable as an upvalue of StartQuery.
		local name, value = debug.getupvalue(gen.StartQuery, i)
		if not name then break end
		if name == "currencyTable" then
			for _, currency in ipairs(value) do
				currencies[#currencies + 1] = { id = currency.id or "", name = currency.name }
			end
		end
		i = i + 1
	end
	return currencies
end

M.trade_options = function()
	ensureBuild()
	local behaviours = array({ "Copy Current", "Keep", "Remove" })
	return {
		currencies = itemUtil.tradeCurrencies(itemUtil.tradeGenerator()),
		realms = array(IS_POE2 and { "poe2" } or { "pc", "xbox", "sony" }),
		jewelTypes = array(IS_POE2 and { "Base", "Radius", "Any" } or { "Base", "Abyss", "Any" }),
		sorts = array({ "StatValue", "StatValuePrice", "Price", "Weight" }),
		runeBehaviours = IS_POE2 and behaviours or null,
		anointBehaviours = IS_POE2 and behaviours or null,
		eldritch = not IS_POE2 and array({ "Copy Current", "Keep regular", "Keep regular+presence", "Remove" }) or null,
		enchantModes = not IS_POE2 and array({ "Keep", "Copy Current", "Remove" }) or null,
		links = not IS_POE2,
		scourge = not IS_POE2,
		talisman = not IS_POE2,
	}
end

-- The stats PoB offers as required or blocked filters for a slot: its item category's mods, then pseudo stats.
M.trade_mods = function(p)
	ensureBuild()
	local slot = build.itemsTab.slots[p and p.slotName or ""]
	if not slot then error("unknown slot " .. tostring(p and p.slotName), 0) end
	local gen, helpers = itemUtil.tradeGenerator(), itemUtil.tradeHelpers()
	local _, category = helpers.getTradeCategory(slot.slotName, build.itemsTab.items[slot.selItemId])
	if category == "Jewel" then category = tostring(p.jewelType or "Base") .. category end
	local mods, seen = array({}), {}
	for _, modType in ipairs({ "Explicit", "Implicit", "Corrupted" }) do
		for _, modData in pairs(gen.modData[modType] or {}) do
			local tradeMod = modData.tradeMod
			if category and modData[category] ~= nil and tradeMod and not seen[tradeMod.id] then
				seen[tradeMod.id] = true
				mods[#mods + 1] = { tradeId = tradeMod.id, text = tradeMod.text, type = modType }
			end
		end
	end
	table.sort(mods, function(a, b) return a.text < b.text end)
	local skipped = { "^pseudo.lake", "^pseudo.pseudo_lake", "^pseudo.pseudo_logbook", "^pseudo.pseudo_temple", "^pseudo.pseudo_map", "^pseudo.pseudo_ritual" }
	for _, group in ipairs(helpers.getTradeStats() or {}) do
		if group.id == "pseudo" then
			for _, entry in ipairs(group.entries or {}) do
				local keep = true
				for _, pattern in ipairs(skipped) do
					if entry.id:find(pattern) then keep = false end
				end
				if keep then mods[#mods + 1] = { tradeId = entry.id, text = entry.text, type = "Pseudo" } end
			end
		end
	end
	return { mods = mods }
end

function itemUtil.tradeModFilters(list)
	local out = {}
	for _, entry in ipairs(type(list) == "table" and list or {}) do
		if type(entry.tradeId) == "string" and entry.tradeId ~= "" then
			out[#out + 1] = { tradeId = entry.tradeId, value = tonumber(entry.value) }
		end
	end
	return out[1] and out or nil
end

function itemUtil.tradeSearchOptions(p, target, gen)
	local slot = target.slot
	local name = slot and slot.slotName or ""
	local isJewel = name:find("Jewel") ~= nil
	local isAbyssal = name:find("Abyssal") ~= nil
	local options = {
		statWeights = itemUtil.tradeWeights(p.statWeights),
		includeCorrupted = p.includeCorrupted == true and not target.slotTbl.alreadyCorrupted,
		includeMirrored = p.includeMirrored == true,
		maxLevel = tonumber(p.maxLevel),
		maxPrice = tonumber(p.maxPrice),
		maxPriceType = type(p.maxPriceType) == "string" and p.maxPriceType ~= "" and p.maxPriceType or nil,
		requiredMods = itemUtil.tradeModFilters(p.requiredMods),
		blockedMods = itemUtil.tradeModFilters(p.blockedMods),
		jewelType = "Base",
	}
	if target.special then
		options.special = { itemName = target.special }
		options.includeAllWEMods = p.includeAllWEMods == true or nil
	end
	if isAbyssal then
		options.jewelType = "Abyss"
	elseif isJewel and not target.special then
		local allowed = IS_POE2 and { Base = true, Radius = true, Any = true } or { Base = true, Abyss = true, Any = true }
		options.jewelType = p.jewelType or "Base"
		if not allowed[options.jewelType] then
			error("jewelType must be Base, " .. (IS_POE2 and "Radius" or "Abyss") .. " or Any", 0)
		end
	end
	-- Each option below applies to the slots PoB's own Query Options popup offers it for.
	local plainSlot = slot and not target.special and not isJewel and not isAbyssal and not name:find("Flask")
	local jewellery = name:find("Belt") or name:find("Ring") or name:find("Amulet")
	gen.lastAugmentBehaviour, gen.lastAnointBehaviour, gen.lastIncludeEldritch, gen.lastCopyEnchantMode = nil, nil, nil, nil
	if IS_POE2 then
		if plainSlot and not jewellery and not name:find("Charm") then options.sockets = tonumber(p.sockets) end
		local augmentable = name:find("Weapon 1") or name:find("Weapon 2") or name:find("Helmet") or name:find("Body Armour") or name:find("Gloves") or name:find("Boots")
		if augmentable and not target.special and p.runeBehaviour then
			gen.lastAugmentBehaviour = p.runeBehaviour
			options.includeRunes = p.runeBehaviour == "Keep"
		else
			options.includeRunes = p.includeRunes == true
		end
		if name:find("Amulet") and not target.special then gen.lastAnointBehaviour = p.anointBehaviour end
	else
		if plainSlot then
			options.sockets = tonumber(p.sockets)
			if not jewellery then options.links = tonumber(p.links) end
		end
		if not target.special then
			local eldritch = { ["Body Armour"] = true, Helmet = true, Gloves = true, Boots = true, Amulet = true }
			if eldritch[name] and p.includeEldritch then
				options.includeEldritch = p.includeEldritch
				gen.lastIncludeEldritch = p.includeEldritch
			end
			if name == "Amulet" or name == "Belt" or name == "Weapon 1" or name == "Weapon 2" then gen.lastCopyEnchantMode = p.copyEnchantMode end
			if name == "Amulet" then options.includeTalisman = p.includeTalisman == true end
			if not isJewel and not isAbyssal then options.includeScourge = p.includeScourge == true end
		end
	end
	local statusIndex = 4
	if p.status then
		statusIndex = nil
		for i, id in ipairs(TRADE_STATUS) do
			if id == p.status then statusIndex = i break end
		end
		if not statusIndex then error("unknown trade status " .. tostring(p.status), 0) end
	end
	gen.tradeTypeIndex = statusIndex
	return options
end

function itemUtil.tradeQueryJson(query)
	if type(query) == "table" then
		return dkjson.encode({ query = query, sort = { ["statgroup.0"] = "desc" } })
	end
	return query
end

M.trade_search_start = function(p)
	ensureBuild()
	p = p or {}
	local target = itemUtil.tradeTarget(p)
	local gen = itemUtil.tradeGenerator()
	local options = itemUtil.tradeSearchOptions(p, target, gen)
	tradeState = { done = false }
	gen.requesterContext = nil
	gen.requesterCallback = function(_, query, errMsg)
		tradeState.done = true
		tradeState.query = itemUtil.tradeQueryJson(query)
		tradeState.err = errMsg and tostring(errMsg) or nil
	end
	gen:StartQuery(target.slot, options)
	if not gen.calcContext or not gen.calcContext.co then
		-- StartQuery bailed (unsupported slot/item type)
		if not tradeState.done then error("this slot's item type is not supported for trade search generation", 0) end
	end
	return { started = true }
end

M.trade_search_step = function(p)
	if not tradeState then error("no trade search in progress", 0) end
	local steps = tonumber(p and p.steps) or 40
	for _ = 1, steps do
		if tradeState.done or not tradeGen.calcContext or not tradeGen.calcContext.co then break end
		tradeGen:OnFrame()
	end
	if not tradeState.done and (not tradeGen.calcContext or not tradeGen.calcContext.co) then
		tradeGen:FinishQuery()
	end
	return { done = tradeState.done and true or false }
end

M.trade_search_result = function()
	if not tradeState or not tradeState.done then error("no finished trade search", 0) end
	if tradeState.err then error(tradeState.err, 0) end
	return { query = tradeState.query, state = itemUtil.tradeLinkState(tradeState.query) }
end

-- The trade sites open a search from its gzipped query in the link's path; pathofexile2.com ignores ?q=.
function itemUtil.tradeLinkState(query)
	if type(query) == "string" then query = (dkjson.decode(query) or {}).query end
	return query and (itemUtil.tradeHelpers().B64GzipEncode(dkjson.encode(query))) or nil
end

-- PoE2 trade lives on pathofexile2.com/trade; PoB still builds and parses pathofexile.com/trade2 links.
itemUtil.POE2_TRADE_SEARCH, itemUtil.POB_TRADE_SEARCH = "https://pathofexile2.com/trade/search/", "https://www.pathofexile.com/trade2/search/"

function itemUtil.tradeSiteUrl(url)
	if not IS_POE2 or type(url) ~= "string" or url:sub(1, #itemUtil.POB_TRADE_SEARCH) ~= itemUtil.POB_TRADE_SEARCH then return url end
	return itemUtil.POE2_TRADE_SEARCH .. url:sub(#itemUtil.POB_TRADE_SEARCH + 1)
end

function itemUtil.pobTradeUrl(url)
	if not IS_POE2 or type(url) ~= "string" then return url end
	local rest = url:match("^https://pathofexile2%.com/trade/search/(.*)$") or url:match("^https://www%.pathofexile2%.com/trade/search/(.*)$")
	return rest and itemUtil.POB_TRADE_SEARCH .. rest or url
end

M.weighted_trade_link = function(p)
	ensureBuild()
	local slotName = itemUtil.resolveSlotName(p.slot)
	local target = itemUtil.tradeTarget({ slotName = slotName })
	local item = new("Item"):Item(p.item_text)
	if not item.base then error("could not parse item text (unrecognised base type or format)", 0) end
	if item.rarity ~= "RARE" or item.clusterJewel then error("weighted search requires a supported rare item", 0) end
	if target.slot.inactive or not build.itemsTab:IsItemValidForSlot(item, slotName) then
		error(item.name .. " does not fit active slot " .. slotName, 0)
	end
	local realm = p.realm or (IS_POE2 and "poe2" or "pc")
	if realm ~= itemUtil.tradeRealm(realm) then error("unsupported trade realm for this game", 0) end
	local league = p.league:match("^%s*(.-)%s*$")
	if league == "" or league == "." or league == ".." or league:find("[%c/\\]") then error("invalid trade league", 0) end

	local statWeights = p.stat_weights
	if statWeights then
		local known, seen = {}, {}
		for _, stat in ipairs(data.powerStatList) do
			if stat.stat and not stat.ignoreForItems then known[stat.stat] = true end
		end
		if #statWeights == 0 then error("stat_weights needs at least one stat", 0) end
		for _, weight in ipairs(statWeights) do
			if not known[weight.stat] or seen[weight.stat] then
				error("unknown or duplicate build stat " .. tostring(weight.stat), 0)
			end
			seen[weight.stat] = true
		end
	end

	-- Keep the chat generator separate from the stepped Trader search.
	if not itemUtil.weightedTradeGen then
		itemUtil.weightedTradeGen = new("TradeQueryGenerator"):TradeQueryGenerator({})
	end
	local gen = itemUtil.weightedTradeGen
	local currency = p.currency == "equivalent" and "" or p.currency
	local validCurrency = false
	for _, entry in ipairs(itemUtil.tradeCurrencies(gen)) do
		if entry.id == currency then validCurrency = true break end
	end
	if not validCurrency then error("unsupported trade currency: " .. p.currency, 0) end
	local options = itemUtil.tradeSearchOptions({
		statWeights = statWeights, status = p.status, maxPrice = p.max_price, maxPriceType = currency,
		maxLevel = p.max_level, sockets = p.sockets, links = p.links,
		jewelType = item.base.subType == (IS_POE2 and "Radius" or "Abyss") and item.base.subType or nil,
	}, target, gen)
	if p.sockets and not options.sockets then error("socket filter is unavailable for this slot", 0) end
	if p.links and not options.links then error("link filter is unavailable for this slot or game", 0) end

	local query, queryError
	gen.requesterCallback = function(_, result, err)
		query, queryError = itemUtil.tradeQueryJson(result), err
	end
	-- The generator looks up the reference in its item table and calculates against the live build.
	gen.itemsTab = { build = build, items = { item } }
	local ok, err = pcall(function()
		gen:StartQuery({ slotName = slotName, selItemId = 1 }, options)
		local co = gen.calcContext.co
		if not co then error("this item's category is unsupported by the weighted trade generator", 0) end
		local deadline = GetTime() + 30000
		while coroutine.status(co) ~= "dead" do
			if GetTime() >= deadline then error("weighted trade calculation timed out", 0) end
			local resumed, failure = coroutine.resume(co, gen)
			if not resumed then error(failure, 0) end
		end
		gen.calcContext.co = nil
		gen:FinishQuery()
	end)
	if gen.calcContext.popup and main.popups[1] == gen.calcContext.popup then main:ClosePopup() end
	gen.itemsTab, gen.requesterCallback, gen.calcContext = nil, nil, {}
	if not ok then error(err, 0) end
	if queryError then error(queryError, 0) end
	local search = query and dkjson.decode(query)
	local weight = search and search.query and search.query.stats and search.query.stats[1]
	if not weight or weight.type ~= "weight" or not weight.filters[1] then
		error("PoB found no mods to weigh for this item and build objective", 0)
	end
	local base = IS_POE2 and itemUtil.POE2_TRADE_SEARCH .. "poe2/" or ("https://www.pathofexile.com/trade/search/" .. (realm == "pc" and "" or realm .. "/"))
	return {
		tradeUrl = base .. urlEncode(league) .. "/" .. itemUtil.tradeLinkState(query),
		itemName = item.name, slot = slotName, realm = realm, league = league, maxPrice = p.max_price, currency = p.currency,
	}
end

-- With a realm, that realm's leagues. Without one, each league once, as the links built before realms needed.
M.trade_leagues = function(p)
	local api = IS_POE2 and "trade2" or "trade"
	local body, err = native.http_get("https://www.pathofexile.com/api/" .. api .. "/data/leagues", "Path of Building/" .. (launch and launch.versionNumber or "2"))
	if not body then error(err or "download failed", 0) end
	local decoded = dkjson.decode(body)
	local realm = p and p.realm and itemUtil.tradeRealm(p.realm)
	local leagues = array({})
	local seen = {}
	for _, l in ipairs((decoded and decoded.result) or {}) do
		if l.id and not seen[l.id] and (not realm or l.realm == realm) then
			seen[l.id] = true
			leagues[#leagues + 1] = { id = l.id, text = l.text or l.id, realm = opt(l.realm) }
		end
	end
	if #leagues == 0 then error("league list unavailable", 0) end
	return { leagues = leagues }
end

-- PoB's currency rates, which the price sorts need. Its own downloader does nothing headless, so it is lent a plain GET.
M.trade_rates = function(p)
	ensureBuild()
	if type(p) ~= "table" or type(p.league) ~= "string" then error("params.league is required", 0) end
	local tq = build.itemsTab.tradeQuery
	local realm = itemUtil.tradeRealm(p.realm)
	tq.pbRealm, tq.pbLeague = realm, p.league
	tq.controls.pbNotice = tq.controls.pbNotice or {}
	tq.controls.pbNotice.label = nil
	local kept = rawget(launch, "DownloadPage")
	launch.DownloadPage = function(_, url, callback)
		local body, err = native.http_get(url, "Path of Building/" .. (launch.versionNumber or "2"))
		if body then callback({ body = body, header = "" }, nil) else callback(nil, err or "download failed") end
	end
	local ok, err = pcall(tq.PullCXData, tq)
	launch.DownloadPage = kept
	if not ok then error(err, 0) end
	local rates = {}
	local map = tq.pbCurrencyConversion[realm] and tq.pbCurrencyConversion[realm][p.league]
	for currency, value in pairs(type(map) == "table" and map or {}) do
		if type(value) == "number" and value == value and value ~= math.huge then rates[currency] = value end
	end
	return { rates = next(rates) and rates or null, notice = opt(tq.controls.pbNotice.label) }
end

function itemUtil.weightGroup(body)
	local search = type(body) == "string" and dkjson.decode(body)
	for _, group in ipairs(type(search) == "table" and type(search.query) == "table" and search.query.stats or {}) do
		if (group.type == "weight" or group.type == "weight2") and group.filters then return group, search end
	end
end

-- PoB lists the weighted stats most useful first, so a search over the site's size limit loses its last ones.
function itemUtil.liveTrim(live, body)
	local limit = itemUtil.liveLimit
	local group, search = itemUtil.weightGroup(limit and body)
	if not group or #group.filters <= limit.weights then return body end
	live.row.trimmed = { used = limit.weights, total = #group.filters }
	local kept = array({})
	for i = 1, limit.weights do kept[i] = group.filters[i] end
	group.filters = kept
	-- PoB's minimum is a share of the sum over every stat, which the kept ones cannot reach.
	group.value = nil
	return dkjson.encode(search)
end

-- A trimmed search has no minimum for PoB to adjust, so its first answer, best sums first, is the one to use.
function itemUtil.liveSettle(live, body)
	local response = dkjson.decode(body)
	if type(response) ~= "table" or type(response.result) ~= "table" then return body end
	if #response.result == 0 then
		live.row.done, live.row.err = true, "No Matching Results Found"
		return nil
	end
	response.total = math.max(live.requests.maxFetchPerSearch + 1, math.min(9999, tonumber(response.total) or 0))
	return dkjson.encode(response)
end

-- True when the refused search goes out again with fewer weighted stats.
function itemUtil.liveRefused(live, request, body)
	local signIn = body:find("Logging in will increase this limit", 1, true) ~= nil
	live.row.signIn = signIn
	local group = itemUtil.weightGroup(request.sent)
	local size = group and #group.filters or 0
	if size <= 2 then
		live.row.refusal = "complex"
		return false
	end
	itemUtil.liveLimit = { weights = size <= 4 and size - 1 or math.floor(size / 2), signIn = signIn }
	table.insert(live.requests.requestQueue.search, 1, request)
	return true
end

-- Live results: PoB's TradeQuery queues its searches, and the host sends each one with the user's sign-in.
function itemUtil.liveDrain(live)
	local out = array({})
	for kind, queue in pairs(live.requests.requestQueue) do
		while queue[1] do
			local request = table.remove(queue, 1)
			itemUtil.liveId = (itemUtil.liveId or 0) + 1
			live.pending[itemUtil.liveId] = request
			request.kind = kind
			request.sent = kind == "search" and itemUtil.liveTrim(live, request.body) or request.body
			out[#out + 1] = { id = itemUtil.liveId, kind = kind, url = request.url, body = opt(request.sent) }
		end
	end
	return out
end

function itemUtil.liveStats(weights, base, evaluation)
	local function value(output, stat)
		local v = tonumber(output[stat]) or 0
		if stat == "FullDPS" and v == 0 then
			v = (tonumber(output.TotalDPS) or 0) + (tonumber(output.TotalDotDPS) or 0) + (tonumber(output.CombinedDPS) or 0)
		end
		return v
	end
	local stats, weightSum, score = array({}), 0, 0
	for i, statTable in ipairs(weights) do
		local detail = evaluation.statDetails and evaluation.statDetails[i]
		local change = detail and detail.percentChange
		if not change then
			-- PoE1's TradeQuery reports no per-stat change, so it comes from the weighted outputs it keeps.
			local before, after = value(base, statTable.stat), value(evaluation.output, statTable.stat)
			local ratio = before ~= 0 and after / before or 1
			change = statTable.transform and (statTable.transform(ratio) - statTable.transform(1)) * 100 or (ratio - 1) * 100
		end
		if change ~= change then change = 0 end
		change = math.max(-99999, math.min(99999, change))
		stats[#stats + 1] = { label = statTable.label, stat = statTable.stat, change = change, weight = statTable.weightMult }
		weightSum = weightSum + statTable.weightMult
		score = score + change * statTable.weightMult
	end
	return stats, weightSum > 0 and score / weightSum or null
end

-- What PoB's Trader does to found items before it weighs them: the rune, anoint, eldritch and enchant choices.
function itemUtil.liveAdjust(live, safe)
	local gen, itemsTab, slotName = live.tq.tradeQueryGenerator, build.itemsTab, live.row.target.slotTbl.slotName
	for _, entry in ipairs(safe) do
		pcall(function()
			local item = new("Item"):Item(entry.item_string)
			if not item.base then return end
			if IS_POE2 then
				if gen.lastAugmentBehaviour == "Copy Current" or gen.lastAnointBehaviour == "Copy Current" then
					if not item.type then return end
					itemsTab:CopyAnointsAndAugments(item, true, true, slotName)
				elseif gen.lastAugmentBehaviour == "Remove" then
					local validRunes = itemsTab:GetValidRunesForItem(item)
					for index, rune in ipairs(item.runes or {}) do
						if not itemsTab:IsSocketBoundRune(item, rune, validRunes) then item.runes[index] = "None" end
					end
					item:UpdateRunes()
				elseif gen.lastAnointBehaviour == "Remove" then
					item.enchantModLines = {}
				else
					return
				end
			else
				item:NormaliseQuality()
				if gen.lastIncludeEldritch == "Copy Current" or gen.lastCopyEnchantMode == "Copy Current" then
					itemsTab:CopyAnointsAndEldritchImplicits(item, true, true, slotName)
				elseif gen.lastIncludeEldritch == "Remove" then
					if item.tangle or item.cleansing then item.implicitModLines = {} end
				elseif gen.lastCopyEnchantMode == "Remove" then
					item.enchantModLines = {}
				end
			end
			entry.item_string = item:BuildRaw()
		end)
	end
end

-- A row's stored listings in one of PoB's four orders, each weighed against the build as it is now.
function itemUtil.liveList(key, sort, weights)
	local tq = build.itemsTab.tradeQuery
	local entries = tq.resultTbl[key]
	if not entries then error("this row has no trade results", 0) end
	tq.sortModes = tq.sortModes or {
		StatValue = "(Highest) Stat Value",
		StatValuePrice = "Stat Value / Price",
		Price = "(Lowest) Price",
		Weight = "(Highest) Weighted Sum",
	}
	local kept = tq.statSortSelectionList
	tq.statSortSelectionList = weights
	local ok, out = pcall(function()
		local order, unpriced = nil, false
		if sort ~= "Weight" then
			local sorted, problem = tq:SortFetchResults(key, tq.sortModes[sort] or tq.sortModes.StatValue)
			if problem == "MissingConversionRates" then
				unpriced = true
				sorted = tq:SortFetchResults(key, tq.sortModes.StatValue)
			end
			order = sorted
		end
		if not order then
			order = {}
			for index = 1, #entries do order[index] = { index = index } end
		end
		local calcFunc, baseOutput = build.calcsTab:GetMiscCalculator()
		local base = tq:ReduceOutput(baseOutput)
		local results = array({})
		for _, position in ipairs(order) do
			local entry = entries[position.index]
			local evaluated, evaluation = pcall(tq.GetResultEvaluation, tq, key, position.index)
			local best = evaluated and evaluation and evaluation[1]
			if entry and best then
				local item = new("Item"):Item(entry.item_string)
				local stats, score = itemUtil.liveStats(weights, base, best)
				local weight = tonumber(best.weight) or 0
				results[#results + 1] = {
					index = position.index,
					name = item.name,
					rarity = opt(item.rarity),
					raw = entry.item_string,
					amount = tonumber(entry.amount) or 0,
					currency = tostring(entry.currency or ""),
					priceType = opt(entry.priceType),
					whisper = opt(entry.whisper),
					trader = opt(entry.trader),
					weight = weight == weight and math.max(-1e9, math.min(1e9, weight)) or 0,
					score = score,
					stats = stats,
				}
			end
		end
		return { results = results, unpriced = unpriced }
	end)
	tq.statSortSelectionList = kept
	if not ok then error(out, 0) end
	return out
end

function itemUtil.liveFinish(live)
	local row, tq = live.row, live.tq
	local target = row.target
	local selected = target.slotTbl.selectedJewelNodeId and build.itemsTab.sockets[target.slotTbl.selectedJewelNodeId]
		or (not target.special and target.slot) or nil
	local safe = tq:FilterToSafeItems(row.items or {}, selected and selected.slotName)
	if not row.byUrl then itemUtil.liveAdjust(live, safe) end
	tq.slotTables[row.key] = target.slotTbl
	tq.resultTbl[row.key] = safe
	tq.lastQueries[row.key] = row.query
	if tq.onlyWeightedBaseOutput then tq.onlyWeightedBaseOutput[row.key] = nil end
	local listed = itemUtil.liveList(row.key, row.sort, live.weights)
	row.results, row.unpriced = listed.results, listed.unpriced
end

function itemUtil.liveState(live)
	local row = live.row
	local requests = itemUtil.liveDrain(live)
	if row.done and not row.err and not row.results then itemUtil.liveFinish(live) end
	return {
		requests = requests,
		done = row.done,
		error = opt(row.err),
		results = row.results or null,
		unpriced = row.unpriced == true,
		queryId = opt(row.queryId),
		refusal = opt(row.refusal),
		trimmed = opt(row.trimmed),
		signInHelps = row.signIn == true or (row.trimmed ~= nil and itemUtil.liveLimit ~= nil and itemUtil.liveLimit.signIn),
		equipSlot = opt(row.target.slot and row.target.slot.slotName),
	}
end

-- `query` is a generated search, which PoB may repeat with adjusted weights; `url` prices a pasted trade link as it is.
-- `fullSize` forgets the size limit an earlier search ran into; `similar` keeps the Trader's own listings for the slot.
M.trade_results_start = function(p)
	ensureBuild()
	p = p or {}
	local target = itemUtil.tradeTarget(p)
	if type(p.league) ~= "string" or p.league == "" then error("params.league is required", 0) end
	local byUrl = type(p.url) == "string" and p.url ~= ""
	if not byUrl and type(p.query) ~= "string" then error("params.query or params.url is required", 0) end
	if p.fullSize then itemUtil.liveLimit = nil end
	local tq = build.itemsTab.tradeQuery
	tq.tradeQueryGenerator = itemUtil.tradeGenerator()
	local realm = itemUtil.tradeRealm(p.realm)
	tq.pbRealm, tq.pbLeague = realm, p.league
	local requests = tq.tradeQueryRequests
	requests.requestQueue.search, requests.requestQueue.fetch = {}, {}
	requests.maxFetchPerSearch = 10 * math.max(1, math.min(10, math.floor(tonumber(p.pages) or 2)))
	local row = { key = p.similar and "similar" or target.key, target = target, done = false, sort = p.sort, byUrl = byUrl }
	local live = { tq = tq, requests = requests, weights = itemUtil.tradeWeights(p.statWeights), pending = {}, row = row }
	itemUtil.live = live
	local function finished(items, errMsg, query)
		-- PoE2 hands back the query it ended on after adjusting the weights; PoE1 sends none.
		row.done, row.err, row.items, row.query = true, errMsg and tostring(errMsg) or nil, items, query or p.query
	end
	local ok, err
	if byUrl then
		local link = itemUtil.pobTradeUrl(p.url)
		-- PoE2's PoB encodes the league again without decoding it first.
		if IS_POE2 then link = link:gsub("%%(%x%x)", function(hex) return string.char(tonumber(hex, 16)) end) end
		ok, err = pcall(requests.SearchWithURL, requests, link, finished)
	else
		ok, err = pcall(requests.SearchWithQueryWeightAdjusted, requests, realm, p.league, p.query, finished, { callbackQueryId = function(id) row.queryId = id end })
	end
	if not ok then row.done, row.err = true, byUrl and "Invalid URL" or tostring(err) end
	return itemUtil.liveState(live)
end

M.trade_results_reply = function(p)
	local live = itemUtil.live
	local id = tonumber(p and p.id)
	local request = live and id and live.pending[id]
	if not request then error("that trade request is no longer wanted", 0) end
	live.pending[id] = nil
	local status = tonumber(p.status) or 0
	if request.kind == "search" and status == 400 and type(p.body) == "string" and p.body:find("Query is too complex", 1, true)
		and itemUtil.liveRefused(live, request, p.body) then
		return itemUtil.liveState(live)
	end
	local body = type(p.body) == "string" and p.body or ""
	if request.kind == "search" and status == 200 and request.sent ~= request.body then
		body = itemUtil.liveSettle(live, body)
		if not body then return itemUtil.liveState(live) end
	end
	local failed = status ~= 200 and ("Response code: " .. status) or nil
	local ok, err = pcall(request.callback, body, failed, unpack(request.callbackParams or {}))
	if not ok then live.row.done, live.row.err = true, tostring(err) end
	return itemUtil.liveState(live)
end

-- A row's listings again: in another order, with other weights, or after the build changed.
M.trade_results = function(p)
	ensureBuild()
	local key = tostring(p and p.key or "")
	local listed = itemUtil.liveList(key, p.sort, itemUtil.tradeWeights(p.statWeights))
	return { results = listed.results, unpriced = listed.unpriced }
end

-- Reads only what the Trader stored; seller names stay out because they name other players.
M.trade_results_stored = function(p)
	ensureBuild()
	p = p or {}
	if p.sort ~= nil and not ({ StatValue = true, StatValuePrice = true, Price = true, Weight = true })[p.sort] then
		error("sort must be StatValue, StatValuePrice, Price or Weight", 0)
	end
	local tq = build.itemsTab.tradeQuery
	tq.tradeQueryGenerator = tq.tradeQueryGenerator or itemUtil.tradeGenerator()
	local slotTables = tq.slotTables or {}
	local limit = math.max(1, math.min(20, math.floor(tonumber(p.limit) or 5)))
	local keys = {}
	for key in pairs(tq.resultTbl or {}) do
		if key ~= "similar" and slotTables[key] and (p.slot == nil or key == p.slot or key == "special:" .. tostring(p.slot)) then keys[#keys + 1] = key end
	end
	table.sort(keys)
	local weights = itemUtil.tradeWeights(nil)
	local rows = array({})
	for _, key in ipairs(keys) do
		local listed = itemUtil.liveList(key, p.sort, weights)
		local results = array({})
		for i = 1, math.min(limit, #listed.results) do
			local r = listed.results[i]
			r.whisper, r.trader = nil, nil
			results[i] = r
		end
		local slotTbl = slotTables[key]
		local socket = slotTbl.selectedJewelNodeId and build.itemsTab.sockets[slotTbl.selectedJewelNodeId]
		local special = key:match("^special:(.+)$")
		rows[#rows + 1] = {
			key = key,
			special = special or null,
			slot = slotTbl.selectedSlotName or (socket and socket.slotName) or (not special and key) or null,
			total = #listed.results,
			unpriced = listed.unpriced,
			results = results,
		}
	end
	local used = array({})
	for i, w in ipairs(weights) do used[i] = { stat = w.stat, weight = w.weightMult } end
	return { rows = rows, weights = used }
end

-- The search that finds one listing again. The weights PoB keeps here leave the trade site's page empty.
M.trade_result_query = function(p)
	ensureBuild()
	local tq = build.itemsTab.tradeQuery
	local key = tostring(p and p.key or "")
	local entry = tq.resultTbl[key] and tq.resultTbl[key][tonumber(p.index) or 0]
	local exact = entry and type(tq.lastQueries[key]) == "string" and dkjson.decode(tq.lastQueries[key])
	if not exact or type(exact.query) ~= "table" then error("no such trade result", 0) end
	local stats = array({})
	for _, group in ipairs(exact.query.stats or {}) do
		if group.type ~= "weight" and group.type ~= "weight2" then stats[#stats + 1] = group end
	end
	if #stats == 0 then stats[1] = { type = "and", filters = array({}) } end
	exact.query.stats = stats
	exact.query.filters = exact.query.filters or {}
	local trade = exact.query.filters.trade_filters or {}
	trade.disabled = false
	trade.filters = trade.filters or {}
	trade.filters.account = { input = entry.trader }
	local amount = tonumber(entry.amount)
	for _, currency in ipairs(itemUtil.tradeCurrencies(itemUtil.tradeGenerator())) do
		if amount and currency.id ~= "" and currency.id == entry.currency then
			trade.filters.price = { option = currency.id, min = amount, max = amount }
		end
	end
	exact.query.filters.trade_filters = trade
	local item = new("Item"):Item(entry.item_string)
	if item.base and not exact.query.type then
		-- PoB tells variants of a base apart with a suffix in brackets that the site does not know.
		exact.query.type = item.baseName:gsub("%s+%b()$", "")
	end
	if item.itemLevel then
		local group = IS_POE2 and "type_filters" or "misc_filters"
		local filters = exact.query.filters[group] or {}
		filters.disabled = false
		filters.filters = filters.filters or {}
		filters.filters.ilvl = { min = item.itemLevel, max = item.itemLevel }
		exact.query.filters[group] = filters
	end
	return { state = itemUtil.tradeLinkState(exact.query) }
end

-- GGG keeps both coins in one inventory; PoB's slotMap expects an inventory per coin.
function cmpUtil.placeCoins(character)
	for _, key in ipairs({ "equipment", "jewels" }) do
		for i = #character[key], 1, -1 do
			local item = character[key][i]
			local inventory = tostring(item.inventoryId)
			if inventory:find("^AssassinCoin") or item.baseType == "Prospero's Coin" then
				item.inventoryId = "AssassinCoin" .. (inventory:match("^AssassinCoin(%d)$") or (tonumber(item.x) or 0) + 1)
				if key == "jewels" then table.insert(character.equipment, table.remove(character.jewels, i)) end
			end
		end
	end
end

-- The host fetches the character from GGG's account API and PoB's ImportTab builds it.
function cmpUtil.characterData(p)
	if not p or type(p.data) ~= "string" then error("params.data is required", 0) end
	local character = dkjson.decode(p.data)
	if type(character) ~= "table" or type(character.passives) ~= "table" then
		error("the character data from pathofexile.com could not be read", 0)
	end
	if IS_POE2 then
		-- GGG marks these optional, and PoE2's ImportTab iterates them unguarded.
		for _, key in ipairs({ "equipment", "jewels", "skills" }) do character[key] = character[key] or {} end
		local passives = character.passives
		for _, key in ipairs({ "hashes", "specialisations", "skill_overrides", "jewel_data", "quest_stats" }) do passives[key] = passives[key] or {} end
		cmpUtil.placeCoins(character)
	end
	return character
end

-- PoB restores a skill's settings only when its gems are unchanged, so one swapped support would lose them.
function cmpUtil.skillStates()
	local states = {}
	for i, group in ipairs(build.skillsTab.socketGroupList) do
		local picked = group.displaySkillList and group.displaySkillList[group.mainActiveSkill or 1]
		local skillId = picked and picked.activeEffect.grantedEffect.id
		states[i] = { group = group, skillId = skillId, main = i == build.mainSocketGroup, calcs = i == tonumber(build.calcsTab.input.skill_number) }
	end
	return states
end

function cmpUtil.gemKey(gem)
	return gem.skillId or gem.gemId or gem.nameSpec or ""
end

function cmpUtil.activeKeys(group)
	local keys = {}
	for _, gem in ipairs(group.gemList) do
		local effect = gem.grantedEffect or (gem.gemData and gem.gemData.grantedEffect)
		if not (effect and effect.support) then keys[#keys + 1] = cmpUtil.gemKey(gem) end
	end
	return keys
end

function cmpUtil.sharedGems(a, b)
	local counts, shared = {}, 0
	for _, gem in ipairs(a.gemList) do counts[cmpUtil.gemKey(gem)] = (counts[cmpUtil.gemKey(gem)] or 0) + 1 end
	for _, gem in ipairs(b.gemList) do
		local key = cmpUtil.gemKey(gem)
		if (counts[key] or 0) > 0 then
			counts[key] = counts[key] - 1
			shared = shared + 1
		end
	end
	return shared
end

function cmpUtil.copySkillState(from, to)
	for _, key in ipairs({ "enabled", "includeInFullDPS", "groupCount", "mainActiveSkill", "mainActiveSkillCalcs" }) do to[key] = from[key] end
	if (to.label or "") == "" then to.label = from.label end
	-- A default attack comes back tied to the weapon set its weapon is in now.
	if to.set1 ~= false and to.set2 ~= false then to.set1, to.set2, to.set3 = from.set1, from.set2, from.set3 end
	local used = {}
	for _, gem in ipairs(to.gemList) do
		for i, old in ipairs(from.gemList) do
			if not used[i] and cmpUtil.gemKey(old) == cmpUtil.gemKey(gem) then
				used[i] = true
				for _, key in ipairs({ "enabled", "count", "enableGlobal1", "enableGlobal2", "reduxPickup" }) do gem[key] = old[key] end
				for key, twin in pairs(calcsSelection.twins) do
					if not key:find("^skillMinion") or gem[key] == nil then
						gem[key], gem[twin] = old[key], old[twin]
					end
				end
				break
			end
		end
	end
end

function cmpUtil.restoreSkills(states)
	local list = build.skillsTab.socketGroupList
	local ids, pairsFound, taken = {}, {}, {}
	for i, group in ipairs(list) do
		if group.id then ids[group.id] = true end
		local keys = table.concat(cmpUtil.activeKeys(group), "|")
		for j, state in ipairs(states) do
			if keys ~= "" and table.concat(cmpUtil.activeKeys(state.group), "|") == keys then
				pairsFound[#pairsFound + 1] = { new = i, old = j, gap = #group.gemList + #state.group.gemList - 2 * cmpUtil.sharedGems(group, state.group) }
			end
		end
	end
	table.sort(pairsFound, function(a, b)
		if a.gap ~= b.gap then return a.gap < b.gap end
		if a.old ~= b.old then return a.old < b.old end
		return a.new < b.new
	end)
	for _, pair in ipairs(pairsFound) do
		local state, group = states[pair.old], list[pair.new]
		if not state.index and not taken[pair.new] then
			state.index, taken[pair.new] = pair.new, true
			cmpUtil.copySkillState(state.group, group)
			if state.group.id and not ids[state.group.id] then
				group.id = state.group.id
				ids[group.id] = true
			end
		end
	end
	local function find(field)
		for _, state in ipairs(states) do
			if state[field] then
				if state.index then return state.index, state end
				local active = state.group.mainActiveSkill or 1
				local want = cmpUtil.activeKeys(state.group)
				want = want[active] or want[1]
				for i, group in ipairs(list) do
					if want and isValueInArray(cmpUtil.activeKeys(group), want) then return i, state end
				end
			end
		end
	end
	local index, old = find("main")
	if not index or not old.index then
		local active
		for i, skill in ipairs(index and list[index].displaySkillList or {}) do
			if skill.activeEffect.grantedEffect.id == old.skillId then active = i end
		end
		if not active then
			-- PoB's guess is the group with the most gems, on its first skill: for a meta gem that deals no damage.
			local candidates = { index }
			if not index then
				for i, group in ipairs(list) do
					if group.enabled then candidates[#candidates + 1] = i end
				end
			end
			local best = gemUtil.strongestSkill(candidates)
			if best then index, active = best.group, best.active end
		end
		if active then calcsSelection.setMainActiveSkill(list[index], active) end
	end
	build.mainSocketGroup = index or build.importTab:GuessMainSocketGroup() or 1
	build.calcsTab.input.skill_number = find("calcs") or build.mainSocketGroup
	M._path.keep()
	build.buildFlag = true
end

function cmpUtil.importCharacterParts(character, tree, gear)
	local importTab = build.importTab
	-- PoE2's ImportTab reads its options from its own checkboxes; PoE1's takes them as arguments.
	local options = importTab.controls
	if tree then
		if IS_POE2 then options.charImportTreeClearJewels.state = tree.deleteJewels end
		importTab:ImportPassiveTreeAndJewels(copyTable(character), tree.deleteJewels)
	end
	if gear then
		if IS_POE2 then
			options.charImportItemsClearItems.state = gear.deleteEquipment
			options.charImportItemsClearSkills.state = gear.deleteSkills
			options.charImportItemsIgnoreWeaponSwap.state = gear.ignoreWeaponSwap
		end
		local states = gear.deleteSkills and build.skillsTab.socketGroupList[1] and cmpUtil.skillStates()
		-- PoE1's import gives a Mercenary an item set of its own.
		local want = setUtil.wanted()
		importTab:ImportItemsAndSkills(copyTable(character), gear.deleteEquipment, gear.deleteSkills, gear.ignoreWeaponSwap)
		setUtil.keep(want)
		if IS_POE2 then
			gemUtil.mergeGranted()
		elseif states then
			build.buildFlag = true
			frame()
		end
		if states then cmpUtil.restoreSkills(states) end
	end
end

-- PoB's own fields, saved as hashes in the build file; Update from account finds the character by them.
function cmpUtil.linkCharacter(character, p)
	if type(character.name) ~= "string" then return end
	local importTab = build.importTab
	importTab.lastCharacterHash = common.sha1(character.name)
	importTab.lastLeague = type(character.league) == "string" and character.league or importTab.lastLeague
	if IS_POE2 then
		importTab.lastRealm = "PoE2"
	elseif type(p.realm) == "string" and p.realm ~= "" then
		importTab.lastRealm = p.realm:upper()
	end
	if type(p.account) == "string" and p.account ~= "" then importTab.lastAccountHash = common.sha1(p.account) end
end

M.import_character = function(p)
	local character = cmpUtil.characterData(p)
	gearUtil.endOptimiserRuns()
	M._revision.base = M._revision.now()
	main:SetMode("BUILD", false, (type(p.name) == "string" and p.name) or character.name or "Imported character")
	frame()
	main.__reduxBuildGeneration = main.__reduxBuildGeneration + 1
	M._scope = { build = main.__reduxBuildGeneration, root = main.__reduxBuildGeneration }
	build = main.modes["BUILD"]
	ensureBuild()
	cmpUtil.importCharacterParts(character, { deleteJewels = true }, { deleteEquipment = true, deleteSkills = true, ignoreWeaponSwap = false })
	cmpUtil.linkCharacter(character, p)
	refresh()
	return M.get_build()
end

M.import_character_into = function(p)
	ensureBuild()
	local character = cmpUtil.characterData(p)
	if not p.tree and not p.gear then error("choose the passive tree, the items and skills, or both", 0) end
	gearUtil.endOptimiserRuns()
	cmpUtil.importCharacterParts(character,
		p.tree and { deleteJewels = p.deleteJewels == true } or nil,
		p.gear and { deleteEquipment = p.deleteEquipment == true, deleteSkills = p.deleteSkills == true, ignoreWeaponSwap = p.ignoreWeaponSwap == true } or nil)
	cmpUtil.linkCharacter(character, p)
	build.itemsTab:AddUndoState()
	build.modFlag = true
	refresh()
	return M.get_build()
end

M.character_hashes = function(p)
	local hashes = {}
	for _, name in ipairs(p and type(p.names) == "table" and p.names or {}) do
		if type(name) == "string" then hashes[name] = common.sha1(name) end
	end
	return { hashes = hashes }
end

M.linked_character = function(p)
	ensureBuild()
	local importTab = build.importTab
	local hash = importTab.lastCharacterHash
	if type(hash) ~= "string" or hash == "" then return { linked = false, realm = null, league = null, name = null } end
	local name = null
	for _, n in ipairs(p and type(p.names) == "table" and p.names or {}) do
		if type(n) == "string" and common.sha1(n) == hash then
			name = n
			break
		end
	end
	return {
		linked = true,
		realm = type(importTab.lastRealm) == "string" and importTab.lastRealm:lower() or null,
		league = opt(importTab.lastLeague),
		name = name,
	}
end

function cmpUtil.copyItem(theirs)
	local item = new("Item"):Item(theirs.raw or theirs:BuildRaw())
	if not item.base then return nil end
	local itemsTab = build.itemsTab
	if item.uniqueID then
		for id, existing in pairs(itemsTab.items) do
			-- As PoB's own re-import does: the game's item id finds the copy the build already holds.
			if existing.uniqueID == item.uniqueID then
				item.id = id
				itemsTab.items[id] = item
				item:BuildModList()
				return item
			end
		end
	end
	itemsTab:AddItem(item, true)
	return item
end

function cmpUtil.socketKey(group)
	local names = {}
	for _, gem in ipairs(group.gemList or {}) do names[#names + 1] = gem.nameSpec or "" end
	return (group.slot or "") .. "|" .. table.concat(names, ",")
end

-- A PoB code is a whole build rather than GGG's character data, so the re-import copies its parts across.
M.merge_build = function(p)
	ensureBuild()
	p = p or {}
	if not p.tree and not p.gear then error("choose the passive tree, the items and skills, or both", 0) end
	local xml = p.xml or (p.code and decodeCode(p.code))
	if type(xml) ~= "string" or xml == "" then error("params.code or params.xml is required", 0) end
	local root = IS_POE2 and "PathOfBuilding2" or "PathOfBuilding"
	if not xml:find("<" .. root .. "[%s>]") then
		error("that build is not a " .. (IS_POE2 and "Path of Exile 2" or "Path of Exile 1") .. " build", 0)
	end
	local ok, entry = pcall(function() return new("CompareEntry"):CompareEntry(xml, "Import") end)
	if not ok or not entry or not entry.itemsTab then
		error("could not read that build" .. (ok and "" or (": " .. tostring(entry))), 0)
	end
	local itemsTab = build.itemsTab
	if entry.characterLevel then
		local previousLevel = build.characterLevel
		build.characterLevel = entry.characterLevel
		build.characterLevelAutoMode = false
		if build.characterLevel ~= previousLevel then
			build.configTab:BuildModList()
		end
	end

	if p.tree then
		if p.deleteJewels then
			for _, slot in pairs(itemsTab.slots) do
				local item = slot.nodeId and slot.selItemId ~= 0 and itemsTab.items[slot.selItemId]
				if item then itemsTab:DeleteItem(item, true) end
			end
		end
		local node = { elem = "Spec" }
		entry.treeTab.specList[entry.treeTab.activeSpec]:Save(node)
		for _, child in ipairs(node) do
			if child.elem == "Sockets" then
				for _, socket in ipairs(child) do
					local theirs = entry.itemsTab.items[tonumber(socket.attrib.itemId) or 0]
					local mine = theirs and cmpUtil.copyItem(theirs)
					socket.attrib.itemId = tostring(mine and mine.id or 0)
				end
			end
		end
		local active = build.treeTab.activeSpec
		local spec = new("PassiveSpec"):PassiveSpec(build, node.attrib.treeVersion or build.spec.treeVersion)
		spec:Load(node, build.dbFileName)
		spec.title = build.treeTab.specList[active].title
		build.treeTab.specList[active] = spec
		build.treeTab:SetActiveSpec(active)
		if spec.PostLoad then spec:PostLoad() end
	end

	if p.gear then
		if p.deleteEquipment then
			for _, slot in pairs(itemsTab.slots) do
				local item = not slot.nodeId and slot.selItemId ~= 0 and itemsTab.items[slot.selItemId]
				if item then itemsTab:DeleteItem(item, true) end
			end
		end
		for name, theirSlot in pairs(entry.itemsTab.slots) do
			local theirs = not theirSlot.nodeId and theirSlot.selItemId ~= 0 and entry.itemsTab.items[theirSlot.selItemId]
			if theirs and itemsTab.slots[name] and not (p.ignoreWeaponSwap and (name:find("Swap") or name:find("Set 3"))) then
				local mine = cmpUtil.copyItem(theirs)
				if mine then itemsTab.slots[name]:SetSelItemId(mine.id) end
			end
		end

		local skillsTab = build.skillsTab
		if p.deleteSkills then
			wipeTable(skillsTab.socketGroupList)
			skillsTab.controls.groupList.selIndex = nil
			skillsTab.controls.groupList.selValue = nil
		end
		local have = {}
		for _, group in ipairs(skillsTab.socketGroupList) do have[cmpUtil.socketKey(group)] = true end
		local saved = { elem = "Skills" }
		entry.skillsTab:Save(saved)
		local before = #skillsTab.socketGroupList
		for _, set in ipairs(saved) do
			if set.elem == "SkillSet" and tonumber(set.attrib.id) == entry.skillsTab.activeSkillSetId then
				for _, skill in ipairs(set) do
					skillsTab:LoadSkill(skill, skillsTab.activeSkillSetId)
					local added = skillsTab.socketGroupList[#skillsTab.socketGroupList]
					if #skillsTab.socketGroupList > before and have[cmpUtil.socketKey(added)] then
						table.remove(skillsTab.socketGroupList)
					else
						before = #skillsTab.socketGroupList
					end
				end
			end
		end
		if p.deleteSkills then
			build.mainSocketGroup = math.max(1, math.min(entry.mainSocketGroup or 1, #skillsTab.socketGroupList))
		end
		skillsTab:SetDisplayGroup()
	end

	itemsTab:PopulateSlots()
	itemsTab:AddUndoState()
	build.buildFlag = true
	build.modFlag = true
	refresh()
	return M.get_build()
end

-- ---------------------------------------------------------------------------
-- GGG Build Planner (*.build) import: JSON with passive stringIds, gem
-- metadata ids and gear hint text. Tree goes through PoB's own
-- ImportFromNodeList (weapon-set allocations included); gear hints land in
-- Notes. The class is inferred by walking the imported node set from each
-- class start.
-- ---------------------------------------------------------------------------

function plannerUtil.parse(json, label)
	if type(json) ~= "string" then error("params.json is required", 0) end
	local where = label and (label .. ": ") or ""
	-- strip a UTF-8 BOM; GGG writes plain UTF-8, other tools may not
	local dat, _, jsonErr = dkjson.decode((json:gsub("^\239\187\191", "")))
	if dat == nil then
		error(where .. "not a valid .build file: " .. tostring(jsonErr or "JSON parse failed"), 0)
	end
	if type(dat) ~= "table" or dat[1] ~= nil then
		error(where .. "not a valid .build file: the top level must be a single Build object", 0)
	end
	if dat.name ~= nil and type(dat.name) ~= "string" then
		error(where .. 'not a valid .build file: "name" must be a string', 0)
	end
	-- The schema allows array entries to be plain id strings or objects with
	-- an `id`; validate both and collect precise problems instead of failing
	-- silently.
	local problems = {}
	for _, field in ipairs({ "passives", "skills", "inventory_slots" }) do
		local v = dat[field]
		if v ~= nil and (type(v) ~= "table" or (next(v) ~= nil and v[1] == nil)) then
			problems[#problems + 1] = '"' .. field .. '" must be an array'
			dat[field] = nil
		end
	end
	return dat, problems
end

-- level_interval: [lo, hi] or a single level (taken as "from here on").
function plannerUtil.interval(entry)
	local li = type(entry) == "table" and entry.level_interval
	if type(li) == "number" then return li, 100 end
	if type(li) == "table" and tonumber(li[1]) then return tonumber(li[1]), tonumber(li[2]) or 100 end
	return 0, 100
end

-- Progression files list early-only entries; one import keeps what is active at the highest level reached.
function plannerUtil.finalLevel(dat)
	local level = 0
	for _, field in ipairs({ "passives", "skills" }) do
		for _, v in ipairs(dat[field] or {}) do
			if type(v) == "table" then
				local _, hi = plannerUtil.interval(v)
				if hi > level then level = hi end
			end
		end
	end
	return level == 0 and 100 or level
end

-- A levelling path gives nearly every passive its own start level; stages share a few.
function plannerUtil.followsPath(dat)
	local starts, count = {}, 0
	for _, entry in ipairs(dat.passives or {}) do
		local lo = plannerUtil.interval(entry)
		if not starts[lo] then
			starts[lo] = true
			count = count + 1
		end
	end
	return count > 2 and #dat.passives < count * 4
end

function plannerUtil.pathFrom(dat, level, byString)
	if not plannerUtil.followsPath(dat) then return nil end
	local events = {}
	for i, entry in ipairs(dat.passives) do
		local id = type(entry) == "table" and entry.level_interval ~= nil and byString[entry.id]
		local lo, hi = plannerUtil.interval(entry)
		if id and lo <= level then
			events[#events + 1] = { at = lo, order = i, id = id, set = tonumber(entry.weapon_set) or 0 }
			if hi < level then events[#events + 1] = { at = hi + 1, order = 0, id = id, remove = true } end
		end
	end
	table.sort(events, function(a, b)
		if a.at ~= b.at then return a.at < b.at end
		if a.order ~= b.order then return a.order < b.order end
		return a.id < b.id
	end)
	local path = {}
	for i, e in ipairs(events) do path[i] = { id = e.id, set = e.set, remove = e.remove } end
	return path
end

-- When the open tree's path holds each passive: node id -> { from, to, set, order }, a refund closing a span.
function plannerUtil.pathSpans()
	local path = M.get_levelling_path().path
	if path == null or #path.steps == 0 then return nil end
	local spans = {}
	for order, step in ipairs(path.steps) do
		local list = spans[step.id] or {}
		spans[step.id] = list
		local open = list[#list]
		if open and not open.to then open.to = step.level - 1 end
		if not step.remove then list[#list + 1] = { from = step.level, set = step.set, order = order } end
	end
	for id, list in pairs(spans) do
		local kept = {}
		for _, s in ipairs(list) do
			s.to = s.to or 100
			if s.to >= s.from then kept[#kept + 1] = s end
		end
		spans[id] = kept
	end
	return spans
end

function plannerUtil.stages(dat)
	local entries = {}
	for _, field in ipairs(plannerUtil.followsPath(dat) and { "skills", "inventory_slots" } or { "passives", "skills", "inventory_slots" }) do
		for _, v in ipairs(dat[field] or {}) do
			entries[#entries + 1] = v
			if field == "skills" and type(v) == "table" and type(v.support_skills) == "table" then
				for _, sup in ipairs(v.support_skills) do entries[#entries + 1] = sup end
			end
		end
	end
	local cuts, any = { [1] = true }, false
	for _, e in ipairs(entries) do
		if type(e) == "table" and e.level_interval ~= nil then
			any = true
			local lo, hi = plannerUtil.interval(e)
			if lo > 1 and lo <= 100 then cuts[math.floor(lo)] = true end
			if hi >= 1 and hi < 100 then cuts[math.floor(hi) + 1] = true end
		end
	end
	if not any then return {} end
	local levels = {}
	for level in pairs(cuts) do levels[#levels + 1] = level end
	table.sort(levels)
	local stages = {}
	for i, lo in ipairs(levels) do
		local hi = (levels[i + 1] or 101) - 1
		local active = {}
		for k, e in ipairs(entries) do
			local elo, ehi = plannerUtil.interval(e)
			if elo <= lo and lo <= ehi then active[#active + 1] = k end
		end
		local sig = table.concat(active, ",")
		local last = stages[#stages]
		if last and last.sig == sig then
			last.hi = hi
		elseif #active > 0 then
			stages[#stages + 1] = { lo = lo, hi = hi, sig = sig }
		end
	end
	for _, s in ipairs(stages) do s.name = s.lo == s.hi and ("Level " .. s.lo) or ("Level " .. s.lo .. "-" .. s.hi) end
	return stages
end

function plannerUtil.apply(dat, level, problems)
	local function activeAtTarget(entry)
		local lo, hi = plannerUtil.interval(entry)
		return lo <= level and level <= hi
	end
	local function entryId(v, where)
		if type(v) == "string" then return v, {} end
		if type(v) == "table" and type(v.id) == "string" then return v.id, v end
		problems[#problems + 1] = where .. ': expected an id string or an object with an "id" string'
		return nil
	end
	local spec = build.spec
	local byString = {}
	for id, node in pairs(spec.tree.nodes) do
		if node.stringId then byString[node.stringId] = id end
	end
	-- A node listed without weapon_set is part of the base tree even if it is
	-- also listed for a set; only nodes that appear exclusively for one set
	-- become set-specific (PoB allocMode 1-3). Getting this wrong severs the
	-- base tree and PoB prunes everything downstream.
	local hashList, weaponSets, missing, seen = {}, {}, {}, {}
	local inBase, inSet, passiveText, passiveAttr = {}, {}, {}, {}
	for i, pass in ipairs(dat.passives or {}) do
		local pid, entry = entryId(pass, "passives[" .. i .. "]")
		if pid and not activeAtTarget(entry) then pid = nil end
		if pid then
			local nid = entry.node and spec.tree.nodes[entry.node] and entry.node or byString[pid]
			if nid then
				passiveText[nid] = passiveText[nid] or entry.additional_text
				passiveAttr[nid] = passiveAttr[nid] or entry.attribute
				if not seen[nid] then
					seen[nid] = true
					hashList[#hashList + 1] = nid
				end
				local ws = tonumber(entry.weapon_set)
				if entry.weapon_set ~= nil and (not ws or ws < 0 or ws > 3 or ws % 1 ~= 0) then
					problems[#problems + 1] = "passives[" .. i .. ']: "weapon_set" must be 0, 1, 2 or 3'
					inBase[nid] = true
				elseif ws and ws > 0 then
					inSet[nid] = inSet[nid] or {}
					inSet[nid][ws] = true
				else
					inBase[nid] = true
				end
			else
				missing[#missing + 1] = pid
			end
		end
	end
	for nid, sets in pairs(inSet) do
		local only, count = nil, 0
		for set in pairs(sets) do only, count = set, count + 1 end
		if not inBase[nid] and count == 1 then
			weaponSets[nid] = only
		end
	end
	-- class and ascendancy: explicit metadata wins; an imported ascendancy
	-- node pins both; otherwise BFS the imported set from each class start.
	-- Twin classes share a start node; a tie goes to a class with ascendancies, then the lower id.
	-- How many imported nodes each class start can reach through the imported
	-- set. PoB deallocates anything not connected to the chosen start, so the
	-- class must match the tree even when the metadata says otherwise.
	local reach, score, bestCid, bestReach = {}, {}, nil, -1
	local cids = {}
	for cid in pairs(spec.tree.classes) do
		if type(cid) == "number" then cids[#cids + 1] = cid end
	end
	table.sort(cids)
	for _, cid in ipairs(cids) do
		local class = spec.tree.classes[cid]
		if type(class) == "table" and class.startNodeId and spec.nodes[class.startNodeId] then
			local visited = { [class.startNodeId] = true }
			local queue, reached = { spec.nodes[class.startNodeId] }, 0
			while #queue > 0 do
				local node = table.remove(queue)
				for _, other in ipairs(node.linked or {}) do
					if not visited[other.id] and seen[other.id] then
						visited[other.id] = true
						reached = reached + 1
						queue[#queue + 1] = other
					end
				end
			end
			reach[cid] = reached
			local playable = false
			for ascId in pairs(class.classes or {}) do
				if ascId ~= 0 then playable = true break end
			end
			score[cid] = reached * 2 + (playable and 1 or 0)
			if not bestCid or score[cid] > score[bestCid] then
				bestReach, bestCid = reached, cid
			end
		end
	end
	local function className(cid)
		local c = spec.tree.classes[cid]
		return (type(c) == "table" and c.name) or tostring(cid)
	end

	local classId, ascendClassId, classSource = nil, 0, nil
	local wantedAscend = dat.ascendancy or dat.ascendancy_class
	if type(wantedAscend) == "string" then
		-- display name ("Gemling Legionnaire"), the game's internal id ("Mercenary3") or a class name ("Ranger")
		local m = (spec.tree.ascendNameMap and spec.tree.ascendNameMap[wantedAscend])
			or (spec.tree.internalAscendNameMap and spec.tree.internalAscendNameMap[wantedAscend])
		if m and m.classId and m.ascendClassId then
			classId, ascendClassId, classSource = m.classId, m.ascendClassId, '"ascendancy" ' .. wantedAscend
		elseif spec.tree.classNameMap and spec.tree.classNameMap[wantedAscend] then
			classId, classSource = spec.tree.classNameMap[wantedAscend], '"ascendancy" ' .. wantedAscend
		else
			problems[#problems + 1] = '"ascendancy": unknown ascendancy ' .. wantedAscend .. " (inferred from the tree instead)"
		end
	end
	local ascFromNodes, ascNodeName
	for nid in pairs(seen) do
		local node = spec.nodes[nid]
		if node and node.ascendancyName and spec.tree.ascendNameMap and spec.tree.ascendNameMap[node.ascendancyName] then
			ascFromNodes, ascNodeName = spec.tree.ascendNameMap[node.ascendancyName], node.ascendancyName
			break
		end
	end
	if not classId and ascFromNodes then
		classId, ascendClassId, classSource = ascFromNodes.classId, ascFromNodes.ascendClassId, "its " .. ascNodeName .. " passives"
	end
	-- Ascendancy passives in the file settle the class. Guide sites export
	-- trees that need not path from the class start (the game's planner only
	-- highlights nodes), so reachability alone would misfile such a build
	-- under whichever start its nodes happen to touch.
	local pinned = ascFromNodes ~= nil and ascFromNodes.classId == classId
	if not pinned and classId and bestCid and #hashList > 0 and (reach[classId] or 0) * 2 < bestReach then
		problems[#problems + 1] = string.format(
			"%s says %s, but the passives connect to the %s start (%d of %d reachable vs %d) — imported as %s without an ascendancy; the file's class label is wrong or the tree is",
			classSource, className(classId), className(bestCid), reach[classId] or 0, #hashList, bestReach, className(bestCid))
		classId, ascendClassId = bestCid, 0
	end
	classId = classId or bestCid or build.classId or 0
	if not classSource and classId == bestCid and #hashList > 0 then
		local twins = {}
		for _, cid in ipairs(cids) do
			if cid ~= bestCid and score[cid] == score[bestCid]
				and spec.tree.classes[cid].startNodeId == spec.tree.classes[bestCid].startNodeId then
				twins[#twins + 1] = className(cid)
			end
		end
		if #twins > 0 then
			problems[#problems + 1] = string.format(
				"the file names no ascendancy and %s shares its start with %s, so it was imported as %s; change the class if the build is %s",
				className(bestCid), table.concat(twins, " and "), className(bestCid), table.concat(twins, " or "))
		end
	end
	spec:ImportFromNodeList(nil, classId, ascendClassId, 0, hashList, weaponSets, {}, {}, latestTreeVersion)
	-- a planner made on an older tree skips the nodes a later tree put between two of its passives
	local connectors = plannerUtil.connectors(spec, seen)
	local treeList = hashList
	if #connectors > 0 then
		treeList = copyTable(hashList, true)
		for _, nid in ipairs(connectors) do treeList[#treeList + 1] = nid end
		spec:ImportFromNodeList(nil, classId, ascendClassId, 0, treeList, weaponSets, {}, {}, latestTreeVersion)
		local names = {}
		for i = 1, math.min(#connectors, 5) do names[i] = spec.nodes[connectors[i]].dn end
		problems[#problems + 1] = string.format("Added %d passive%s the file skips between its own (%s%s), as the tree has changed since it was made",
			#connectors, #connectors == 1 and "" or "s", table.concat(names, ", "), #connectors > #names and ", …" or "")
	end
	spec:AddUndoState()
	-- PoB prunes nodes it cannot connect to the class start; report rather
	-- than pretend they were allocated
	local allocatedCount, prunedIds = 0, {}
	for _, nid in ipairs(hashList) do
		if spec.allocNodes[nid] then
			allocatedCount = allocatedCount + 1
		else
			prunedIds[#prunedIds + 1] = nid
		end
	end
	-- the format carries no character level; gem levels below follow the estimate
	if dat.characterLevel then
		build.characterLevelAutoMode = false
		build.characterLevel = dat.characterLevel
	elseif allocatedCount > 0 then
		build.characterLevelAutoMode = true
		build:EstimatePlayerProgress()
	end
	-- the format has no field for an attribute choice; nodes neither a note nor their id names wait for the requirements
	local attrById, attrOpen = { Strength = 0, Dexterity = 0, Intelligence = 0 }, {}
	for _, nid in ipairs(treeList) do
		local node = spec.allocNodes[nid]
		if node and node.isAttribute then
			local hint = passiveAttr[nid] or plannerUtil.attributeHint(passiveText[nid])
			local pick = hint or plannerUtil.attributeFromId(spec.tree.nodes[nid].stringId)
			local index = pick and spec:GetAttributeIndexForNodeId(nid, pick) or 0
			if index > 0 then
				spec:SwitchAttributeNode(nid, index)
				if not hint then attrById[pick] = attrById[pick] + 1 end
			else
				attrOpen[#attrOpen + 1] = nid
			end
		end
	end
	plannerUtil.allocCampaignRewards(spec, build.characterLevel or 1)
	spec:BuildAllDependsAndPaths()
	-- skills: one socket group per entry. The game references BaseItemTypes
	-- ids; PoB keys some gems (notably supports) under internal ids with the
	-- game's id in `gameId`, so resolve through both.
	local gameIdIndex
	local function lookup(gid)
		if data.gems[gid] then return gid end
		if not gameIdIndex then
			gameIdIndex = {}
			for key, gem in pairs(data.gems) do
				if gem.gameId and not gameIdIndex[gem.gameId] then gameIdIndex[gem.gameId] = key end
			end
		end
		if gameIdIndex[gid] then return gameIdIndex[gid] end
		for _, alt in ipairs({ (gid:gsub("/Gems/", "/Gem/")), (gid:gsub("/Gem/", "/Gems/")) }) do
			if data.gems[alt] then return alt end
			if gameIdIndex[alt] then return gameIdIndex[alt] end
		end
	end
	local stoodIn = {}
	local function findGem(gid)
		gid = tostring(gid or "")
		local key = lookup(gid)
		if key then return key end
		local alias = plannerUtil.gemAliases[(gid:gsub("/Gem/", "/Gems/"))]
		if alias then return lookup(alias) end
		local stem, tier = gid:match("^(.-)(Three)$")
		if not stem then stem, tier = gid:match("^(.-)(Two)$") end
		-- PoB's data lags new gem tiers; poe.ninja's PoB export puts the lower tier in their place too
		for _, lower in ipairs(tier == "Three" and { stem .. "Two", stem } or tier == "Two" and { stem } or {}) do
			key = lookup(lower)
			if key then
				if not stoodIn[gid] then
					stoodIn[gid] = true
					local name = data.gems[key].name
					problems[#problems + 1] = string.format("PoB has no data for %s yet, so %s stands in for it",
						name:gsub(" I+$", "") .. (tier == "Three" and " III" or " II"), name)
				end
				return key
			end
		end
	end
	build.spec.__reduxPath = dat.path or plannerUtil.pathFrom(dat, level, byString)
	local addedGroups, missingSkills = 0, {}
	-- planners often list a gem twice (socketed setup plus a bare mention);
	-- a bare repeat of an active already imported is dropped
	local seenActive = {}
	for i, sk in ipairs(dat.skills or {}) do
		local skId, skEntry = entryId(sk, "skills[" .. i .. "]")
		if skId and not activeAtTarget(skEntry) then skId = nil end
		local gid = skId and findGem(skId)
		local supports = type(skEntry and skEntry.support_skills) == "table" and skEntry.support_skills or {}
		if gid and not (seenActive[gid] and #supports == 0) then
			seenActive[gid] = true
			local group = { label = "", enabled = true, gemList = {} }
			local function addGem(id, from)
				local gemData = data.gems[id]
				local gem = {
					level = 1,
					quality = build.skillsTab.defaultGemQuality or 0,
					enabled = true,
					enableGlobal1 = true,
					enableGlobal2 = true,
					gemId = id,
					nameSpec = gemData.name,
					skillId = gemData.grantedEffectId,
				}
				gem.level = build.skillsTab:ProcessGemLevel(gemData)
				if type(from) == "table" then
					gem.level = tonumber(from.level) or gem.level
					gem.quality = tonumber(from.quality) or gem.quality
				end
				group.gemList[#group.gemList + 1] = gem
			end
			addGem(gid, skEntry)
			if skEntry.support_skills ~= nil and type(skEntry.support_skills) ~= "table" then
				problems[#problems + 1] = "skills[" .. i .. ']: "support_skills" must be an array'
			end
			for j, sup in ipairs(supports) do
				local supId, supEntry = entryId(sup, "skills[" .. i .. "].support_skills[" .. j .. "]")
				local sgid = supId and activeAtTarget(supEntry) and findGem(supId)
				if sgid then addGem(sgid, supEntry) elseif supId and activeAtTarget(supEntry) then missingSkills[#missingSkills + 1] = supId end
			end
			table.insert(build.skillsTab.socketGroupList, group)
			build.skillsTab:ProcessSocketGroup(group)
			addedGroups = addedGroups + 1
		elseif skId and not gid then
			missingSkills[#missingSkills + 1] = skId
		end
	end
	if dat.gemOrder then
		local waiting = {}
		for _, group in ipairs(build.skillsTab.socketGroupList) do
			for _, gem in ipairs(group.gemList) do
				if gem.gemId then
					waiting[gem.gemId] = waiting[gem.gemId] or {}
					table.insert(waiting[gem.gemId], gem)
				end
			end
		end
		for i, id in ipairs(dat.gemOrder) do
			local copies = waiting[findGem(id)]
			local gem = copies and table.remove(copies, 1)
			if gem then gem.reduxPickup = i end
		end
		build.skillsTab.skillSets[build.skillsTab.activeSkillSetId].reduxStageLevel = dat.gemOrder.level
	end
	if addedGroups > 0 then
		build.mainSocketGroup = 1
		build.skillsTab:AddUndoState()
	end
	-- gear: the format carries text hints, but they usually name a base plus
	-- numbered mod lines (and unique_name for uniques) — enough to build real
	-- items through PoB's parser. Uniques come from PoB's own unique DB when
	-- the name matches. Only unresolvable hints fall back to Notes.
	local invMapIn = {
		Weapon1 = "Weapon 1",
		Offhand1 = "Weapon 2",
		Weapon2 = "Weapon 1 Swap",
		Offhand2 = "Weapon 2 Swap",
		Weapon3 = "Weapon 1 Set 3",
		Offhand3 = "Weapon 2 Set 3",
		Helm1 = "Helmet",
		BodyArmour1 = "Body Armour",
		Gloves1 = "Gloves",
		Boots1 = "Boots",
		Belt1 = "Belt",
		Amulet1 = "Amulet",
		Ring1 = "Ring 1",
		Ring2 = "Ring 2",
		Ring3 = "Ring 3",
	}
	local gearAdded, gearHints, offhands = 0, {}, {}
	local hintReport = { items = 0, wanted = 0, resolved = 0, skipped = {}, seen = {} }
	local uniqueByTitle
	local function findUnique(title)
		if main.uniqueDB.loading then return nil end
		if not uniqueByTitle then
			-- the unique DB is keyed "Name, Base"
			uniqueByTitle = {}
			for key, dbItem in pairs(main.uniqueDB.list) do
				local t = key:match("^(.-),%s") or key
				if not uniqueByTitle[t] then uniqueByTitle[t] = dbItem end
			end
		end
		-- authors sometimes annotate the name, e.g. "Darkness Enthroned (gloves)"
		return uniqueByTitle[title] or main.uniqueDB.list[title] or uniqueByTitle[(title:gsub("%s*%b()%s*$", ""))]
	end
	for i, slot in ipairs(type(dat.inventory_slots) == "table" and dat.inventory_slots or {}) do
		if type(slot) ~= "table" then
			problems[#problems + 1] = "inventory_slots[" .. i .. "]: expected an object"
		elseif activeAtTarget(slot) then
			local iid = tostring(slot.inventory_id or "")
			local sx = tonumber(slot.slot_x) or 0
			local slotName = invMapIn[iid]
			if not slotName and iid == "Flask1" then slotName = "Flask " .. (sx + 1) end
			if not slotName and iid == "Charm1" then slotName = "Charm " .. (sx + 1) end
			-- the game's own id for charms, whose columns follow the two flasks
			if not slotName and iid == "Trinket1" and sx >= 2 then slotName = "Charm " .. (sx - 1) end
			local text = tostring(slot.additional_text or "")
			-- Guide sites wrap the hint text in their own markup (Maxroll:
			-- `<rgb(1,2,3)>{<b>{name}}`) and pad it with headings and `#`
			-- placeholder lines; only plain "base name, then one mod per line"
			-- is something PoB's item parser can take.
			local lines, numbered = {}, false
			for line in (text .. "\n"):gmatch("(.-)\n") do
				-- older PoB Redux exports wrote <b>name</b>
				line = line:gsub("<[^<>]*>{", ""):gsub("}", ""):gsub("</?%a+>", ""):gsub("\r", "")
				line = line:match("^%s*(.-)%s*$")
				if line ~= "" and not line:match("^%-+$") and not line:match(":$") then
					if #lines > 0 and line:match("^%d+[%.%)]%s") then numbered = true end
					lines[#lines + 1] = line
				end
			end
			local baseName = lines[1]
			-- Maxroll puts headings such as "Stat Priority" between the base and its numbered list
			local mods, valued = {}, {}
			for j = 2, #lines do
				if not numbered or lines[j]:match("^%d+[%.%)]%s") then
					local mod = lines[j]:gsub("^%d+[%.%)]%s+", "")
					mods[#mods + 1] = mod
					if not mod:find("#", 1, true) then valued[#valued + 1] = mod end
				end
			end
			local function makeItem(raw)
				local ok, made = pcall(function() return new("Item"):Item(raw) end)
				return ok and made or nil
			end
			local item
			local uniqueName = type(slot.unique_name) == "string" and slot.unique_name ~= "" and slot.unique_name or nil
			if uniqueName then
				local dbItem = findUnique(uniqueName)
				if dbItem then
					item = makeItem(dbItem:BuildRaw())
				elseif baseName then
					item = makeItem("Rarity: UNIQUE\n" .. uniqueName .. "\n" .. baseName .. "\n" .. table.concat(valued, "\n"))
				end
			elseif baseName then
				local ok, made = pcall(plannerUtil.itemFromHints, baseName, mods, math.max(1, build.characterLevel or 1), hintReport)
				item = ok and made or nil
				if not item then
					item = makeItem("Rarity: RARE\nImported " .. baseName .. "\n" .. baseName .. "\n" .. table.concat(valued, "\n"))
				end
				if not (item and item.base) and baseName:find("%(") then
					-- "Kamasan Tiara (Int Base)": the note after the base name is the author's
					local bare = baseName:gsub("%s*%b()%s*$", "")
					item = makeItem("Rarity: RARE\nImported " .. bare .. "\n" .. bare .. "\n" .. table.concat(valued, "\n"))
				end
			end
			if item and item.base then
				build.itemsTab:AddItem(item, true)
				if slotName and slotName:match("^Weapon 2") then
					offhands[#offhands + 1] = { item = item, slot = slotName }
				elseif slotName and build.itemsTab.slots[slotName] and build.itemsTab:IsItemValidForSlot(item, slotName) then
					build.itemsTab.slots[slotName]:SetSelItemId(item.id)
				end
				gearAdded = gearAdded + 1
			elseif #lines > 0 or uniqueName then
				gearHints[#gearHints + 1] = { id = iid, unique = uniqueName, text = text }
			end
		end
	end
	for _, entry in ipairs(dat.items or {}) do
		if plannerUtil.maxrollItem(entry) then
			gearAdded = gearAdded + 1
		else
			problems[#problems + 1] = "PoB could not read the item in " .. entry.slot
		end
	end
	if #offhands > 0 then
		-- an off-hand is valid only beside its main hand, and Giant's Blood comes from this tree's calculation
		build.itemsTab:PopulateSlots()
		frame()
		for _, o in ipairs(offhands) do
			if build.itemsTab:IsItemValidForSlot(o.item, o.slot) then
				build.itemsTab.slots[o.slot]:SetSelItemId(o.item.id)
			else
				local main = build.itemsTab.items[build.itemsTab.slots[(o.slot:gsub("^Weapon 2", "Weapon 1"))].selItemId]
				problems[#problems + 1] = string.format("%s cannot be held beside %s, so it is in your items but not equipped",
					o.item.name, main and main.name or "an empty main hand")
			end
		end
	end
	if gearAdded > 0 then
		build.itemsTab:PopulateSlots()
		build.itemsTab:AddUndoState()
	end
	if hintReport.wanted > 0 then
		local skipped = {}
		for i = 1, math.min(#hintReport.skipped, 5) do skipped[i] = hintReport.skipped[i] end
		problems[#problems + 1] = string.format(
			"The gear lists stats without values, so its %d items are example rares: %d of %d listed stats, each at its best tier for item level %d and rolled in the middle%s",
			hintReport.items, hintReport.resolved, hintReport.wanted, math.max(1, build.characterLevel or 1),
			#skipped > 0 and (". Not matched: " .. table.concat(skipped, ", ") .. (#hintReport.skipped > #skipped and ", …" or "")) or "")
	end
	local attrGiven = { Strength = 0, Dexterity = 0, Intelligence = 0 }
	if #attrOpen > 0 then
		build.buildFlag = true
		frame()
		local o = build.calcsTab.mainOutput or {}
		local short, fallback = {}, nil
		for _, name in ipairs(plannerUtil.ATTRIBUTES) do
			local abbr = name:sub(1, 3)
			short[name] = (o["Req" .. abbr] or 0) - (o[abbr] or 0)
			if not fallback or attrById[name] > attrById[fallback]
				or (attrById[name] == attrById[fallback] and (o[abbr] or 0) > (o[fallback:sub(1, 3)] or 0)) then
				fallback = name
			end
		end
		for _, nid in ipairs(attrOpen) do
			local pick, gap = fallback, 0
			for _, name in ipairs(plannerUtil.ATTRIBUTES) do
				if short[name] > gap then pick, gap = name, short[name] end
			end
			local index = spec:GetAttributeIndexForNodeId(nid, pick)
			if index > 0 then
				spec:SwitchAttributeNode(nid, index)
				short[pick] = short[pick] - 5
				attrGiven[pick] = attrGiven[pick] + 1
			end
		end
		spec:BuildAllDependsAndPaths()
		build.buildFlag = true
		frame()
	end
	local function attrCounts(counts)
		local parts = {}
		for _, name in ipairs(plannerUtil.ATTRIBUTES) do
			if counts[name] > 0 then parts[#parts + 1] = counts[name] .. " " .. name end
		end
		return table.concat(parts, ", ")
	end
	local byId, given = attrCounts(attrById), attrCounts(attrGiven)
	if byId ~= "" or given ~= "" then
		problems[#problems + 1] = "The file does not say which attribute its \"+5 to any Attribute\" passives take, so "
			.. (byId ~= "" and (byId .. " follow their node names") or "")
			.. (byId ~= "" and given ~= "" and " and " or "")
			.. (given ~= "" and (given .. " go to the gems' and gear's attribute requirements") or "")
	end
	if addedGroups > 0 then gemUtil.mergeGranted() end
	if #prunedIds > 0 then
		local amuletSlot = build.itemsTab.slots.Amulet
		local amulet = amuletSlot and build.itemsTab.items[amuletSlot.selItemId]
		local anointable = {}
		for _, nid in ipairs(prunedIds) do
			if spec.tree.nodes[nid] and spec.tree.nodes[nid].recipe then anointable[#anointable + 1] = nid end
		end
		-- poe.ninja lists the amulet's anoint as a passive; a lone one that cannot connect goes back on the amulet
		if amulet and #anointable == 1 and #(build.itemsTab:getAnoint(amulet) or {}) == 0 then
			M.set_item_anoint({ itemId = amulet.id, nodeId = anointable[1] })
			problems[#problems + 1] = "Anointed the amulet with " .. spec.tree.nodes[anointable[1]].dn .. ", which the file lists as a passive"
		else
			build.buildFlag = true
			frame()
		end
		-- an anoint or a jewel in the imported gear grants these passives
		local granted = build.calcsTab.mainEnv and build.calcsTab.mainEnv.grantedPassives or {}
		local names, pruned, grantable = {}, 0, false
		for _, nid in ipairs(prunedIds) do
			if granted[nid] then
				allocatedCount = allocatedCount + 1
			else
				pruned = pruned + 1
				grantable = grantable or (spec.nodes[nid] and spec.nodes[nid].type ~= "Socket")
				if #names < 5 then names[#names + 1] = (spec.nodes[nid] and spec.nodes[nid].dn) or tostring(nid) end
			end
		end
		if pruned > 0 then
			problems[#problems + 1] = string.format(
				"%d of %d passives could not be connected to the tree from the %s start and were dropped by PoB (%s%s).%s",
				pruned, #hashList, className(classId), table.concat(names, ", "), pruned > #names and ", …" or "",
				grantable and " An anoint or a jewel such as Megalomaniac may grant them; add that item to get them back." or "")
		end
	end
	-- the format has no "main skill"; pick the socket group PoB rates highest
	-- for damage (auras, buffs and item-granted groups never win by accident)
	if addedGroups > 0 then
		local candidates = {}
		for i, group in ipairs(build.skillsTab.socketGroupList) do
			if group.enabled and not group.source then candidates[#candidates + 1] = i end
		end
		if #candidates <= 1 then
			build.mainSocketGroup = candidates[1] or build.mainSocketGroup
		else
			local best, bestDps = candidates[1], -1
			for _, i in ipairs(candidates) do
				build.mainSocketGroup = i
				build.buildFlag = true
				frame()
				local o = build.calcsTab.mainOutput
				local dps = o and (o.CombinedDPS or o.TotalDPS or 0) or 0
				if dps > bestDps then bestDps, best = dps, i end
			end
			build.mainSocketGroup = best
		end
	end
	return {
		allocated = allocatedCount,
		requested = #hashList,
		missing = missing,
		missingSkills = missingSkills,
		groups = addedGroups,
		gear = gearAdded,
		hints = gearHints,
	}
end

function plannerUtil.importAll(parts, buildName)
	-- finish the unique-DB parse up front; gear import reads it
	while itemUtil.stepItemDb() do end
	M.new_build({ name = buildName, withoutRewards = true })
	local multi = #parts > 1
	local issues, missing, missingSkills, hints, seen = {}, {}, {}, {}, {}
	local function once(list, key, value)
		if seen[key] then return end
		seen[key] = true
		list[#list + 1] = value
	end
	local used, last = {}, nil
	local raised, raisedBy = {}, {}
	for i, part in ipairs(parts) do
		local name = (part.name:gsub("[{}]", ""))
		if multi then
			local n = 2
			local base = name
			while used[name] do
				name, n = base .. " " .. n, n + 1
			end
			used[name] = true
			if i == 1 then
				build.spec.title = name
				build.itemsTab.itemSets[build.itemsTab.activeItemSetId].title = name
				build.skillsTab.skillSets[build.skillsTab.activeSkillSetId].title = name
				build.configTab.configSets[build.configTab.activeConfigSetId].title = name
				build:SyncLoadouts()
			else
				build:NewLoadout(name)
			end
		end
		local problems = {}
		for _, s in ipairs(part.problems or {}) do problems[#problems + 1] = s end
		last = plannerUtil.apply(part.dat, part.level, problems)
		for _, s in ipairs(problems) do
			if not raisedBy[s] then
				raisedBy[s] = {}
				raised[#raised + 1] = s
			end
			local names = raisedBy[s]
			if names[#names] ~= name then names[#names + 1] = name end
		end
		for _, s in ipairs(last.missing) do once(missing, "p|" .. s, s) end
		for _, s in ipairs(last.missingSkills) do once(missingSkills, "g|" .. s, s) end
		for _, h in ipairs(last.hints) do once(hints, "h|" .. h.id .. "|" .. (h.unique or "") .. "|" .. h.text, h) end
	end
	for _, s in ipairs(raised) do
		local names = raisedBy[s]
		issues[#issues + 1] = #names == #parts and s or (table.concat(names, ", ") .. ": " .. s)
	end
	local dat = parts[1].dat
	local notes = {}
	if dat.author then notes[#notes + 1] = "Author: " .. tostring(dat.author) end
	if dat.link then notes[#notes + 1] = "Link: " .. tostring(dat.link) end
	if dat.description then notes[#notes + 1] = tostring(dat.description) end
	if #hints > 0 then
		notes[#notes + 1] = ""
		notes[#notes + 1] = "== Gear hints that could not be turned into items =="
		for _, hint in ipairs(hints) do
			notes[#notes + 1] = ""
			notes[#notes + 1] = "[" .. hint.id .. "]"
			if hint.unique then notes[#notes + 1] = hint.unique end
			notes[#notes + 1] = hint.text
		end
	end
	local all = {}
	for _, s in ipairs(issues) do all[#all + 1] = s end
	for _, s in ipairs(missing) do all[#all + 1] = "Unknown passive: " .. s end
	for _, s in ipairs(missingSkills) do all[#all + 1] = "Unknown gem: " .. s end
	if #all > 0 then
		notes[#notes + 1] = ""
		notes[#notes + 1] = "== Import issues =="
		for _, s in ipairs(all) do notes[#notes + 1] = "- " .. s end
	end
	if #notes > 0 then M.set_notes({ text = table.concat(notes, "\n") }) end
	M._path.keep()
	calcsSelection.startOnMainSkill()
	refresh()
	return {
		info = M.get_build(),
		allocated = last.allocated,
		requested = last.requested,
		missingPassives = strArray(missing),
		skillGroups = last.groups,
		missingSkills = strArray(missingSkills),
		gearItems = last.gear,
		gearHints = #hints,
		warnings = strArray(issues),
		loadouts = #parts,
	}
end

-- params: { json, name, stages }; stages = false keeps a levelling file as one loadout
M.import_game_build = function(p)
	if not p or type(p.json) ~= "string" then error("params.json is required", 0) end
	local dat, problems = plannerUtil.parse(p.json)
	local name = (p.name and p.name ~= "" and p.name) or dat.name or "Imported build"
	local stages = p.stages ~= false and plannerUtil.stages(dat) or {}
	if #stages < 2 then
		return plannerUtil.importAll({ { dat = dat, problems = problems, name = name, level = plannerUtil.finalLevel(dat) } }, name)
	end
	local parts = {}
	for i, s in ipairs(stages) do
		parts[i] = { dat = dat, problems = i == 1 and problems or {}, name = s.name, level = plannerUtil.followsPath(dat) and s.hi or s.lo }
	end
	return plannerUtil.importAll(parts, name)
end

plannerUtil.MAXROLL_SLOTS = {
	Weapon = "Weapon 1", Offhand = "Weapon 2", Weapon2 = "Weapon 1 Swap", Offhand2 = "Weapon 2 Swap", Weapon3 = "Weapon 1 Set 3", Offhand3 = "Weapon 2 Set 3",
	Helm = "Helmet", BodyArmour = "Body Armour", Gloves = "Gloves", Boots = "Boots", Belt = "Belt", Amulet = "Amulet", Ring = "Ring 1", Ring2 = "Ring 2", Ring3 = "Ring 3",
	Flask1 = "Flask 1", Flask2 = "Flask 2", Charm1 = "Charm 1", Charm2 = "Charm 2", Charm3 = "Charm 3", Coin1 = "Prospero's Coin 1", Coin2 = "Prospero's Coin 2",
}
plannerUtil.MAXROLL_CLASSES = {
	StrFourb = "Warrior", StrDexFour = "Duelist", StrDexFourb = "Mercenary", DexFour = "Ranger", DexFourb = "Huntress",
	DexIntFour = "Shadow", DexIntFourb = "Monk", IntFour = "Witch", IntFourb = "Sorceress", StrIntFourb = "Druid",
}
plannerUtil.MAXROLL_FRAMES = { normal = 0, magic = 1, rare = 2, unique = 3 }

function plannerUtil.statLines(stats)
	if not stats or not next(stats) then return {} end
	return data.describeStats(copyTable(stats), "stat_descriptions")
end

-- Maxroll leaves the name off some uniques; the one on this base sharing the most lines is it.
function plannerUtil.uniqueName(baseName, lines)
	local best, bestScore
	for _, item in pairs(main.uniqueDB.list) do
		if item.baseName == baseName then
			local keys, score = {}, 0
			for _, modLine in ipairs(item.explicitModLines) do keys[plannerUtil.statKey(modLine.line)] = true end
			for _, line in ipairs(lines) do
				if keys[plannerUtil.statKey(line)] then score = score + 1 end
			end
			if not best or score > bestScore then best, bestScore = item.title, score end
		end
	end
	return best
end

function plannerUtil.maxrollItem(entry)
	local src = entry.item
	local base = data.itemBases[src.base]
	local rarityFrame = plannerUtil.MAXROLL_FRAMES[src.rarity]
	if not base or not rarityFrame then return false end
	local mods, lines, explicit = {}, { implicit = {}, explicit = {}, enchant = {} }, {}
	for group, list in pairs(src.mods or {}) do
		local out = lines[group] or lines.explicit
		for id, stats in pairsSortByKey(list) do
			mods[group] = mods[group] or {}
			table.insert(mods[group], { id = id, stats = stats })
			for _, line in ipairs(plannerUtil.statLines(stats)) do
				out[#out + 1] = line
				if out == lines.explicit then explicit[#explicit + 1] = line end
			end
		end
	end
	local name = src.name or ""
	if src.rarity == "unique" and name == "" then name = plannerUtil.uniqueName(base.name, explicit) or "" end
	local sockets, runes, runeMods = {}, {}, plannerUtil.statLines(src.stats and src.stats.rune)
	for i = 1, table.maxn(src.sockets or {}) do
		sockets[i] = { type = "rune" }
		local rune = __rune_ids[tostring(src.sockets[i]):match("[^/]+$")]
		if rune then runes[#runes + 1] = { socket = i - 1, baseType = rune } end
	end
	local before = build.itemsTab.slots[entry.slot] and build.itemsTab.slots[entry.slot].selItemId
	build.importTab:ImportItem({
		id = entry.uid,
		frameType = rarityFrame,
		name = (src.rarity == "rare" and name == "") and "Imported" or (src.rarity == "magic" or src.rarity == "normal") and "" or name,
		typeLine = base.name,
		baseType = base.name,
		ilvl = tonumber(src.ilvl) or 0,
		properties = (tonumber(src.quality) or 0) > 0 and { { name = "Quality", values = { { "+" .. src.quality .. "%" } } } } or nil,
		corrupted = (tonumber(src.flags) or 0) % 2 == 1 or nil,
		sockets = sockets,
		socketedItems = runes,
		mods = mods,
		implicitMods = lines.implicit,
		explicitMods = lines.explicit,
		enchantMods = lines.enchant,
		runeMods = runeMods,
	}, entry.slot)
	local slot = build.itemsTab.slots[entry.slot]
	return slot ~= nil and slot.selItemId ~= before and slot.selItemId ~= 0
end

-- Maxroll records a tree as the order it was clicked in: a node, a node for one weapon set, or a step that adds and removes several.
function plannerUtil.maxrollTree(history)
	local at, order, path = {}, {}, {}
	local function add(e)
		local id = type(e) == "table" and e.id or e
		order[#order + 1] = id
		at[id] = { index = #order, set = type(e) == "table" and e.set or 0 }
		path[#path + 1] = { id = id, set = at[id].set }
	end
	for _, step in ipairs(history or {}) do
		if type(step) == "table" and not step.id then
			for _, e in ipairs(step.add or {}) do add(e) end
			for _, id in ipairs(step.remove or {}) do
				at[id] = nil
				path[#path + 1] = { id = id, remove = true }
			end
		else
			add(step)
		end
	end
	local out = {}
	for i, id in ipairs(order) do
		if at[id] and at[id].index == i then out[#out + 1] = { id = id, set = at[id].set } end
	end
	return out, path
end

function plannerUtil.maxrollPart(planner, profile, tree, step, gear)
	local dat = { ascendancy = profile.ascendancy or plannerUtil.MAXROLL_CLASSES[profile.class], passives = {}, skills = {}, items = {} }
	local nodes, path = plannerUtil.maxrollTree(tree and tree.history)
	dat.path = path[1] and path or nil
	if step and step.gemOrder then
		dat.gemOrder = copyTable(step.gemOrder)
		dat.gemOrder.level = step.buildMetadata and step.buildMetadata.minLevel
	end
	for _, node in ipairs(nodes) do
		local choice = tree.attributes and tree.attributes[tostring(node.id)]
		dat.passives[#dat.passives + 1] = {
			id = tostring(node.id), node = node.id,
			weapon_set = node.set > 0 and node.set or nil,
			attribute = choice and plannerUtil.ATTRIBUTES[choice + 1] or nil,
		}
	end
	local level = tonumber(profile.level)
	-- 100 is what a planner shows until its author sets a level
	if level and level < 100 then dat.characterLevel = level end
	for _, skill in ipairs(step and step.skills or {}) do
		local gems = skill.gems or {}
		if gems[1] then
			local entry = { id = gems[1].id, support_skills = {} }
			if dat.characterLevel then entry.level, entry.quality = gems[1].level, gems[1].quality end
			for i = 2, #gems do entry.support_skills[i - 1] = { id = gems[i].id } end
			dat.skills[#dat.skills + 1] = entry
		end
	end
	local function item(slotName, id)
		local src = slotName and planner.items and planner.items[tostring(id)]
		if src then dat.items[#dat.items + 1] = { slot = slotName, item = src, uid = "maxroll-" .. id .. "-" .. slotName } end
	end
	for key, id in pairsSortByKey(gear and gear.items or {}) do item(plannerUtil.MAXROLL_SLOTS[key], id) end
	table.sort(dat.items, function(a, b) return a.slot < b.slot end)
	for node, id in pairsSortByKey(tree and tree.jewels or {}) do item("Jewel " .. node, id) end
	return dat
end

-- params: { json, name, link, profile }; profile (from 0) loads one of the planner's builds
M.import_maxroll_planner = function(p)
	if not IS_POE2 then error("Maxroll planners load in PoE2 only", 0) end
	if type(p) ~= "table" or type(p.json) ~= "string" then error("params.json is required", 0) end
	local planner = dkjson.decode(p.json)
	if type(planner) ~= "table" or type(planner.profiles) ~= "table" or #planner.profiles == 0 then error("not a Maxroll planner", 0) end
	local parts = {}
	-- authors leave blank sets behind; one adds nothing to a loadout
	local function filled(list, has)
		local out = {}
		for _, v in ipairs(list or {}) do
			if has(v) then out[#out + 1] = v end
		end
		return out
	end
	local function named(set, title)
		for _, v in ipairs(set) do
			if v.name == title then return v end
		end
	end
	for index, profile in ipairs(planner.profiles) do
		if not p.profile or p.profile == index - 1 then
			local trees = filled(profile.passives and profile.passives.variants, function(v) return next(v.history or {}) end)
			local steps = filled(profile.skills and profile.skills.steps, function(v) return next(v.skills or {}) end)
			local gears = filled(profile.equipment and profile.equipment.variants, function(v) return next(v.items or {}) end)
			local count = math.max(#trees, #steps, #gears, 1)
			for i = 1, count do
				local step = steps[math.min(i, #steps)]
				local level = step and step.buildMetadata and step.buildMetadata.minLevel
				local gear = step and named(gears, step.name)
				if not gear and level then
					for _, g in ipairs(gears) do
						if g.buildMetadata and (g.buildMetadata.minLevel or 0) <= level then gear = g end
					end
				end
				gear = gear or gears[math.min(i, #gears)]
				local tree = trees[math.min(i, #trees)]
				local dat = plannerUtil.maxrollPart(planner, profile, tree, step, gear)
				dat.link = p.link
				local title = #steps == count and step.name or #gears == count and gear.name or #trees == count and tree.name or nil
				title = title and title:match("^%s*(.-)%s*$")
				local name = count == 1 and profile.name or title
				if count > 1 and (not p.profile and #planner.profiles > 1) then name = (profile.name or "") .. ": " .. (title or i) end
				parts[#parts + 1] = { dat = dat, name = name and name:match("%S") and name or ("Build " .. #parts + 1), level = 100 }
			end
		end
	end
	if #parts == 0 then error("the planner has no build " .. tostring(p.profile), 0) end
	return plannerUtil.importAll(parts, p.name and p.name:match("%S") and p.name or parts[1].name)
end

-- params: { files = [{ json, name }], name }
M.import_game_builds = function(p)
	local files = type(p) == "table" and p.files
	if type(files) ~= "table" or #files == 0 then error("params.files is required", 0) end
	local parts = {}
	for i, f in ipairs(files) do
		local label = type(f.name) == "string" and f.name:match("%S") and f.name or ("file " .. i)
		local dat, problems = plannerUtil.parse(f.json, label)
		parts[i] = { dat = dat, problems = problems, name = type(dat.name) == "string" and dat.name:match("%S") and dat.name or label, level = plannerUtil.finalLevel(dat) }
	end
	local prefix = parts[1].name
	for _, part in ipairs(parts) do
		while prefix ~= "" and part.name:sub(1, #prefix) ~= prefix do prefix = prefix:sub(1, -2) end
	end
	local shared = #parts > 1 and prefix:match("^(.-%S)%s*[%-:|]%s*$")
	if shared then
		for _, part in ipairs(parts) do
			local rest = part.name:sub(#prefix + 1):match("^%s*(.-)%s*$")
			if rest ~= "" then part.name = rest end
		end
	elseif #parts > 1 then
		-- "Act 1 - Titan Warr" and "Endgame - Titan Warrior": guide sites cut names at 40 characters
		local heads, longest = {}, ""
		for i, part in ipairs(parts) do
			local head, tail = part.name:match("^(.-%S)%s+%-%s+(%S.*)$")
			if not head then
				heads = nil
				break
			end
			heads[i] = { head = head, tail = tail }
			if #tail > #longest then longest = tail end
		end
		for _, h in ipairs(heads or {}) do
			if longest:sub(1, #h.tail) ~= h.tail then
				heads = nil
				break
			end
		end
		if heads then
			shared = longest
			for i, part in ipairs(parts) do part.name = heads[i].head end
		end
	end
	local name = (type(p.name) == "string" and p.name:match("%S") and p.name) or shared or parts[1].name
	return plannerUtil.importAll(parts, name)
end

-- Build Planner text markup is <tag>{text}; a brace inside the text would end it early.
function plannerUtil.markup(tag, s)
	return "<" .. tag .. ">{" .. (tostring(s):gsub("[{}]", "")) .. "}"
end

function plannerUtil.plain(s)
	return (tostring(s or ""):gsub("%^x%x%x%x%x%x%x", ""):gsub("%^%d", ""):gsub("\r", ""):gsub("[{}]", ""))
end

plannerUtil.ATTRIBUTES = { "Strength", "Dexterity", "Intelligence" }

-- Maxroll's step notes name the recommended attribute only by its colour.
plannerUtil.ATTRIBUTE_COLOURS = { ["200,103,110"] = "Strength", ["134,189,163"] = "Dexterity", ["162,207,251"] = "Intelligence" }

-- Maxroll's step notes say "Next node: X", which names the next node, not this one's attribute.
function plannerUtil.attributeHint(text)
	if type(text) ~= "string" then return nil end
	local own = text:gsub("\r", ""):gsub("[Nn]ext node:[^\n]*", "")
	local found = {}
	for rgb in own:gmatch("<rgb%(([%d%s,]+)%)>") do
		local name = plannerUtil.ATTRIBUTE_COLOURS[(rgb:gsub("%s", ""))]
		if name then found[name] = true end
	end
	local plain = plannerUtil.plain(own):gsub("<[^<>]*>", "")
	for _, name in ipairs(plannerUtil.ATTRIBUTES) do
		if plain:find(name, 1, true) then found[name] = true end
	end
	local pick
	for name in pairs(found) do
		if pick then return nil end
		pick = name
	end
	return pick
end

function plannerUtil.attributeFromId(stringId)
	local stem = type(stringId) == "string" and stringId:match("^(%a+)")
	for _, name in ipairs(plannerUtil.ATTRIBUTES) do
		if stem == name:lower() then return name end
	end
end

-- Area levels of the campaign rewards that have no choice to make.
plannerUtil.REWARD_LEVELS = {
	QuestFlagRewardPassiveCroneDropUsed = 2,
	QuestFlagRewardPassiveSpiritDraught1Used = 11,
	QuestFlagRewardPassiveManorGargoyleUsed = 15,
	QuestFlagRewardPassiveKinarhaShrineActivated = 30,
	QuestFlagRewardPassiveSpiritDraught2Used = 36,
	QuestFlagRewardPassiveSoulCoreConsumableUsed = 37,
	QuestFlagRewardPassiveNavaliCorpseActivated = 51,
	["QuestFlagRewardPassiveWaterWheelVial-TitansHeadUsed"] = 61,
	QuestFlagRewardPassiveGemcrustSkullUsed = 61,
}

function plannerUtil.allocCampaignRewards(spec, level)
	for _, reward in ipairs(spec.tree.campaignRewards or {}) do
		if (plannerUtil.REWARD_LEVELS[reward.stringId] or math.huge) <= level then
			local node = spec.nodes[reward.id]
			node.alloc = true
			spec.allocNodes[node.id] = node
		end
	end
end

M._rewards = {}

function M._rewards.list(spec)
	local out = {}
	for _, reward in ipairs(spec.tree.campaignRewards or {}) do out[#out + 1] = reward end
	table.sort(out, function(a, b)
		local function rank(r)
			local act = table.concat(r.reminderText or {}, " "):match("Unlocked in Act (%d+)")
			return tonumber(act) or 99
		end
		local x, y = rank(a), rank(b)
		if x ~= y then return x < y end
		if a.dn ~= b.dn then return a.dn < b.dn end
		return a.id < b.id
	end)
	return out
end

function M._rewards.effect(spec, id)
	local chosen = spec.hashOverrides[id]
	return chosen and chosen.variantEffectId
end

-- "id" or "id:effectId" per taken reward. A leading "all" also takes rewards that a later tree adds.
function M._rewards.read(spec)
	local parts, list = {}, M._rewards.list(spec)
	for _, reward in ipairs(list) do
		local node = spec.allocNodes[reward.id]
		local effect = M._rewards.effect(spec, reward.id)
		if node then parts[#parts + 1] = reward.id .. (effect and ":" .. effect or "") end
	end
	if #list > 0 and #parts == #list then table.insert(parts, 1, "all") end
	return table.concat(parts, " ")
end

function M._rewards.write(spec, text)
	local want, all = {}, false
	for token in text:gmatch("%S+") do
		local id, effect = token:match("^(%d+):?(%d*)$")
		if token == "all" then all = true
		elseif id then want[tonumber(id)] = tonumber(effect) or 0
		else error("unknown campaign reward " .. token, 0) end
	end
	for _, reward in ipairs(M._rewards.list(spec)) do
		local node, effect = spec.nodes[reward.id], want[reward.id] or (all and 0) or nil
		if node and not effect then
			if node.alloc then spec:DeallocSingleNode(node) end
		elseif node then
			if reward.options then
				if effect == 0 then effect = node.alloc and M._rewards.effect(spec, reward.id) or reward.options[1].effectId end
				if not spec:SwitchVariantNode(reward.id, effect) then spec:SwitchVariantNode(reward.id, reward.options[1].effectId) end
			end
			node.alloc, node.allocMode = true, 0
			spec.allocNodes[reward.id] = node
		end
	end
	spec:BuildAllDependsAndPaths()
end

function M._rewards.start(spec)
	local text = main.campaignRewards
	if not text or text == "" or not spec.tree.campaignRewards then return false end
	M._rewards.write(spec, text)
	return true
end

M.get_campaign_rewards = function()
	ensureBuild()
	local spec, rewards = build.spec, array({})
	for _, reward in ipairs(M._rewards.list(spec)) do
		local node, options = spec.allocNodes[reward.id], array({})
		for _, o in ipairs(reward.options or {}) do
			options[#options + 1] = { effect = o.effectId, name = opt(o.name), stats = strArray(o.stats or o.sd or {}) }
		end
		rewards[#rewards + 1] = {
			id = reward.id,
			name = reward.dn,
			stats = strArray(reward.options and {} or reward.sd or {}),
			source = strArray(reward.reminderText or {}),
			options = options,
			taken = node ~= nil,
			effect = opt(node and M._rewards.effect(spec, reward.id)),
		}
	end
	return { rewards = rewards, taken = M._rewards.read(spec) }
end

M.set_campaign_rewards = function(p)
	ensureBuild()
	if not p or type(p.taken) ~= "string" then error("params.taken is required", 0) end
	local spec = build.spec
	if not spec.tree.campaignRewards then error("this tree has no campaign rewards; convert it to the latest version first", 0) end
	M._rewards.write(spec, p.taken)
	spec:AddUndoState()
	refresh()
	return M.get_campaign_rewards()
end

M._questFlags = {
	choices = {
		MedallionSerpentActive = { 22820, 1 }, MedallionHyenaActive = { 22820, 2 },
		SnakeLadyPotionUsed1 = { 52660, 1 }, SnakeLadyPotionUsed2 = { 52660, 2 }, SnakeLadyPotionUsed3 = { 52660, 3 },
		Act4KaomTotemUsed = { 61963, 1 }, Act4RakiataTotemUsed = { 61963, 2 },
		Tattoo1Used = { 30762, 1 }, Tattoo1_2Used = { 30762, 2 },
		Tattoo2Used = { 61559, 1 }, Tattoo2_2Used = { 61559, 2 },
		Tattoo3Used = { 7855, 1 }, Tattoo3_2Used = { 7855, 2 },
		JusticeScaleActive1 = { 64768, 1 }, JusticeScaleActive2 = { 64768, 2 },
	},
}

-- Some planners save quest rewards as Config flags, and only the ones with a choice.
function M._questFlags.apply()
	if not IS_POE2 then return false end
	local input, picks, found = build.configTab.input, {}, false
	for name, value in pairs(input) do
		local pick = name:match("^quest") and type(value) == "string" and M._questFlags.choices[value:gsub("_+$", "")]
		if pick then
			picks[pick[1]] = pick[2]
			input[name] = nil
			found = true
		end
	end
	if not found then return false end
	for _, spec in ipairs(build.treeTab.specList) do
		local taken = not spec.tree.campaignRewards
		for _, reward in ipairs(spec.tree.campaignRewards or {}) do
			taken = taken or spec.allocNodes[reward.id] ~= nil
		end
		if not taken then
			plannerUtil.allocCampaignRewards(spec, build.characterLevel or 1)
			for id, option in pairs(picks) do
				local node = spec.nodes[id]
				if node and node.options and node.options[option] then
					spec:SwitchVariantNode(id, node.options[option].effectId)
					node.alloc = true
					spec.allocNodes[id] = node
				end
			end
			spec:BuildAllDependsAndPaths()
		end
	end
	return true
end

function plannerUtil.connectors(spec, listed)
	local have, added = {}, {}
	for id in pairs(spec.allocNodes) do have[id] = true end
	for _ = 1, 50 do
		local queue = {}
		for id in pairs(have) do queue[#queue + 1] = id end
		table.sort(queue)
		local head = 1
		while head <= #queue do
			local id = queue[head]
			head = head + 1
			for _, o in ipairs(spec.nodes[id].linked or {}) do
				if not have[o.id] and listed[o.id] and not o.ascendancyName then
					have[o.id] = true
					queue[#queue + 1] = o.id
				end
			end
		end
		local depth, prev, from = {}, {}, nil
		for _, id in ipairs(queue) do depth[id] = 0 end
		head = 1
		while head <= #queue and not from do
			local id = queue[head]
			head = head + 1
			for _, o in ipairs(spec.nodes[id].linked or {}) do
				if not have[o.id] and listed[o.id] and not o.ascendancyName then
					if depth[id] > 0 then
						from = id
						break
					end
				elseif depth[o.id] == nil and depth[id] < 2 and not listed[o.id] and not o.ascendancyName
					and not o.isCampaignReward and (o.type == "Normal" or o.type == "Notable") then
					depth[o.id] = depth[id] + 1
					prev[o.id] = id
					queue[#queue + 1] = o.id
				end
			end
		end
		if not from then break end
		while depth[from] > 0 do
			have[from] = true
			added[#added + 1] = from
			from = prev[from]
		end
	end
	return added
end

function plannerUtil.statKey(line)
	local s = line:lower():gsub("%(local%)", ""):gsub("^%s*pseudo%s+", ""):gsub("%b()", "#"):gsub("%d+%.?%d*", "#"):gsub("%+", ""):gsub("%s+", " ")
	return s:match("^%s*(.-)%s*$")
end

-- Planner files carry no rarity. A "#" line is a wish for a rare; otherwise a magic item holds one prefix and one suffix.
function plannerUtil.hintedRarity(item, lines)
	if #lines > 2 then return "RARE" end
	local sides = {}
	for i, line in ipairs(lines) do
		if line:find("#", 1, true) then return "RARE" end
		local key = plannerUtil.statKey(line)
		sides[i] = {}
		for _, mod in pairs(item.affixes) do
			for _, modLine in ipairs(mod) do
				if plannerUtil.statKey(modLine) == key then sides[i][mod.type] = true end
			end
		end
	end
	local a, b = sides[1], sides[2]
	if a and b and next(a) and next(b) and not (a.Prefix and b.Suffix or a.Suffix and b.Prefix) then return "RARE" end
	return "MAGIC"
end

-- Planner gear lists stats as "#" placeholders; each becomes its best tier at the item level, rolled in the middle.
function plannerUtil.itemFromHints(baseName, lines, itemLevel, report)
	local base = data.getItemBase(baseName)
	if not base then return nil end
	local ok, item = pcall(itemUtil.makeCraftedItem, { name = base.name, base = base }, "RARE", "Imported " .. base.name, 0.5)
	if not ok or not item.affixes then return nil end
	if item.rarity == "RARE" and plannerUtil.hintedRarity(item, lines) == "MAGIC" then
		item = itemUtil.makeCraftedItem({ name = base.name, base = base }, "MAGIC", nil, 0.5)
	end
	item.itemLevel = itemLevel
	local usedFamilies, usedTags = {}, itemUtil.clusterTags(item) or {}
	local filled = { Prefix = 0, Suffix = 0 }
	local custom = {}
	for _, line in ipairs(lines) do
		local key = plannerUtil.statKey(line)
		local bareLine = line:gsub("%s*%(local%)%s*$", "")
		if line:lower():match("^%s*pseudo") or (bareLine:match("^[%w_]+$") and bareLine:find("_", 1, true)) then
			if not report.seen[line] then
				report.seen[line] = true
				report.skipped[#report.skipped + 1] = line
			end
		elseif not line:find("#", 1, true) then
			custom[#custom + 1] = { line = line:match("^[%d%.]+ to %a") and ("+" .. line) or line, custom = true }
		else
			report.wanted = report.wanted + 1
			local bestId, bestMod, bestScore
			for modId, mod in pairs(item.affixes) do
				local slot = mod.type == "Prefix" or mod.type == "Suffix"
				if slot and (mod.level or 1) <= itemLevel and not M._affix.blocked(usedFamilies, mod, modId)
					and item:GetModSpawnWeight(mod, usedTags) > 0 then
					for _, modLine in ipairs(mod) do
						if plannerUtil.statKey(modLine) == key then
							local score = (#mod == 1 and 1000 or 0) + (mod.level or 0)
							if not bestScore or score > bestScore then bestId, bestMod, bestScore = modId, mod, score end
							break
						end
					end
				end
			end
			local tableName = bestMod and (bestMod.type == "Prefix" and "prefixes" or "suffixes")
			local limit = tableName and (item[tableName].limit or (item.affixLimit / 2))
			if bestMod and filled[bestMod.type] < limit then
				filled[bestMod.type] = filled[bestMod.type] + 1
				item[tableName][filled[bestMod.type]] = { modId = bestId, range = 0.5 }
				M._affix.use(usedFamilies, bestMod, bestId)
				for _, tag in ipairs(bestMod.tags or {}) do usedTags[tag] = true end
				report.resolved = report.resolved + 1
			elseif not bestMod and not report.seen[line] then
				report.seen[line] = true
				report.skipped[#report.skipped + 1] = line
			end
		end
	end
	for _, l in ipairs(custom) do item.explicitModLines[#item.explicitModLines + 1] = l end
	item:Craft()
	item:BuildAndParseRaw()
	if item.rarity == "RARE" then report.items = report.items + 1 end
	return item
end

function plannerUtil.cells(line)
	local cells = {}
	for cell in (line:match("^%s*(.-)%s*$"):gsub("^|", ""):gsub("|$", "") .. "|"):gmatch("([^|]*)|") do
		cells[#cells + 1] = cell:match("^%s*(.-)%s*$")
	end
	return cells
end

-- Notes are written in markdown; the game shows the description as typed.
function plannerUtil.description(s)
	local lines = {}
	for line in (plannerUtil.plain(s) .. "\n"):gmatch("(.-)\n") do lines[#lines + 1] = line end
	local function inline(line)
		line = line:gsub("!?%[([^%]\n]*)%]%((https?://[^%s%)]+)%)", function(label, url)
			return label ~= "" and label .. " (" .. url .. ")" or url
		end)
		line = line:gsub("%*%*([^%*%s].-)%*%*", function(inner)
			return inner:find("[^%*%s]$") and inner or nil
		end)
		return (line:gsub("`([^`]+)`", "%1"))
	end
	local function separator(line)
		return line and line:find("|", 1, true) and line:find("-", 1, true) and not line:find("[^%s|:%-]")
	end
	local out, code = {}, false
	local i = 1
	while i <= #lines do
		local line = lines[i]
		if line:match("^%s*```") then
			code = not code
		elseif code then
			out[#out + 1] = line
		else
			local hashes, title = line:match("^(#+)%s+(.-)%s*$")
			local width = line:find("|", 1, true) and separator(lines[i + 1]) and #plannerUtil.cells(line)
			if hashes and #hashes <= 6 then
				out[#out + 1] = inline((title:gsub("%s+#+$", "")))
			elseif width and width == #plannerUtil.cells(lines[i + 1]) then
				out[#out + 1] = inline(table.concat(plannerUtil.cells(line), " | "))
				i = i + 2
				while lines[i] and lines[i]:find("|", 1, true) and lines[i]:match("%S") do
					out[#out + 1] = inline(table.concat(plannerUtil.cells(lines[i]), " | "))
					i = i + 1
				end
				i = i - 1
			elseif line:match("^[%s%*%-_]*$") then
				out[#out + 1] = line
			else
				local indent, rest = line:match("^(%s*)[%*%+]%s+(.*)$")
				out[#out + 1] = inline(rest and indent .. "- " .. rest or line)
			end
		end
		i = i + 1
	end
	return table.concat(out, "\n")
end

function plannerUtil.itemText(item, withUniqueName)
	local unique = item.rarity == "UNIQUE" or item.rarity == "RELIC"
	if unique and not withUniqueName then return item.baseName end
	local lines = unique and { plannerUtil.markup("b", item.title or item.name), item.baseName } or { plannerUtil.markup("b", item.baseName or item.name) }
	for _, modLine in ipairs(item.explicitModLines or {}) do
		local line = not modLine.disabled and itemLib.formatModLine(modLine, false, true)
		if line then lines[#lines + 1] = plannerUtil.plain(line) end
	end
	return table.concat(lines, "\n")
end

-- The game's SkillGems row for a bound spectre names Bind Spectre as its BaseSkillGem.
plannerUtil.gemAliases = {
	["Metadata/Items/Gems/SkillGemBindSpectre"] = "Metadata/Items/Gems/SkillGemSummonSpectre",
}

function plannerUtil.basicAttack(id)
	if not plannerUtil.basicAttacks then
		plannerUtil.basicAttacks = {}
		for _, offHand in pairs(data.characterMeleeSkills or {}) do
			for _, defaults in pairs(offHand) do
				if defaults[1] then plannerUtil.basicAttacks[defaults[1].gameId] = true end
			end
		end
		for _, gem in ipairs(data.characterShapeShiftBasicSkills or {}) do
			if gem then plannerUtil.basicAttacks[gem.gameId] = true end
		end
	end
	return plannerUtil.basicAttacks[id]
end

-- GGG's docs list no meta gems, but Mobalytics and poe.ninja write one as the skill and what it holds as supports.
function plannerUtil.group(group)
	local g = { skills = {}, unknown = {} }
	local source = group.source
	if not group.enabled or source and not (source:match("^Tree:") or source:match("^Item:") or source == "Default Attack") then return g end
	local gems, meta = {}, nil
	for _, gem in ipairs(group.gemList or {}) do
		local gd = gem.gemData
		if gem.enabled then
			if not gd then
				if gem.nameSpec and gem.nameSpec ~= "" then g.unknown[#g.unknown + 1] = gem.nameSpec end
			else
				local support = gd.gemType == "Support" or (gd.grantedEffect and gd.grantedEffect.support)
				gems[#gems + 1] = { id = gd.gameId or gd.id, support = support }
				if not meta and not support and gd.tags and gd.tags.meta then meta = gems[#gems] end
			end
		end
	end
	local function skill(main, withActives)
		local supports = {}
		for _, s in ipairs(gems) do
			if s ~= main and (s.support or withActives) then supports[#supports + 1] = s.id end
		end
		local default = source == "Default Attack"
		-- both producers list granted skills bare but leave out a weapon's unsupported basic attack
		if #supports == 0 and default and plannerUtil.basicAttack(main.id) then return end
		g.skills[#g.skills + 1] = { id = main.id, supports = supports, granted = source ~= nil }
		-- poe.ninja keeps the weapon's own bare Spear Throw beside each supported setup of it
		if #supports > 0 and default and not plannerUtil.basicAttack(main.id) then g.skills[#g.skills + 1] = { id = main.id, supports = {}, granted = true } end
	end
	if meta then
		skill(meta, true)
	else
		for _, a in ipairs(gems) do
			if not a.support then skill(a, false) end
		end
	end
	return g
end

function plannerUtil.bare(title)
	return ((title or "Default"):gsub("%s*{[%w,]+}", ""):gsub("^%s+", ""):gsub("%s+$", ""))
end

function plannerUtil.sets()
	local trees, items, skills = {}, {}, {}
	for id, spec in ipairs(build.treeTab.specList) do
		local old = spec.treeVersion ~= latestTreeVersion and treeVersions[spec.treeVersion]
		trees[#trees + 1] = { id = id, title = spec.title or "Default", version = old and old.display or nil, path = (spec.__reduxPath or {})[1] ~= nil }
	end
	for _, id in ipairs(build.itemsTab.itemSetOrderList) do
		items[#items + 1] = { id = id, title = build.itemsTab.itemSets[id].title or "Default" }
	end
	for _, id in ipairs(build.skillsTab.skillSetOrderList) do
		skills[#skills + 1] = { id = id, title = build.skillsTab.skillSets[id].title or "Default" }
	end
	return trees, items, skills
end

-- The title wins over a stale id, so deleting a set does not shift stored rows.
function plannerUtil.resolve(list, ref)
	if type(ref) ~= "table" then return nil end
	local id, title = tonumber(ref.id), type(ref.title) == "string" and ref.title or nil
	local hit
	for _, s in ipairs(list) do
		if s.id == id then
			hit = s
			break
		end
	end
	if hit and (not title or hit.title == title) then return hit end
	if title then
		for _, s in ipairs(list) do
			if s.title == title then return s end
		end
		local bare = plannerUtil.bare(title)
		if hit and plannerUtil.bare(hit.title) == bare then return hit end
		for _, s in ipairs(list) do
			if plannerUtil.bare(s.title) == bare then return s end
		end
	end
	return hit
end

function plannerUtil.closest(title, list)
	if #list == 1 then return list[1] end
	local want = plannerUtil.bare(title):lower()
	for _, s in ipairs(list) do
		if plannerUtil.bare(s.title):lower() == want then return s end
	end
	local function words(t)
		local w = {}
		for word in plannerUtil.bare(t):lower():gsub("levell", "level"):gmatch("%w+") do w[word] = true end
		return w
	end
	local wanted, best, bestScore, tie = words(title), nil, 0, false
	for _, s in ipairs(list) do
		local score = 0
		for word in pairs(words(s.title)) do
			if wanted[word] then score = score + 1 end
		end
		if score > bestScore then
			best, bestScore, tie = s, score, false
		elseif score > 0 and score == bestScore then
			tie = true
		end
	end
	return not tie and best or nil
end

function plannerUtil.suggest(trees, items, skills)
	local function byId(list, id)
		for _, s in ipairs(list) do
			if s.id == id then return s end
		end
	end
	local function ref(s) return { id = s.id, title = s.title } end
	local openTree = byId(trees, build.treeTab.activeSpec) or trees[1]
	local openItems = byId(items, build.itemsTab.activeItemSetId) or items[1]
	local openSkills = byId(skills, build.skillsTab.activeSkillSetId) or skills[1]
	local rows = {}
	local function add(name, t, i, s)
		rows[#rows + 1] = { name = plannerUtil.bare(name), tree = ref(t), items = ref(i), skills = ref(s) }
	end
	for _, name in ipairs(M.get_loadouts().loadouts) do
		local lo = build:GetLoadoutByName(name)
		local t = lo and lo.specId and byId(trees, lo.specId) or plannerUtil.closest(name, trees)
		if t then
			local label = t.version and "[" .. t.version .. "] "
			add(label and name:sub(1, #label) == label and name:sub(#label + 1) or name, t,
				lo and lo.itemSetId and byId(items, lo.itemSetId) or plannerUtil.closest(name, items) or openItems,
				lo and lo.skillSetId and byId(skills, lo.skillSetId) or plannerUtil.closest(name, skills) or openSkills)
		end
	end
	if #rows >= 2 then return rows end
	rows = {}
	local current = {}
	for _, t in ipairs(trees) do
		if not t.version then current[#current + 1] = t end
	end
	local kinds = {
		{ key = "tree", list = #current > 0 and current or trees, open = openTree },
		{ key = "skills", list = skills, open = openSkills },
		{ key = "items", list = items, open = openItems },
	}
	local driver = kinds[1]
	for _, k in ipairs(kinds) do
		if #k.list > #driver.list then driver = k end
	end
	if #driver.list < 2 then
		add(openTree.title, openTree, openItems, openSkills)
		return rows
	end
	for i, d in ipairs(driver.list) do
		local picked = {}
		for _, k in ipairs(kinds) do
			picked[k.key] = k == driver and d or plannerUtil.closest(d.title, k.list) or (#k.list == #driver.list and k.list[i]) or k.open
		end
		add(d.title, picked.tree, picked.items, picked.skills)
	end
	return rows
end

M.planner_variants = function()
	ensureBuild()
	local trees, items, skills = plannerUtil.sets()
	for _, s in ipairs(skills) do
		local unknown, seen = {}, {}
		for _, group in ipairs(build.skillsTab.skillSets[s.id].socketGroupList or {}) do
			for _, n in ipairs(plannerUtil.group(group).unknown) do
				if not seen[n] then seen[n] = true unknown[#unknown + 1] = n end
			end
		end
		s.unknownGems = strArray(unknown)
	end
	local function out(list)
		local a = array({})
		for i, v in ipairs(list) do a[i] = v end
		return a
	end
	return {
		trees = out(trees),
		itemSets = out(items),
		skillSets = out(skills),
		rows = out(plannerUtil.suggest(trees, items, skills)),
		open = { tree = build.treeTab.activeSpec, items = build.itemsTab.activeItemSetId, skills = build.skillsTab.activeSkillSetId },
	}
end

-- params: { mode = "current" | "each" | "levelling", rows, author, link, description, notes, levels } (all optional); levels = true takes them from each tree's path
M.export_game_build = function(p)
	ensureBuild()
	p = p or {}
	local mode = p.mode or "current"
	if mode ~= "current" and mode ~= "each" and mode ~= "levelling" then error("mode must be current, each or levelling", 0) end
	local function text(v)
		if type(v) == "string" and v:match("%S") then return (v:gsub("^%s+", ""):gsub("%s+$", "")) end
		return nil
	end
	local invMap = {
		["Weapon 1"] = "Weapon1",
		["Weapon 2"] = "Offhand1",
		["Weapon 1 Swap"] = "Weapon2",
		["Weapon 2 Swap"] = "Offhand2",
		["Weapon 1 Set 3"] = "Weapon3",
		["Weapon 2 Set 3"] = "Offhand3",
		["Helmet"] = "Helm1",
		["Body Armour"] = "BodyArmour1",
		["Gloves"] = "Gloves1",
		["Boots"] = "Boots1",
		["Belt"] = "Belt1",
		["Amulet"] = "Amulet1",
		["Ring 1"] = "Ring1",
		["Ring 2"] = "Ring2",
		["Ring 3"] = "Ring3",
	}
	local unknownGems = {}
	local skillKeys = setmetatable({}, { __mode = "k" })
	local nodeOf = setmetatable({}, { __mode = "k" })
	local function snapshot()
		local spec = build.spec
		local snap = { passives = {}, skills = {}, gear = {} }
		local asc = spec.curAscendClass
		if (spec.curAscendClassId or 0) > 0 and asc and asc.name ~= "None" then
			-- the game's own files carry the internal id ("Warrior1")
			snap.ascendancy = asc.internalId or asc.name
		end
		-- trees before 0_4 carry no PassiveSkills ids; a node keeps its hash across versions
		local current = spec.treeVersion ~= latestTreeVersion and main:LoadTree(latestTreeVersion).nodes
		-- poe.ninja lists anointed and jewel-granted notables, but not sockets a jewel such as Voices adds
		local granted = build.calcsTab.mainEnv and build.calcsTab.mainEnv.grantedPassives or {}
		local nodes = {}
		for id, node in pairs(spec.allocNodes) do nodes[id] = node end
		for id in pairs(granted) do nodes[id] = nodes[id] or spec.tree.nodes[id] end
		for id, node in pairs(nodes) do
			-- a chosen attribute replaces the allocated node; the tree node keeps the game's id
			local base = spec.tree.nodes[id] or node
			local stringId = base.stringId or (current and current[id] and current[id].stringId)
			local addedSocket = stringId and granted[id] and base.type == "Socket" and not stringId:match("^DeliriumAnoint")
			if stringId and node.type ~= "ClassStart" and not addedSocket then
				local entry = { id = stringId }
				if node.allocMode and node.allocMode > 0 then entry.weapon_set = node.allocMode end
				local hover = {}
				local chosen = spec.hashOverrides and spec.hashOverrides[id]
				if chosen and chosen.isAttribute and chosen.dn then hover[#hover + 1] = plannerUtil.markup("b", chosen.dn) end
				local jewelId = spec.jewels and spec.jewels[id]
				local jewel = jewelId and jewelId ~= 0 and build.itemsTab.items[jewelId]
				if jewel then hover[#hover + 1] = plannerUtil.itemText(jewel, true) end
				if #hover > 0 then entry.additional_text = table.concat(hover, "\n") end
				nodeOf[entry] = id
				snap.passives[#snap.passives + 1] = entry
			end
		end
		table.sort(snap.passives, function(a, b)
			if a.id ~= b.id then return a.id < b.id end
			return (a.weapon_set or 0) < (b.weapon_set or 0)
		end)
		local occurrences, groups, socketed = {}, {}, {}
		for i, group in ipairs(build.skillsTab.socketGroupList) do
			groups[i] = plannerUtil.group(group)
			for _, s in ipairs(groups[i].skills) do
				if not s.granted then socketed[s.id] = true end
			end
		end
		for _, g in ipairs(groups) do
			for _, n in ipairs(g.unknown) do unknownGems[n] = true end
			for _, s in ipairs(g.skills) do
				-- poe.ninja lists a skill an item grants only once when it is also socketed as a gem
				if not (s.granted and #s.supports == 0 and socketed[s.id]) then
					local entry = { id = s.id }
					occurrences[s.id] = (occurrences[s.id] or 0) + 1
					skillKeys[entry] = s.id .. "#" .. occurrences[s.id]
					if #s.supports > 0 then
						entry.support_skills = {}
						for i, id in ipairs(s.supports) do entry.support_skills[i] = { id = id } end
					end
					snap.skills[#snap.skills + 1] = entry
				end
			end
		end
		for slotName, slot in pairs(build.itemsTab.slots) do
			local item = slot.selItemId and slot.selItemId ~= 0 and build.itemsTab.items[slot.selItemId]
			local invId, sx = invMap[slotName], 0
			local flask, charm = slotName:match("^Flask (%d)$"), slotName:match("^Charm (%d)$")
			if flask then invId, sx = "Flask1", tonumber(flask) - 1 end
			if charm then invId, sx = "Charm1", tonumber(charm) - 1 end
			if item and invId and not slot.nodeId and itemUtil.slotAvailable(slot) then
				local entry = { inventory_id = invId, slot_x = sx, slot_y = 0, additional_text = plannerUtil.itemText(item) }
				if item.rarity == "UNIQUE" or item.rarity == "RELIC" then entry.unique_name = item.title or item.name end
				snap.gear[#snap.gear + 1] = entry
			end
		end
		table.sort(snap.gear, function(a, b)
			if a.inventory_id ~= b.inventory_id then return a.inventory_id < b.inventory_id end
			return a.slot_x < b.slot_x
		end)
		local used, _, _, _, ws1, ws2, ws3 = countAllocNodes(spec)
		snap.points = nodeUtil.passivePointsSpent(used, ws1, ws2, ws3)
		snap.extra = build.calcsTab.mainOutput and build.calcsTab.mainOutput.ExtraPoints or 0
		snap.optionalExtra = build.calcsTab.mainOutput and build.calcsTab.mainOutput.OptionalExtraPoints or 0
		if p.levels == true then
			snap.spans = plannerUtil.pathSpans()
			snap.from = build.skillsTab.skillSets[build.skillsTab.activeSkillSetId].reduxStageLevel
			for id, list in pairs(snap.spans or {}) do
				local base = spec.tree.nodes[id]
				list.id = base and base.stringId or (current and current[id] and current[id].stringId)
			end
		end
		return snap
	end
	local function levelled(snap)
		if not snap.spans then return snap.passives end
		local order, out = {}, {}
		local function add(entry, at)
			order[entry] = at
			out[#out + 1] = entry
		end
		local open = {}
		for _, e in ipairs(snap.passives) do
			local list = snap.spans[nodeOf[e]]
			local last = list and list[#list]
			if last and last.to == 100 then
				open[last] = true
				e.level_interval = { last.from, 100 }
				add(e, last.order)
			else
				add(e, 0)
			end
		end
		for _, list in pairs(snap.spans) do
			for _, s in ipairs(list.id and list or {}) do
				if not open[s] and s.to < 100 then
					add({ id = list.id, weapon_set = s.set > 0 and s.set or nil, level_interval = { s.from, s.to } }, s.order)
				end
			end
		end
		table.sort(out, function(a, b)
			if order[a] ~= order[b] then return order[a] < order[b] end
			return a.id < b.id
		end)
		return out
	end
	local description = text(p.description)
	if not description and p.notes then description = text(plannerUtil.description(M.get_notes().text)) end
	local function file(name, snap)
		return {
			name = name,
			author = text(p.author),
			link = text(p.link),
			description = description,
			ascendancy = snap.ascendancy,
			passives = snap.passives,
			skills = snap.skills,
			inventory_slots = snap.gear,
		}
	end
	local function sorted(set)
		local list = {}
		for k in pairs(set) do list[#list + 1] = k end
		table.sort(list)
		return strArray(list)
	end
	local function result(files, dropped)
		local out = array({})
		for _, f in ipairs(files) do
			out[#out + 1] = { name = f.name, json = dkjson.encode(f), passives = #f.passives, skills = #f.skills, gear = #f.inventory_slots }
		end
		return { files = out, unknownGems = sorted(unknownGems), droppedRows = strArray(dropped) }
	end
	local buildName = build.buildName or "PoB Redux build"
	local function single(name, snap)
		snap.passives = levelled(snap)
		return file(name, snap)
	end
	if mode == "current" then return result({ single(buildName, snapshot()) }, {}) end

	local trees, items, skills = plannerUtil.sets()
	local wanted = type(p.rows) == "table" and p.rows or plannerUtil.suggest(trees, items, skills)
	local rows, dropped, used = {}, {}, {}
	for _, r in ipairs(wanted) do
		local t, i, s = plannerUtil.resolve(trees, r.tree), plannerUtil.resolve(items, r.items), plannerUtil.resolve(skills, r.skills)
		local name = text(r.name) or (t and plannerUtil.bare(t.title)) or "Default"
		if t and i and s then
			local unique, n = name, 2
			while used[unique] do
				unique, n = name .. " " .. n, n + 1
			end
			used[unique] = true
			rows[#rows + 1] = { name = unique, specId = t.id, itemSetId = i.id, skillSetId = s.id }
		else
			dropped[#dropped + 1] = name
		end
	end
	if #rows == 0 then return result({ single(buildName, snapshot()) }, dropped) end

	-- Visit each row, then put back the exact sets and unsaved state the user had.
	local tabs = { build, build.notesTab, build.partyTab, build.configTab, build.treeTab, build.skillsTab, build.itemsTab, build.calcsTab }
	local flags, specFlag = {}, build.spec.modFlag
	for i, tab in ipairs(tabs) do flags[i] = tab.modFlag end
	local was = {
		spec = build.treeTab.activeSpec,
		items = build.itemsTab.activeItemSetId,
		skills = build.skillsTab.activeSkillSetId,
		config = build.configTab.activeConfigSetId,
	}
	local originalSpec = build.spec
	local stages = {}
	itemUtil.holdCharms(true)
	local ok, err = pcall(function()
		for _, r in ipairs(rows) do
			build:SetActiveLoadout({ specId = r.specId, itemSetId = r.itemSetId, skillSetId = r.skillSetId, configSetId = build.configTab.activeConfigSetId })
			refresh()
			local snap = snapshot()
			snap.name = r.name
			stages[#stages + 1] = snap
		end
	end)
	if build.treeTab.activeSpec ~= was.spec then build.treeTab:SetActiveSpec(was.spec, true) end
	if build.itemsTab.activeItemSetId ~= was.items then build.itemsTab:SetActiveItemSet(was.items, true) end
	if build.skillsTab.activeSkillSetId ~= was.skills then build.skillsTab:SetActiveSkillSet(was.skills, true) end
	if build.configTab.activeConfigSetId ~= was.config then build.configTab:SetActiveConfigSet(was.config, false, true) end
	build:SyncLoadouts()
	refresh()
	itemUtil.holdCharms(false)
	for i, tab in ipairs(tabs) do tab.modFlag = flags[i] end
	originalSpec.modFlag = specFlag
	frame()
	if not ok then error(err, 0) end
	if #stages == 1 then return result({ single(buildName, stages[1]) }, dropped) end

	if mode == "each" then
		local files = {}
		for _, s in ipairs(stages) do files[#files + 1] = single(buildName .. " - " .. s.name, s) end
		return result(files, dropped)
	end

	-- each stage stays above the one before, since endgame rows often spend the same points
	for i, s in ipairs(stages) do
		local act, level = 0, 1
		repeat
			act = act + 1
			local extra = s.extra + (act == build.maxActs and s.optionalExtra or 0)
			level = math.min(math.max(s.points + 1 - build.acts[act].questPoints - extra, build.acts[act].level), 100)
		until act == build.maxActs or level <= build.acts[act + 1].level
		s.level = i == 1 and 1 or math.min(math.max(s.from or level, stages[i - 1].level + 1), 100)
	end
	local function span(first, last)
		local nextStage = stages[last + 1]
		return stages[first].level, nextStage and math.max(stages[last].level, nextStage.level - 1) or 100
	end
	-- One entry per unbroken run of stages an entry appears in.
	local function merge(lists, keyOf, first, last, finish)
		local order, seen, out = {}, {}, {}
		for i = first, last do
			for _, e in ipairs(lists(stages[i])) do
				local k = keyOf(e)
				if not seen[k] then
					seen[k] = {}
					order[#order + 1] = k
				end
				seen[k][i] = e
			end
		end
		for _, k in ipairs(order) do
			local at, i = seen[k], first
			while i <= last do
				if at[i] then
					local j = i
					while j < last and at[j + 1] do j = j + 1 end
					local e = copyTable(at[j])
					e.node = nodeOf[at[j]]
					e.level_interval = { span(i, j) }
					if finish then finish(e, i, j, k) end
					out[#out + 1] = e
					i = j + 1
				else
					i = i + 1
				end
			end
		end
		return out
	end
	local final = stages[#stages]
	return result({ file(buildName, {
		ascendancy = final.ascendancy,
		passives = merge(function(s) return s.passives end, function(e) return e.id .. "|" .. (e.weapon_set or 0) end, 1, #stages, function(e, i)
			local list = stages[i].spans and stages[i].spans[e.node]
			local last = list and list[#list]
			e.node = nil
			if last then e.level_interval[1] = math.max(e.level_interval[1], math.min(last.from, e.level_interval[2])) end
		end),
		skills = merge(function(s) return s.skills end, function(e) return skillKeys[e] end, 1, #stages, function(e, i, j, key)
			e.support_skills = nil
			local supports = merge(function(s)
				for _, skill in ipairs(s.skills) do
					if skillKeys[skill] == key then return skill.support_skills or {} end
				end
				return {}
			end, function(sup) return sup.id end, i, j)
			if #supports > 0 then e.support_skills = supports end
		end),
		gear = merge(function(s) return s.gear end, function(e) return e.inventory_id .. "|" .. e.slot_x .. "|" .. (e.unique_name or e.additional_text or "") end, 1, #stages),
	}) }, dropped)
end

function calcsSelection.usableIn(group, set)
	local slot = group.slot and build.itemsTab.slots[group.slot]
	if slot and slot.weaponSet and slot.weaponSet ~= set then return false end
	return not IS_POE2 or group["set" .. set] ~= false
end

-- The mark lives on the group, so undo, skill sets and reordering carry it along.
function calcsSelection.rememberMain()
	local list = build.skillsTab.socketGroupList
	local main = list[build.mainSocketGroup or 1]
	if not main then return end
	local set = itemUtil.weaponSet(build.itemsTab.activeItemSet)
	if not calcsSelection.usableIn(main, set) then
		set = 1
		while set < 3 and not calcsSelection.usableIn(main, set) do set = set + 1 end
	end
	for _, group in ipairs(list) do group["reduxMain" .. set] = nil end
	main["reduxMain" .. set] = true
	calcsSelection.keepMains()
end

function calcsSelection.mainFor(set)
	local list = build.skillsTab.socketGroupList
	for i, group in ipairs(list) do
		if group["reduxMain" .. set] and group.enabled and calcsSelection.usableIn(group, set) then return i end
	end
	local main = list[build.mainSocketGroup or 1]
	if main and calcsSelection.usableIn(main, set) then return build.mainSocketGroup or 1 end
	local mainSlot = main and main.slot and build.itemsTab.slots[main.slot]
	if not mainSlot or not mainSlot.weaponSet then return nil end
	for i, group in ipairs(list) do
		local slot = group.slot and build.itemsTab.slots[group.slot]
		if slot and slot.weaponSet == set then return i end
	end
end

function calcsSelection.setMains()
	local itemsTab = build.itemsTab
	local count = IS_POE2 and itemsTab.GetWeaponSetCount and itemsTab:GetWeaponSetCount() or 2
	local used = count > 2
	for _, slot in pairs(itemsTab.slots) do
		used = used or (slot.weaponSet or 1) > 1 and (slot.selItemId or 0) > 0
	end
	if not used then return null end
	local sets = array({})
	local active = itemUtil.weaponSet(itemsTab.activeItemSet)
	local main = build.skillsTab.socketGroupList[build.mainSocketGroup or 1]
	for set = 1, count do
		local current = set == active and main and calcsSelection.usableIn(main, set) and (build.mainSocketGroup or 1)
		sets[set] = { set = set, group = opt(current or calcsSelection.mainFor(set)) }
	end
	return { active = active, sets = sets }
end

function calcsSelection.keepMains()
	build.savers.WeaponSetSkills = {
		Save = function(_, xml)
			for id, skillSet in pairs(build.skillsTab.skillSets) do
				for i, group in ipairs(skillSet.socketGroupList) do
					for set = 1, 3 do
						if group["reduxMain" .. set] then
							xml[#xml + 1] = { elem = "Main", attrib = { skillSet = tostring(id), group = tostring(i), set = tostring(set) } }
						end
					end
				end
			end
		end,
	}
end

function calcsSelection.loadMains()
	for _, section in ipairs(build.xmlSectionList or {}) do
		for _, child in ipairs(type(section) == "table" and section.elem == "WeaponSetSkills" and section or {}) do
			local a = type(child) == "table" and child.attrib or {}
			local skillSet = build.skillsTab.skillSets[tonumber(a.skillSet)]
			local group = skillSet and skillSet.socketGroupList[tonumber(a.group)]
			local set = tonumber(a.set)
			if group and (set == 1 or set == 2 or set == 3) then
				group["reduxMain" .. set] = true
				calcsSelection.keepMains()
			end
		end
	end
end

-- Weapon set I, II or III, each with its own main skill.
M.set_weapon_set = function(p)
	ensureBuild()
	local itemsTab = build.itemsTab
	local to = tonumber(p and p.set)
	if to ~= 2 and not (to == 3 and itemUtil.weaponSetCount() == 3) then to = 1 end
	local from = itemUtil.weaponSet(itemsTab.activeItemSet)
	if from == to then
		return M.list_slots()
	end
	calcsSelection.rememberMain()
	itemUtil.setWeaponSet(itemsTab.activeItemSet, to)
	itemsTab:AddUndoState()
	local index = calcsSelection.mainFor(to)
	if index then calcsSelection.setMainSocketGroup(index) end
	refresh()
	return M.list_slots()
end

-- ---------------------------------------------------------------------------
-- Configuration
-- ---------------------------------------------------------------------------

local configOptionsCache
M.list_config_options = function()
	if not configOptionsCache then
		local varList = LoadModule("Modules/ConfigOptions")
		local options = array({})
		local section, group, groupIsSkill = null, null, false
		for _, o in ipairs(varList) do
			if o.section then
				section, group, groupIsSkill = o.section, null, false
			elseif o.var then
				-- PoB lists general options straight after a skill's own, with no heading between them
				if groupIsSkill and not o.ifSkill and (o.ifFlag or o.ifCond or o.ifMult or o.ifMod) then
					group, groupIsSkill = null, false
				end
				local default = o.defaultState
				if o.defaultIndex and o.list and o.list[o.defaultIndex] then default = o.list[o.defaultIndex].val end
				local entry = {
					var = o.var,
					label = opt(o.label),
					type = opt(o.type),
					section = section,
					group = group,
					tooltip = opt(o.tooltip),
					defaultState = (default ~= nil and isScalar(default)) and default or null,
					ifSkill = o.ifSkill and (type(o.ifSkill) == "table" and strArray(o.ifSkill) or o.ifSkill) or null,
					ifFlag = o.ifFlag and (type(o.ifFlag) == "table" and strArray(o.ifFlag) or o.ifFlag) or null,
					ifCond = o.ifCond and (type(o.ifCond) == "table" and strArray(o.ifCond) or o.ifCond) or null,
					ifMod = o.ifMod and (type(o.ifMod) == "table" and strArray(o.ifMod) or o.ifMod) or null,
				}
				if o.list then
					local list = array({})
					for _, e in ipairs(o.list) do
						list[#list + 1] = { val = e.val == nil and null or (isScalar(e.val) and e.val or tostring(e.val)), label = e.label }
					end
					entry.list = list
				end
				options[#options + 1] = entry
			elseif o.label then
				group, groupIsSkill = o.label, o.ifSkill ~= nil
			end
		end
		configOptionsCache = { options = options }
	end
	for _, o in ipairs(configOptionsCache.options) do
		if o.var == "impaleSource" then o.list = setUtil.impaleSources() or o.list end
	end
	return configOptionsCache
end

M.get_config = function()
	ensureBuild()
	local configTab = build.configTab
	local set = configTab.configSets[configTab.activeConfigSetId]
	local config, placeholder = {}, {}
	for key, value in pairs(set.input) do
		if isScalar(value) then config[key] = value end
	end
	for key, value in pairs(set.placeholder or {}) do
		if isScalar(value) then placeholder[key] = value end
	end
	local output = build.calcsTab.mainOutput
	if output and output.MaximumDarkness and placeholder.multiplierDarkness == nil then
		placeholder.multiplierDarkness = output.MaximumDarkness
	end
	local sets = array({})
	for _, id in ipairs(configTab.configSetOrderList) do
		local s = configTab.configSets[id]
		if s then
			sets[#sets + 1] = { id = id, title = opt(s.title), active = id == configTab.activeConfigSetId }
		end
	end
	return { config = config, placeholder = placeholder, activeConfigSet = configTab.activeConfigSetId, sets = sets }
end

M.set_config = function(p)
	ensureBuild()
	if not p or not p.var then error("params.var is required", 0) end
	local configTab = build.configTab
	local input = configTab.configSets[configTab.activeConfigSetId].input
	local value = p.value
	if value == null then value = nil end
	local previous = input[p.var]
	if p.strict then
		-- PoB's ConfigTab stores whatever it is given: "false" is truthy, and a list option left nil is not its default.
		local options = M.list_config_options().options
		local option
		for _, o in ipairs(options) do
			if o.var == p.var then option = o break end
		end
		if not option then
			local want, near = tostring(p.var):lower(), {}
			for _, o in ipairs(options) do
				local label = o.label ~= null and o.label:lower() or ""
				if #near < 6 and (o.var:lower():find(want, 1, true) or want:find(o.var:lower(), 1, true) or label:find(want, 1, true)) then near[#near + 1] = o.var end
			end
			error(string.format("No config option %s.%s list_config_options gives the vars.", tostring(p.var), #near > 0 and (" Close: " .. table.concat(near, ", ") .. ".") or ""), 0)
		end
		local function refuse(what) error(string.format("%s takes %s, not %s.", p.var, what, tostring(p.value)), 0) end
		if value == nil then
			value = option.defaultState ~= null and option.defaultState or nil
		elseif option.type == "check" then
			local s = tostring(value):lower()
			if s == "true" or s == "1" or s == "yes" or s == "on" then value = true
			elseif s == "false" or s == "0" or s == "no" or s == "off" then value = false
			else refuse("true or false") end
		elseif option.type == "count" or option.type == "countAllowZero" or option.type == "integer" or option.type == "float" then
			value = tonumber(value) or refuse("a number")
		elseif option.type == "list" then
			local match
			for _, e in ipairs(option.list or {}) do
				if tostring(e.val) == tostring(value) or (type(value) == "string" and tostring(e.label):lower() == value:lower()) then match = e break end
			end
			if not match then
				local allowed = {}
				for _, e in ipairs(option.list or {}) do allowed[#allowed + 1] = string.format("%s (%s)", tostring(e.val), tostring(e.label)) end
				refuse("one of " .. table.concat(allowed, "; "))
			end
			value = match.val ~= null and match.val or nil
		end
	end
	input[p.var] = value
	-- Boss skill presets read the enemyIsBoss dropdown's selection, not the input.
	M._enemy.sync(p.var)
	if p.var == "pantheonMajorGod" or p.var == "pantheonMinorGod" then
		build[p.var] = value or "None"
	end
	configTab:BuildModList()
	configTab.modFlag = true
	refresh()
	if p.strict then
		local ok, vis = pcall(M.config_visibility)
		return {
			var = p.var,
			value = value == nil and null or value,
			previous = (previous == nil or previous == null) and null or (isScalar(previous) and previous or tostring(previous)),
			shown = ok and vis.visibility[p.var] or false,
		}
	end
	return M.get_config()
end

M.select_config_set = function(p)
	setUtil.edit("config", "select", p)
	return M.get_config()
end

M.create_config_set = function(p)
	setUtil.edit("config", "create", p)
	return M.get_config()
end

M.copy_config_set = function(p)
	setUtil.edit("config", "copy", p)
	return M.get_config()
end

M.rename_config_set = function(p)
	setUtil.edit("config", "rename", p)
	return M.get_config()
end

M.delete_config_set = function(p)
	setUtil.edit("config", "delete", p)
	return M.get_config()
end

-- ---------------------------------------------------------------------------
-- Loadouts: PoB's named (tree, item set, skill set, config set) groupings.
-- A loadout exists where set titles match exactly or share a {linkId} tag.
-- ---------------------------------------------------------------------------

do
	-- PoB's dropdown lists a spec on an older tree as "[3.29] Title", which never matches its sets' titles.
	local function oldTreeLoadouts()
		local function byTitle(order, sets)
			local ids = {}
			for _, id in ipairs(order) do
				local title = sets[id].title or "Default"
				if not ids[title] then ids[title] = id end
			end
			return ids, #order == 1 and order[1] or nil
		end
		local items, oneItem = byTitle(build.itemsTab.itemSetOrderList, build.itemsTab.itemSets)
		local skills, oneSkill = byTitle(build.skillsTab.skillSetOrderList, build.skillsTab.skillSets)
		local configs, oneConfig = byTitle(build.configTab.configSetOrderList, build.configTab.configSets)
		local current, seen, found = {}, {}, {}
		for specId, spec in ipairs(build.treeTab.specList) do
			local title = spec.title or "Default"
			local itemSetId, skillSetId, configSetId = oneItem or items[title], oneSkill or skills[title], oneConfig or configs[title]
			if not title:match("%{[%w,]+%}") and itemSetId and skillSetId and configSetId then
				local label = spec.treeVersion ~= latestTreeVersion and "[" .. treeVersions[spec.treeVersion].display .. "] " .. title
				local listed = label and (oneItem or items[label]) and (oneSkill or skills[label]) and (oneConfig or configs[label])
				if spec.treeVersion == latestTreeVersion then
					current[title] = true
				elseif listed then
					found[#found + 1] = { name = label, title = title, listed = true, specId = specId, itemSetId = itemSetId, skillSetId = skillSetId, configSetId = configSetId }
				elseif not seen[title] then
					seen[title] = true
					found[#found + 1] = { name = title, specId = specId, itemSetId = itemSetId, skillSetId = skillSetId, configSetId = configSetId }
				end
			end
		end
		local list = {}
		for _, lo in ipairs(found) do
			if lo.listed or not current[lo.name] then list[#list + 1] = lo end
		end
		return list
	end

	M.get_loadouts = function()
		ensureBuild()
		build:SyncLoadouts(true)
		local names = array({})
		for _, entry in ipairs(build.controls.buildLoadouts.list) do
			if type(entry) == "string" and not entry:match("^%^7%^7") and entry ~= "No Loadouts" then
				names[#names + 1] = entry
			end
		end
		local older = oldTreeLoadouts()
		for _, lo in ipairs(older) do
			if not lo.listed then names[#names + 1] = lo.name end
		end
		-- SyncLoadouts selects the dropdown entry whose sets are all active, so a
		-- freshly loaded build reports its loadout before anything is picked.
		local ctl = build.controls and build.controls.buildLoadouts
		local sel = ctl and ctl.list and ctl.list[ctl.selIndex or 0]
		local name = type(sel) == "string" and not sel:match("^%^7%^7") and sel ~= "No Loadouts" and sel or nil
		for _, lo in ipairs(name and {} or older) do
			if lo.specId == build.treeTab.activeSpec and lo.itemSetId == build.itemsTab.activeItemSetId
				and lo.skillSetId == build.skillsTab.activeSkillSetId and lo.configSetId == build.configTab.activeConfigSetId then
				name = lo.name
				break
			end
		end
		-- PoB marks a tagged loadout open only when its tree title reads "Name {1}" exactly, as its list entry does.
		if not name then
			local tt, kinds = build.treeTab, setUtil.kinds()
			local title = tt.specList[tt.activeSpec].title or "Default"
			local row = setUtil.links(kinds)[tt.activeSpec]
			local on = { items = build.itemsTab.activeItemSetId, skills = build.skillsTab.activeSkillSetId, config = build.configTab.activeConfigSetId }
			local whole, listed = row ~= nil, {}
			for _, k in ipairs(kinds) do
				if whole and row[k.key] ~= on[k.key] then whole = false end
			end
			for _, n in ipairs(names) do listed[n] = true end
			local bare = plannerUtil.bare(title)
			bare = bare ~= "" and bare or "Default"
			for tag in pairs(whole and setUtil.tags(title) or {}) do
				if listed[bare .. " {" .. tag .. "}"] then
					name = bare .. " {" .. tag .. "}"
					break
				end
			end
		end
		return { loadouts = names, active = name or null, tree = plannerUtil.bare(build.treeTab.specList[build.treeTab.activeSpec].title) }
	end

	-- PoB's GetLoadoutByName matches any name while a build has a single set of one kind.
	local function loadoutName(p, key, shouldExist)
		local name = p and p[key]
		if type(name) ~= "string" or name:match("^%s*$") then error("params." .. key .. " is required", 0) end
		local exists = false
		for _, n in ipairs(M.get_loadouts().loadouts) do
			if n == name then exists = true break end
		end
		-- An older tree's loadout listed under PoB's "[3.29] Title" still answers to the bare title corpus stages recorded.
		for _, lo in ipairs(shouldExist and not exists and oldTreeLoadouts() or {}) do
			if lo.title == name then exists = true break end
			-- PoB drops that "[3.29] " once the build has a second set of one kind.
			if lo.name == name:gsub("^%[[^%]]+%]%s*", "") then return lo.name end
		end
		local tagged, count = nil, 0
		for _, n in ipairs(shouldExist and not exists and M.get_loadouts().loadouts or {}) do
			if plannerUtil.bare(n) == name then tagged, count = n, count + 1 end
		end
		if count == 1 then return tagged end
		if shouldExist and not exists then error("unknown loadout " .. name, 0) end
		if not shouldExist and exists then error("a loadout named " .. name .. " already exists", 0) end
		return name
	end

	M.select_loadout = function(p)
		ensureBuild()
		build:SetActiveLoadout(build:GetLoadoutByName(loadoutName(p, "name", true)))
		refresh()
		return M.get_loadouts()
	end

	local function loadoutTree(p, key)
		return build:GetLoadoutByName(loadoutName(p, key, true)).specId
	end

	M.new_loadout = function(p)
		ensureBuild()
		setUtil.apply({ { op = "new", name = loadoutName(p, "name", false), sets = "own", open = true } })
		return M.get_loadouts()
	end

	M.copy_loadout = function(p)
		ensureBuild()
		setUtil.apply({ { op = "copy", tree = loadoutTree(p, "source"), name = loadoutName(p, "name", false), sets = "own", open = true } })
		return M.get_loadouts()
	end

	M.rename_loadout = function(p)
		ensureBuild()
		setUtil.apply({ { op = "rename", tree = loadoutTree(p, "name"), name = loadoutName(p, "newName", false) } })
		return M.get_loadouts()
	end

	M.delete_loadout = function(p)
		ensureBuild()
		local tree = loadoutTree(p, "name")
		if #M.get_loadouts().loadouts < 2 then error("cannot delete the only loadout", 0) end
		setUtil.apply({ { op = "delete", tree = tree } })
		return M.get_loadouts()
	end

	M.loadout_table = function()
		ensureBuild()
		local tt, kinds, want, worn = build.treeTab, setUtil.kinds(), setUtil.wanted(), setUtil.worn()
		local trees, users = array({}), {}
		for _, k in ipairs(kinds) do users[k.key] = {} end
		for i, spec in ipairs(tt.specList) do
			local title = spec.title or "Default"
			local old = spec.treeVersion ~= latestTreeVersion and treeVersions[spec.treeVersion]
			local asc = spec.curAscendClassName
			trees[i] = {
				index = i, title = title, name = plannerUtil.bare(title), version = old and old.display or null,
				className = spec.curClassName or null, ascendancy = asc and asc ~= "None" and asc or null,
				points = spec:CountAllocNodes(), active = i == tt.activeSpec,
			}
			for _, k in ipairs(kinds) do
				local id = want[spec][k.key]
				trees[i][k.key] = id or null
				if id then users[k.key][id] = (users[k.key][id] or 0) + 1 end
			end
		end
		local out = { trees = trees }
		for _, k in ipairs(kinds) do
			local list = array({})
			for i, id in ipairs(k.order) do
				local set, size = k.sets[id], 0
				if k.key == "items" then
					for _, slot in pairs(set) do
						if type(slot) == "table" and (slot.selItemId or 0) ~= 0 then size = size + 1 end
					end
				elseif k.key == "skills" then
					size = #set.socketGroupList
				end
				list[i] = {
					id = id, title = set.title or "Default", name = plannerUtil.bare(set.title), size = size, users = users[k.key][id] or 0,
					active = id == k.active(), wornBy = k.key == "items" and worn[id] or null,
				}
			end
			out[k.key] = list
		end
		return out
	end

	M.manage_loadouts = function(p)
		ensureBuild()
		local ops = type(p) == "table" and p.ops
		if type(ops) ~= "table" then error("params.ops is required", 0) end
		local moved = setUtil.apply(ops)
		return { loadouts = M.get_loadouts(), table = M.loadout_table(), trees = moved }
	end
end

-- ---------------------------------------------------------------------------
-- Party tab: imported support-build buffs (auras, curses, warcries, links,
-- party member stats, enemy conditions/mods), driven exactly like PoB's
-- PartyTab buttons drive it.
-- ---------------------------------------------------------------------------

local partyKinds = {
	partyMemberStats = { ctl = "editPartyMemberStats" },
	auras = { ctl = "editAuras", simple = "simpleAuras" },
	warcries = { ctl = "editWarcries", simple = "simpleWarcries" },
	links = { ctl = "editLinks", simple = "simpleLinks" },
	enemyConditions = { ctl = "enemyCond", simple = "simpleEnemyCond" },
	enemyMods = { ctl = "enemyMods", simple = "simpleEnemyMods" },
	curses = { ctl = "editCurses", simple = "simpleCurses" },
}

local function partyWipeActor(pt)
	wipeTable(pt.actor)
	wipeTable(pt.enemyModList)
	pt.actor = { Aura = {}, Curse = {}, Warcry = {}, Link = {}, modDB = new("ModDB"):ModDB(), output = {} }
	pt.actor.modDB.actor = pt.actor
	pt.enemyModList = new("ModList"):ModList()
end

-- PoB's "Rebuild All" button: reparse every buffer into the party actor.
local function partyRebuild(pt)
	partyWipeActor(pt)
	pt:ParseBuffs(pt.actor["modDB"], pt.controls.editPartyMemberStats.buf, "PartyMemberStats", pt.actor["output"])
	pt:ParseBuffs(pt.actor["Aura"], pt.controls.editAuras.buf, "Aura", pt.controls.simpleAuras)
	pt:ParseBuffs(pt.actor["Curse"], pt.controls.editCurses.buf, "Curse", pt.controls.simpleCurses)
	pt:ParseBuffs(pt.actor["Warcry"], pt.controls.editWarcries.buf, "Warcry", pt.controls.simpleWarcries)
	pt:ParseBuffs(pt.actor["Link"], pt.controls.editLinks.buf, "Link", pt.controls.simpleLinks)
	pt:ParseBuffs(pt.enemyModList, pt.controls.enemyCond.buf, "EnemyConditions")
	pt:ParseBuffs(pt.enemyModList, pt.controls.enemyMods.buf, "EnemyMods", pt.controls.simpleEnemyMods)
	build.buildFlag = true
end

function partyUtil.flagNames(bits, names)
	local list = array({})
	for name, v in pairs(names) do
		if type(v) == "number" and v > 0 and bit.band(v, v - 1) == 0 and bit.band(bits or 0, v) ~= 0 then list[#list + 1] = name end
	end
	table.sort(list)
	return list
end

function partyUtil.sourceName(src)
	src = tostring(src or "")
	local item = src:match("^Item:%d+:(.+)$") or src:match("^Party %- (.+)$")
	if item then return item end
	local nodeId = tonumber(src:match("^Tree:(%d+)$"))
	if nodeId then
		local node = build.spec and build.spec.tree.nodes[nodeId]
		return node and node.dn or (nodeId >= 65536 and "Cluster jewel passive" or "Passive skill")
	end
	local skillId = src:match("^Skill:(.+)$")
	if skillId then return data.skills[skillId] and data.skills[skillId].name or skillId end
	return src ~= "" and src or null
end

function partyUtil.modInfo(mod)
	local tags = array({})
	for _, tag in ipairs(mod) do
		if tag.type ~= "GlobalEffect" then
			local t = {}
			for k, v in pairs(tag) do
				local kind = type(v)
				if kind == "string" or kind == "number" or kind == "boolean" then t[k] = v end
			end
			tags[#tags + 1] = t
		end
	end
	local kind = type(mod.value)
	return {
		name = mod.name,
		type = mod.type,
		value = (kind == "number" or kind == "boolean" or kind == "string") and mod.value or null,
		flags = partyUtil.flagNames(mod.flags, ModFlag),
		keywordFlags = partyUtil.flagNames(mod.keywordFlags, KeywordFlag),
		tags = tags,
		source = partyUtil.sourceName(mod.source),
	}
end

function partyUtil.sourceOrigin(src)
	src = tostring(src or "")
	return src:match("^Tree:") and "tree" or src:match("^Item:") and "item" or src:match("^Skill:") and "skill" or "other"
end

-- The stats CalcPerform scales a party aura or link by; effectSources keeps a breakdown only while it still adds up to PoB's effect.
partyUtil.EFFECT_STATS = { Aura = { "AuraEffect", "BuffEffect" }, AuraDebuff = { "AuraEffect", "BuffEffect", "DebuffEffect" }, Link = { "LinkEffect", "BuffEffect" } }

function partyUtil.effectRows(skill, stats)
	local rows, byKey = array({}), {}
	local function collect(kind, modType, names)
		for _, entry in ipairs(skill.skillModList:Tabulate(modType, skill.skillCfg, unpack(names))) do
			local value = tonumber(entry.value) or 0
			if value ~= 0 then
				local source, origin = partyUtil.sourceName(entry.mod.source), partyUtil.sourceOrigin(entry.mod.source)
				local key = kind .. "|" .. origin .. "|" .. tostring(source)
				local row = byKey[key]
				if row then
					row.value = modType == "MORE" and ((1 + row.value / 100) * (1 + value / 100) - 1) * 100 or row.value + value
					local id = tostring(entry.mod.source)
					if not row.seen[id] then
						row.seen[id] = true
						row.count = row.count + 1
					end
				else
					row = { kind = kind, source = source, origin = origin, value = value, count = 1, seen = { [tostring(entry.mod.source)] = true } }
					byKey[key] = row
					rows[#rows + 1] = row
				end
			end
		end
	end
	collect("inc", "INC", stats)
	collect("more", "MORE", stats)
	if IS_POE2 then
		collect("magnitudeInc", "INC", { "Magnitude" })
		collect("magnitudeMore", "MORE", { "Magnitude" })
	end
	local function factor(incKind, moreKind)
		local inc, more = 0, 1
		for _, row in ipairs(rows) do
			if row.kind == incKind then
				inc = inc + row.value
			elseif row.kind == moreKind then
				more = more * (1 + row.value / 100)
			end
		end
		return (1 + inc / 100) * more
	end
	local order = { inc = 1, more = 2, magnitudeInc = 3, magnitudeMore = 4 }
	for _, row in ipairs(rows) do row.seen = nil end
	table.sort(rows, function(x, y)
		if x.kind ~= y.kind then return order[x.kind] < order[y.kind] end
		if x.value ~= y.value then return x.value > y.value end
		return tostring(x.source) < tostring(y.source)
	end)
	return rows, factor("inc", "more") * factor("magnitudeInc", "magnitudeMore")
end

function partyUtil.effectSources(env, name, effectMult)
	if not effectMult then return nil end
	local skills = {}
	for _, skill in ipairs(env.player.activeSkillList) do
		skills[#skills + 1] = skill
		for _, minionSkill in ipairs(skill.minion and skill.minion.activeSkillList or {}) do skills[#skills + 1] = minionSkill end
	end
	for _, skill in ipairs(skills) do
		if not (skill.skillFlags and skill.skillFlags.disable) and skill.buffList then
			for _, buff in ipairs(skill.buffList) do
				local stats = buff.name == name and partyUtil.EFFECT_STATS[buff.type]
				if stats then
					local rows, mult = partyUtil.effectRows(skill, stats)
					if math.abs(mult - effectMult) <= 0.005 + effectMult * 0.005 then return #rows > 0 and rows or nil end
				end
			end
		end
	end
	return nil
end

function partyUtil.addBuff(list, kind, group, name, buff, effect, sources)
	local bySource, order = {}, {}
	for _, mod in ipairs(buff.modList) do
		local info = partyUtil.modInfo(mod)
		-- Extra aura effects arrive as one block; their item or passive names them better.
		local key = group == "extraAura" and (info.source ~= null and info.source or name) or name
		if not bySource[key] then
			bySource[key] = array({})
			order[#order + 1] = key
		end
		table.insert(bySource[key], info)
	end
	for _, key in ipairs(order) do
		list[#list + 1] = { kind = kind, group = group, name = key, effect = effect or null, isMark = buff.isMark == true, mods = bySource[key], sources = sources }
	end
end

-- PoB fills its party export only while "Export support" is on; a throwaway pass captures it without touching the build.
function partyUtil.ownExports()
	local pt = build.partyTab
	local enabled, captured, env = pt.enableExportBuffs, nil, nil
	pt.enableExportBuffs = true
	pt.setBuffExports = function(_, exports) captured = exports end
	local ok, err = pcall(function()
		local calcs = build.calcsTab.calcs
		env = calcs.initEnv(build, "MAIN")
		calcs.perform(env)
	end)
	pt.setBuffExports = nil
	pt.enableExportBuffs = enabled
	if not ok then error(err, 0) end
	return captured or {}, env
end

function partyUtil.given()
	local exports, env = partyUtil.ownExports()
	local function percent(buff)
		local mult = tonumber(buff.effectMult)
		return mult and mult * 100 or nil
	end
	local function effectType(buff, fallback)
		for _, mod in ipairs(buff.modList) do
			for _, tag in ipairs(mod) do
				if tag.type == "GlobalEffect" and tag.effectType then return tag.effectType end
			end
		end
		return fallback
	end
	local function list(kind, group, entries)
		local out = array({})
		for name, buff in pairs(entries or {}) do
			if name == "otherEffects" then
				for inner, b in pairs(buff) do partyUtil.addBuff(out, kind, "otherEffects", inner, b, percent(b)) end
			elseif name == "extraAura" then
				partyUtil.addBuff(out, kind, "extraAura", name, buff, nil)
			elseif type(buff) == "table" and buff.modList then
				local own = (kind == "aura" or kind == "curse") and effectType(buff, group) or group
				local base = name:gsub("_Debuff$", "")
				local sources = (kind == "aura" or kind == "link") and partyUtil.effectSources(env, base, tonumber(buff.effectMult)) or nil
				partyUtil.addBuff(out, kind, own, base, buff, percent(buff), sources)
			end
		end
		table.sort(out, function(a, b) return a.name < b.name end)
		return out
	end
	return {
		auras = list("aura", "Aura", exports.Aura),
		curses = list("curse", "Curse", exports.Curse),
		curseLimit = tonumber(exports.CurseLimit) or null,
		warcries = list("warcry", "Warcry", exports.Warcry),
		links = list("link", "Link", exports.Link),
	}
end

-- The spectre and beast libraries: which monsters this build owns. PoB keeps
-- them on the build, and they only do anything once a Raise Spectre or
-- Companion gem in the build is set to one of them.
local function libraryField(kind)
	return kind == "beast" and "beastList" or "spectreList"
end

local function minionEntry(id)
	local m = build.data.minions[id]
	if not m then return nil end
	local flags = m.extraFlags or {}
	return {
		id = id,
		name = m.name or id,
		category = opt(m.monsterCategory),
		recommended = (flags.recommendedSpectre or flags.recommendedBeast) and true or false,
	}
end

M.minion_library = function(p)
	ensureBuild()
	local kind = (p and p.kind == "beast") and "beast" or "spectre"
	local field = libraryField(kind)
	local owned = array({})
	for _, id in ipairs(build[field] or {}) do
		local e = minionEntry(id)
		if e then owned[#owned + 1] = e end
	end
	local available = array({})
	local categories, seen = array({}), {}
	for id in pairs(build.data.spectres or {}) do
		local e = minionEntry(id)
		if e then
			-- A beast library only offers what PoB counts as a beast.
			if kind ~= "beast" or e.category == "Beast" then
				available[#available + 1] = e
				if e.category ~= null and not seen[e.category] then
					seen[e.category] = true
					categories[#categories + 1] = e.category
				end
			end
		end
	end
	table.sort(available, function(a, b)
		if a.name == b.name then return a.id < b.id end
		return a.name < b.name
	end)
	table.sort(categories)
	return {
		kind = kind,
		owned = owned,
		available = available,
		categories = categories,
		-- PoE1 has no separate beast library.
		hasBeasts = build.beastList ~= nil,
	}
end

M.set_minion_library = function(p)
	ensureBuild()
	if not p or type(p.ids) ~= "table" then error("params.ids is required", 0) end
	local kind = (p.kind == "beast") and "beast" or "spectre"
	local field = libraryField(kind)
	if kind == "beast" and build.beastList == nil then error("this game has no beast library", 0) end
	local next_ = {}
	local seen = {}
	for _, id in ipairs(p.ids) do
		id = tostring(id)
		if build.data.minions[id] and not seen[id] then
			seen[id] = true
			next_[#next_ + 1] = id
		end
	end
	build[field] = next_
	build.modFlag = true
	refresh()
	return M.minion_library({ kind = kind })
end

-- ---------------------------------------------------------------------------
-- Tattoos (PoE1): TreeTab:ModifyNodePopup. A tattoo replaces one tree node's
-- modifier in place; the spec keeps it in hashOverrides so it survives a save.
-- ---------------------------------------------------------------------------

local TATTOO_LIMIT = 50

local function tattooTree()
	local tree = build.spec and build.spec.tree
	return tree and tree.tattoo and tree.tattoo.nodes or nil
end

local function tattooCount()
	local n = 0
	for _, node in pairs(build.spec.hashOverrides or {}) do
		if node and node.isTattoo then n = n + 1 end
	end
	return n
end

M.node_tattoos = function(p)
	ensureBuild()
	local pool = tattooTree()
	local nodeId = tonumber(p and p.node)
	if not pool or not nodeId then
		return { available = false, options = array({}), applied = null, count = tattooCount(), limit = TATTOO_LIMIT }
	end
	local node = build.spec.nodes[nodeId]
	local treeNode = build.spec.tree.nodes[nodeId]
	if not node or not treeNode then error("unknown node id", 0) end
	local showLegacy = p.legacy == true
	local nodeName = treeNode.dn or ""
	local nodeValue = (treeNode.sd and treeNode.sd[1]) or ""
	local linked = node.linkedId and #node.linkedId or 0
	local options = array({})
	for id, t in pairs(pool) do
		local target = t.targetType or ""
		local matches = nodeName:match((target:gsub("^Small ", "")))
			or (t.targetValue ~= "" and t.targetValue ~= nil and nodeValue:match(t.targetValue))
			or (target == "Small Attribute" and (nodeName == "Intelligence" or nodeName == "Strength" or nodeName == "Dexterity"))
			or (target == "Keystone" and treeNode.type == target)
		local legacyOk = (t.legacy == nil or t.legacy == false) or t.legacy == showLegacy
		if matches and (t.MinimumConnected or 0) <= linked and legacyOk then
			options[#options + 1] = { id = id, name = t.dn or id, stats = strArray(t.sd or {}), legacy = t.legacy == true }
		end
	end
	table.sort(options, function(a, b) return a.name < b.name end)
	local current = build.spec.hashOverrides and build.spec.hashOverrides[nodeId]
	return {
		available = #options > 0,
		options = options,
		applied = (current and current.isTattoo) and { id = opt(current.id2 or current.skill), name = opt(current.dn), stats = strArray(current.sd or {}) } or null,
		nodeName = nodeName,
		count = tattooCount(),
		limit = TATTOO_LIMIT,
	}
end

M.set_node_tattoo = function(p)
	ensureBuild()
	local pool = tattooTree()
	if not pool then error("this game has no tattoos", 0) end
	local nodeId = tonumber(p and p.node)
	local node = nodeId and build.spec.nodes[nodeId]
	if not node then error("unknown node id", 0) end
	if p.remove then
		build.spec.tree.nodes[nodeId].isTattoo = false
		build.spec.hashOverrides[nodeId] = nil
		build.spec:ReplaceNode(node, build.spec.tree.nodes[nodeId])
		node.allMasteryOptions = false
	else
		local t = p.tattoo and pool[p.tattoo]
		if not t then error("unknown tattoo id", 0) end
		if tattooCount() >= TATTOO_LIMIT and not (build.spec.hashOverrides[nodeId] and build.spec.hashOverrides[nodeId].isTattoo) then
			error("a character may carry " .. TATTOO_LIMIT .. " tattoos", 0)
		end
		t.id = nodeId
		build.spec.hashOverrides[nodeId] = t
		build.spec:ReplaceNode(node, t)
		if node.type == "Mastery" then node.allMasteryOptions = false end
	end
	build.spec:BuildAllDependsAndPaths()
	build.spec:AddUndoState()
	build.modFlag = true
	refresh()
	return M.node_tattoos({ node = nodeId, legacy = p.legacy })
end

-- ---------------------------------------------------------------------------
-- Timeless jewel search: TreeTab:FindTimelessJewel. Every seed of a legion jewel
-- rewrites the passives around one socket; PoE1's data.readLUT or PoE2's
-- Modules/TimelessJewel says into what. The search walks the jewel's seed range, weighs each seed by the
-- nodes the caller asked for and ranks them. It runs in steps because a range
-- is thousands of seeds wide. PoE1's abyss jewels (types 7 and up) name the
-- passives they change per seed instead of covering a radius.
-- ---------------------------------------------------------------------------

timelessUtil.TIMELESS_TYPES = IS_POE2 and {
	{ id = 1, label = "Heroic Tragedy", name = "kalguur" },
	{ id = 2, label = "Undying Hate", name = "abyss" },
} or {
	{ id = 1, label = "Glorious Vanity", name = "vaal" },
	{ id = 2, label = "Lethal Pride", name = "karui" },
	{ id = 3, label = "Brutal Restraint", name = "maraketh" },
	{ id = 4, label = "Militant Faith", name = "templar" },
	{ id = 5, label = "Elegant Hubris", name = "eternal" },
	{ id = 6, label = "Heroic Tragedy", name = "kalguur" },
	{ id = 7, label = "Festering Vengeance", name = "abyss_murderous", base = "Murderous Eye Jewel" },
	{ id = 8, label = "Extinguishing Grasp", name = "abyss_searching", base = "Searching Eye Jewel" },
	{ id = 9, label = "Baleful Dominion", name = "abyss_hypnotic", base = "Hypnotic Eye Jewel" },
	{ id = 10, label = "Destructive Aspiration", name = "abyss_ghastly", base = "Ghastly Eye Jewel" },
	{ id = 11, label = "Reclaimed Malevolence", name = "abyss_special", base = "Assembled Eye Jewel" },
}

timelessUtil.TIMELESS_CONQUERORS = IS_POE2 and {
	[1] = { "Any", "Vorana (Black Scythe Training)", "Medved (Circular Teachings)", "Olroth (Knightly Tenets)" },
	[2] = { "Any", "Amanamu (Sacrifice of Flesh)", "Kulemak (Sacrifice of Loyalty)", "Kurgal (Sacrifice of Mind)", "Tecrod (Sacrifice of Blood)", "Ulaman (Sacrifice of Sight)" },
} or {
	[1] = { "Any", "Doryani (Corrupted Soul)", "Xibaqua (Divine Flesh)", "Ahuana (Immortal Ambition)" },
	[2] = { "Any", "Kaom (Strength of Blood)", "Rakiata (Tempered by War)", "Akoya (Chainbreaker)" },
	[3] = { "Any", "Asenath (Dance with Death)", "Nasima (Second Sight)", "Balbala (The Traitor)" },
	[4] = { "Any", "Avarius (Power of Purpose)", "Dominus (Inner Conviction)", "Maxarius (Transcendence)" },
	[5] = { "Any", "Cadiro (Supreme Decadence)", "Victario (Supreme Grandstanding)", "Caspiro (Supreme Ostentation)" },
	[6] = { "Any", "Vorana (Black Scythe Training)", "Uhtred (Celestial Mathematics)", "Medved (The Unbreaking Circle)" },
	[7] = { "Tecrod (Overwhelming Hate)" },
	[8] = { "Ulaman (Weighted Exchange)" },
	[9] = { "Kurgal (Reconstructed Essence)" },
	[10] = { "Amanamu (The Loyal Few)" },
	[11] = { "Zorath" },
}

timelessUtil.TIMELESS_DEVOTION = {
	"Any", "Totem Damage", "Brand Damage", "Channelling Damage", "Area Damage",
	"Elemental Damage", "Elemental Resistances", "Effect of non-Damaging Ailments",
	"Elemental Ailment Duration", "Duration of Curses", "Minion Attack and Cast Speed",
	"Minions Accuracy Rating", "Mana Regen", "Mana Cost (legacy)", "Non-Curse Aura Effect",
	"Defences from Shield", "Mana Cost Efficiency",
}

-- Devotion variants are listed in the order the trade ids expect, which is not
-- the order the dropdown shows them in.
timelessUtil.TIMELESS_DEVOTION_TRADE = { 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 16, 15 }

timelessUtil.TIMELESS_IGNORED = {
	["Might of the Vaal"] = true, ["Legacy of the Vaal"] = true, ["Strength"] = true,
	["Add Strength"] = true, ["Dex"] = true, ["Add Dexterity"] = true, ["Devotion"] = true,
	["Price of Glory"] = true, ["Ward"] = true,
}

timelessUtil.TIMELESS_TOTALS = IS_POE2 and {} or { [2] = "Strength", [3] = "Dexterity", [4] = "Devotion" }

-- Must match ModParser's seed patterns, which are what set conqueredBy.
timelessUtil.TIMELESS_ITEM_LINES = IS_POE2 and {
	[1] = { "Remembrancing %d songworthy deeds by the line of %s", "Kalguur" },
	[2] = { "Glorifying the defilement of %d souls in tribute to %s", "Abyssals" },
} or {
	[1] = { "Bathed in the blood of %d sacrificed in the name of %s", "Vaal" },
	[2] = { "Commanded leadership over %d warriors under %s", "Karui" },
	[3] = { "Denoted service of %d dekhara in the akhara of %s", "Maraketh" },
	[4] = { "Carved to glorify %d new faithful converted by High Templar %s", "Templars" },
	[5] = { "Commissioned %d coins to commemorate %s", "Eternal Empire" },
	[6] = { "Remembrancing %d songworthy deeds by the line of %s", "Kalguur" },
	[7] = { "Subjugating %d souls in the thrall of %s", "Abyssal" },
	[8] = { "Subjugating %d souls in the thrall of %s", "Abyssal" },
	[9] = { "Subjugating %d souls in the thrall of %s", "Abyssal" },
	[10] = { "Subjugating %d souls in the thrall of %s", "Abyssal" },
	[11] = { "Binding %d souls to phylacteries to sustain %s", "Abyssal" },
}

-- Legion ids that roll into the "Total <stat>" pseudo-entry.
timelessUtil.TIMELESS_TOTAL_MEMBERS = {
	karui_notable_add_strength = true, karui_attribute_strength = true, karui_small_strength = true,
	maraketh_notable_add_dexterity = true, maraketh_attribute_dex = true, maraketh_small_dex = true,
	templar_notable_devotion = true, templar_devotion_node = true, templar_small_devotion = true,
}

timelessUtil.TIMELESS_ATTRIBUTES = { Strength = true, Dexterity = true, Intelligence = true }

function timelessUtil.timelessTree()
	local tree = build.spec and build.spec.tree
	if not tree or not tree.legion then error("this tree has no legion data", 0) end
	if IS_POE2 and not tree.timeless then error("this tree version has no timeless jewel data", 0) end
	return tree
end

function timelessUtil.timelessType(id)
	for _, t in ipairs(timelessUtil.TIMELESS_TYPES) do
		if t.id == id then return t end
	end
	error("jewel type " .. tostring(id) .. " cannot be searched by seed", 0)
end

function timelessUtil.jewelId(jewel)
	if jewel == nil then return 1 end
	if tonumber(jewel) then return tonumber(jewel) end
	local labels = {}
	for _, t in ipairs(timelessUtil.TIMELESS_TYPES) do
		if t.label:lower() == tostring(jewel):lower() then return t.id end
		labels[#labels + 1] = t.label
	end
	error("unknown timeless jewel '" .. tostring(jewel) .. "'; one of: " .. table.concat(labels, ", "), 0)
end

function timelessUtil.conquerorId(jewelType, conqueror)
	if conqueror == nil then return 1 end
	if tonumber(conqueror) then return tonumber(conqueror) end
	local labels = timelessUtil.TIMELESS_CONQUERORS[jewelType]
	local want = tostring(conqueror):lower()
	for i, label in ipairs(labels) do
		if label:lower() == want or label:lower():sub(1, #want + 1) == want .. " " then return i end
	end
	error("unknown conqueror '" .. tostring(conqueror) .. "'; one of: " .. table.concat(labels, ", "), 0)
end

function timelessUtil.wantedId(candidates, wanted, jewelType)
	if wanted == nil then error("each wanted entry needs a node", 0) end
	local want = tostring(wanted):lower()
	for _, c in ipairs(candidates) do
		if c.id:lower() == want or c.name:lower() == want then return c.id end
	end
	local close = {}
	for _, c in ipairs(candidates) do
		local text = (c.name .. " " .. table.concat(c.stats, " ")):lower()
		local all = true
		for word in want:gmatch("%w+") do
			if not text:find(word, 1, true) then all = false break end
		end
		if all and #close < 5 then close[#close + 1] = c.name end
	end
	error("'" .. tostring(wanted) .. "' is not a node or stat " .. timelessUtil.timelessType(jewelType).label .. " can make"
		.. (#close > 0 and ("; names that match: " .. table.concat(close, ", "))
			or "; wanted takes what the jewel makes (list_timeless_options `nodes`), not a passive in range"), 0)
end

function timelessUtil.currentLeague()
	if not timelessUtil.league then
		local ok, r = pcall(M.trade_leagues)
		timelessUtil.league = ok and r.leagues[1] and r.leagues[1].id or nil
	end
	return timelessUtil.league or "Standard"
end

function timelessUtil.conquerorLabel(jewelType, conqueror)
	local labels = timelessUtil.TIMELESS_CONQUERORS[jewelType]
	return labels[math.min(math.max(conqueror, 2), #labels)]
end

function timelessUtil.seedLine(jewelType, conqueror, seed)
	local name = timelessUtil.conquerorLabel(jewelType, conqueror):match("^(%S+)")
	return timelessUtil.TIMELESS_ITEM_LINES[jewelType][1]:format(seed, name)
end

function timelessUtil.itemText(jewelType, conqueror, seed, extraLines)
	local kind = timelessUtil.timelessType(jewelType)
	local lines = { "Rarity: Unique", kind.label, kind.base or "Timeless Jewel", "Limited to: 1 Historic" }
	if not kind.base then lines[#lines + 1] = "Radius: " .. (IS_POE2 and "Very Large" or "Large") end
	lines[#lines + 1] = "Implicits: 0"
	lines[#lines + 1] = timelessUtil.seedLine(jewelType, conqueror, seed)
	for _, line in ipairs(extraLines or {}) do
		if type(line) == "string" and not line:find("[\r\n]") then lines[#lines + 1] = line end
	end
	lines[#lines + 1] = (kind.base and "Passives affected" or "Passives in radius") .. " are Conquered by the " .. timelessUtil.TIMELESS_ITEM_LINES[jewelType][2]
	lines[#lines + 1] = "Historic"
	return table.concat(lines, "\n")
end

timelessUtil.RADIUS_INDEX = IS_POE2 and 4 or 3

function timelessUtil.inRadius(tree, socketId)
	local socket = tree.nodes[socketId]
	return socket and socket.nodesInRadius and socket.nodesInRadius[timelessUtil.RADIUS_INDEX] or {}
end

function timelessUtil.isAbyss(jewelType)
	return not IS_POE2 and jewelType >= 7
end

-- Reclaimed Malevolence follows the allocated path from its socket to the class start.
function timelessUtil.abyssPath(jewelType, socketId)
	return jewelType == 11 and build.spec:GetShortestPathToClassStart(socketId) or nil
end

function timelessUtil.readAbyss(jewelType, socketId, seed, path)
	return data.readAbyssJewelLUT(seed, socketId, jewelType, path, build.spec.curAscendClassName)
end

-- One loaded Abyss jewel holds about 80 MB, so only the searched and the socketed ones stay in memory.
function timelessUtil.dropAbyssData(keep)
	local held = { [keep] = true }
	for socketId in pairs(build.spec.jewels) do
		local jewel = timelessUtil.socketed(socketId)
		if jewel then held[jewel.jewelType] = true end
	end
	for id = 7, 11 do
		if not held[id] then data.timelessJewelLUTs[id] = nil end
	end
end

--- Every passive some seed of an Abyss jewel changes from this socket.
function timelessUtil.abyssRange(jewelType, socketId)
	local path = timelessUtil.abyssPath(jewelType, socketId)
	local key = { jewelType, socketId, build.spec.treeVersion }
	if jewelType == 11 then
		if not path then return {} end
		local ids = {}
		for id in pairs(path) do ids[#ids + 1] = id end
		table.sort(ids)
		key[#key + 1] = table.concat(ids, ",")
		key[#key + 1] = tostring(build.spec.curAscendClassName)
	end
	key = table.concat(key, "|")
	local last = timelessUtil.lastAbyssRange
	if last and last.key == key then return last.nodes end
	timelessUtil.dropAbyssData(jewelType)
	local nodes = {}
	for seed = data.timelessJewelSeedMin[jewelType], data.timelessJewelSeedMax[jewelType] do
		for id in pairs(timelessUtil.readAbyss(jewelType, socketId, seed, path)) do nodes[id] = true end
	end
	if not data.timelessJewelLUTs[jewelType] then return nodes end
	timelessUtil.lastAbyssRange = { key = key, nodes = nodes }
	return nodes
end

function timelessUtil.reach(tree, jewelType, socketId)
	if timelessUtil.isAbyss(jewelType) then return timelessUtil.abyssRange(jewelType, socketId) end
	return timelessUtil.inRadius(tree, socketId)
end

function timelessUtil.abyssRoll(component, mod)
	local roll = mod and component.rolls[mod.index]
	if roll and roll < 0 and mod.min >= 0 then roll = -roll end
	return roll
end

function timelessUtil.abyssStat(node, index)
	for key, mod in pairs(node.stats) do
		if mod.index == index then return key, mod end
	end
end

-- A small passive and a Notable bonus can share a display name.
function timelessUtil.legionName(node)
	local name = node.dn:gsub("%s+$", "")
	if node.id:match("^abyss_%a+_notable_%d+$") and not IS_POE2 then return name .. " (Notable)" end
	return name
end

function timelessUtil.seedRange(tree, jewelType)
	if IS_POE2 then
		local jewel = tree.timeless.jewels[timelessUtil.timelessType(jewelType).name]
		return jewel.seedMin, jewel.seedMax, 1
	end
	local step = jewelType == 5 and 20 or 1
	return data.timelessJewelSeedMin[jewelType] * step, data.timelessJewelSeedMax[jewelType] * step, step
end

function timelessUtil.formula()
	timelessUtil.formulaModule = timelessUtil.formulaModule or LoadModule("Modules/TimelessJewel")
	return timelessUtil.formulaModule
end

function timelessUtil.extraOptions(tree, jewelType)
	local out = array({})
	if not IS_POE2 or timelessUtil.timelessType(jewelType).name ~= "abyss" then return out end
	for _, o in ipairs(tree.timeless.overrides) do
		out[#out + 1] = { line = "One Conquered Notable Passive Skill becomes " .. o.dn, name = o.dn, stats = strArray(o.sd), notable = true }
	end
	table.sort(out, function(a, b) return a.name < b.name end)
	for _, r in ipairs(tree.timeless.rolls or {}) do
		local line = data.describeStats({ [r.stat] = r.max }, "stat_descriptions")[1]
		if line then out[#out + 1] = { line = line, name = line, stats = array({}), notable = false } end
	end
	return out
end

function timelessUtil.socketed(socketId)
	local jewelId = build.spec.jewels[socketId]
	local item = jewelId and build.itemsTab.items[jewelId]
	local by = item and item.jewelData and item.jewelData.conqueredBy
	if not by or not by.conqueror then return nil end
	for _, t in ipairs(timelessUtil.TIMELESS_TYPES) do
		if t.name == by.conqueror.type then
			local extra = array({})
			for _, ml in ipairs(item.explicitModLines or {}) do
				if ml.line:match("^Conquered ") or ml.line:match("^One Conquered ") then extra[#extra + 1] = ml.line end
			end
			local conqueror = 1
			for i, label in ipairs(timelessUtil.TIMELESS_CONQUERORS[t.id]) do
				local name = label:match("^(%S+)")
				for _, ml in ipairs(item.explicitModLines or {}) do
					if i > 1 and ml.line:find(name, 1, true) then conqueror = i end
				end
			end
			return { jewelType = t.id, seed = by.id, conqueror = conqueror, extra = extra }
		end
	end
end

function timelessUtil.pathCost(nodeId)
	local node = build.spec.nodes[nodeId]
	if not node then return nil end
	if node.alloc then return 0 end
	return #(nodeUtil.mainPath(node))
end

--- The jewel sockets on the tree, labelled by their nearest keystone the way
--- PoB labels them.
function timelessUtil.timelessSockets(tree)
	local out = array({})
	for socketId, socketData in pairs(build.spec.nodes) do
		local usable = socketData.isJewelSocket and socketData.name ~= "Charm Socket"
		if usable and (not IS_POE2 or tree.timeless.sockets[socketId]) then
			local keystone = "Unknown"
			if IS_POE2 then
				local best = math.huge
				for nodeId in pairs(timelessUtil.inRadius(tree, socketId)) do
					local near = tree.nodes[nodeId]
					if near and (near.isKeystone or near.isNotable) then
						local d = (near.x - socketData.x) ^ 2 + (near.y - socketData.y) ^ 2
						if near.isKeystone then d = d - 1e12 end
						if d < best then
							keystone = near.dn
							best = d
						end
					end
				end
			elseif socketId == 26725 then
				keystone = "Marauder"
			elseif socketId == 54127 then
				keystone = "Duelist"
			elseif socketId == 7960 then
				keystone = "Templar/Witch"
			else
				local best = math.huge
				for _, near in pairs(tree.nodes[socketId] and tree.nodes[socketId].nodesInRadius[3] or {}) do
					if near.isKeystone then
						local d = (near.x - socketData.x) ^ 2 + (near.y - socketData.y) ^ 2
						if d < best then
							keystone = near.name
							best = d
						end
					end
				end
			end
			out[#out + 1] = {
				id = socketId,
				keystone = keystone,
				label = keystone .. ": " .. socketId,
				allocated = build.spec.allocNodes[socketId] ~= nil,
				cost = opt(timelessUtil.pathCost(socketId)),
				jewel = opt(timelessUtil.socketed(socketId)),
			}
		end
	end
	table.sort(out, function(a, b) return a.label < b.label end)
	return out
end

--- The nodes a seed can produce for one jewel type, which is the list the
--- caller picks its wanted nodes from.
function timelessUtil.timelessNodes(tree, jewelType)
	local kind = timelessUtil.timelessType(jewelType)
	local out = array({})
	local total = timelessUtil.TIMELESS_TOTALS[jewelType]
	if total then
		out[#out + 1] = {
			id = "total_" .. total:lower(),
			name = "Total " .. total,
			stats = strArray({ "Every addition to " .. total .. " around the socket, counted together" }),
			notable = false,
			total = true,
		}
	end
	if IS_POE2 then
		for _, entry in ipairs(tree.timeless.jewels[kind.name].pool) do
			local node = tree.legion.nodesById[entry.id]
			out[#out + 1] = { id = node.id, name = node.dn, stats = strArray(node.sd), notable = true, total = false }
		end
		table.sort(out, function(a, b) return a.name < b.name end)
		return out
	end
	local abyss = timelessUtil.isAbyss(jewelType)
	for _, node in pairs(tree.legion.nodes) do
		if node.id:match("^" .. kind.name .. "_.+") and (abyss or not timelessUtil.TIMELESS_IGNORED[node.dn] and not node.ks) then
			out[#out + 1] = {
				id = node.id,
				name = timelessUtil.legionName(node),
				stats = strArray(node.sd),
				notable = (node["not"] or node.ks or node.id:match("_ascendancy_notable_")) and true or false,
				total = false,
				second = abyss and timelessUtil.abyssStat(node, 2) ~= nil or nil,
			}
		end
	end
	if kind.name ~= "vaal" then
		for _, addition in pairs(tree.legion.additions) do
			if addition.id:match("^" .. kind.name .. "_.+") and (abyss or not timelessUtil.TIMELESS_IGNORED[addition.dn]) then
				out[#out + 1] = {
					id = addition.id,
					name = timelessUtil.legionName(addition),
					stats = strArray(addition.sd),
					notable = abyss,
					total = false,
					second = abyss and timelessUtil.abyssStat(addition, 2) ~= nil or nil,
				}
			end
		end
	end
	table.sort(out, function(a, b)
		if a.total ~= b.total then return a.total end
		if a.notable ~= b.notable then return a.notable end
		return a.name < b.name
	end)
	return out
end

--- The passives one socket's radius covers, which is what a seed can rewrite.
function timelessUtil.timelessRadius(tree, socketId, jewelType)
	local out = array({})
	local socket = socketId and tree.nodes[socketId]
	if not socket or not socket.isJewelSocket then return out end
	local roots = {}
	for _, class in pairs(tree.classes) do roots[class.startNodeId] = true end
	for nodeId in pairs(timelessUtil.reach(tree, jewelType, socketId)) do
		local node = tree.nodes[nodeId]
		if node and not roots[nodeId] and not node.isJewelSocket then
			out[#out + 1] = {
				id = nodeId,
				name = node.dn,
				notable = node.isNotable and true or false,
				keystone = node.isKeystone and true or false,
				allocated = build.spec.allocNodes[nodeId] ~= nil,
				cost = timelessUtil.pathCost(nodeId),
			}
		end
	end
	table.sort(out, function(a, b)
		if a.keystone ~= b.keystone then return a.keystone end
		if a.notable ~= b.notable then return a.notable end
		return a.name < b.name
	end)
	return out
end

-- Until the app has downloaded the timeless jewel archives, a timeless jewel changes no passives instead of failing the build load.
if data.readLUT then
	local readLUT = data.readLUT
	timelessUtil.rawReadLUT = readLUT
	data.readLUT = function(seed, nodeId, jewelType)
		local ok, result = pcall(readLUT, seed, nodeId, jewelType)
		if ok then return result end
		ConPrintf("Timeless jewel data unavailable: %s", tostring(result))
		return { }
	end
end

-- The app calls this once the timeless jewel archives finish downloading; a lookup before then cached nothing.
M.reload_timeless_data = function()
	data.timelessJewelLUTs = { }
	timelessUtil.lastAbyssRange = nil
	if build and build.spec and build.calcsTab then
		build.spec:BuildAllDependsAndPaths()
		refresh()
	end
	return true
end

function timelessUtil.radiusSize(tree, jewelType, socketId)
	local socket = socketId and tree.nodes[socketId]
	if socket and timelessUtil.isAbyss(jewelType) then
		local far = 0
		for id in pairs(timelessUtil.abyssRange(jewelType, socketId)) do
			local node = tree.nodes[id]
			if node and not node.ascendancyName and build.spec.allocNodes[id] then
				far = math.max(far, (node.x - socket.x) ^ 2 + (node.y - socket.y) ^ 2)
			end
		end
		return math.max(math.sqrt(far), 1800 * (tree.scaleImage or 1))
	end
	local r = data.jewelRadius[timelessUtil.RADIUS_INDEX]
	return (r and r.outer or 1800) * (tree.scaleImage or 1)
end

M.timeless_info = function(p)
	ensureBuild()
	local tree = timelessUtil.timelessTree()
	local jewelType = timelessUtil.jewelId(p and (p.jewel or p.jewelType))
	local jewels = array({})
	for _, t in ipairs(timelessUtil.TIMELESS_TYPES) do
		local seedMin, seedMax, step = timelessUtil.seedRange(tree, t.id)
		local conquerors = array({})
		for i, label in ipairs(timelessUtil.TIMELESS_CONQUERORS[t.id]) do
			conquerors[i] = { id = i, label = label }
		end
		jewels[#jewels + 1] = {
			id = t.id,
			label = t.label,
			name = t.name,
			-- Elegant Hubris stores its seed divided by twenty; the number a
			-- player reads off the jewel, and the one trade wants, is the
			-- multiple, so the range is reported already multiplied.
			seedMin = seedMin,
			seedMax = seedMax,
			step = step,
			conquerors = conquerors,
			total = opt(timelessUtil.TIMELESS_TOTALS[t.id]),
		}
	end
	local devotion = array({})
	for i, label in ipairs(timelessUtil.TIMELESS_DEVOTION) do
		devotion[i] = { id = i, label = label }
	end
	return {
		available = true,
		jewelType = jewelType,
		jewels = jewels,
		sockets = timelessUtil.timelessSockets(tree),
		nodes = timelessUtil.timelessNodes(tree, jewelType),
		radius = timelessUtil.timelessRadius(tree, tonumber(p and p.socket), jewelType),
		radiusSize = timelessUtil.radiusSize(tree, jewelType, tonumber(p and p.socket)),
		ring = not timelessUtil.isAbyss(jewelType),
		devotion = devotion,
		extra = timelessUtil.extraOptions(tree, jewelType),
	}
end

timelessUtil.timeless = nil

function timelessUtil.newSearch(p)
	local tree = timelessUtil.timelessTree()
	local jewelType = tonumber(p.jewelType) or 1
	local kind = timelessUtil.timelessType(jewelType)
	local socketId = tonumber(p.socket)
	if not socketId then error("params.socket is required", 0) end
	local socket = tree.nodes[socketId]
	if not socket or not socket.isJewelSocket then error("node " .. socketId .. " is not a jewel socket", 0) end

	local legionNodes, legionAdditions = tree.legion.nodes, tree.legion.additions
	local totalId = timelessUtil.TIMELESS_TOTALS[jewelType] and ("total_" .. timelessUtil.TIMELESS_TOTALS[jewelType]:lower()) or nil

	-- The wanted nodes, keyed the way a LUT result resolves: a legion node id,
	-- or "totalStat" for the pooled attribute or devotion entry.
	local desired, minimums, order = {}, {}, 0
	for _, want in ipairs(p.desired or {}) do
		local id = tostring(want.id or "")
		if totalId and id == totalId then id = "totalStat" end
		local name = id
		if IS_POE2 then
			local node = tree.legion.nodesById[id]
			name = node and node.dn or id
		elseif id ~= "totalStat" then
			for _, node in pairs(legionNodes) do
				if node.id == id then name = timelessUtil.legionName(node) break end
			end
			if name == id then
				for _, addition in pairs(legionAdditions) do
					if addition.id == id then name = timelessUtil.legionName(addition) break end
				end
			end
		else
			name = "Total " .. timelessUtil.TIMELESS_TOTALS[jewelType]
		end
		if not desired[id] then
			order = order + 1
			desired[id] = {
				weight = tonumber(want.weight) or 1,
				weight2 = tonumber(want.weight2) or 0,
				name = name,
				order = order,
			}
			local min, count = tonumber(want.minWeight), tonumber(want.minCount)
			if (min and min > 0) or (count and count > 0) then
				minimums[#minimums + 1] = { id = id, weight = min or 0, count = count or 0 }
			end
		end
	end
	if not next(desired) then error("params.desired needs at least one node", 0) end

	local protect = {}
	for _, name in ipairs(p.protect or {}) do protect[tostring(name)] = true end

	local roots = {}
	for _, class in pairs(tree.classes) do roots[class.startNodeId] = true end

	local filter = p.socketFilter and true or false
	local reach = tonumber(p.socketFilterDistance) or 0
	local grantedPassives = build.calcsTab.mainEnv and build.calcsTab.mainEnv.grantedPassives or {}

	local abyss = timelessUtil.isAbyss(jewelType)
	local path = timelessUtil.abyssPath(jewelType, socketId)
	if jewelType == 11 and not path then error(kind.label .. " changes the allocated path to the class start: allocate the socket first", 0) end
	local targets, inReach, smalls, attributeSmalls = {}, {}, 0, 0
	for nodeId in pairs(timelessUtil.reach(tree, jewelType, socketId)) do
		local node = tree.nodes[nodeId]
		local wanted = node and not roots[nodeId] and not node.isJewelSocket and (abyss or not node.isKeystone)
		if wanted and filter then
			local alloc = grantedPassives[nodeId] ~= nil or build.spec.allocNodes[nodeId] ~= nil
			local dist = build.spec.nodes[nodeId] and build.spec.nodes[nodeId].pathDist or 1000
			wanted = alloc or (reach > 0 and dist <= reach)
		end
		if wanted then
			if node.isNotable or abyss or kind.name == "vaal" then
				targets[#targets + 1] = nodeId
				inReach[nodeId] = true
			elseif desired.totalStat then
				if timelessUtil.TIMELESS_ATTRIBUTES[node.dn] then
					attributeSmalls = attributeSmalls + 1
				else
					smalls = smalls + 1
				end
			end
		end
	end
	if abyss and not data.timelessJewelLUTs[jewelType] then error("the timeless jewel data has not been downloaded yet", 0) end
	if #targets == 0 then error("no passives this jewel can change match the filter", 0) end
	table.sort(targets)

	local loss
	if type(p.loss) == "table" then
		loss = {}
		for _, l in ipairs(p.loss) do loss[tonumber(l.id) or 0] = tonumber(l.weight) or 0 end
	end
	local overrides
	if IS_POE2 and type(p.extra) == "table" and p.extra[1] then
		local item = new("Item"):Item(timelessUtil.itemText(jewelType, 2, (timelessUtil.seedRange(tree, jewelType)), p.extra))
		overrides = item.jewelData and item.jewelData.conqueredNotableOverrides
	end

	local seedMin, seedMax, step = timelessUtil.seedRange(tree, jewelType)
	return {
		tree = tree,
		jewelType = jewelType,
		kind = kind,
		socket = socketId,
		targets = targets,
		inReach = inReach,
		abyss = abyss,
		path = path,
		desired = desired,
		minimums = minimums,
		protect = protect,
		smalls = smalls,
		attributeSmalls = attributeSmalls,
		step = step,
		seed = seedMin,
		seedMax = seedMax,
		total = (seedMax - seedMin) / step + 1,
		totalMinWeight = tonumber(p.totalMinWeight) or 0,
		loss = loss,
		overrides = overrides,
		checked = 0,
		found = 0,
		results = {},
		outcomes = {},
	}
end

M.timeless_search_start = function(p)
	ensureBuild()
	timelessUtil.timeless = timelessUtil.newSearch(p or {})
	return { done = false, progress = 0, checked = 0, found = 0, total = timelessUtil.timeless.total }
end

--- Score one seed. Returns the per-node weights and the seed total, or nil if
--- the seed is invalid for this search.
local function timelessCredit(hits, id, amount, targetName)
	if not hits then hits = {} end
	local hit = hits[id]
	if not hit then
		hit = { weight = 0, targets = {} }
		hits[id] = hit
	end
	hit.weight = hit.weight + amount
	hit.targets[#hit.targets + 1] = targetName
	return hits
end

function timelessUtil.accept(t, hits, weight)
	for _, min in ipairs(t.minimums) do
		local hit = hits and hits[min.id]
		if not hit or hit.weight < min.weight or #hit.targets < min.count then return nil end
	end
	if t.loss then return hits or {}, weight end
	if not hits or weight <= 0 or weight < t.totalMinWeight then return nil end
	return hits, weight
end

function timelessUtil.formulaScore(t, seed)
	local formula, timeless = timelessUtil.formula(), t.tree.timeless
	local jewel, socket = timeless.jewels[t.kind.name], timeless.sockets[t.socket]
	local hidden = formula.hiddenValue(jewel, socket, seed)
	local placed = {}
	if t.overrides then
		local first, second = timeless.overridesByName[t.overrides[1]], timeless.overridesByName[t.overrides[2]]
		local a, b = formula.placeOverrides(socket, hidden, first, second)
		if a then placed[a] = first.id end
		if b then placed[b] = second.id end
	end
	local hits, weight = nil, 0
	for _, targetId in ipairs(t.targets) do
		local id = placed[targetId] or formula.notable(jewel, hidden, targetId)
		local want = t.desired[id]
		if want then
			hits = timelessCredit(hits, id, want.weight, t.tree.nodes[targetId].dn)
			weight = weight + want.weight
		end
	end
	return timelessUtil.accept(t, hits, weight)
end

function timelessUtil.abyssScore(t, seed)
	local hits, weight = nil, 0
	for targetId, modification in pairs(timelessUtil.readAbyss(t.jewelType, t.socket, seed, t.path)) do
		if t.inReach[targetId] then
			local target = t.tree.nodes[targetId]
			for _, component in ipairs(modification) do
				local node, replaces = data.resolveAbyssJewelComponent(component, t.tree.legion)
				if node and replaces then
					if t.protect[target.dn] then return nil end
					if t.loss then weight = weight - (t.loss[targetId] or 0) end
				end
				local want = node and t.desired[node.id]
				if want then
					local _, first = timelessUtil.abyssStat(node, 1)
					local _, second = timelessUtil.abyssStat(node, 2)
					local amount = want.weight * (timelessUtil.abyssRoll(component, first) or 1)
						+ want.weight2 * (timelessUtil.abyssRoll(component, second) or 0)
					hits = timelessCredit(hits, node.id, amount, target.dn)
					weight = weight + amount
				end
			end
		end
	end
	return timelessUtil.accept(t, hits, weight)
end

function timelessUtil.timelessScore(t, seed, readFn)
	local legionNodes, legionAdditions = t.tree.legion.nodes, t.tree.legion.additions
	local desired, protect = t.desired, t.protect
	local hits, weight = nil, 0
	if IS_POE2 then return timelessUtil.formulaScore(t, seed) end
	if t.abyss then return timelessUtil.abyssScore(t, seed) end
	readFn = readFn or data.readLUT

	for _, targetId in ipairs(t.targets) do
		local lut = readFn(seed, targetId, t.jewelType)
		if next(lut) then
			local targetNode = t.tree.nodes[targetId]
			local node, id
			local protected = t.jewelType == 4 and protect[targetNode.dn]
			if protected then
				if lut[1] >= data.timelessJewelAdditions then return nil end
				if not desired.totalStat then
					desired.totalStat = { weight = 0.1, weight2 = 0, name = "Devotion", order = 99 }
				end
				id = "totalStat"
			end
			if lut[1] >= data.timelessJewelAdditions and not protected then
				node = legionNodes[lut[1] + 1 - data.timelessJewelAdditions]
				id = node and node.id or nil
			elseif not protected then
				node = legionAdditions[lut[1] + 1]
				id = node and node.id or nil
			end
			if t.loss and not protected and lut[1] >= data.timelessJewelAdditions then weight = weight - (t.loss[targetId] or 0) end
			if desired.totalStat and timelessUtil.TIMELESS_TOTAL_MEMBERS[id] then id = "totalStat" end

			if t.jewelType == 1 then
				local size = #lut
				if size == 2 or size == 3 then
					local want = desired[id]
					if want and node then
						local first = node.stats[node.sortedStats[1]]
						local amount = want.weight * (lut[first.index + 1] or 0)
						local second = node.stats[node.sortedStats[2]]
						if second then amount = amount + want.weight2 * (lut[second.index + 1] or 0) end
						hits = timelessCredit(hits, id, amount, targetNode.name)
						weight = weight + amount
					end
				elseif size == 6 or size == 8 then
					for i = 1, size / 2 do
						local addition = legionAdditions[lut[i] + 1]
						local addId = addition and addition.id or nil
						local want = addId and desired[addId]
						if want then
							local amount = want.weight * (lut[i + size / 2] or 0)
							hits = timelessCredit(hits, addId, amount, targetNode.name)
							weight = weight + amount
						end
					end
				end
			elseif id and desired[id] then
				local amount = desired[id].weight
				hits = timelessCredit(hits, id, amount, targetNode.name)
				weight = weight + amount
			end
		end
	end

	if desired.totalStat then
		if not hits then hits = {} end
		local hit = hits.totalStat
		if not hit then
			hit = { weight = 0, targets = {} }
			hits.totalStat = hit
		end
		local base = desired.totalStat.weight
		local extra
		if t.jewelType == 4 then
			extra = base * (5 * t.smalls + 10 * t.attributeSmalls) + hit.weight * 4
		else
			extra = base * (4 * t.smalls + 2 * t.attributeSmalls) + hit.weight * 19
		end
		hit.weight = hit.weight + extra
		weight = weight + extra
	end

	return timelessUtil.accept(t, hits, weight)
end

timelessUtil.KEEP_RESULTS = 500
timelessUtil.KEEP_SEEDS = 100

-- Only a measured search weighs everything a seed does, so only there do equal hits and weight mean equal seeds.
function timelessUtil.outcomeKey(hits, weight)
	local parts = {}
	for id, hit in pairs(hits) do parts[#parts + 1] = id .. "*" .. #hit.targets end
	table.sort(parts)
	parts[#parts + 1] = string.format("%.4f", weight)
	return table.concat(parts, "|")
end

function timelessUtil.sortResults(t)
	table.sort(t.results, function(a, b)
		if a.weight ~= b.weight then return a.weight > b.weight end
		return a.seed < b.seed
	end)
	for i = #t.results, timelessUtil.KEEP_RESULTS + 1, -1 do
		t.outcomes[t.results[i].key] = nil
		t.results[i] = nil
	end
end

function timelessUtil.scan(t, budget)
	local readFn = timelessUtil.rawReadLUT or data.readLUT
	if not IS_POE2 and not t.abyss and not t.lutChecked then
		t.lutChecked = true
		if t.targets[1] and not pcall(readFn, t.seed, t.targets[1], t.jewelType) then
			t.seed = t.seedMax + 1
			return
		end
	end
	local t0 = GetTime()
	local n = 0
	while t.seed <= t.seedMax do
		if budget and n > 0 and n % 256 == 0 and GetTime() - t0 >= budget then break end
		local hits, weight = timelessUtil.timelessScore(t, t.seed, readFn)
		if hits then
			t.found = t.found + 1
			local key = t.loss and timelessUtil.outcomeKey(hits, weight) or tostring(t.seed)
			local same = t.outcomes[key]
			if same then
				same.count = same.count + 1
				if #same.seeds < timelessUtil.KEEP_SEEDS then same.seeds[#same.seeds + 1] = t.seed end
			else
				same = { key = key, seed = t.seed, seeds = { t.seed }, count = 1, weight = weight, hits = hits }
				t.outcomes[key] = same
				t.results[#t.results + 1] = same
			end
			if #t.results >= timelessUtil.KEEP_RESULTS * 8 then timelessUtil.sortResults(t) end
		end
		t.seed = t.seed + t.step
		t.checked = t.checked + 1
		n = n + 1
	end
end

M.timeless_search_step = function(p)
	ensureBuild()
	if not timelessUtil.timeless then error("no search is running; call timeless_search_start first", 0) end
	local t = timelessUtil.timeless
	timelessUtil.scan(t, tonumber(p and p.budgetMs) or 150)
	return {
		done = t.seed > t.seedMax,
		progress = math.min(t.checked / t.total, 1),
		checked = t.checked,
		found = t.found,
		total = t.total,
	}
end

function timelessUtil.searchResult(t, limit, seedLimit)
	timelessUtil.sortResults(t)
	local wanted = array({})
	for id, want in pairs(t.desired) do
		wanted[#wanted + 1] = { id = id, name = want.name, order = want.order }
	end
	table.sort(wanted, function(a, b) return a.order < b.order end)
	local out = array({})
	for i = 1, math.min(#t.results, limit) do
		local r = t.results[i]
		local nodes = array({})
		for _, want in ipairs(wanted) do
			local hit = r.hits[want.id]
			if hit then
				nodes[#nodes + 1] = {
					id = want.id,
					name = want.name,
					weight = hit.weight,
					targets = strArray(hit.targets),
				}
			end
		end
		local seeds = array({})
		for j = 1, math.min(#r.seeds, seedLimit or #r.seeds) do seeds[j] = r.seeds[j] end
		out[#out + 1] = { seed = r.seed, seeds = seeds, count = r.count, weight = r.weight, nodes = nodes }
	end
	return {
		results = out,
		found = t.found,
		checked = t.checked,
		total = t.total,
		jewelType = t.jewelType,
		jewelName = t.kind.label,
		socket = t.socket,
		desired = wanted,
	}
end

M.timeless_search_result = function(p)
	ensureBuild()
	if not timelessUtil.timeless then error("no search has been run", 0) end
	return timelessUtil.searchResult(timelessUtil.timeless, math.max(math.min(tonumber(p and p.limit) or 100, 500), 1))
end

timelessUtil.POE2_TRADE_IDS = {
	[1] = { keystone = { "explicit.stat_3418580811|21", "explicit.stat_3418580811|22", "explicit.stat_3418580811|23" } },
	[2] = { keystone = { "explicit.stat_3418580811|24", "explicit.stat_3418580811|25", "explicit.stat_3418580811|26", "explicit.stat_3418580811|27", "explicit.stat_3418580811|28" } },
}

--- The pathofexile.com trade search for a set of seeds, built the way
--- TreeTab's "Open Trade URL" builds it.
M.timeless_trade_url = function(p)
	ensureBuild()
	timelessUtil.timelessTree()
	p = p or {}
	local jewelType = tonumber(p.jewelType) or (timelessUtil.timeless and timelessUtil.timeless.jewelType) or 1
	timelessUtil.timelessType(jewelType)
	local tradeIds = IS_POE2 and timelessUtil.POE2_TRADE_IDS[jewelType] or data.timelessJewelTradeIDs and data.timelessJewelTradeIDs[jewelType]
	if not tradeIds then error("no trade ids for that jewel type", 0) end
	local conqueror = tonumber(p.conqueror) or 1
	local keystones = {}
	if conqueror > 1 then
		keystones[1] = tradeIds.keystone[conqueror - 1]
	else
		for i, id in ipairs(tradeIds.keystone) do keystones[i] = id end
	end
	local filters = {}
	for _, seed in ipairs(p.seeds or {}) do
		local n = tonumber(seed)
		if n then
			for _, id in ipairs(keystones) do
				filters[#filters + 1] = { id = id, value = { min = n, max = n } }
			end
		end
	end
	if #filters == 0 then error("params.seeds needs at least one seed", 0) end
	local search = {
		status = { option = tostring(p.status or "securable") },
		stats = { { filters = filters, type = "count", value = { min = 1 } } },
	}
	if tradeIds.devotion then
		local devotion = {}
		for _, variant in ipairs(p.devotion or {}) do
			local idx = tonumber(variant)
			if idx and idx > 1 then
				local tradeIdx = timelessUtil.TIMELESS_DEVOTION_TRADE[idx] and timelessUtil.TIMELESS_DEVOTION_TRADE[idx] - 1 or nil
				if tradeIdx and tradeIds.devotion[tradeIdx] then
					devotion[#devotion + 1] = { id = tradeIds.devotion[tradeIdx] }
				end
			end
		end
		if #devotion > 0 then
			search.stats[#search.stats + 1] = { filters = devotion, type = "and" }
		end
	end
	local realm = tostring(p.realm or "pc"):lower()
	local league = tostring(p.league or "Standard")
	local url = (IS_POE2 and itemUtil.POE2_TRADE_SEARCH .. "poe2/" or "https://www.pathofexile.com/trade/search/" .. (realm == "pc" and "" or (realm .. "/")))
		.. league:gsub("[^a-zA-Z0-9]", function(c) return string.format("%%%02X", c:byte()) end)
		.. "/" .. itemUtil.tradeLinkState(search)
	return { url = url, seeds = #(p.seeds or {}), jewelType = jewelType }
end

-- PoB saves the search setup in the build as <TimelessData>; searchList rows read "id, weight, weight2, minimum".
M.timeless_setup = function()
	ensureBuild()
	timelessUtil.timelessTree()
	local td = build.timelessData
	local jewelType = td.jewelType and td.jewelType.id
	local supported = false
	for _, t in ipairs(timelessUtil.TIMELESS_TYPES) do
		if t.id == jewelType then supported = true end
	end
	local wanted = array({})
	for line in tostring(supported and td.searchList or ""):gmatch("[^\r\n]+") do
		local cols = {}
		for v in line:gmatch("[^,%s]+") do cols[#cols + 1] = v end
		if cols[1] then
			local weight2, min = tonumber(cols[3]), cols[4] == "required" and 0.001 or tonumber(cols[4])
			wanted[#wanted + 1] = {
				id = cols[1],
				weight = tonumber(cols[2]) or 1,
				weight2 = opt(weight2 and weight2 ~= 0 and weight2 or nil),
				minWeight = opt(min and min > 0 and min or nil),
			}
		end
	end
	return {
		jewelType = opt(supported and jewelType or nil),
		conqueror = opt(supported and td.conquerorType and td.conquerorType.id or nil),
		socket = opt(td.jewelSocket and td.jewelSocket.id),
		socketFilter = td.socketFilter and true or false,
		socketFilterDistance = tonumber(td.socketFilterDistance) or 0,
		socketAllocate = td.socketAllocate and true or false,
		wanted = wanted,
	}
end

M.timeless_setup_save = function(p)
	ensureBuild()
	timelessUtil.timelessTree()
	local td, changed = build.timelessData, false
	local function setId(key, value)
		value = tonumber(value)
		if value and (type(td[key]) ~= "table" or td[key].id ~= value) then
			td[key] = { id = value }
			changed = true
		end
	end
	local function set(key, value)
		if td[key] ~= value then
			td[key] = value
			changed = true
		end
	end
	local rows = {}
	for _, w in ipairs(p and p.wanted or {}) do
		rows[#rows + 1] = table.concat({ tostring(w.id), tostring(tonumber(w.weight) or 1), tostring(tonumber(w.weight2) or 0), tostring(tonumber(w.minWeight) or 0) }, ", ")
	end
	setId("jewelType", p.jewelType)
	setId("conquerorType", p.conqueror)
	setId("jewelSocket", p.socket)
	set("socketFilter", p.socketFilter and true or nil)
	set("socketFilterDistance", tonumber(p.socketFilterDistance) or 0)
	set("socketAllocate", p.socketAllocate and true or nil)
	set("searchList", table.concat(rows, "\n"))
	if changed then build.modFlag = true end
	return { changed = changed }
end

-- TimelessJewelListControl:OnSelClick: the title carries "[seed; weight; socket]" so the copies stay apart in the item list.
M.timeless_add_seed = function(p)
	ensureBuild()
	local tree = timelessUtil.timelessTree()
	local jewelType = tonumber(p and p.jewelType) or 0
	local label = timelessUtil.timelessType(jewelType).label
	local seed = tonumber(p.seed)
	if not seed then error("params.seed is required", 0) end
	local socketId = tonumber(p.socket)
	local keystone = "Unknown"
	for _, s in ipairs(socketId and timelessUtil.timelessSockets(tree) or {}) do
		if s.id == socketId then keystone = s.keystone end
	end
	local itemsTab = build.itemsTab
	local item = itemsTab.items[tonumber(p.itemId) or -1]
	if not item then
		local line = timelessUtil.seedLine(jewelType, tonumber(p.conqueror) or 1, seed)
		for _, existing in pairs(itemsTab.items) do
			for _, mod in ipairs(existing.explicitModLines or {}) do
				if mod.line == line then item = existing end
			end
		end
	end
	local added = not item
	if added then
		local weight = math.floor((tonumber(p.weight) or 0) * 100 + 0.5) / 100
		local text = timelessUtil.itemText(jewelType, tonumber(p.conqueror) or 1, seed, p.extra)
			:gsub("\n" .. label .. "\n", string.format("\n%s [%d; %s; %s]\n", label, seed, tostring(weight), keystone), 1)
		item = new("Item"):Item(text)
		itemsTab:AddItem(item, true)
	end
	local socket = socketId and itemsTab.sockets[socketId]
	local allocated = socketId ~= nil and build.spec.allocNodes[socketId] ~= nil
	local socketed = false
	if p.equip and socket and allocated and itemsTab:IsItemValidForSlot(item, socket.slotName) then
		itemUtil.fillSlot(socket, item.id)
		socketed = true
	end
	if added or socketed then
		itemsTab:PopulateSlots()
		itemsTab:AddUndoState()
		refresh()
	end
	return { itemId = item.id, name = item.name, added = added, socketed = socketed, allocated = allocated }
end

-- Mirrors replaceHelperFunc, which PassiveSpec keeps local to BuildAllDependsAndPaths.
function timelessUtil.rolled(line, key, mod, value)
	if not mod or not value then return line end
	if mod.fmt == "g" then
		if key:find("per_minute") then
			value = round(value / 60, 1)
		elseif key:find("permyriad") then
			value = value / 100
		elseif key:find("_ms") then
			value = value / 1000
		end
	end
	if mod.min ~= mod.max then
		return (line:gsub("%(" .. mod.min .. "%-" .. mod.max .. "%)", value))
	elseif mod.min ~= value then
		return (line:gsub(mod.min, value))
	end
	return line
end

function timelessUtil.timelessChanges(t, seed)
	local legionNodes, legionAdditions = t.tree.legion.nodes, t.tree.legion.additions
	local out = array({})
	if IS_POE2 then
		local conquest = timelessUtil.formula().conquest(t.tree.timeless, t.socket, t.kind.name, seed, t.overrides) or {}
		for _, targetId in ipairs(t.targets) do
			local node = t.tree.legion.nodesById[conquest[targetId]]
			if node then
				out[#out + 1] = { id = targetId, name = t.tree.nodes[targetId].dn, becomes = node.dn, replaced = true, stats = strArray(node.sd) }
			end
		end
		return out
	end
	if t.abyss then
		local modifications = timelessUtil.readAbyss(t.jewelType, t.socket, seed, t.path)
		for _, targetId in ipairs(t.targets) do
			local target = t.tree.nodes[targetId]
			local becomes, replaced, stats = target.dn, false, {}
			for _, component in ipairs(modifications[targetId] or {}) do
				local node, replaces = data.resolveAbyssJewelComponent(component, t.tree.legion)
				if node and replaces then becomes, replaced = node.dn:gsub("%s+$", ""), true end
				for _, line in ipairs(node and node.sd or {}) do
					for key, mod in pairs(node.stats) do line = timelessUtil.rolled(line, key, mod, timelessUtil.abyssRoll(component, mod)) end
					stats[#stats + 1] = line
				end
			end
			if stats[1] then
				out[#out + 1] = {
					id = targetId, name = target.dn, becomes = becomes, replaced = replaced, stats = strArray(stats),
					allocated = build.spec.allocNodes[targetId] ~= nil,
				}
			end
		end
		return out
	end
	for _, targetId in ipairs(t.targets) do
		local target = t.tree.nodes[targetId]
		local lut = target.isNotable and data.readLUT(seed, targetId, t.jewelType) or {}
		if next(lut) then
			local becomes, replaced, stats = target.dn, false, {}
			if t.jewelType == 1 and (#lut == 2 or #lut == 3) then
				local node = legionNodes[lut[1] + 1 - data.timelessJewelAdditions]
				if node then
					becomes, replaced = node.dn, true
					for i, line in ipairs(node.sd) do
						local key = node.sortedStats[i]
						stats[#stats + 1] = timelessUtil.rolled(line, key, key and node.stats[key], key and node.stats[key] and lut[node.stats[key].index + 1])
					end
				end
			elseif t.jewelType == 1 and (#lut == 6 or #lut == 8) then
				local half, bias, sums, order = #lut / 2, 0, {}, {}
				for i = 1, half do
					local v = lut[i]
					bias = bias + (v <= 21 and 1 or -1)
					if not sums[v] then
						sums[v] = 0
						order[#order + 1] = v
					end
					sums[v] = sums[v] + lut[i + half]
				end
				becomes, replaced = legionNodes[bias >= 0 and 77 or 78].dn, true
				for _, v in ipairs(order) do
					local addition = legionAdditions[v + 1]
					for _, line in ipairs(addition and addition.sd or {}) do
						for key, mod in pairs(addition.stats) do line = timelessUtil.rolled(line, key, mod, sums[v]) end
						stats[#stats + 1] = line
					end
				end
			elseif t.jewelType ~= 1 then
				for _, v in ipairs(lut) do
					if v >= data.timelessJewelAdditions then
						local node = legionNodes[v + 1 - data.timelessJewelAdditions]
						if node then
							becomes, replaced, stats = node.dn, true, {}
							for _, line in ipairs(node.sd) do stats[#stats + 1] = line end
						end
					else
						local addition = legionAdditions[v + 1]
						for _, line in ipairs(addition and addition.sd or {}) do stats[#stats + 1] = line end
					end
				end
			end
			out[#out + 1] = { id = targetId, name = target.dn, becomes = becomes, replaced = replaced, stats = strArray(stats) }
		end
	end
	return out
end

--- Runs fn with a timeless jewel (or nothing, without text) in a socket and every other Historic jewel out, then puts the build back.
function timelessUtil.trial(socketId, text, fn)
	local spec, tab = build.spec, build.itemsTab
	local item = text and new("Item"):Item(text) or {}
	item.id = 0
	for id in pairs(tab.items) do item.id = math.max(item.id, id) end
	item.id = item.id + 1
	local saved, alloc = {}, {}
	for id, slot in pairs(tab.sockets) do
		local held = tab.items[spec.jewels[id] or 0]
		if id == socketId or (held and held.limit and held.jewelData and held.jewelData.conqueredBy) then
			saved[id] = { sel = slot.selItemId, jewel = spec.jewels[id] }
		end
	end
	if not saved[socketId] then error("node " .. tostring(socketId) .. " is not a jewel socket", 0) end
	for id, node in pairs(spec.allocNodes) do alloc[id] = node end
	if text then tab.items[item.id] = item end
	for id in pairs(saved) do
		local to = text and id == socketId and item.id or 0
		spec.jewels[id], tab.sockets[id].selItemId = to, to
	end
	local function setSeed(seedText)
		local nextItem = new("Item"):Item(seedText)
		nextItem.id = item.id
		tab.items[item.id] = nextItem
		spec:BuildAllDependsAndPaths()
	end
	local ok, res = pcall(function()
		spec:BuildAllDependsAndPaths()
		return fn(setSeed)
	end)
	for id, s in pairs(saved) do spec.jewels[id], tab.sockets[id].selItemId = s.jewel, s.sel end
	tab.items[item.id] = nil
	for id, node in pairs(spec.allocNodes) do
		if not alloc[id] then
			node.alloc = false
			spec.allocNodes[id] = nil
		end
	end
	for id, node in pairs(alloc) do
		node.alloc = true
		spec.allocNodes[id] = node
	end
	spec:BuildAllDependsAndPaths()
	if not ok then error(res, 0) end
	return res
end

function timelessUtil.numbers(out, dpsStat)
	return { dps = gearUtil.optDpsValue(out, dpsStat), ehp = out.TotalEHP or 0, tribute = out.Tribute or 0 }
end

function timelessUtil.percent(now, base)
	if not base or base <= 0 then return 0 end
	return (now / base - 1) * 100
end

function timelessUtil.unmeasurable(socketId)
	if not build.spec.allocNodes[socketId] then return "socket" end
	local held = build.itemsTab.items[build.spec.jewels[socketId] or 0]
	if held and held.clusterJewel then return "cluster" end
end

function timelessUtil.request(p)
	local tree = timelessUtil.timelessTree()
	local jewelType, socketId = tonumber(p.jewelType) or 0, tonumber(p.socket)
	local kind = timelessUtil.timelessType(jewelType)
	if not socketId or not build.itemsTab.sockets[socketId] then error("params.socket is not a jewel socket", 0) end
	local blocked = timelessUtil.unmeasurable(socketId)
	if blocked == "socket" then error("allocate the socket before measuring a jewel in it", 0) end
	if blocked then error("take the cluster jewel out of the socket before measuring a timeless jewel in it", 0) end
	local conqueror = tonumber(p.conqueror) or 1
	return tree, jewelType, kind, socketId, function(seed) return timelessUtil.itemText(jewelType, conqueror, seed, p.extra) end
end

-- "Adds (6-7) to (13-16)" is one line with two rolls, so its value is shared over both.
function timelessUtil.abyssJobs(tree, kind)
	local jobs = {}
	local function add(node)
		if not node.id:match("^" .. kind.name .. "_") then return end
		local key1, first = timelessUtil.abyssStat(node, 1)
		local key2, second = timelessUtil.abyssStat(node, 2)
		if second and #node.sd == 2 then
			jobs[#jobs + 1] = { id = node.id, per = first.max, lines = { timelessUtil.rolled(node.sd[1], key1, first, first.max) } }
			jobs[#jobs + 1] = { id = node.id, second = true, per = second.max, lines = { timelessUtil.rolled(node.sd[2], key2, second, second.max) } }
			return
		end
		local lines = {}
		for i, line in ipairs(node.sd) do
			line = timelessUtil.rolled(line, key1, first, first.max)
			lines[i] = second and timelessUtil.rolled(line, key2, second, second.max) or line
		end
		local split = second and { first.max, second.max } or nil
		jobs[#jobs + 1] = { id = node.id, per = first.max + (second and second.max or 0), split = split, lines = lines }
	end
	for _, node in pairs(tree.legion.nodes) do add(node) end
	for _, addition in pairs(tree.legion.additions) do add(addition) end
	return jobs
end

M.timeless_measure_start = function(p)
	ensureBuild()
	p = p or {}
	local tree, jewelType, kind, socketId, text = timelessUtil.request(p)
	local jobs = {}
	local abyss = timelessUtil.isAbyss(jewelType)
	if abyss then jobs = timelessUtil.abyssJobs(tree, kind) end
	for _, node in ipairs(abyss and {} or timelessUtil.timelessNodes(tree, jewelType)) do
		if not node.total then jobs[#jobs + 1] = { id = node.id, lines = node.stats } end
	end
	local total = timelessUtil.TIMELESS_TOTALS[jewelType]
	if total then jobs[#jobs + 1] = { id = "total_" .. total:lower(), lines = { "+20 to " .. total }, per = 20 } end
	for _, e in ipairs(timelessUtil.extraOptions(tree, jewelType)) do
		for _, line in ipairs(p.extra or {}) do
			if e.notable and e.line == line then jobs[#jobs + 1] = { id = tree.timeless.overridesByName[e.name:lower()].id, lines = e.stats } end
		end
	end
	if kind.name == "vaal" then
		local rolled = {}
		for _, job in ipairs(jobs) do
			local legion
			for _, n in pairs(tree.legion.nodes) do if n.id == job.id then legion = n end end
			for _, n in pairs(tree.legion.additions) do if n.id == job.id then legion = n end end
			for i, line in ipairs(legion and legion.sd or {}) do
				local key = legion.sortedStats and legion.sortedStats[i]
				local stat = key and legion.stats[key]
				if not stat then stat, key = select(2, next(legion.stats)), next(legion.stats) end
				if i <= 2 and stat then
					rolled[#rolled + 1] = { id = job.id, second = i == 2, per = stat.max ~= 0 and stat.max or 1, lines = { timelessUtil.rolled(line, key, stat, stat.max) } }
				end
			end
		end
		jobs = rolled
	end
	local keepsOriginals = not IS_POE2 and (kind.name == "karui" or kind.name == "maraketh" or kind.name == "templar")
	local roots = {}
	for _, class in pairs(tree.classes) do roots[class.startNodeId] = true end
	local targets = {}
	for nodeId in pairs(timelessUtil.reach(tree, jewelType, socketId)) do
		local node = tree.nodes[nodeId]
		if node and (abyss or node.isNotable) and not roots[nodeId] and build.spec.allocNodes[nodeId] then
			if not abyss then targets[#targets + 1] = nodeId end
			if keepsOriginals or abyss then jobs[#jobs + 1] = { target = nodeId, original = node } end
		end
	end
	timelessUtil.measure = {
		jobs = jobs, at = 1, socket = socketId, targets = targets, dpsStat = p.dpsStat,
		text = not abyss and text((timelessUtil.seedRange(tree, jewelType))) or nil, marginal = abyss, known = {}, effects = array({}), loss = array({}),
	}
	return { done = #jobs == 0, checked = 0, total = #jobs, effects = timelessUtil.measure.effects, loss = timelessUtil.measure.loss }
end

M.timeless_measure_step = function(p)
	ensureBuild()
	local t = timelessUtil.measure
	if not t then error("call timeless_measure_start first", 0) end
	local budget = tonumber(p and p.budgetMs) or 250
	if t.at <= #t.jobs then
		timelessUtil.trial(t.socket, t.text, function()
			local spec = build.spec
			local calcFunc = build.calcsTab:GetMiscCalculator()
			local removed, model = {}, nil
			for _, id in ipairs(t.targets) do
				local node = spec.allocNodes[id]
				if node then
					removed[node] = true
					model = model or node
				end
			end
			if not model then
				for _, node in pairs(spec.allocNodes) do
					if node.type == "Notable" and not node.ascendancyName then model = node break end
				end
			end
			if not model then error("allocate a Notable before measuring", 0) end
			local function run(add, without)
				return timelessUtil.numbers(withoutFullDPS(calcFunc, { removeNodes = without or removed, addNodes = add }, t.dpsStat == "FullDPS"), t.dpsStat)
			end
			t.base = t.base or run(nil)
			local started, n = GetTime(), 0
			while t.at <= #t.jobs and (n == 0 or GetTime() - started < budget) do
				local job = t.jobs[t.at]
				local node = setmetatable(copyTable(model, true), getmetatable(model))
				local taken = t.marginal and job.target and spec.allocNodes[job.target]
				local same = taken and taken.type .. "\n" .. table.concat(taken.sd or {}, "\n")
				if taken then
					node = nil
				elseif job.original then
					node.sd = false
					spec:ReplaceNode(node, job.original)
				else
					spec:NodeAdditionOrReplacementFromString(node, table.concat(job.lines, "\n"), true)
				end
				if node then node.id = -1 end
				local now = same and t.known[same] or node and run({ [node] = true }) or run(nil, { [taken] = true })
				if same then t.known[same] = now end
				local per = taken and -1 or job.per or 1
				local row = { dps = timelessUtil.percent(now.dps, t.base.dps) / per, ehp = timelessUtil.percent(now.ehp, t.base.ehp) / per }
				if job.split then
					for i, part in ipairs(job.split) do
						t.effects[#t.effects + 1] = { id = job.id, second = i == 2, per = part, dps = row.dps, ehp = row.ehp }
					end
				elseif job.target then
					row.id = job.target
					t.loss[#t.loss + 1] = row
				else
					row.id, row.second, row.per = job.id, job.second or false, job.per or 1
					t.effects[#t.effects + 1] = row
				end
				t.at, n = t.at + 1, n + 1
			end
		end)
	end
	return { done = t.at > #t.jobs, checked = t.at - 1, total = #t.jobs, effects = t.effects, loss = t.loss }
end

M.timeless_measure_seeds = function(p)
	ensureBuild()
	p = p or {}
	local _, _, _, socketId, text = timelessUtil.request(p)
	local seeds = {}
	for _, s in ipairs(p.seeds or {}) do seeds[#seeds + 1] = tonumber(s) end
	if not seeds[1] then error("params.seeds needs at least one seed", 0) end
	local full = p.dpsStat == "FullDPS"
	local before = timelessUtil.numbers(withoutFullDPS(build.calcsTab:GetMiscCalculator(), {}, full), p.dpsStat)
	local rows = timelessUtil.trial(socketId, text(seeds[1]), function(setSeed)
		local out = array({})
		local calcFunc = build.calcsTab:GetMiscCalculator()
		for i, seed in ipairs(seeds) do
			if i > 1 then setSeed(text(seed)) end
			local now = timelessUtil.numbers(withoutFullDPS(calcFunc, {}, full), p.dpsStat)
			out[i] = {
				seed = seed, dps = timelessUtil.percent(now.dps, before.dps), ehp = timelessUtil.percent(now.ehp, before.ehp),
				tribute = now.tribute,
			}
		end
		return out
	end)
	return { before = before, results = rows }
end

M.timeless_seed = function(p)
	ensureBuild()
	p = p or {}
	local tree = timelessUtil.timelessTree()
	local jewelType, socketId, seed = tonumber(p.jewelType) or 0, tonumber(p.socket), tonumber(p.seed)
	local kind = timelessUtil.timelessType(jewelType)
	if not socketId or not build.itemsTab.sockets[socketId] then error("params.socket is not a jewel socket", 0) end
	local seedMin, seedMax, step = timelessUtil.seedRange(tree, jewelType)
	if not seed or seed < seedMin or seed > seedMax or seed % step ~= 0 then
		error("the seed of " .. kind.label .. " runs from " .. seedMin .. " to " .. seedMax .. (step > 1 and " in steps of " .. step or ""), 0)
	end
	local changed = {}
	local t = timelessUtil.newSearch({ jewelType = jewelType, socket = socketId, desired = { { id = "none" } }, extra = p.extra })
	for _, c in ipairs(timelessUtil.timelessChanges(t, seed)) do changed[c.id] = c end
	local names = {}
	for _, o in ipairs(IS_POE2 and tree.timeless.overrides or {}) do names[o.dn] = true end
	local label = timelessUtil.conquerorLabel(jewelType, tonumber(p.conqueror) or 1)
	local nodes = array({})
	for _, n in ipairs(timelessUtil.timelessRadius(tree, socketId, jewelType)) do
		local c = changed[n.id]
		if n.keystone and not t.abyss then
			local becomes = label and label:match("%((.+)%)$")
			local stats = {}
			for _, node in pairs(tree.legion.nodes) do
				if node.dn == becomes and node.id:match("^" .. kind.name .. "_keystone") then stats = node.sd end
			end
			c = becomes and { becomes = becomes, replaced = true, stats = strArray(stats) }
		end
		local small = not n.notable and not n.keystone
		if c and (not small or t.abyss and n.allocated) then
			nodes[#nodes + 1] = {
				id = n.id, name = n.name, keystone = n.keystone, small = small, allocated = n.allocated, cost = opt(n.cost),
				becomes = c.becomes, replaced = c.replaced, stats = c.stats, desecrated = names[c.becomes] or false,
			}
		end
	end
	return { seed = seed, jewelType = jewelType, socket = socketId, nodes = nodes }
end

--- One whole search on its own state, so it cannot disturb a search the Tree view is stepping through.
M.timeless_find = function(p)
	ensureBuild()
	p = p or {}
	local tree = timelessUtil.timelessTree()
	local jewelType = timelessUtil.jewelId(p.jewel)
	timelessUtil.timelessType(jewelType)
	local conqueror = timelessUtil.conquerorId(jewelType, p.conqueror)
	local candidates = timelessUtil.timelessNodes(tree, jewelType)
	local desired = {}
	for _, want in ipairs(p.wanted or {}) do
		desired[#desired + 1] = {
			id = timelessUtil.wantedId(candidates, want.node, jewelType),
			weight = want.weight,
			weight2 = want.weight2,
			minWeight = want.min,
		}
	end
	local t = timelessUtil.newSearch({
		jewelType = jewelType,
		socket = p.socket,
		desired = desired,
		protect = p.keep,
		socketFilter = p.takenOnly,
		socketFilterDistance = p.reach,
	})
	timelessUtil.scan(t)
	local out = timelessUtil.searchResult(t, math.max(math.min(tonumber(p.limit) or 10, 50), 1), 10)
	for _, r in ipairs(out.results) do
		local changes = timelessUtil.timelessChanges(t, r.seed)
		if t.abyss then
			r.changes = array({})
			for _, c in ipairs(changes) do if c.allocated then r.changes[#r.changes + 1] = c end end
		else
			r.changes = changes
		end
		r.itemText = timelessUtil.itemText(jewelType, conqueror, r.seed)
	end
	out.slot = "Jewel " .. t.socket
	local radius = array({})
	for _, n in ipairs(timelessUtil.timelessRadius(tree, t.socket, jewelType)) do
		if n.notable or n.keystone then radius[#radius + 1] = n end
	end
	out.radius = radius
	out.conqueror = timelessUtil.TIMELESS_CONQUERORS[jewelType][conqueror]
	if #out.results > 0 then
		local seeds = {}
		for _, r in ipairs(out.results) do
			for _, seed in ipairs(r.seeds) do
				if #seeds < 10 then seeds[#seeds + 1] = seed end
			end
		end
		local league = p.league or timelessUtil.currentLeague()
		local ok, trade = pcall(M.timeless_trade_url, { jewelType = jewelType, conqueror = conqueror, seeds = seeds, league = league })
		if ok then
			out.tradeUrl = trade.url
			out.tradeLeague = league
		end
	end
	return out
end

-- ---------------------------------------------------------------------------
-- Compare: a second build held beside the open one. PoB's own CompareEntry is
-- a build without the UI chrome, living in the same Lua state, so both sides'
-- numbers come from the same calculator and nothing has to be reimplemented.
--
-- A CompareEntry rebuild wipes the shared calc cache, so the open build pays
-- for its next recalculation after one is added or its loadout changes.
-- ---------------------------------------------------------------------------

cmpUtil.compares = {}
cmpUtil.compareActive = 0

function cmpUtil.compareEntry()
	local c = cmpUtil.compares[cmpUtil.compareActive]
	if not c then error("no comparison build is loaded; call compare_add first", 0) end
	return c.entry
end

cmpUtil.configLabels = nil
function cmpUtil.configLabel(var)
	if not cmpUtil.configLabels then
		cmpUtil.configLabels = {}
		for _, v in ipairs(require("Modules.ConfigOptions")) do
			if v.var then cmpUtil.configLabels[v.var] = (v.label or v.var):gsub(":%s*$", "") end
		end
	end
	return cmpUtil.configLabels[var] or var
end

--- Build:FormatStat's rule: `pc` and `mod` stats are fractions shown as percent, a `mod` as its change from 1.
function cmpUtil.fmtStat(value, entry, delta)
	if type(value) ~= "number" then return value == nil and null or tostring(value) end
	local v = value * ((entry.pc or entry.mod) and 100 or 1) - ((entry.mod and not delta) and 100 or 0)
	local ok, s = pcall(string.format, "%" .. (entry.fmt or "g"), v)
	s = formatNumSep(ok and s or tostring(v))
	return (delta and v > 0) and ("+" .. s) or s
end

function cmpUtil.skillFlags(skill)
	if not skill then return {} end
	return (IS_POE2 and skill.activeEffect and skill.activeEffect.statSet and skill.activeEffect.statSet.skillFlags) or skill.skillFlags or {}
end

--- nil where Build:AddDisplayStatList would leave the row out for that build's main skill.
function cmpUtil.statValue(output, entry, skill)
	if not output or entry.hideStat then return nil end
	if skill and (entry.flag or entry.notFlag) then
		local flags = cmpUtil.skillFlags(skill)
		local need = type(entry.flag) == "string" and { entry.flag } or entry.flag or {}
		local refuse = type(entry.notFlag) == "string" and { entry.notFlag } or entry.notFlag or {}
		for _, f in ipairs(need) do
			if not flags[f] then return nil end
		end
		for _, f in ipairs(refuse) do
			if flags[f] then return nil end
		end
	end
	local v = output[entry.stat]
	if entry.childStat then
		if type(v) ~= "table" then return nil end
		v = v[entry.childStat]
	end
	if type(v) ~= "number" then return nil end
	if entry.condFunc then
		local ok, show = pcall(entry.condFunc, v, output)
		if not (ok and show) then return nil end
	elseif v == 0 then
		return nil
	end
	return v
end

--- Both sides of PoB's sidebar stat list, as rows the UI can diff.
function cmpUtil.compareStatRows(mine, theirs, onlyDiff, mineSkill, theirSkill)
	local rows = array({})
	for _, entry in ipairs(build.displayStats or {}) do
		if entry.stat then
			local a, b = cmpUtil.statValue(mine, entry, mineSkill), cmpUtil.statValue(theirs, entry, theirSkill)
			if a ~= nil or b ~= nil then
				local same = a == b
				if not (onlyDiff and same) then
					local delta = (a ~= nil and b ~= nil) and (b - a) or nil
					local better = null
					if delta and delta ~= 0 then
						better = entry.lowerIsBetter and delta < 0 or (not entry.lowerIsBetter and delta > 0)
					end
					rows[#rows + 1] = {
						stat = entry.stat .. (entry.childStat and ("." .. entry.childStat) or ""),
						label = entry.label or entry.stat,
						mine = a == nil and null or a,
						theirs = b == nil and null or b,
						mineText = a == nil and null or cmpUtil.fmtStat(a, entry),
						theirsText = b == nil and null or cmpUtil.fmtStat(b, entry),
						delta = delta == nil and null or delta,
						deltaText = delta == nil and null or cmpUtil.fmtStat(delta, entry, true),
						percent = (delta and a and a ~= 0) and (delta / math.abs(a) * 100) or null,
						better = better,
						same = same,
					}
				end
			end
		end
	end
	return rows
end

function cmpUtil.compareMeta(c)
	local e = c.entry
	local spec = e.treeTab and e.treeTab.specList and e.treeTab.specList[e.treeTab.activeSpec]
	return {
		label = c.label,
		className = spec and spec.curClassName or null,
		ascendClassName = (spec and spec.curAscendClassName ~= "None") and spec.curAscendClassName or null,
		level = e.characterLevel,
	}
end

M.compare_list = function()
	ensureBuild()
	local entries = array({})
	for i, c in ipairs(cmpUtil.compares) do
		local m = cmpUtil.compareMeta(c)
		m.index = i
		m.active = i == cmpUtil.compareActive
		entries[#entries + 1] = m
	end
	return { entries = entries, active = cmpUtil.compareActive }
end

function cmpUtil.load(p)
	local xml = p.xml
	if not xml and p.code then xml = decodeCode(p.code) end
	if not xml and p.path then
		local f = io.open(p.path, "r")
		if not f then error("could not read " .. tostring(p.path), 0) end
		xml = f:read("*a")
		f:close()
	end
	if type(xml) ~= "string" or xml == "" then error("params.xml, params.code or params.path is required", 0) end
	local root = IS_POE2 and "PathOfBuilding2" or "PathOfBuilding"
	if not xml:find("<" .. root .. "[%s>]") then
		error("that build is not a " .. (IS_POE2 and "Path of Exile 2" or "Path of Exile 1") .. " build", 0)
	end
	local label = tostring(p.label or "Comparison")
	local ok, entry = pcall(function() return new("CompareEntry"):CompareEntry(xml, label) end)
	build.spec:SetWindowTitleWithBuildClass()
	if not ok or not entry or not entry.calcsTab then
		error("could not load that build for comparison" .. (ok and "" or (": " .. tostring(entry))), 0)
	end
	return { entry = entry, label = label, xml = xml }
end

M.compare_add = function(p)
	ensureBuild()
	cmpUtil.compares[#cmpUtil.compares + 1] = cmpUtil.load(p or {})
	cmpUtil.compareActive = #cmpUtil.compares
	return M.compare_list()
end

M.compare_select = function(p)
	ensureBuild()
	local i = tonumber(p and p.index) or 0
	if not cmpUtil.compares[i] then error("no comparison build at " .. tostring(i), 0) end
	cmpUtil.compareActive = i
	return M.compare_list()
end

M.compare_remove = function(p)
	ensureBuild()
	local i = tonumber(p and p.index) or cmpUtil.compareActive
	if not cmpUtil.compares[i] then error("no comparison build at " .. tostring(i), 0) end
	table.remove(cmpUtil.compares, i)
	cmpUtil.compareActive = math.min(cmpUtil.compareActive, #cmpUtil.compares)
	return M.compare_list()
end

M.compare_clear = function()
	ensureBuild()
	cmpUtil.compares = {}
	cmpUtil.compareActive = 0
	return M.compare_list()
end

M.compare_summary = function(p)
	ensureBuild()
	local entry = cmpUtil.compareEntry()
	return {
		rows = cmpUtil.compareStatRows(build.calcsTab.mainOutput, entry:GetOutput(), p and p.onlyDifferences and true or false,
			build.calcsTab.mainEnv and build.calcsTab.mainEnv.player.mainSkill, entry.calcsTab.mainEnv and entry.calcsTab.mainEnv.player.mainSkill),
		mine = { label = build.buildName or "This build", level = build.characterLevel },
		theirs = cmpUtil.compareMeta(cmpUtil.compares[cmpUtil.compareActive]),
	}
end

--- The loadout each side is showing: trees, item sets, skill sets and the
--- main socket group.
function cmpUtil.loadoutSide(b)
	local specs = array({})
	for i, spec in ipairs(b.treeTab.specList or {}) do
		specs[#specs + 1] = { index = i, title = spec.title or "Default", pointsUsed = (countAllocNodes(spec)), active = i == b.treeTab.activeSpec }
	end
	local itemSets = array({})
	for _, id in ipairs(b.itemsTab.itemSetOrderList or {}) do
		local set = b.itemsTab.itemSets[id]
		if set then itemSets[#itemSets + 1] = { id = id, title = set.title or "Default", active = id == b.itemsTab.activeItemSetId } end
	end
	local skillSets = array({})
	for _, id in ipairs(b.skillsTab.skillSetOrderList or {}) do
		local set = b.skillsTab.skillSets[id]
		if set then skillSets[#skillSets + 1] = { id = id, title = set.title or "Default", active = id == b.skillsTab.activeSkillSetId } end
	end
	local groups = array({})
	for i, group in ipairs(b.skillsTab.socketGroupList or {}) do
		groups[#groups + 1] = { index = i, label = group.displayLabel or group.label or ("Group " .. i), active = i == b.mainSocketGroup }
	end
	return { specs = specs, itemSets = itemSets, skillSets = skillSets, socketGroups = groups }
end

M.compare_loadouts = function()
	ensureBuild()
	return { mine = cmpUtil.loadoutSide(build), theirs = cmpUtil.loadoutSide(cmpUtil.compareEntry()) }
end

M.compare_set_loadout = function(p)
	ensureBuild()
	local entry = cmpUtil.compareEntry()
	p = p or {}
	if p.spec then
		entry:SetActiveSpec(tonumber(p.spec))
		build.spec:SetWindowTitleWithBuildClass()
	end
	if p.itemSet then entry:SetActiveItemSet(tonumber(p.itemSet)) end
	if p.skillSet then entry:SetActiveSkillSet(tonumber(p.skillSet)) end
	if p.socketGroup then
		entry:SetMainSocketGroup(tonumber(p.socketGroup))
		entry:SyncCalcsSkillSelection()
		entry:Rebuild()
	end
	return M.compare_loadouts()
end

--- One row per equipment slot, with what each side has in it.
M.compare_items = function(p)
	ensureBuild()
	local entry = cmpUtil.compareEntry()
	local onlyDiff = p and p.onlyDifferences and true or false
	local rows = array({})
	for _, slot in ipairs(build.itemsTab.orderedSlots) do
		local shown = true
		if type(slot.shown) == "function" then
			local ok, s = pcall(slot.shown)
			shown = ok and s and true or false
		end
		if shown and not slot.inactive then
			local mineItem = slot.selItemId and slot.selItemId ~= 0 and build.itemsTab.items[slot.selItemId] or nil
			local theirSlot = entry.itemsTab.slots[slot.slotName]
			local theirItem = theirSlot and theirSlot.selItemId and theirSlot.selItemId ~= 0
				and entry.itemsTab.items[theirSlot.selItemId] or nil
			local same = (mineItem and mineItem.name or "") == (theirItem and theirItem.name or "")
			if not (onlyDiff and same) then
				rows[#rows + 1] = {
					slot = slot.slotName,
					label = opt(slot.label),
					nodeId = opt(slot.nodeId),
					mine = mineItem and { name = mineItem.name, rarity = opt(mineItem.rarity) } or null,
					theirs = theirItem and { name = theirItem.name, rarity = opt(theirItem.rarity) } or null,
					same = same,
				}
			end
		end
	end
	return { rows = rows }
end

--- The raw item text of one slot on either side, for a tooltip or a copy.
M.compare_item_text = function(p)
	ensureBuild()
	local entry = cmpUtil.compareEntry()
	local slotName = tostring(p and p.slot or "")
	local side = (p and p.side) == "mine" and "mine" or "theirs"
	local b = side == "mine" and build or entry
	local slot = b.itemsTab.slots[slotName]
	if not slot then error("unknown slot " .. slotName, 0) end
	local item = slot.selItemId and slot.selItemId ~= 0 and b.itemsTab.items[slot.selItemId] or nil
	if not item then return { text = null, name = null } end
	return { text = item.raw or item:BuildRaw(), name = item.name }
end

--- Put the comparison build's item for one slot into the open build.
M.compare_copy_item = function(p)
	ensureBuild()
	local entry = cmpUtil.compareEntry()
	local slotName = tostring(p and p.slot or "")
	local theirSlot = entry.itemsTab.slots[slotName]
	if not theirSlot then error("unknown slot " .. slotName, 0) end
	local theirItem = theirSlot.selItemId and theirSlot.selItemId ~= 0 and entry.itemsTab.items[theirSlot.selItemId] or nil
	if not theirItem then error("the comparison build has nothing in " .. slotName, 0) end
	local raw = theirItem.raw or theirItem:BuildRaw()
	local item = new("Item"):Item(raw)
	if not item.base then error("could not read that item", 0) end
	build.itemsTab:AddItem(item, true)
	if not build.itemsTab:IsItemValidForSlot(item, slotName) then
		error(item.name .. " does not fit " .. slotName, 0)
	end
	itemUtil.fillSlot(build.itemsTab.slots[slotName], item.id)
	build.itemsTab:PopulateSlots()
	build.itemsTab:AddUndoState()
	refresh()
	gemUtil.dropUnusableSets(true)
	return { ok = true, slot = slotName, itemName = item.name }
end

-- The trade URL comes from CompareBuySimilar's own buildURL, read as an upvalue of its popup.
itemUtil.buySimilar, itemUtil.buySimilarUrl, itemUtil.buySimilarHelpers = nil, nil, nil
itemUtil.buySimilarListed = {
	{ label = "Instant Buyout", apiValue = "securable" },
	{ label = "Instant Buyout & In Person", apiValue = "available" },
	{ label = "In Person (Online)", apiValue = "online" },
	{ label = "Any", apiValue = "any" },
}

function itemUtil.buySimilarModule()
	if itemUtil.buySimilar then return itemUtil.buySimilar end
	if IS_POE2 then
		itemUtil.buySimilar = LoadModule("Classes/CompareBuySimilar")
		itemUtil.buySimilarHelpers = LoadModule("Classes/TradeHelpers")
	else
		itemUtil.buySimilar = require("Classes.CompareBuySimilar")
		itemUtil.buySimilarHelpers = require("Classes.TradeHelpers")
	end
	local i = 1
	while true do
		local name, value = debug.getupvalue(itemUtil.buySimilar.openPopup, i)
		if not name then break end
		if name == "buildURL" then itemUtil.buySimilarUrl = value end
		i = i + 1
	end
	if not itemUtil.buySimilarUrl then error("this Path of Building version has no Buy Similar search", 0) end
	i = 1
	while true do
		local name, value = debug.getupvalue(itemUtil.buySimilarUrl, i)
		if not name then break end
		if name == "LISTED_STATUS_OPTIONS" then itemUtil.buySimilarListed = value end
		i = i + 1
	end
	return itemUtil.buySimilar
end

-- An unequipped item borrows the trade category of the slot its type goes in.
itemUtil.BUY_SIMILAR_TYPE_SLOT = {
	["Body Armour"] = "Body Armour", Helmet = "Helmet", Gloves = "Gloves", Boots = "Boots",
	Amulet = "Amulet", Ring = "Ring 1", Belt = "Belt", Jewel = "Jewel", Flask = "Flask 1",
}

function itemUtil.buySimilarTarget(p)
	if type(p.raw) == "string" then
		local slotName = tostring(p.slot or "")
		if not build.itemsTab.slots[slotName] then error("unknown slot " .. slotName, 0) end
		local item = new("Item"):Item(p.raw)
		if not item.base then error("could not read that item", 0) end
		return item, slotName
	end
	if p.side == "mine" or p.side == "theirs" then
		local b = p.side == "mine" and build or cmpUtil.compareEntry()
		local slotName = tostring(p.slot or "")
		local slot = b.itemsTab.slots[slotName]
		if not slot then error("unknown slot " .. slotName, 0) end
		local item = slot.selItemId and slot.selItemId ~= 0 and b.itemsTab.items[slot.selItemId] or nil
		if not item then error("nothing is equipped in " .. slotName, 0) end
		return item, slotName
	end
	local item = build.itemsTab.items[tonumber(p.itemId) or -1]
	if not item then error("unknown item " .. tostring(p.itemId), 0) end
	for name, slot in pairs(build.itemsTab.slots) do
		if slot.selItemId == item.id then return item, name end
	end
	local itemType = item.type or (item.base and item.base.type) or ""
	return item, itemUtil.BUY_SIMILAR_TYPE_SLOT[itemType] or (itemType:find("Jewel") and "Jewel") or "Weapon 1"
end

function itemUtil.buySimilarRows(item)
	local isUnique = item.rarity == "UNIQUE" or item.rarity == "RELIC"
	local sources = {
		{ list = item.enchantModLines, type = "enchant" },
		{ list = item.implicitModLines, type = "implicit" },
		{ list = item.explicitModLines, type = "explicit" },
	}
	if not IS_POE2 then
		sources[#sources + 1] = { list = item.scourgeModLines, type = "scourge" }
	end
	local mods = itemUtil.buySimilarModule().addModEntries(item, sources)
	local defences = {}
	if not isUnique and item.armourData and item.base and item.base.armour then
		for _, def in ipairs({
			{ key = "Armour", label = "Armour", tradeKey = "ar" },
			{ key = "Evasion", label = "Evasion", tradeKey = "ev" },
			{ key = "EnergyShield", label = "Energy Shield", tradeKey = "es" },
			{ key = "Ward", label = IS_POE2 and "Runic Ward" or "Ward", tradeKey = "ward" },
		}) do
			local val = item.armourData[def.key]
			if val and val > 0 then
				defences[#defences + 1] = { label = def.label, value = val, tradeKey = def.tradeKey }
			end
		end
	end
	return isUnique, mods, defences
end

--- The rows PoB's Buy Similar popup offers for an item.
--- params: { itemId } for this build's item, { slot, side = "mine"|"theirs" } on the Compare tab, or { raw, slot } for an item not in the build
M.buy_similar_info = function(p)
	ensureBuild()
	local item, slotName = itemUtil.buySimilarTarget(p or {})
	local isUnique, mods, defences = itemUtil.buySimilarRows(item)
	local outMods = array({})
	for i, m in ipairs(mods) do
		local lines = array({})
		for j, l in ipairs(m.formattedLines) do lines[j] = l end
		outMods[i] = {
			lines = lines,
			type = m.type,
			searchable = #m.tradeIds > 0,
			value = opt(m.value),
			ranged = not (m.isOption or m.needsExactValue) and m.value ~= nil,
		}
	end
	local outDefences = array({})
	for i, d in ipairs(defences) do
		outDefences[i] = { label = d.label, value = math.floor(d.value) }
	end
	local listed, listedStatus = array({}), array({})
	for i, option in ipairs(itemUtil.buySimilarListed) do
		listed[i] = option.label
		listedStatus[i] = option.apiValue
	end
	local compareSlot = build.itemsTab.slots[slotName] and slotName
	if not compareSlot and slotName == "Jewel" then
		local socket = itemUtil.tradeSockets()[1]
		compareSlot = socket and socket.slot
	end
	return {
		name = item.name,
		compareSlot = opt(compareSlot),
		unique = isUnique,
		category = itemUtil.buySimilarHelpers.getTradeCategoryLabel(slotName, item),
		baseName = opt(item.baseName),
		realms = IS_POE2 and array({ "PoE2" }) or array({ "PC", "PS4", "Xbox" }),
		listed = listed,
		listedStatus = listedStatus,
		defences = outDefences,
		mods = outMods,
	}
end

--- The trade site URL for the choices made against buy_similar_info's rows.
--- params: the item as for buy_similar_info, plus realm, league, listed (1-based),
--- baseType, ilvlMin, ilvlMax, defences = [{checked,min,max}], mods = [{checked,min,max}]
M.buy_similar_url = function(p)
	ensureBuild()
	p = p or {}
	local item, slotName = itemUtil.buySimilarTarget(p)
	local isUnique, mods, defences = itemUtil.buySimilarRows(item)
	local function given(v)
		return v ~= nil and v ~= null and tostring(v) or ""
	end
	local function choice(v)
		return { GetSelValue = function() return v end }
	end
	local controls = {
		realmDrop = choice(given(p.realm) ~= "" and p.realm or (IS_POE2 and "PoE2" or "PC")),
		leagueDrop = choice(given(p.league) ~= "" and p.league or "Standard"),
		listedDrop = { selIndex = tonumber(p.listed) or 1 },
		baseTypeCheck = { state = p.baseType == true },
		ilvlMin = { buf = given(p.ilvlMin) },
		ilvlMax = { buf = given(p.ilvlMax) },
	}
	for i = 1, #defences do
		local d = type(p.defences) == "table" and p.defences[i] or {}
		controls["def" .. i .. "Check"] = { state = d.checked == true }
		controls["def" .. i .. "Min"] = { buf = given(d.min) }
		controls["def" .. i .. "Max"] = { buf = given(d.max) }
	end
	for i = 1, #mods do
		local m = type(p.mods) == "table" and p.mods[i] or {}
		controls["mod" .. i .. "Check"] = { state = m.checked == true }
		controls["mod" .. i .. "Min"] = { buf = given(m.min) }
		controls["mod" .. i .. "Max"] = { buf = given(m.max) }
	end
	return { url = itemUtil.tradeSiteUrl(itemUtil.buySimilarUrl(item, slotName, controls, mods, defences, isUnique)) }
end

--- Socket groups on both sides, matched by the order they appear in.
M.compare_skills = function(p)
	ensureBuild()
	local entry = cmpUtil.compareEntry()
	local onlyDiff = p and p.onlyDifferences and true or false
	local function groupRow(group)
		if not group then return null end
		local gems = array({})
		for _, gem in ipairs(group.gemList or {}) do
			gems[#gems + 1] = {
				name = gem.nameSpec or (gem.gemData and gem.gemData.name) or "?",
				level = gem.level,
				quality = gem.quality,
				enabled = gem.enabled ~= false,
			}
		end
		return { label = group.displayLabel or group.label or "", slot = opt(group.slot), enabled = group.enabled ~= false, gems = gems }
	end
	local function key(group)
		if not group then return "" end
		local parts = {}
		for _, gem in ipairs(group.gemList or {}) do
			parts[#parts + 1] = (gem.nameSpec or "?") .. "/" .. tostring(gem.level) .. "/" .. tostring(gem.quality)
		end
		return table.concat(parts, ",")
	end
	local mine, theirs = build.skillsTab.socketGroupList or {}, entry.skillsTab.socketGroupList or {}
	local rows = array({})
	for i = 1, math.max(#mine, #theirs) do
		local same = key(mine[i]) == key(theirs[i])
		if not (onlyDiff and same) then
			rows[#rows + 1] = { index = i, mine = groupRow(mine[i]), theirs = groupRow(theirs[i]), same = same }
		end
	end
	return { rows = rows }
end

--- Config options the two builds set differently.
M.compare_config = function(p)
	ensureBuild()
	local entry = cmpUtil.compareEntry()
	local onlyDiff = p and p.onlyDifferences
	if onlyDiff == nil then onlyDiff = true end
	local mine = build.configTab.configSets[build.configTab.activeConfigSetId].input
	local theirs = entry.configTab.input
	local keys, seen = {}, {}
	for k, v in pairs(mine) do if isScalar(v) and not seen[k] then seen[k] = true keys[#keys + 1] = k end end
	for k, v in pairs(theirs) do if isScalar(v) and not seen[k] then seen[k] = true keys[#keys + 1] = k end end
	table.sort(keys)
	local rows = array({})
	for _, k in ipairs(keys) do
		local a, b = mine[k], theirs[k]
		local same = a == b
		if k ~= "impaleSource" and not (onlyDiff and same) then
			rows[#rows + 1] = {
				var = k,
				label = cmpUtil.configLabel(k),
				mine = a == nil and null or a,
				theirs = b == nil and null or b,
				same = same,
			}
		end
	end
	return { rows = rows }
end

M.compare_copy_config = function()
	ensureBuild()
	local entry = cmpUtil.compareEntry()
	local configTab = build.configTab
	local mine = configTab.configSets[configTab.activeConfigSetId].input
	local theirs = entry.configTab.input
	local keys = {}
	for k, v in pairs(mine) do if isScalar(v) then keys[k] = true end end
	for k, v in pairs(theirs) do if isScalar(v) then keys[k] = true end end
	local changed = 0
	-- The Impale source names a skill group of the build it was set in.
	keys.impaleSource = nil
	for k in pairs(keys) do
		if mine[k] ~= theirs[k] then
			mine[k] = theirs[k]
			changed = changed + 1
			M._enemy.sync(k)
			if k == "pantheonMajorGod" or k == "pantheonMinorGod" then
				build[k] = theirs[k] or "None"
			end
		end
	end
	if changed > 0 then
		configTab:BuildModList()
		configTab.modFlag = true
		refresh()
	end
	return { changed = changed }
end

--- Run fn against the build in p.xml or p.code without adding it to the Compare tab, or against the tab's own when p has neither.
function cmpUtil.withBuild(p, fn)
	local picks = { spec = p.tree, itemSet = p.itemSet, skillSet = p.skillSet, socketGroup = p.mainGroup }
	if not p.xml and not p.code then
		if not cmpUtil.compares[cmpUtil.compareActive] then error("no build is open in the Compare tab; pass a source", 0) end
		if next(picks) then error("tree, item_set, skill_set and main_group need a source; the Compare tab's build keeps the sets picked there", 0) end
		return fn()
	end
	local kept, keptActive = cmpUtil.compares, cmpUtil.compareActive
	cmpUtil.compares, cmpUtil.compareActive = { cmpUtil.load(p) }, 1
	local ok, result = pcall(function()
		local side = cmpUtil.loadoutSide(cmpUtil.compareEntry())
		for _, pick in ipairs({
			{ key = "spec", list = side.specs, id = "index", what = "tree" },
			{ key = "itemSet", list = side.itemSets, id = "id", what = "item set" },
			{ key = "skillSet", list = side.skillSets, id = "id", what = "skill set" },
		}) do
			local want, found = tonumber(picks[pick.key]), picks[pick.key] == nil
			for _, e in ipairs(pick.list) do found = found or e[pick.id] == want end
			if not found then error("that build has no " .. pick.what .. " " .. tostring(picks[pick.key]), 0) end
		end
		local group = picks.socketGroup
		picks.socketGroup = nil
		if next(picks) then M.compare_set_loadout(picks) end
		if group then
			if not cmpUtil.compareEntry().skillsTab.socketGroupList[tonumber(group)] then error("that build has no socket group " .. tostring(group), 0) end
			M.compare_set_loadout({ socketGroup = group })
		end
		return fn()
	end)
	cmpUtil.compares, cmpUtil.compareActive = kept, keptActive
	if not ok then error(result, 0) end
	return result
end

function cmpUtil.itemKey(item)
	if not item then return "" end
	local lines = {}
	for _, list in ipairs({ "enchantModLines", "runeModLines", "implicitModLines", "explicitModLines" }) do
		for _, modLine in ipairs(item[list] or {}) do
			if not item.CheckModLineVariant or item:CheckModLineVariant(modLine) then lines[#lines + 1] = itemLib.formatModLine(modLine) or modLine.line end
		end
	end
	table.sort(lines)
	return item.name .. "\n" .. tostring(item.quality or 0) .. "\n" .. tostring(item.variant) .. "\n" .. table.concat(lines, "\n")
end

function cmpUtil.reportItems()
	local entry = cmpUtil.compareEntry()
	local function worn(b)
		local bySlot, order = {}, {}
		for _, slot in ipairs(b.itemsTab.orderedSlots) do
			local shown = true
			if type(slot.shown) == "function" then
				local ok, s = pcall(slot.shown)
				shown = ok and s and true or false
			end
			local item = shown and not slot.inactive and slot.selItemId and slot.selItemId ~= 0 and b.itemsTab.items[slot.selItemId] or nil
			if item then
				bySlot[slot.slotName] = item
				order[#order + 1] = slot.slotName
			end
		end
		return bySlot, order
	end
	local mine, order = worn(build)
	local theirs, theirOrder = worn(entry)
	for _, name in ipairs(theirOrder) do
		if not mine[name] then order[#order + 1] = name end
	end
	local rows = array({})
	for _, name in ipairs(order) do
		local a, b = mine[name], theirs[name]
		if cmpUtil.itemKey(a) ~= cmpUtil.itemKey(b) then
			rows[#rows + 1] = {
				slot = name,
				mine = a and a.name or null,
				theirs = b and b.name or null,
				theirsText = b and ((b.raw or b:BuildRaw()):gsub("Unique ID: [^\n]*\n", "")) or null,
			}
		end
	end
	return rows
end

function cmpUtil.reportSkills()
	local function groups(b)
		local out, count = {}, {}
		for i, group in ipairs(b.skillsTab.socketGroupList or {}) do
			local gems = array({})
			for _, gem in ipairs(group.gemList or {}) do
				gems[#gems + 1] = string.format("%s (level %s, quality %s)%s", gem.nameSpec or (gem.gemData and gem.gemData.name) or "?",
					tostring(gem.level), tostring(gem.quality), gem.enabled == false and " [off]" or "")
			end
			local key = table.concat(gems, "\n") .. tostring(group.enabled ~= false)
			count[key] = (count[key] or 0) + 1
			out[i] = { key = key, row = { index = i, label = StripEscapes(group.displayLabel or group.label or ""), slot = opt(group.slot), enabled = group.enabled ~= false, gems = gems } }
		end
		return out, count
	end
	local mine, mineCount = groups(build)
	local theirs, theirCount = groups(cmpUtil.compareEntry())
	local function without(list, other)
		local rows = array({})
		for _, g in ipairs(list) do
			if (other[g.key] or 0) > 0 then
				other[g.key] = other[g.key] - 1
			else
				rows[#rows + 1] = g.row
			end
		end
		return rows
	end
	return { onlyMine = without(mine, theirCount), onlyTheirs = without(theirs, mineCount) }
end

function cmpUtil.reportTree()
	local entry = cmpUtil.compareEntry()
	local theirSpec = entry.treeTab.specList[entry.treeTab.activeSpec]
	if not theirSpec then error("the comparison build has no tree", 0) end
	local function allocated(spec)
		local nodes, count = {}, 0
		for id, node in pairs(spec.nodes) do
			if node.alloc then
				count = count + 1
				local effect = spec.masterySelections and spec.masterySelections[id]
				nodes[id .. ":" .. (node.dn or "") .. ":" .. tostring(effect)] = node
			end
		end
		return nodes, count
	end
	local mine, mineCount = allocated(build.spec)
	local theirs, theirCount = allocated(theirSpec)
	local function without(nodes, other)
		local rows, small = array({}), 0
		for key, node in pairs(nodes) do
			if not other[key] then
				if node.type == "Keystone" or node.type == "Notable" or node.type == "Mastery" then
					rows[#rows + 1] = {
						id = node.id,
						name = node.dn,
						type = node.type,
						ascendancy = node.ascendancyName,
						stats = node.type == "Mastery" and strArray(node.sd) or nil,
					}
				else
					small = small + 1
				end
			end
		end
		table.sort(rows, function(a, b)
			if a.name ~= b.name then return a.name < b.name end
			return a.id < b.id
		end)
		return { nodes = rows, otherNodes = small }
	end
	return {
		mine = { title = build.spec.title or "Default", allocated = mineCount },
		theirs = { title = theirSpec.title or "Default", allocated = theirCount },
		onlyMine = without(mine, theirs),
		onlyTheirs = without(theirs, mine),
	}
end

function cmpUtil.reportStats()
	local rows = array({})
	for _, r in ipairs(M.compare_summary({ onlyDifferences = true }).rows) do
		local row = { stat = r.stat, label = StripEscapes(r.label), mine = r.mineText, theirs = r.theirsText }
		if r.delta ~= null then row.delta = r.deltaText end
		if r.percent ~= null then row.percent = round(r.percent, 1) end
		if r.better ~= null then row.better = r.better end
		rows[#rows + 1] = row
	end
	return rows
end

function cmpUtil.reportConfig()
	local rows = array({})
	for _, r in ipairs(M.compare_config({ onlyDifferences = true }).rows) do
		rows[#rows + 1] = { var = r.var, label = StripEscapes(r.label), mine = r.mine, theirs = r.theirs }
	end
	return rows
end

--- Everything the Compare tab shows, differences only, in one reply.
--- params: { xml | code, label, tree, itemSet, skillSet, mainGroup, sections = { "stats", ... } }
M.compare_report = function(p)
	ensureBuild()
	p = p or {}
	local parts = {
		stats = cmpUtil.reportStats,
		tree = cmpUtil.reportTree,
		items = cmpUtil.reportItems,
		skills = cmpUtil.reportSkills,
		config = cmpUtil.reportConfig,
	}
	local sections = type(p.sections) == "table" and #p.sections > 0 and p.sections or { "stats", "tree", "items", "skills", "config" }
	for _, name in ipairs(sections) do
		if not parts[name] then error("no section " .. tostring(name) .. "; use stats, tree, items, skills or config", 0) end
	end
	return cmpUtil.withBuild(p, function()
		local entry = cmpUtil.compareEntry()
		local function side(b, label)
			local meta = cmpUtil.compareMeta({ entry = b, label = label })
			local skill = b.calcsTab.mainEnv and b.calcsTab.mainEnv.player.mainSkill
			meta.mainSkill = skill and skill.activeEffect and skill.activeEffect.grantedEffect.name or null
			return meta
		end
		local out = {
			mine = side(build, build.buildName or "This build"),
			theirs = side(entry, cmpUtil.compares[cmpUtil.compareActive].label),
		}
		local sets = cmpUtil.loadoutSide(entry)
		for from, to in pairs({ specs = "trees", itemSets = "itemSets", skillSets = "skillSets", socketGroups = "socketGroups" }) do
			if #sets[from] > 1 then out.theirs[to] = sets[from] end
		end
		for _, name in ipairs(sections) do out[name] = parts[name]() end
		return out
	end)
end

--- Copy another build's active config set into this build's, and list what changed.
--- params: { xml | code, label }
M.copy_config = function(p)
	ensureBuild()
	return cmpUtil.withBuild(p or {}, function()
		local changes = array({})
		for _, r in ipairs(cmpUtil.reportConfig()) do
			changes[#changes + 1] = { var = r.var, label = r.label, from = r.mine, to = r.theirs }
		end
		M.compare_copy_config()
		return { changes = changes }
	end)
end

--- What the two trees allocate, and the keystones each side has that the
--- other does not.
M.compare_tree = function()
	ensureBuild()
	local entry = cmpUtil.compareEntry()
	local mySpec = build.spec
	local theirSpec = entry.treeTab.specList[entry.treeTab.activeSpec]
	if not theirSpec then error("the comparison build has no tree", 0) end
	local function allocated(spec)
		local ids, keystones, count = {}, {}, 0
		for id, node in pairs(spec.nodes) do
			if node.alloc then
				count = count + 1
				ids[id] = true
				if node.type == "Keystone" and node.dn then keystones[node.dn] = true end
			end
		end
		return ids, keystones, count
	end
	local myIds, myKeys, myCount = allocated(mySpec)
	local theirIds, theirKeys, theirCount = allocated(theirSpec)
	local gained, lost = array({}), array({})
	for id in pairs(theirIds) do if not myIds[id] then gained[#gained + 1] = id end end
	for id in pairs(myIds) do if not theirIds[id] then lost[#lost + 1] = id end end
	table.sort(gained)
	table.sort(lost)
	local keyGained, keyLost = strArray({}), strArray({})
	for k in pairs(theirKeys) do if not myKeys[k] then keyGained[#keyGained + 1] = k end end
	for k in pairs(myKeys) do if not theirKeys[k] then keyLost[#keyLost + 1] = k end end
	table.sort(keyGained)
	table.sort(keyLost)
	return {
		mine = { nodes = myCount, title = mySpec.title or "Default", className = mySpec.curClassName },
		theirs = { nodes = theirCount, title = theirSpec.title or "Default", className = theirSpec.curClassName },
		gained = gained,
		lost = lost,
		keystonesGained = keyGained,
		keystonesLost = keyLost,
	}
end

--- Copy the comparison build's tree into the open build as a new spec, which
--- the tree tab's compare overlay can then draw against.
M.compare_copy_tree = function()
	ensureBuild()
	local entry = cmpUtil.compareEntry()
	local theirSpec = entry.treeTab.specList[entry.treeTab.activeSpec]
	if not theirSpec then error("the comparison build has no tree", 0) end
	local url = theirSpec:EncodeURL("https://www.pathofexile.com/passive-skill-tree/")
	local spec = new("PassiveSpec"):PassiveSpec(build, theirSpec.treeVersion or build.spec.treeVersion)
	local err = spec:DecodeURL(url)
	if err then error("could not copy that tree: " .. tostring(err), 0) end
	spec.title = (cmpUtil.compares[cmpUtil.compareActive].label or "Comparison") .. " tree"
	spec:BuildAllDependsAndPaths()
	table.insert(build.treeTab.specList, spec)
	build.treeTab:SetActiveSpec(#build.treeTab.specList)
	build.modFlag = true
	refresh()
	return { ok = true, index = #build.treeTab.specList, title = spec.title }
end

M.get_party = function()
	ensureBuild()
	local pt = build.partyTab
	local out = {}
	for key, def in pairs(partyKinds) do
		out[key] = {
			text = pt.controls[def.ctl].buf or "",
			summary = def.simple and (pt.controls[def.simple].label or "") or "",
		}
	end
	out.enableExportBuffs = pt.enableExportBuffs and true or false
	out.given = partyUtil.given()

	local modInfo = partyUtil.modInfo
	local function buffList(kind, groups)
		local list = array({})
		for group, entries in pairs(groups or {}) do
			if type(entries) == "table" then
				for name, buff in pairs(entries) do
					if name == "Vaal" then
						for vaalName, vaalBuff in pairs(buff) do partyUtil.addBuff(list, kind, group, vaalName, vaalBuff, tonumber(vaalBuff.effectMult)) end
					elseif type(buff) == "table" and buff.modList then
						partyUtil.addBuff(list, kind, group, name, buff, tonumber(buff.effectMult))
					end
				end
			end
		end
		table.sort(list, function(a, b) return a.name < b.name end)
		return list
	end

	local enemyMods = array({})
	for line in (pt.controls.enemyMods.buf or ""):gmatch("[^\n]+") do
		local mod = line:find("|") and modLib.parseFormattedSourceMod(line)
		if mod then enemyMods[#enemyMods + 1] = modInfo(mod) end
	end
	local conditions, seen = array({}), {}
	for line in (pt.controls.enemyCond.buf or ""):gmatch("[^\n]+") do
		local name = line:gsub("^Condition:", "")
		if not seen[name] then
			seen[name] = true
			conditions[#conditions + 1] = name
		end
	end
	local stats = array({})
	for key, value in pairs(pt.actor.output or {}) do
		if type(value) == "number" then
			stats[#stats + 1] = { name = key, value = value }
		elseif type(value) == "table" then
			for sub, v in pairs(value) do
				if type(v) == "number" then stats[#stats + 1] = { name = key .. "." .. sub, value = v } end
			end
		end
	end
	table.sort(stats, function(a, b) return a.name < b.name end)
	local flags = array({})
	for line in (pt.controls.editPartyMemberStats.buf or ""):gmatch("[^\n]+") do
		if not line:find("=") then flags[#flags + 1] = line end
	end

	local actor = pt.actor
	out.details = {
		auras = buffList("aura", actor.Aura),
		curses = buffList("curse", actor.Curse),
		curseLimit = actor.Curse and tonumber(actor.Curse.limit) or null,
		warcries = buffList("warcry", actor.Warcry),
		links = buffList("link", actor.Link),
		memberStats = stats,
		memberFlags = flags,
		enemyConditions = conditions,
		enemyMods = enemyMods,
	}
	return out
end

M.set_party_text = function(p)
	ensureBuild()
	local def = partyKinds[p and p.kind or ""]
	if not def then error("unknown party kind " .. tostring(p and p.kind), 0) end
	build.partyTab.controls[def.ctl]:SetText(p.text or "")
	partyRebuild(build.partyTab)
	refresh()
	return M.get_party()
end

-- Import a support build's exported buffs (its share code) into the party tab.
-- Mirrors finishImport with destination "All".
M.party_import = function(p)
	ensureBuild()
	local xmlText = p and p.xml
	if not xmlText then
		local code = p and p.code
		if not code then error("params.code or params.xml is required", 0) end
		xmlText = Inflate(common.base64.decode(code:gsub("-", "+"):gsub("_", "/")))
		if not xmlText then error("could not decode the build code", 0) end
	end
	local dbXML, errMsg = common.xml.ParseXML(xmlText)
	if not dbXML then error("could not parse build XML: " .. tostring(errMsg), 0) end
	local rootElem = IS_POE2 and "PathOfBuilding2" or "PathOfBuilding"
	if dbXML[1].elem ~= rootElem then error("'" .. rootElem .. "' root element missing", 0) end
	local pt = build.partyTab
	local append = p and p.append and true or false
	local only = p and p.only
	if only == "" or only == "all" then only = nil end
	if not append then
		for _, def in pairs(partyKinds) do
			pt.controls[def.ctl]:SetText("")
		end
	end
	local names = {
		["PartyMemberStats"] = "editPartyMemberStats",
		["Aura"] = "editAuras",
		["Curse"] = "editCurses",
		["Warcry Skills"] = "editWarcries",
		["Link Skills"] = "editLinks",
		["EnemyConditions"] = "enemyCond",
		["EnemyMods"] = "enemyMods",
	}
	local found = false
	for _, tabNode in ipairs(dbXML[1]) do
		if type(tabNode) == "table" and tabNode.elem == "Party" then
			for _, node in ipairs(tabNode) do
				if node.elem == "ExportedBuffs" and node.attrib.name and names[node.attrib.name] and (not only or names[node.attrib.name] == only) then
					found = true
					local ctl = pt.controls[names[node.attrib.name]]
					local text = node[1] or ""
					if append and #ctl.buf > 0 then
						-- PoB reads a second curse limit header as a curse name, so keep one with the higher limit.
						local header = "^%-%-%- Curse Limit %-%-%-\n(%d*)\n?"
						local theirs, mine = text:match(header), ctl.buf:match(header)
						if theirs and mine then
							text = text:gsub(header, "", 1)
							local merged = ctl.buf:gsub(header, "--- Curse Limit ---\n" .. math.max(tonumber(theirs) or 0, tonumber(mine) or 0) .. "\n", 1)
							text = merged .. "\n" .. text
						else
							text = ctl.buf .. "\n" .. text
						end
					end
					ctl:SetText(text)
				end
			end
			break
		end
	end
	if not found then
		error("that build has no exported support buffs (export it with \"Export support\" enabled)", 0)
	end
	partyRebuild(pt)
	refresh()
	return M.get_party()
end

M.party_clear = function()
	ensureBuild()
	local pt = build.partyTab
	for _, def in pairs(partyKinds) do
		pt.controls[def.ctl]:SetText("")
	end
	for _, def in pairs(partyKinds) do
		if def.simple then pt.controls[def.simple].label = "" end
	end
	partyWipeActor(pt)
	build.buildFlag = true
	refresh()
	return M.get_party()
end

-- Turns the party's effects off without losing the pasted data; party_rebuild
-- puts them back. PoB calls this "Disable Party Effects".
M.party_disable = function()
	ensureBuild()
	partyWipeActor(build.partyTab)
	build.buildFlag = true
	refresh()
	return M.get_party()
end

M.party_rebuild = function()
	ensureBuild()
	partyRebuild(build.partyTab)
	refresh()
	return M.get_party()
end

M.party_set_export = function(p)
	ensureBuild()
	build.partyTab.enableExportBuffs = p and p.enabled and true or false
	build.buildFlag = true
	refresh()
	return M.get_party()
end

-- ---------------------------------------------------------------------------
-- App options that live on PoB's `main` (never saved via SaveSettings; the
-- frontend persists them and re-applies on boot).
-- ---------------------------------------------------------------------------

local appOptionKeys = {
	showThousandsSeparators = "boolean",
	thousandsSeparator = "string",
	decimalSeparator = "string",
	defaultGemQuality = "number",
	defaultCharLevel = "number",
	defaultItemAffixQuality = "number",
	campaignRewards = "string",
}

M.get_app_options = function()
	local out = {}
	for key in pairs(appOptionKeys) do
		local v = main[key]
		out[key] = v == nil and null or v
	end
	return { options = out }
end

M.set_app_options = function(p)
	if not p then error("params are required", 0) end
	for key, wanted in pairs(appOptionKeys) do
		local v = p[key]
		if v ~= nil and v ~= null then
			if type(v) ~= wanted then error(key .. " must be a " .. wanted, 0) end
			main[key] = v
		end
	end
	if build then refresh() end
	return M.get_app_options()
end

-- ---------------------------------------------------------------------------
-- Custom modifiers (per config set)
-- ---------------------------------------------------------------------------

local function customModsList()
	local configTab = build.configTab
	local set = configTab.configSets[configTab.activeConfigSetId]
	if not set.customModsList then set.customModsList = {} end
	if #set.customModsList == 0 then
		table.insert(set.customModsList, { title = "Default", enabled = true, text = (set.input and set.input.customMods) or "" })
	end
	return set.customModsList
end

local function customModsChanged()
	local configTab = build.configTab
	pcall(function() configTab:UpdateCustomModsControls() end)
	configTab:AddUndoState()
	configTab:BuildModList()
	refresh()
end

M.get_custom_mods = function()
	ensureBuild()
	local blocks = array({})
	for i, block in ipairs(customModsList()) do
		local lines = array({})
		for line in ((block.text or "") .. "\n"):gmatch("(.-)\n") do
			local trimmed = line:match("^%s*(.-)%s*$")
			local status = "empty"
			if #trimmed > 0 then
				local modList, extra = modLib.parseMod(trimmed)
				status = modList and (extra and "partial" or "ok") or "none"
			end
			lines[#lines + 1] = { text = line, status = status }
		end
		-- drop the trailing empty line the split produces
		if #lines > 0 and lines[#lines].text == "" then lines[#lines] = nil end
		blocks[#blocks + 1] = {
			index = i,
			title = opt(block.title),
			enabled = block.enabled and true or false,
			text = block.text or "",
			lines = lines,
		}
	end
	return { blocks = blocks }
end

M.set_custom_mod_block = function(p)
	ensureBuild()
	local blocks = customModsList()
	local block = blocks[tonumber(p and p.index) or -1]
	if not block then error("unknown custom mod block index", 0) end
	if p.title ~= nil and p.title ~= null then block.title = p.title end
	if p.enabled ~= nil and p.enabled ~= null then block.enabled = p.enabled and true or false end
	if p.text ~= nil and p.text ~= null then block.text = p.text end
	customModsChanged()
	return M.get_custom_mods()
end

M.add_custom_mod_block = function(p)
	ensureBuild()
	local blocks = customModsList()
	table.insert(blocks, { title = (p and p.title) or ("Group " .. (#blocks + 1)), enabled = true, text = "" })
	customModsChanged()
	return M.get_custom_mods()
end

M.delete_custom_mod_block = function(p)
	ensureBuild()
	local blocks = customModsList()
	local index = tonumber(p and p.index)
	if not index or not blocks[index] then error("unknown custom mod block index", 0) end
	table.remove(blocks, index)
	customModsChanged()
	return M.get_custom_mods()
end

-- Supported example mod lines for the custom-mod browser: the same collection
-- PoB's Mod Browser popup builds (Modules/ConfigModBrowser.lua) — tree node
-- stats plus item/crafted/veiled mod pools — filtered to parseable lines.
local modBrowserCache
M.custom_mod_browser = function()
	ensureBuild()
	local treeVersion = build.spec and build.spec.treeVersion or "?"
	if modBrowserCache and modBrowserCache.version == treeVersion then
		return modBrowserCache.result
	end
	local modSet = {}
	local function templateOf(text)
		return text
			:gsub("([%+-]?)%((%-?%d+%.?%d*)%-(%-?%d+%.?%d*)%)", "%1#")
			:gsub("%d+%.?%d*", "#")
			:lower()
	end
	local function addModLine(line, source, supported)
		local template = templateOf(line)
		local entry = modSet[template]
		if not entry then
			entry = { text = line, sources = {}, template = template }
			modSet[template] = entry
		end
		entry.sources[source] = true
		if supported ~= nil then
			if supported and not entry.supported then entry.text = line end
			entry.supported = entry.supported or supported
		end
	end
	local seenGroups = {}
	local function addItemMod(mod, source)
		if seenGroups[mod.group] then return end
		seenGroups[mod.group] = true
		if mod.tradeHashes then
			for _, statDescription in pairs(mod.tradeHashes) do
				local line = table.concat(statDescription, " ")
				local rangedLine = itemLib.applyRange(line, 0.5)
				local modList, extra = modLib.parseMod(rangedLine)
				addModLine(rangedLine, source, (not not modList) and not extra)
			end
		else
			for _, line in ipairs(mod) do
				local rangedLine = itemLib.applyRange(line, 0.5)
				local modList, extra = modLib.parseMod(rangedLine)
				addModLine(rangedLine, source, (not not modList) and not extra)
			end
		end
	end
	local tree = build.spec.tree
	for _, node in pairs(tree.nodes) do
		if node.type == "Mastery" and node.masteryEffects then
			for _, masteryEffect in ipairs(node.masteryEffects) do
				for _, statLine in ipairs(masteryEffect.stats) do
					local modList, extra = modLib.parseMod(statLine)
					addModLine(statLine, string.format("%s Node", node.type), (not not modList) and not extra)
				end
			end
		elseif node.stats and node.mods then
			local i = 1
			while node.stats[i] do
				local combinedLine = node.stats[i]
				while node.mods[i + 1] do
					if node.mods[i + 1].combined then
						combinedLine = combinedLine .. " " .. node.stats[i + 1]
						i = i + 1
					else
						break
					end
				end
				local supported = not not node.mods[i].list and not node.mods[i].extra
				local ascendancyPrefix = node.isBloodline and "Bloodline " or node.ascendancyName and "Ascendancy " or ""
				addModLine(combinedLine, string.format("%s%s Node", ascendancyPrefix, node.type), supported)
				i = i + 1
			end
		end
	end
	local bData = build.data
	if bData.masterMods then
		for _, mod in ipairs(bData.masterMods) do addItemMod(mod, "Crafted mod") end
	end
	local ignoredCats = { Item = true, Runes = true }
	if bData.itemMods then
		for catName, catMods in pairs(bData.itemMods) do
			if not ignoredCats[catName] and type(catMods) == "table" then
				for _, mod in pairs(catMods) do addItemMod(mod, "Item mod") end
			end
		end
	end
	if bData.veiledMods then
		for _, mod in pairs(bData.veiledMods) do addItemMod(mod, "Veiled mod") end
	end
	if bData.beastCraft then
		for _, mod in pairs(bData.beastCraft) do addItemMod(mod, "Item mod") end
	end
	local supportedList = {}
	for template, mod in pairs(modSet) do
		if mod.supported then
			mod.sortKey = template:gsub("#", " "):gsub("[^%a]+", " "):match("^%s*(.-)%s*$")
			table.insert(supportedList, mod)
		end
	end
	table.sort(supportedList, function(a, b)
		if a.sortKey ~= b.sortKey then return a.sortKey < b.sortKey end
		if a.template ~= b.template then return a.template < b.template end
		return a.text < b.text
	end)
	local mods = array({})
	for _, mod in ipairs(supportedList) do
		local sources = array({})
		for source in pairs(mod.sources) do sources[#sources + 1] = source end
		table.sort(sources)
		mods[#mods + 1] = { text = mod.text, sources = sources }
	end
	local result = { mods = mods }
	modBrowserCache = { version = treeVersion, result = result }
	return result
end

-- ---------------------------------------------------------------------------
-- Notes
-- ---------------------------------------------------------------------------

M.get_notes = function()
	ensureBuild()
	local ctl = build.notesTab and build.notesTab.controls and build.notesTab.controls.edit
	return { text = ctl and ctl.buf or "" }
end

M.set_notes = function(p)
	ensureBuild()
	local ctl = build.notesTab and build.notesTab.controls and build.notesTab.controls.edit
	if not ctl then error("notes tab unavailable", 0) end
	ctl:SetText(p and p.text or "")
	build.notesTab.modFlag = true
	build.modFlag = true
	return { ok = true }
end

-- ---------------------------------------------------------------------------
-- Gear optimiser. For each slot, a greedy search over the affix families that
-- roll on the slot's base, each candidate scored by PoB's own calculation
-- through the slot-replacement override (the same path as the item compare
-- tooltip), so nothing is equipped until the caller applies a proposal. A
-- decided slot is equipped for the rest of the run so later slots see it, and
-- the original gear is restored at the end.
-- ---------------------------------------------------------------------------

gearUtil.OPT_SLOTS = { "Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots", "Belt", "Amulet", "Ring 1", "Ring 2", "Ring 3" }
gearUtil.OPT_PRESETS = {
	balanced = { dps = 1.0, life = 1.0, ehp = 1.0 },
	defence = { dps = 0.5, life = 1.5, ehp = 1.5 },
	damage = { dps = 2.0, life = 0.6, ehp = 0.6 },
}
gearUtil.OPT_HEADLINE = { "Life", "EnergyShield", "TotalEHP", "SecondMinimalMaximumHitTaken", "PhysicalMaximumHitTaken", "Armour", "Evasion", "Accuracy", "CombinedDPS", "FullDPS", "AverageDamage", "TotalDot", "MinionDPS", "Mana", "Spirit", "SpiritUnreserved", "SpellSuppressionChance", "FireResist", "ColdResist", "LightningResist", "ChaosResist", "Str", "Dex", "Int", "ReqStr", "ReqDex", "ReqInt", "MovementSpeedMod" }

gearUtil.gearOpt = nil

function gearUtil.optMinionDps(o)
	return o.Minion and (o.Minion.CombinedDPS or o.Minion.TotalDPS) or 0
end

function gearUtil.optDpsValue(x, stat)
	if stat == "FullDPS" then
		local f = x.FullDPS or 0
		if f > 0 then return f end
	elseif stat == "AverageDamage" then
		return x.AverageDamage or 0
	elseif stat == "TotalDot" then
		return x.TotalDot or x.TotalDotDPS or 0
	end
	return math.max(x.CombinedDPS or 0, x.MinionDPS or gearUtil.optMinionDps(x))
end

function gearUtil.optHeadline(o)
	local out = {}
	for _, k in ipairs(gearUtil.OPT_HEADLINE) do out[k] = o[k] or 0 end
	out.MinionDPS = gearUtil.optMinionDps(o)
	return out
end

-- Read from PoB's modifiers, so a keystone that an item grants counts too.
local keystone = {}

function keystone.profile()
	local o = build.calcsTab and build.calcsTab.mainOutput or {}
	local env = build.calcsTab and build.calcsTab.mainEnv
	local modDB = env and env.modDB
	local player = env and env.player
	local function sum(name)
		if not modDB then return 0 end
		local ok, v = pcall(function() return modDB:Sum("BASE", nil, name) end)
		return ok and tonumber(v) or 0
	end
	local function flag(name)
		if not modDB then return false end
		local ok, v = pcall(function() return modDB:Flag(nil, name) end)
		return ok and v == true
	end
	local function override(name)
		if not modDB then return nil end
		local ok, v = pcall(function() return modDB:Override(nil, name) end)
		return ok and v or nil
	end
	-- PoE1's Eldritch Battery and Iron Reflexes are flags; PoE2's are conversions.
	local esToMana = IS_POE2 and math.min(sum("EnergyShieldConvertToMana"), 100) or 0
	local manaFirst = math.min(tonumber(o.sharedMindOverMatter) or 0, 100)
	local chaosImmune = o.ChaosInoculation == true

	local resists = {}
	local shiftHit = player and player.damageShiftTable
	local shiftDot = player and player.damageOverTimeShiftTable
	for _, elem in ipairs({ "Fire", "Cold", "Lightning", "Chaos" }) do
		local hitKeep = shiftHit and shiftHit[elem] and tonumber(shiftHit[elem][elem]) or 100
		local dotKeep = shiftDot and shiftDot[elem] and tonumber(shiftDot[elem][elem]) or 100
		local ignored = flag("SelfIgnore" .. elem .. "Resistance")
		local overridden = override(elem .. "Resist") ~= nil
		local final = tonumber(o[elem .. "Resist"]) or 0
		local missing = o["Missing" .. elem .. "Resist"]
		local max = missing ~= nil and (final + tonumber(missing)) or 75
		local skip = (elem == "Chaos" and chaosImmune) or ignored or overridden or (hitKeep <= 0 and dotKeep <= 0)
		local dotOnly = (not skip) and hitKeep <= 0 and dotKeep > 0
		resists[elem] = {
			hitKeep = hitKeep,
			dotKeep = dotKeep,
			ignored = ignored,
			overridden = overridden,
			final = final,
			max = max,
			target = math.min(75, max),
			skip = skip,
			dotOnly = dotOnly,
		}
	end

	local eleToChaos = 0
	for _, elem in ipairs({ "Fire", "Cold", "Lightning" }) do
		local hit = shiftHit and shiftHit[elem] and tonumber(shiftHit[elem]["Chaos"]) or 0
		local dot = shiftDot and shiftDot[elem] and tonumber(shiftDot[elem]["Chaos"]) or 0
		if hit > eleToChaos then eleToChaos = hit end
		if dot > eleToChaos then eleToChaos = dot end
	end

	local disabledSlots = {}
	local function scanDisabled(modList)
		if type(modList) ~= "table" then return end
		for _, mod in ipairs(modList) do
			local m = mod.mod or mod
			if type(m) == "table" then
				for _, tag in ipairs(m) do
					if type(tag) == "table" and tag.type == "DisablesItem" and tag.slotName then
						disabledSlots[tag.slotName] = true
					end
				end
			end
		end
	end
	if modDB then
		for _, name in ipairs(IS_POE2 and { "CanNotUseFifthFlask", "CanNotUseBody", "CanNotUseHelmet" } or { "CanNotUseItem" }) do
			local ok, list = pcall(function() return modDB:Tabulate("Flag", nil, name) end)
			if ok then scanDisabled(list) end
		end
	end

	local emptyCharmScaling = false
	if IS_POE2 and modDB and type(modDB.mods) == "table" then
		for _, list in pairs(modDB.mods) do
			if type(list) == "table" then
				for _, mod in ipairs(list) do
					if type(mod) == "table" then
						for _, tag in ipairs(mod) do
							if type(tag) == "table" and tag.type == "PerStat" and tag.stat == "EmptyCharms" then
								emptyCharmScaling = true
								break
							end
						end
					end
					if emptyCharmScaling then break end
				end
			end
			if emptyCharmScaling then break end
		end
	end

	local keySet = {}
	for _, name in ipairs(keystone.names()) do keySet[name] = true end

	local ascNotables = {}
	for _, node in pairs(build.spec and build.spec.allocNodes or {}) do
		if node.ascendancyName and node.type == "Notable" and node.dn then
			ascNotables[node.dn] = true
		end
	end

	local uniques = {}
	for slotName, slot in pairs(build.itemsTab and build.itemsTab.slots or {}) do
		if not slot.inactive and not slotName:find("Swap", 1, true) and not slotName:find("Set 3", 1, true) and not disabledSlots[slotName] then
			local item = slot.selItemId and slot.selItemId ~= 0 and build.itemsTab.items[slot.selItemId]
			if item and (item.rarity == "UNIQUE" or item.rarity == "RELIC") then
				uniques[item.title or item.name or ""] = true
			end
		end
	end

	local esBypass = 0
	for _, elem in ipairs(chaosImmune and { "Physical", "Fire", "Cold", "Lightning" } or { "Physical", "Fire", "Cold", "Lightning", "Chaos" }) do
		local b = sum(elem .. "EnergyShieldBypass")
		if b > esBypass then esBypass = b end
	end

	local avatarOfFire = keySet["Avatar of Fire"] == true
	local onlyElement
	if avatarOfFire or keySet["Voracious Flame"] then
		onlyElement = "Fire"
	elseif keySet["Bitter Frost"] then
		onlyElement = "Cold"
	elseif keySet["Roiling Tempest"] or uniques["Doryani's Prototype"] then
		onlyElement = "Lightning"
	end

	return {
		chaosImmune = chaosImmune,
		noMana = (o.Mana or 0) <= 0,
		esToMana = esToMana,
		esProtectsMana = not IS_POE2 and flag("EnergyShieldProtectsMana"),
		manaFirst = manaFirst,
		evasionToArmour = IS_POE2 and math.min(sum("EvasionConvertToArmour"), 100) or (flag("IronReflexes") and 100 or 0),
		manaPool = esToMana > 0 or manaFirst > 0,
		resists = resists,
		eleToChaos = eleToChaos,
		chaosNotBypassEs = flag("ChaosNotBypassEnergyShield"),
		fireResToColdLightning = sum("FireResConvertToCold") > 0 and sum("FireResConvertToLightning") > 0,
		valakoMaxFireRes = not IS_POE2 and ascNotables["Valako, Storm's Embrace"] == true,
		noLifeRecoveryOutsideLeech = flag("CannotRecoverLifeOutsideLeech") or keySet["Vaal Pact"] == true,
		dissolution = flag("DamageInsteadReservesLife"),
		agnostic = keySet["The Agnostic"] == true,
		giantsBlood = keySet["Giant's Blood"] == true,
		emptyFlaskCharges = sum("FlaskChargesGeneratedPerEmptyFlask") > 0 or (not IS_POE2 and ascNotables["Intensifying Suffusion"] == true),
		ancestralBond = flag("AncestralBond") or keySet["Ancestral Bond"] == true,
		eternalLife = flag("EternalLife") or (IS_POE2 and ascNotables["Eternal Life"] == true),
		omniReq = flag("OmniscienceRequirements"),
		ignoreAttrReq = flag("IgnoreAttributeRequirements") or keySet["Supreme Ostentation"] == true,
		charmLimitOverrideZero = IS_POE2 and (override("CharmLimit") == 0 or keySet["Oasis"] == true),
		emptyCharmScaling = emptyCharmScaling,
		disabledSlots = disabledSlots,
		keySet = keySet,
		ascNotables = ascNotables,
		uniques = uniques,
		lifeToEs = IS_POE2 and math.max(sum("LifeConvertToEnergyShield"), uniques["Ghostwrithe"] and 50 or 0) or 0,
		lifeFlaskToEs = flag("LifeFlaskAppliesToEnergyShield") or keySet["Supreme Decadence"] == true or uniques["Shavronne's Satchel"] == true,
		lifeLeechToEs = flag("LifeLeechAppliesToEnergyShield") or flag("GhostReaver") or keySet["Ghost Reaver"] == true or uniques["Essentia Sanguis"] == true,
		zealotsOath = flag("ZealotsOath") or keySet["Zealot's Oath"] == true,
		noEsRecharge = flag("NoEnergyShieldRecharge") or keySet["Zealot's Oath"] == true or keySet["Ghost Reaver"] == true or keySet["Scarred Faith"] == true or keySet["Eternal Youth"] == true,
		noEs = keySet["The Agnostic"] == true or keySet["Divine Flesh"] == true or (not IS_POE2 and ascNotables["Crimson Power"] == true),
		noSpirit = IS_POE2 and (keySet["Embrace the Night"] == true or override("Spirit") == 0),
		cannotGainSpiritFromEquipment = IS_POE2 and ascNotables["Lead me through Grace..."] == true,
		esBypass = esBypass,
		neverCrit = flag("NeverCrit") or keySet["Resolute Technique"] == true or keySet["Precise Technique"] == true,
		noExtraCritDamage = flag("NoExtraCritDamage") or keySet["Elemental Overload"] == true or keySet["Perfect Agony"] == true,
		noDot = IS_POE2 and keySet["Withering Disintegration"] == true,
		cannotEvade = (not IS_POE2 and keySet["Unwavering Stance"] == true) or flag("CannotEvade"),
		alwaysLowLife = uniques["Coward's Legacy"] == true or flag("Condition:LowLife"),
		doryaniPrototype = uniques["Doryani's Prototype"] == true,
		hollowPalm = keySet["Hollow Palm Technique"] == true,
		arcaneArchery = IS_POE2 and (flag("ArcaneArchery") or keySet["Arcane Archery"] == true),
		lordOfTheWilds = IS_POE2 and keySet["Lord of the Wilds"] == true,
		smithMasterwork = IS_POE2 and ascNotables["Smith's Masterwork"] == true,
		escapeArtist = not IS_POE2 and ascNotables["Escape Artist"] == true,
		crimsonPowerPoe2 = IS_POE2 and ascNotables["Crimson Power"] == true,
		amazonCrit = IS_POE2 and ascNotables["Critical Strike"] == true,
		undeniable = not IS_POE2 and ascNotables["Undeniable"] == true,
		oathOfTheMaji = not IS_POE2 and ascNotables["Oath of the Maji"] == true,
		precursorsRelease = not IS_POE2 and (ascNotables["Precursor's Release"] == true or ascNotables[" Precursor's Release"] == true),
		deliriousNoNormalJewels = not IS_POE2 and ascNotables["That didn't happen!"] == true,
		onlyElement = onlyElement,
		avatarOfFire = avatarOfFire,
	}
end

function keystone.names()
	local names, seen = array({}), {}
	local function add(name)
		if type(name) == "string" and not seen[name] then
			seen[name] = true
			names[#names + 1] = name
		end
	end
	for _, node in pairs(build.spec and build.spec.allocNodes or {}) do
		if node.type == "Keystone" then add(node.dn) end
	end
	local env = build.calcsTab and build.calcsTab.mainEnv
	local ok, granted = pcall(function() return env.modDB:List(nil, "Keystone") end)
	if ok and type(granted) == "table" then
		for _, name in ipairs(granted) do add(name) end
	end
	table.sort(names)
	return names
end

function nodeUtil.identityContext()
	local keys = keystone.profile()
	return { keys = keys, identity = identityUtil.read(keys) }
end

function keystone.rules(k)
	local rules = array({})
	local ks = k.keySet or {}
	local asc = k.ascNotables or {}
	local u = k.uniques or {}
	if k.chaosImmune then
		local keep = {}
		if k.lifeToEs > 0 then keep[#keep + 1] = "maximum life (converted to energy shield by Ghostwrithe)" end
		if k.zealotsOath then keep[#keep + 1] = "life regeneration (applied to energy shield by Zealot's Oath)" end
		if k.lifeFlaskToEs then keep[#keep + 1] = "life flask recovery (applied to energy shield)" end
		if k.lifeLeechToEs then keep[#keep + 1] = "life leech (converted to energy shield leech)" end
		local baseRule = IS_POE2
			and "Maximum life is 1 (Chaos Inoculation): immune to chaos damage and bleeding, so chaos resistance and bleed avoidance do nothing, and energy shield is the main pool."
			or "Maximum life is 1 (Chaos Inoculation): immune to chaos damage (NOT bleeding), so chaos resistance does nothing and energy shield is the main pool."
		if #keep > 0 then
			rules[#rules + 1] = baseRule .. " Most life lines do nothing, EXCEPT " .. table.concat(keep, ", ") .. "."
		else
			rules[#rules + 1] = baseRule .. " Life lines and life recovery do nothing."
		end
	end
	if k.esToMana > 0 then
		rules[#rules + 1] = string.format("%d%% of energy shield becomes mana (Eldritch Battery): energy shield lines and ES gear raise mana, even though energy shield reads 0.", k.esToMana)
	end
	if k.esProtectsMana then
		rules[#rules + 1] = k.manaFirst > 0
			and "Energy shield protects mana instead of life (Eldritch Battery + Mind Over Matter): energy shield backs the Mind Over Matter buffer and pays skill costs."
			or "Energy shield protects mana instead of life (Eldritch Battery without Mind Over Matter): energy shield pays skill costs and does not protect life against hits."
	end
	if k.manaFirst > 0 then
		rules[#rules + 1] = string.format("%d%% of damage is taken from mana before life (Mind Over Matter): mana and mana recovery are defensive stats.", k.manaFirst)
	end
	if k.noMana then
		rules[#rules + 1] = "The build has no mana (Blood Magic): skills cost life, so mana and mana regeneration lines do nothing."
	end
	if k.evasionToArmour > 0 then
		rules[#rules + 1] = "Evasion becomes armour (Iron Reflexes): evasion lines and evasion bases raise armour."
	elseif k.cannotEvade then
		rules[#rules + 1] = "Cannot evade enemy attacks (Unwavering Stance): evasion lines and evasion flasks do nothing."
	end
	if k.noEsRecharge then
		local src = {}
		if ks["Zealot's Oath"] then src[#src + 1] = "Zealot's Oath" end
		if ks["Ghost Reaver"] then src[#src + 1] = "Ghost Reaver" end
		if ks["Scarred Faith"] then src[#src + 1] = "Scarred Faith" end
		if ks["Eternal Youth"] then src[#src + 1] = "Eternal Youth" end
		rules[#rules + 1] = string.format("Energy shield does not recharge (%s): ES recharge rate and faster start of recharge do nothing for ES%s.",
			#src > 0 and table.concat(src, ", ") or "active modifier",
			ks["Eternal Youth"] and " (Eternal Youth moves recharge to life)" or "")
	end
	if k.noEs then
		rules[#rules + 1] = "The build removes or bypasses all energy shield: energy shield lines do nothing."
	end
	if k.noLifeRecoveryOutsideLeech then
		rules[#rules + 1] = "Cannot recover life outside leech (Vaal Pact): life regeneration, life recoup and life flasks do nothing."
	end
	if ks["Ghost Dance"] then
		rules[#rules + 1] = "Ghost Dance caps energy shield recovery at Evasion Rating: keep Evasion at or above maximum energy shield."
	end
	if ks["Divine Shield"] or ks["Scarred Faith"] then
		rules[#rules + 1] = string.format("%s caps energy shield recovery at Armour: keep Armour at or above maximum energy shield.", ks["Scarred Faith"] and "Scarred Faith" or "Divine Shield")
	end
	if ks["Versatile Combatant"] then
		rules[#rules + 1] = "Versatile Combatant turns overcapped attack block into spell block (2:1) with lower caps: attack block past the cap is useful."
	end
	if k.neverCrit then
		rules[#rules + 1] = ks["Precise Technique"]
			and "Precise Technique (never crit; 40% more attack damage while Accuracy > Max Life): critical strike chance and multiplier do nothing, and raising life above accuracy breaks the 40% multiplier."
			or "Never deal critical strikes: critical strike chance and critical damage multiplier do nothing."
	elseif k.noExtraCritDamage then
		rules[#rules + 1] = ks["Elemental Overload"]
			and "Elemental Overload: critical strikes deal no extra damage, so critical multiplier does nothing (only enough crit chance to proc every 8 seconds matters)."
			or "Perfect Agony: critical strike multiplier scales ailment DoT multiplier instead of hit crit damage, and non-crits cannot inflict ailments."
	end
	if k.avatarOfFire then
		rules[#rules + 1] = "Only Fire damage is dealt. Added damage of other types can contribute through conversion to Fire."
	elseif k.onlyElement then
		rules[#rules + 1] = string.format("Can only deal %s damage: flat added damage and supports of other damage types do nothing.", k.onlyElement)
	end
	if k.noDot then
		rules[#rules + 1] = "Withering Disintegration disables all damage over time: ignite, bleeding, poison and DoT modifiers do nothing."
	end
	if k.noSpirit then
		rules[#rules + 1] = "Embrace the Night removes all Spirit and grants a Nightguard pool: spirit lines and spirit reservations do nothing. PoB does not add Nightguard to EHP yet."
	elseif k.cannotGainSpiritFromEquipment then
		rules[#rules + 1] = "Lead me through Grace grants Spirit from Body Armour Evasion and Energy Shield and blocks Spirit from equipment: Spirit affixes on gear do nothing."
	end
	if k.hollowPalm then
		rules[#rules + 1] = "Hollow Palm Technique requires BOTH weapon slots empty: never equip a weapon or shield. Local Evasion (attack speed) and local Energy Shield (crit chance) on armour are primary DPS stats."
	end
	if k.giantsBlood then
		rules[#rules + 1] = "Giant's Blood triples martial weapon attribute requirements and halves inherent life from Strength (+1/Str): reduced attribute requirements on weapons is useful, not dead."
	end
	if k.arcaneArchery then
		rules[#rules + 1] = "Arcane Archery allows equipping a Wand in the off-hand alongside a Bow (at 50% less bonuses from the wand)."
	end
	if k.lordOfTheWilds then
		rules[#rules + 1] = "Lord of the Wilds allows a non-Unique Sceptre alongside a Talisman, at 50% less Spirit and 50% less non-minion reservation efficiency."
	end
	if ks["Wildsurge Incantation"] then
		rules[#rules + 1] = "Wildsurge Incantation gives Storm and Plant spells 50% more damage and 50% less cost at 75% less duration: duration scaling matters."
	end
	if ks["Indomitable Will"] then
		rules[#rules + 1] = "Indomitable Will shifts ES stun/ailment threshold modifiers to maximum Mana. PoB does not calculate this swap yet."
	end
	if k.charmLimitOverrideZero then
		rules[#rules + 1] = "Charm limit is 0 (Oasis): charms do nothing; rely on flasks for recovery and ailment answers."
	end
	if k.smithMasterwork then
		rules[#rules + 1] = "Smith's Masterwork requires a Normal (white) Body Armour: never replace it with a rare or unique body armour."
	end
	if k.crimsonPowerPoe2 then
		rules[#rules + 1] = "Crimson Power (Blood Mage) adds 100% of equipped Body Armour Energy Shield to maximum Life: prefer a high-ES Body Armour even on a life build."
	end
	if k.eternalLife then
		rules[#rules + 1] = "Eternal Life (Lich): life cannot change while you have Energy Shield, blocking ES-bypass damage while ES holds."
	end
	if k.amazonCrit then
		rules[#rules + 1] = "Critical Strike (Amazon): excess accuracy past 100% hit chance converts to critical hit chance, so accuracy past cap is a damage stat."
	end
	if k.escapeArtist then
		rules[#rules + 1] = "Escape Artist (Trickster): Helmet ES grants Evasion and Body Armour Evasion grants ES. Prefer a pure ES Helmet and pure Evasion Body Armour."
	end
	if k.undeniable then
		rules[#rules + 1] = "Undeniable (Juggernaut): Strength grants double Accuracy and Accuracy grants Attack Speed."
	end
	if k.fireResToColdLightning then
		rules[#rules + 1] = "Tasalio (Chieftain): Fire Resistance also applies to Cold and Lightning Resistance at 50% value; stack Fire Resistance to cap all three."
	end
	if k.valakoMaxFireRes then
		rules[#rules + 1] = "Valako (Chieftain): modifiers to maximum Fire Resistance also apply to maximum Cold and Lightning Resistance."
	end
	if k.oathOfTheMaji or k.precursorsRelease then
		rules[#rules + 1] = "Empty-socket bonus active (Oath of the Maji / Precursor's Release): leaving specific armour slots with zero socketed gems is intentional."
	end
	if k.deliriousNoNormalJewels then
		rules[#rules + 1] = "That didn't happen! (Delirious Bloodline) disables non-cluster/passage/mycelium jewels in tree sockets: regular jewels do nothing."
	end
	if k.doryaniPrototype then
		rules[#rules + 1] = "Doryani's Prototype sets nearby enemies' Lightning Resistance equal to yours and applies Armour to Lightning hits: negative Lightning Resistance is a major DPS multiplier and adding Lightning Resistance lowers damage."
	end
	if u["Plaguefinger"] then
		rules[#rules + 1] = "Plaguefinger makes all hit damage contribute to Poison magnitude (and disables elemental ailments): elemental flat damage and elemental supports scale Poison."
	end
	if u["Aegis Aurora"] then
		rules[#rules + 1] = "Aegis Aurora recovers Energy Shield equal to 2% of Armour on Block: Armour, Block and Energy Shield scale survival together."
	end
	if u["Whispers of Infinity"] then
		rules[#rules + 1] = "Whispers of Infinity makes skills cost Energy Shield instead of Mana or Life and adds Chaos attack damage per 100 max Mana."
	end
	if u["Coward's Legacy"] then
		rules[#rules + 1] = "Coward's Legacy makes the character count as on Low Life (even with Chaos Inoculation): 'while on Low Life' lines apply."
	end
	if k.ignoreAttrReq then
		rules[#rules + 1] = "Attribute requirements are ignored (Supreme Ostentation): attributes give no inherent bonuses and are not needed for gear or gem requirements."
	end
	if k.resists then
		local shifted, ignored = {}, {}
		for _, elem in ipairs({ "Fire", "Cold", "Lightning" }) do
			local ri = k.resists[elem]
			if ri then
				if ri.ignored and not (k.doryaniPrototype and elem == "Lightning") then
					ignored[#ignored + 1] = elem:lower()
				elseif ri.hitKeep <= 0 and ri.dotKeep <= 0 then
					shifted[#shifted + 1] = elem:lower()
				end
			end
		end
		if #shifted > 0 then
			rules[#rules + 1] = string.format("100%% of %s damage is converted to other types: %s resistance does not apply.", table.concat(shifted, " and "), table.concat(shifted, " and "))
		end
		if #ignored > 0 then
			rules[#rules + 1] = string.format("%s resistance does not affect %s damage taken: low or negative resistance is intentional.", table.concat(ignored, " and "), table.concat(ignored, " and "))
		end
	end
	if (k.eleToChaos or 0) >= 25 then
		rules[#rules + 1] = string.format("%.0f%% of elemental damage is taken as chaos: chaos resistance mitigates elemental damage and should be capped.", k.eleToChaos)
	end
	if k.emptyFlaskCharges then
		rules[#rules + 1] = "Empty flask slots power an active bonus (The Traitor / Intensifying Suffusion): leaving flask slots empty is intentional."
	end
	return rules
end

identityUtil.DEFENCES = { { "Armour", "armour" }, { "Evasion", "evasion" }, { "EnergyShield", "es" } }
identityUtil.DEFENCE_WORDS = { armour = "armour", evasion = "evasion", es = "energy shield" }
identityUtil.STAT_WORDS = {
	Str = "Strength",
	Dex = "Dexterity",
	Int = "Intelligence",
	Mana = "maximum mana",
	Life = "maximum life",
	EnergyShield = "maximum energy shield",
	Armour = "Armour",
	Evasion = "Evasion Rating",
	Accuracy = "Accuracy Rating",
}

function identityUtil.label(set)
	local parts = {}
	for _, d in ipairs(identityUtil.DEFENCES) do
		if set[d[2]] then parts[#parts + 1] = d[2] end
	end
	return #parts > 0 and table.concat(parts, "/") or nil
end

function identityUtil.words(label)
	local parts = {}
	for part in label:gmatch("[^/]+") do parts[#parts + 1] = identityUtil.DEFENCE_WORDS[part] or part end
	return table.concat(parts, " and ")
end

identityUtil.CUTS = { poe2 = { evade = 29, armour = 34 }, poe1 = { evade = 36, armour = 46 } }

-- A fixed enemy at the character's level keeps the label the same whichever enemy the sidebar measures against.
function identityUtil.layers(o)
	local calcs = build.calcsTab.calcs
	local level = math.max(1, math.min(build.characterLevel or 1, IS_POE2 and 82 or 83))
	local hitChance = IS_POE2 and calcs.monsterHitChance or calcs.hitChance
	local evasion, armour = tonumber(o.Evasion) or 0, tonumber(o.Armour) or 0
	local hit = (data.monsterDamageTable[level] or 0) * 1.5
	return {
		evade = evasion > 0 and 100 - hitChance(evasion, data.monsterAccuracyTable[level] or 0) or 0,
		armour = armour > 0 and math.floor(calcs.armourReductionF(armour, hit) + 0.5) or 0,
	}
end

function identityUtil.esWorn(k)
	local pieces, es = 0, 0
	for _, slotName in ipairs({ "Helmet", "Body Armour", "Gloves", "Boots", "Weapon 2" }) do
		local slot = build.itemsTab.slots[slotName]
		local item = slot and not k.disabledSlots[slotName] and slot.selItemId and build.itemsTab.items[slot.selItemId]
		local a = item and item.base and item.base.armour
		local function base(key) return a and tonumber(a[key] or a[key .. "BaseMax"]) or 0 end
		if base("Armour") + base("Evasion") + base("EnergyShield") > 0 then
			pieces = pieces + 1
			if base("EnergyShield") > 0 then es = es + 1 end
		end
	end
	return pieces > 0 and es * 2 >= pieces
end

-- Energy shield bases count as well as the total, since Eldritch Battery leaves energy shield gear at 0.
function identityUtil.defence(k, o, layers)
	local cut = identityUtil.CUTS[IS_POE2 and "poe2" or "poe1"]
	local es, pool = tonumber(o.EnergyShield) or 0, (tonumber(o.Life) or 0) + (tonumber(o.EnergyShield) or 0)
	local worn = identityUtil.esWorn(k)
	local esCut = worn and 0.25 or 0.5
	local margin = {
		armour = layers.armour / cut.armour,
		evasion = layers.evade / cut.evade,
		es = (worn and k.esToMana > 0) and math.huge or pool > 0 and es / pool / esCut or 0,
	}
	local set, count, weakest = {}, 0, nil
	for key, m in pairs(margin) do
		if m >= 1 then
			set[key], count = true, count + 1
			if not weakest or m < margin[weakest] then weakest = key end
		end
	end
	-- No build invests in all three; the weakest one comes from gear worn for its other lines.
	if count == 3 then set[weakest] = nil end
	return identityUtil.label(set)
end

function identityUtil.region()
	local c = build.spec and build.spec.curClass
	if not c then return nil end
	local attrs = { armour = c.base_str or 0, evasion = c.base_dex or 0, es = c.base_int or 0 }
	local top = math.max(attrs.armour, attrs.evasion, attrs.es)
	local set = {}
	for key, v in pairs(attrs) do
		if v == top then set[key] = true end
	end
	return identityUtil.label(set)
end

identityUtil.STAT_LINES = {
	{ "Str", "%+d to Strength" },
	{ "Dex", "%+d to Dexterity" },
	{ "Int", "%+d to Intelligence" },
	{ "Mana", "%+d to maximum Mana" },
	{ "Life", "%+d to maximum Life" },
	{ "EnergyShield", "%+d to maximum Energy Shield" },
	{ "Armour", "%+d to Armour" },
	{ "Evasion", "%+d to Evasion Rating" },
	{ "Accuracy", "%+d to Accuracy Rating" },
}

-- PoB measures each stat both ways; a one-sided move is a condition or threshold, not scaling.
function identityUtil.stacking(o, minion, k)
	local cache = identityUtil.stackCache
	if cache and cache.gen == main.__reduxBuildGeneration and cache.rev == build.outputRevision then return cache.stacks end
	local calcFunc, base = build.calcsTab:GetMiscCalculator()
	local function dps(x) return tonumber(minion and gearUtil.optMinionDps(x) or x.CombinedDPS) or 0 end
	local before = dps(base)
	local req = gemUtil.requirementSummary()
	local stacks = {}
	for _, s in ipairs(before > 0 and identityUtil.STAT_LINES or {}) do
		local statName = s[1]
		local skip = (statName == "Life" and k and k.chaosImmune)
			or (statName == "EnergyShield" and k and k.noEs)
			or (statName == "Mana" and k and k.noMana)
			or (statName == "Accuracy" and not ((tonumber(o.HitChance) or 0) >= 99 or (k and (k.amazonCrit or k.undeniable))))
		local have = skip and 0 or (tonumber(o[statName]) or 0)
		if have > 0 then
			local delta = math.max(10, math.floor(have * 0.1 + 0.5))
			local function change(sign)
				local node = { id = -90001, type = "Normal", name = "identity", dn = "identity", sd = { string.format(s[2], sign * delta) } }
				build.spec.tree:ProcessStats(node)
				return (dps(withoutFullDPS(calcFunc, { addNodes = { [node] = true } }, false, nil, true)) - before) / before * have / delta
			end
			local gain = change(1)
			local value = gain >= 0.3 and math.min(gain, -change(-1)) or 0
			if value >= 0.3 then
				local r = req[statName:lower()]
				stacks[#stacks + 1] = { stat = statName, have = have, need = opt(r and tonumber(r.need)), damage = math.floor(value * 100 + 0.5) / 10 }
			end
		end
	end
	stacks = array(stacks)
	identityUtil.stackCache = { gen = main.__reduxBuildGeneration, rev = build.outputRevision, stacks = stacks }
	return stacks
end

function identityUtil.element(out)
	local hits, total = {}, 0
	for _, t in ipairs({ "Physical", "Lightning", "Cold", "Fire", "Chaos" }) do
		local v = 0
		for _, pass in ipairs({ out.MainHand or out, out.OffHand or {} }) do
			v = v + (tonumber(pass[t .. "HitAverage"]) or 0)
		end
		hits[t], total = v, total + v
	end
	if total <= 0 then return nil end
	local best
	for t, v in pairs(hits) do
		if not best or v > hits[best] then best = t end
	end
	return hits[best] >= total * 0.6 and best or "Mixed"
end

function identityUtil.damage(o)
	local env = build.calcsTab.mainEnv
	local skill = env and env.player and env.player.mainSkill
	local types = skill and skill.skillTypes or {}
	local function has(name) return SkillType[name] ~= nil and types[SkillType[name]] == true end
	local minion = has("Minion") or has("CreatesMinion")
	local kind = minion and "minion" or has("Attack") and "attack" or has("Spell") and "spell" or "other"
	local out = minion and o.Minion or o
	local dps = tonumber(out.CombinedDPS) or tonumber(out.TotalDPS) or 0
	local dot = tonumber(out.TotalDotDPS) or 0
	return {
		kind = kind,
		overTime = has("DamageOverTime") or (dps > 0 and dot >= dps * 0.5),
		element = opt(identityUtil.element(out)),
		crit = (tonumber(out.CritChance) or 0) >= 40,
	}
end

function identityUtil.antiSynergies(k, o)
	local issues = array({})
	local ks = k.keySet or {}
	local function slotItem(slotName)
		local slot = build.itemsTab and build.itemsTab.slots and build.itemsTab.slots[slotName]
		return slot and not slot.inactive and slot.selItemId and slot.selItemId ~= 0 and build.itemsTab.items[slot.selItemId] or nil
	end
	local function add(id, severity, message, fix)
		issues[#issues + 1] = { id = id, severity = severity, message = message, fix = fix }
	end
	if k.chaosImmune and (k.esBypass or 0) > 0 and (k.manaFirst or 0) == 0 and not k.eternalLife then
		add("anti.ci-bypass", "high",
			string.format("%.0f%% of hit damage bypasses Energy Shield with Chaos Inoculation (1 Life)", k.esBypass),
			"Any hit that bypasses energy shield kills a 1-life character unless Mind Over Matter or Eternal Life catches it. Remove the ES-bypass item (such as Atziri's Disdain) or drop Chaos Inoculation.")
	end
	if ks["Precise Technique"] and not k.chaosImmune then
		local acc, life = tonumber(o.Accuracy) or 0, tonumber(o.Life) or 0
		if life > 0 and acc <= life then
			add("anti.precise-technique", "high",
				string.format("Precise Technique is inactive: Accuracy (%.0f) is not higher than maximum Life (%.0f)", acc, life),
				"Raise Accuracy above maximum Life (Precision, accuracy on gear or tree) to re-enable the 40% more attack damage multiplier.")
		end
	end
	if ks["Ghost Dance"] and (tonumber(o.EnergyShield) or 0) > (tonumber(o.Evasion) or 0) and (tonumber(o.EnergyShield) or 0) > 100 then
		add("anti.ghost-dance", "medium",
			string.format("Energy Shield (%.0f) exceeds Evasion (%.0f) with Ghost Dance", tonumber(o.EnergyShield) or 0, tonumber(o.Evasion) or 0),
			"Ghost Dance prevents recovering Energy Shield above your Evasion Rating. Raise Evasion or trim excess Energy Shield.")
	end
	if (ks["Divine Shield"] or ks["Scarred Faith"]) and (tonumber(o.EnergyShield) or 0) > (tonumber(o.Armour) or 0) and (tonumber(o.EnergyShield) or 0) > 100 then
		local src = ks["Scarred Faith"] and "Scarred Faith" or "Divine Shield"
		add("anti.es-above-armour", "medium",
			string.format("Energy Shield (%.0f) exceeds Armour (%.0f) with %s", tonumber(o.EnergyShield) or 0, tonumber(o.Armour) or 0, src),
			src .. " prevents recovering Energy Shield above your Armour. Raise Armour or trim excess Energy Shield.")
	end
	if k.hollowPalm and (slotItem("Weapon 1") ~= nil or slotItem("Weapon 2") ~= nil) then
		add("anti.hollow-palm", "high",
			"Hollow Palm Technique is allocated while a weapon or off-hand item is equipped",
			"Hollow Palm only works while both hand slots are empty. Unequip Weapon 1 and Weapon 2, or refund Hollow Palm Technique.")
	end
	if k.smithMasterwork then
		local body = slotItem("Body Armour")
		if body and body.rarity ~= "NORMAL" then
			add("anti.smith-masterwork", "high",
				string.format("Smith's Masterwork requires a Normal Body Armour, but %s is %s", body.name or "the equipped chest", tostring(body.rarity)),
				"Equip a Normal (white) Body Armour so Smith's Masterwork forged bonuses apply.")
		end
	end
	if k.noSpirit and (tonumber(o.SpiritReserved) or 0) > 0 then
		add("anti.embrace-night", "high",
			string.format("Embrace the Night sets Spirit to 0, but %.0f Spirit is reserved", tonumber(o.SpiritReserved) or 0),
			"Disable spirit-reserving persistent buffs, minions or meta gems, or drop Embrace the Night.")
	end
	if k.doryaniPrototype and (tonumber(o.LightningResist) or 0) > 0 then
		add("anti.doryani-res", "medium",
			string.format("Lightning Resistance is +%.0f%% with Doryani's Prototype", tonumber(o.LightningResist) or 0),
			"Doryani's Prototype sets nearby enemies' Lightning Resistance equal to yours. Lower your Lightning Resistance (ideally deep negative) to multiply damage.")
	end
	if k.deliriousNoNormalJewels then
		local deadJewels = 0
		for id, jewelId in pairs(build.spec and build.spec.jewels or {}) do
			if jewelId and jewelId ~= 0 and build.spec.allocNodes[id] then
				local node = build.spec.nodes[id]
				local item = build.itemsTab and build.itemsTab.items[jewelId]
				local isCluster = node and node.expansionJewel ~= nil
				local base = item and (item.baseName or "") or ""
				if not isCluster and not base:find("Cluster", 1, true) and not base:find("Passage", 1, true) and not base:find("Mycelium", 1, true) then
					deadJewels = deadJewels + 1
				end
			end
		end
		if deadJewels > 0 then
			add("anti.delirious-jewels", "medium",
				string.format("%d regular jewel(s) socketed in the tree do nothing under 'That didn't happen!'", deadJewels),
				"Refund those jewel sockets or replace them with cluster jewels.")
		end
	end
	return issues
end

function identityUtil.constraints(k, o)
	local deadStats, valuedStats, slotConstraints, blindSpots = array({}), array({}), array({}), array({})
	local ks = k.keySet or {}
	local u = k.uniques or {}
	local function add(t, v) t[#t + 1] = v end
	local function addSlot(slot, rule) slotConstraints[#slotConstraints + 1] = { slot = slot, rule = rule } end

	if k.chaosImmune then
		add(deadStats, "Chaos Resistance")
		if IS_POE2 then add(deadStats, "Bleeding Avoidance / Immunity") end
		if k.lifeToEs <= 0 then add(deadStats, "Maximum Life") end
		if not k.zealotsOath then add(deadStats, "Life Regeneration") end
		if not k.lifeFlaskToEs then add(deadStats, "Life Flask Recovery") end
		if not k.lifeLeechToEs then add(deadStats, "Life Leech") end
	end
	if k.noMana then
		add(deadStats, "Maximum Mana / Mana Regeneration")
	end
	if k.noEs then
		add(deadStats, "Maximum Energy Shield")
	end
	if k.noEsRecharge then
		add(deadStats, "Energy Shield Recharge Rate / Faster Start")
	end
	if k.noLifeRecoveryOutsideLeech then
		add(deadStats, "Life Regeneration / Life Recoup / Life Flasks")
	end
	if k.cannotEvade and (k.evasionToArmour or 0) == 0 then
		add(deadStats, "Evasion Rating")
	end
	if k.neverCrit then
		add(deadStats, "Critical Strike Chance and Multiplier")
	elseif k.noExtraCritDamage and ks["Elemental Overload"] then
		add(deadStats, "Critical Strike Multiplier")
	end
	if k.avatarOfFire then
		add(deadStats, "Unconverted damage of types other than Fire")
	elseif k.onlyElement then
		add(deadStats, "Non-" .. k.onlyElement .. " flat damage and supports")
	end
	if k.noDot then
		add(deadStats, "Ignite / Bleeding / Poison / Damage over Time")
	end
	if k.noSpirit then
		add(deadStats, "Spirit and Spirit-reserving skills")
	elseif k.cannotGainSpiritFromEquipment then
		add(deadStats, "Spirit on Equipment")
	end
	if k.doryaniPrototype then
		add(deadStats, "Positive Lightning Resistance (lowers DPS)")
	end
	if k.charmLimitOverrideZero then
		add(deadStats, "Charms and Charm Slots")
	end

	if k.esToMana > 0 then add(valuedStats, "Energy Shield on gear (converted to maximum Mana)") end
	if k.manaFirst > 0 then add(valuedStats, "Maximum Mana and Mana Recovery (defensive pool)") end
	if k.lifeToEs > 0 then add(valuedStats, "Maximum Life (converted to Energy Shield by Ghostwrithe)") end
	if k.crimsonPowerPoe2 then add(valuedStats, "Local Energy Shield on Body Armour (grants Maximum Life)") end
	if k.cannotGainSpiritFromEquipment then add(valuedStats, "Local Evasion and Energy Shield on Body Armour (grants Spirit)") end
	if k.hollowPalm then add(valuedStats, "Local Evasion (attack speed) and Energy Shield (crit chance) on armour") end
	if k.amazonCrit then add(valuedStats, "Accuracy Rating past 100% hit chance (grants Critical Hit Chance)") end
	if k.undeniable then add(valuedStats, "Strength and Accuracy Rating (grants Attack Speed)") end
	if k.fireResToColdLightning then add(valuedStats, "Fire Resistance (also caps Cold and Lightning Resistance)") end
	if k.valakoMaxFireRes then add(valuedStats, "Maximum Fire Resistance (also raises max Cold and Lightning Resistance)") end
	if k.doryaniPrototype then add(valuedStats, "Negative Lightning Resistance (DPS) and Armour (mitigates Lightning hits)") end
	if u["Aegis Aurora"] then add(valuedStats, "Armour and Block Chance (recovers Energy Shield on Block)") end
	if u["Plaguefinger"] then add(valuedStats, "Elemental and Physical hit damage (all hit damage scales Poison)") end
	if u["Ephemeral Edge"] then add(valuedStats, "Maximum Energy Shield (scales flat Lightning attack damage)") end
	if u["Whispers of Infinity"] then add(valuedStats, "Maximum Mana (scales flat Chaos attack damage) and Energy Shield (pays skill costs)") end
	if u["Rathpith Globe"] then add(valuedStats, "Maximum Life (scales spell damage and critical strike chance)") end

	if k.hollowPalm then addSlot("Weapon 1 / Weapon 2", "Must stay empty for Hollow Palm Technique") end
	if k.smithMasterwork then addSlot("Body Armour", "Must stay Normal (white) for Smith's Masterwork") end
	if k.crimsonPowerPoe2 then addSlot("Body Armour", "Prefer high pure Energy Shield base for Crimson Power") end
	if k.cannotGainSpiritFromEquipment then addSlot("Body Armour", "Prefer high Evasion/ES base to generate Spirit; avoid Spirit on other gear") end
	if k.escapeArtist then
		addSlot("Helmet", "Prefer pure Energy Shield base (Escape Artist grants +4 Evasion per ES)")
		addSlot("Body Armour", "Prefer pure Evasion base (Escape Artist grants +1 ES per 8 Evasion)")
	end
	if k.arcaneArchery then addSlot("Weapon 2", "Can equip a Wand alongside a Bow (50% less wand bonuses)") end
	if k.lordOfTheWilds then addSlot("Weapon 2", "Can equip a non-Unique Sceptre alongside a Talisman") end
	if k.oathOfTheMaji or k.precursorsRelease then addSlot("Armour slots", "Keep empty-socket slots free of gems where the ascendancy bonus applies") end

	if k.noSpirit then add(blindSpots, "Embrace the Night Nightguard pool is not included in PoB EHP or Maximum Hit yet.") end
	if ks["Indomitable Will"] then add(blindSpots, "Indomitable Will mana-based stun/ailment threshold swap is not calculated by PoB yet.") end
	if ks["Resonance"] then add(blindSpots, "Resonance charge rotation is not applied automatically; verify active charges in Config.") end
	if ks["Ritual Cadence"] then add(blindSpots, "Ritual Cadence invocation trigger timing is not fully modelled in PoB.") end
	if ks["Scarred Faith"] then add(blindSpots, "Scarred Faith's block on ES regeneration is not applied in PoB.") end
	if not IS_POE2 and build.spec and build.spec.curAscendClassName == "Luminary" then
		add(blindSpots, "Luminary builds deal primary damage through a hired Mercenary; check get_mercenary before judging sheet DPS.")
	end

	return {
		deadStats = deadStats,
		valuedStats = valuedStats,
		slotConstraints = slotConstraints,
		antiSynergies = identityUtil.antiSynergies(k, o),
		blindSpots = blindSpots,
	}
end

function identityUtil.read(k)
	local o = build.calcsTab.mainOutput or {}
	local life, es = tonumber(o.Life) or 0, tonumber(o.EnergyShield) or 0
	local pool = (k.chaosImmune or es >= life * 1.5) and "es"
		or k.manaFirst >= 40 and "mana"
		or es >= life * 0.3 and "life+es"
		or "life"
	local lowLife = k.alwaysLowLife or (tonumber(o.LifeReservedPercent) or 0) >= 100 - (tonumber(o.LowLifePercentage) or 35)
	local layers = identityUtil.layers(o)
	local defence = identityUtil.defence(k, o, layers)
	local region = identityUtil.region()
	local avoidance = array({})
	if (tonumber(o.EffectiveBlockChance) or 0) >= 25 then avoidance[#avoidance + 1] = "block" end
	if IS_POE2 and (tonumber(o.DeflectChance) or 0) >= 20 then avoidance[#avoidance + 1] = "deflect" end
	if not IS_POE2 and (tonumber(o.SpellSuppressionChance) or 0) >= 50 then avoidance[#avoidance + 1] = "suppress" end
	local damage = identityUtil.damage(o)
	local stacks = identityUtil.stacking(o, damage.kind == "minion", k)
	local constraints = identityUtil.constraints(k, o)

	local tags = array({ "pool:" .. pool })
	local function tag(t) tags[#tags + 1] = t end
	if k.chaosImmune then tag("ci") end
	if lowLife then tag("low-life") end
	if k.manaFirst >= 20 then tag("mind-over-matter") end
	if k.esToMana > 0 or k.esProtectsMana then tag("eldritch-battery") end
	if k.noMana then tag("blood-magic") end
	if k.noSpirit then tag("nightguard") end
	if k.hollowPalm then tag("hollow-palm") end
	if k.doryaniPrototype then tag("doryani") end
	tag("defence:" .. (defence or "none"))
	for _, a in ipairs(avoidance) do tag(a) end
	for _, s in ipairs(stacks) do tag("stack:" .. s.stat:lower()) end
	tag(damage.kind)
	if damage.overTime then tag("dot") end
	if damage.element ~= null then tag(damage.element:lower()) end
	if damage.crit then tag("crit") end

	local rules = array({})
	for _, s in ipairs(stacks) do
		local word = identityUtil.STAT_WORDS[s.stat]
		rules[#rules + 1] = string.format("The build scales from %s: in PoB, 10%% more %s gives about %.1f%% more damage. Count %s%s as a gain when judging gear and passives.", word, word, s.damage, word, s.need ~= null and " past the requirement" or "")
	end
	if pool == "es" and not k.chaosImmune then
		rules[#rules + 1] = "Energy shield is the main pool (more energy shield than life): judge defensive changes by energy shield before life."
	end
	if lowLife then
		local reason = k.alwaysLowLife and "via unique/condition" or string.format("%d%% of life reserved", math.floor((tonumber(o.LifeReservedPercent) or 0) + 0.5))
		rules[#rules + 1] = string.format("The build runs on low life (%s): \"while on Low Life\" lines apply and \"while on Full Life\" lines never do.", reason)
	end
	if defence and not k.escapeArtist and not k.crimsonPowerPoe2 then
		rules[#rules + 1] = string.format("The build defends with %s: keep bases of that family when replacing a piece unless the user asks to change defences.", identityUtil.words(defence))
	end

	return {
		pool = pool,
		lowLife = lowLife,
		manaFirst = k.manaFirst,
		esToMana = k.esToMana,
		defence = opt(defence),
		evadeChance = layers.evade,
		armourReduction = layers.armour,
		region = opt(region),
		avoidance = avoidance,
		stacks = stacks,
		damage = damage,
		tags = tags,
		rules = rules,
		constraints = constraints,
	}
end

function gearUtil.weakMaxHit(x)
	local s = tonumber(x and x.SecondMinimalMaximumHitTaken) or 0
	if s > 0 then return s end
	return tonumber(x and x.PhysicalMaximumHitTaken) or 0
end

-- Log-ratio gains against the starting build, minus the cost of breaking a
-- constraint. Log ratios keep DPS in the hundreds of thousands and life in
-- the thousands on one scale; the penalties are sized so ten missing points
-- of resistance weigh about the same as a 20% loss of DPS.
function gearUtil.optScore(o, base, w, cfg)
	-- +1 keeps a build that starts at zero (no weapon, no DPS) scoring its
	-- first real number as the large gain it is.
	local function lr(a, b)
		return math.log((math.max(0, a or 0) + 1) / (math.max(0, b or 0) + 1))
	end
	local keys = cfg.keys or {}
	local ks = keys.keySet or {}
	local function pool(x)
		local es = (keys.esProtectsMana and (keys.manaFirst or 0) == 0) and 0 or (x.EnergyShield or 0)
		return (x.Life or 0) + es + (keys.manaPool and (x.Mana or 0) or 0)
	end
	local s = w.dps * lr(gearUtil.optDpsValue(o, cfg.dpsStat), gearUtil.optDpsValue(base, cfg.dpsStat))
		+ w.life * lr(pool(o), pool(base))
		+ w.ehp * lr(o.TotalEHP, base.TotalEHP)
	local baseWeak, curWeak = gearUtil.weakMaxHit(base), gearUtil.weakMaxHit(o)
	if baseWeak > 0 and curWeak > 0 then
		s = s + 0.35 * w.ehp * lr(curWeak, baseWeak)
	end
	for _, st in ipairs(cfg.identity and cfg.identity.stacks or {}) do
		local bVal, cVal = tonumber(base[st.stat]) or 0, tonumber(o[st.stat]) or 0
		if bVal > 0 then
			s = s + 0.15 * w.dps * lr(cVal, bVal)
		end
	end
	if (base.TotalEHP or 0) > 0 then
		local maxDrop = cfg.maxEhpDrop
		if maxDrop == nil and w.ehp >= w.dps then maxDrop = 5 end
		if type(maxDrop) == "number" and maxDrop < 100 then
			local floor = 1 - math.max(0, maxDrop) / 100
			local kept = (o.TotalEHP or 0) / base.TotalEHP
			if kept < floor then s = s - (floor - kept) * 50 end
		end
	end
	if keys.chaosImmune and (base.EnergyShield or 0) > 0 and w.ehp >= w.dps then
		local keptEs = (o.EnergyShield or 0) / base.EnergyShield
		if keptEs < 0.9 then s = s - (0.9 - keptEs) * 20 end
	end
	if ks["Precise Technique"] and not keys.chaosImmune then
		if (base.Accuracy or 0) > (base.Life or 0) and (o.Accuracy or 0) <= (o.Life or 0) then
			s = s - 5.0
		end
	end
	if ks["Ghost Dance"] and (o.EnergyShield or 0) > (o.Evasion or 0) and (o.EnergyShield or 0) > 100 then
		s = s - 0.25 * lr(o.EnergyShield, math.max(1, o.Evasion or 1))
	end
	if (ks["Divine Shield"] or ks["Scarred Faith"]) and (o.EnergyShield or 0) > (o.Armour or 0) and (o.EnergyShield or 0) > 100 then
		s = s - 0.25 * lr(o.EnergyShield, math.max(1, o.Armour or 1))
	end
	if keys.doryaniPrototype then
		local deltaLit = (o.LightningResist or 0) - (base.LightningResist or 0)
		if deltaLit > 0 then s = s - deltaLit * 0.04 end
	end
	for _, elem in ipairs({ "Fire", "Cold", "Lightning" }) do
		local ri = keys.resists and keys.resists[elem]
		if not (ri and (ri.skip or ri.dotOnly)) then
			local cap = math.min(cfg.resist, ri and ri.max or cfg.resist)
			local v = o[elem .. "Resist"] or 0
			if v < cap then s = s - (cap - v) * 0.02 end
		end
	end
	local chaosInfo = keys.resists and keys.resists.Chaos
	if not keys.chaosImmune and not (chaosInfo and chaosInfo.skip) then
		local chaos = o.ChaosResist or 0
		local eleToChaos = (keys.eleToChaos or 0) >= 25
		local chaosTarget = eleToChaos and math.max(cfg.chaos, math.min(75, chaosInfo and chaosInfo.max or 75)) or cfg.chaos
		if chaos < chaosTarget then s = s - (chaosTarget - chaos) * (eleToChaos and 0.02 or 0.01) end
	end
	if cfg.keepAttributes ~= false and not keys.ignoreAttrReq then
		local attrs = keys.omniReq and { "Omni", "Str", "Dex", "Int" } or { "Str", "Dex", "Int" }
		for _, a in ipairs(attrs) do
			local have, need = o[a] or 0, o["Req" .. a] or 0
			if have < need then s = s - (need - have) * 0.05 end
		end
	end
	if (cfg.moveSpeed or 0) > 0 then
		local ms = o.MovementSpeedMod or 1
		if ms < cfg.moveSpeed then s = s - (cfg.moveSpeed - ms) * 2 end
	end
	if IS_POE2 and cfg.keepSpirit and not keys.noSpirit then
		local unres = o.SpiritUnreserved or 0
		if unres < 0 then s = s + unres * 0.08 end
		local baseSp, curSp = base.Spirit or 0, o.Spirit or 0
		if curSp < baseSp then s = s - (baseSp - curSp) * 0.05 end
	end
	if not IS_POE2 and cfg.capSuppression then
		local sup = math.min(100, o.SpellSuppressionChance or 0)
		if sup < 100 then s = s - (100 - sup) * 0.025 end
	end
	return s
end

function gearUtil.optProgress(done, total, slot, note)
	if gearUtil.gearOpt then
		local prev = gearUtil.gearOpt.progress or {}
		gearUtil.gearOpt.progress = { done = done or prev.done or 0, total = total or prev.total or 0, slot = opt(slot), note = note or "" }
	end
end

-- Choosing a base for an empty slot, from the build alone: the defence type
-- from the character's attributes, the weapon type from the main skill, a
-- shield when a skill needs one or Giant's Blood allows one, and within a
-- family the best base the character's level can wear.

gearUtil.JEWELLERY_PREFERENCE = IS_POE2 and {
	Amulet = { "Stellar Amulet", "Solar Amulet", "Lunar Amulet", "Bloodstone Amulet", "Amber Amulet" },
	["Ring 1"] = { "Ruby Ring", "Iron Ring" },
	["Ring 2"] = { "Sapphire Ring", "Topaz Ring", "Iron Ring" },
	["Ring 3"] = { "Topaz Ring", "Iron Ring" },
	Belt = { "Heavy Belt", "Plate Belt", "Wide Belt", "Linen Belt" },
} or {
	Amulet = { "Onyx Amulet", "Citrine Amulet", "Amber Amulet", "Jade Amulet", "Lapis Amulet" },
	["Ring 1"] = { "Diamond Ring", "Ruby Ring", "Iron Ring" },
	["Ring 2"] = { "Sapphire Ring", "Topaz Ring", "Iron Ring" },
	["Ring 3"] = { "Topaz Ring", "Iron Ring" },
	Belt = { "Stygian Vise", "Leather Belt", "Heavy Belt" },
}
-- The weapon family to try when the main skill does not say.
gearUtil.DEFAULT_WEAPON_TYPES = IS_POE2 and { "Two Hand Mace", "One Hand Mace" } or { "Two Handed Mace", "One Handed Mace" }

function gearUtil.defenceProfile(o)
	local str, dex, int = o.Str or 0, o.Dex or 0, o.Int or 0
	local ranked = { { "Armour", str }, { "Evasion", dex }, { "Energy Shield", int } }
	table.sort(ranked, function(a, b) return a[2] > b[2] end)
	-- A second attribute close behind the first means the tree straddles two
	-- kinds of defence and a hybrid base fits better than a pure one.
	if ranked[2][2] >= ranked[1][2] * 0.75 and ranked[2][2] > 20 then
		local pair = { ranked[1][1], ranked[2][1] }
		local order = { Armour = 1, Evasion = 2, ["Energy Shield"] = 3 }
		table.sort(pair, function(a, b) return order[a] < order[b] end)
		return pair[1] .. "/" .. pair[2]
	end
	return ranked[1][1]
end

-- Runeforged variants are a mapping-tier version of each base; a campaign
-- character does not find them, so the picker ignores them before 70.
function gearUtil.campaignBase(e, level)
	return level >= 70 or not e.name:find("^Runeforged ")
end

gearUtil.SHIELD_LISTS = IS_POE2 and {
	Armour = "Tower Shield: Armour",
	Evasion = "Buckler: Evasion",
	["Armour/Evasion"] = "Targe: Armour/Evasion",
	["Armour/Energy Shield"] = "Crest Shield: Armour/Energy Shield",
} or {}

function gearUtil.bestArmourBase(listName, level)
	local best, bestVal
	for _, e in ipairs(data.itemBaseLists[listName] or {}) do
		local b = e.base
		local req = (gearUtil.campaignBase(e, level) and b.req and b.req.level) or 999
		local a = b.armour or {}
		local val = (a.Armour or 0) + (a.Evasion or 0) + (a.EnergyShield or 0)
		if req <= level and val > 0 and (not best or val > bestVal) then best, bestVal = e, val end
	end
	return best
end

gearUtil.IDENTITY_PROFILE_MAP = {
	armour = "Armour",
	evasion = "Evasion",
	es = "Energy Shield",
	["armour/evasion"] = "Armour/Evasion",
	["armour/es"] = "Armour/Energy Shield",
	["evasion/es"] = "Evasion/Energy Shield",
}

function gearUtil.identityDefenceProfile(id, keys, slotName, o)
	if keys then
		if keys.escapeArtist then
			if slotName == "Helmet" then return "Energy Shield" end
			if slotName == "Body Armour" then return "Evasion" end
		end
		if keys.crimsonPowerPoe2 and slotName == "Body Armour" then return "Energy Shield" end
		if keys.cannotGainSpiritFromEquipment and slotName == "Body Armour" then return "Evasion/Energy Shield" end
		if keys.hollowPalm then return "Evasion/Energy Shield" end
	end
	if id then
		if id.defence and id.defence ~= null and gearUtil.IDENTITY_PROFILE_MAP[id.defence] then
			return gearUtil.IDENTITY_PROFILE_MAP[id.defence]
		end
		if id.pool == "es" then return "Energy Shield" end
		if id.region and id.region ~= null and gearUtil.IDENTITY_PROFILE_MAP[id.region] then
			return gearUtil.IDENTITY_PROFILE_MAP[id.region]
		end
	end
	return gearUtil.defenceProfile(o)
end

gearUtil.CASTER_WEAPON_TYPES = {
	Wand = true,
	Staff = true,
	Sceptre = true,
	Focus = true,
	["Rune Dagger"] = true,
}

function gearUtil.bestWeaponBase(typeName, level, dmgKind, isCrit)
	local best, bestVal
	local caster = dmgKind == "spell" or dmgKind == "minion" or gearUtil.CASTER_WEAPON_TYPES[typeName] == true
	for _, e in ipairs(data.itemBaseLists[typeName] or {}) do
		local b = e.base
		local req = (gearUtil.campaignBase(e, level) and b.req and b.req.level) or 999
		if req <= level then
			local w = b.weapon
			local val
			if caster then
				local imp = (b.implicit or ""):lower()
				local bonus = (dmgKind == "minion" and (imp:find("minion", 1, true) or imp:find("spirit", 1, true))) and 20
					or (dmgKind == "spell" and (imp:find("spell", 1, true) or imp:find("cast", 1, true) or imp:find("critical", 1, true) or imp:find("elemental", 1, true))) and 10
					or 0
				val = req * 10 + bonus
			elseif w then
				local dps = ((w.PhysicalMin or 0) + (w.PhysicalMax or 0)) / 2 * (w.AttackRateBase or 1)
				val = isCrit and (dps * (1 + (w.CritChanceBase or 5) / 25)) or dps
			end
			if val and (not best or val > bestVal) then best, bestVal = e, val end
		end
	end
	return best
end

function gearUtil.mainSkillWeaponTypes()
	local group = build.skillsTab.socketGroupList[build.mainSocketGroup or 1]
	if not group then return nil end
	for _, gem in ipairs(group.gemList) do
		local gd = gem.gemData
		if gd and gd.grantedEffect and not gd.grantedEffect.support then
			if gd.weaponRequirements and gd.weaponRequirements ~= "" then
				local types = {}
				for t in gd.weaponRequirements:gmatch("[^,]+") do types[#types + 1] = t:gsub("^%s+", ""):gsub("%s+$", "") end
				return types
			end
			-- PoE1 skills carry a weaponTypes set instead.
			if type(gd.grantedEffect.weaponTypes) == "table" then
				local types = {}
				for t, on in pairs(gd.grantedEffect.weaponTypes) do
					if on and data.weaponTypeInfo[t] then types[#types + 1] = t end
				end
				table.sort(types)
				if #types > 0 then return types end
			end
			return nil
		end
	end
	return nil
end

function gearUtil.buildWantsShield()
	for _, group in ipairs(build.skillsTab.socketGroupList) do
		for _, gem in ipairs(group.gemList) do
			local gd = gem.gemData
			if gd and gd.weaponRequirements and gd.weaponRequirements:lower():find("shield", 1, true) then return true end
			if gd and gd.name and gd.name:lower():find("shield", 1, true) then return true end
		end
	end
	return false
end

function gearUtil.hasGiantsBlood()
	local env = build.calcsTab and build.calcsTab.mainEnv
	local ok, flag = pcall(function() return env.modDB:Flag(nil, "GiantsBlood") end)
	return ok and flag == true
end

-- Returns entry, itemType, reason; or nil, reason when the slot should stay empty.
function gearUtil.pickBaseForSlot(slotName, level, o, defenceOverride, cfg)
	local keys = cfg and cfg.keys or nil
	local id = cfg and cfg.identity or nil
	local dmg = id and id.damage or nil
	local dmgKind = dmg and dmg.kind or nil
	local isCrit = dmg and dmg.crit == true
	local profile = (defenceOverride and defenceOverride ~= "auto" and defenceOverride ~= "any") and defenceOverride or gearUtil.identityDefenceProfile(id, keys, slotName, o)
	local family = ({ Helmet = "Helmet", ["Body Armour"] = "Body Armour", Gloves = "Gloves", Boots = "Boots" })[slotName]
	if family then
		if slotName == "Body Armour" and keys and keys.smithMasterwork then
			return nil, "kept Normal for Smith's Masterwork"
		end
		local listName = family .. ": " .. profile
		local e = gearUtil.bestArmourBase(listName, level) or gearUtil.bestArmourBase(family .. ": Armour", level)
		if not e then return nil, "no " .. listName .. " base at level " .. level end
		return e, listName, string.format("best %s at level %d", listName, level)
	end
	if slotName == "Weapon 1" then
		if keys and keys.hollowPalm then return nil, "kept empty for Hollow Palm Technique" end
		local allowed = gearUtil.mainSkillWeaponTypes()
		local fallback = gearUtil.DEFAULT_WEAPON_TYPES
		if not allowed then
			if dmgKind == "minion" then
				fallback = IS_POE2 and { "Sceptre", "Wand" } or { "Wand", "Sceptre" }
			elseif dmgKind == "spell" then
				fallback = IS_POE2 and { "Wand", "Staff" } or { "Wand", "Rune Dagger", "Sceptre", "Staff" }
			end
		end
		local twoHanded = {}
		local oneHanded = {}
		for _, t in ipairs(allowed or fallback) do
			local info = data.weaponTypeInfo[t]
			if info then
				if info.oneHand then oneHanded[#oneHanded + 1] = t else twoHanded[#twoHanded + 1] = t end
			end
		end
		local wantShield = gearUtil.buildWantsShield()
		local preferOneHand = (wantShield and not gearUtil.hasGiantsBlood()) or dmgKind == "spell" or dmgKind == "minion"
		local order = {}
		if preferOneHand then
			for _, t in ipairs(oneHanded) do order[#order + 1] = t end
			for _, t in ipairs(twoHanded) do order[#order + 1] = t end
		else
			for _, t in ipairs(twoHanded) do order[#order + 1] = t end
			for _, t in ipairs(oneHanded) do order[#order + 1] = t end
		end
		for _, t in ipairs(order) do
			local e = gearUtil.bestWeaponBase(t, level, dmgKind, isCrit)
			if e then return e, t, string.format("%s for %s at level %d", t, allowed and "the main skill" or (dmgKind or "the class"), level) end
		end
		return nil, "no weapon base for the main skill at level " .. level
	end
	if slotName == "Weapon 2" then
		if keys and keys.hollowPalm then return nil, "kept empty for Hollow Palm Technique" end
		local w1 = build.itemsTab.slots["Weapon 1"]
		local w1Item = w1 and w1.selItemId and w1.selItemId ~= 0 and build.itemsTab.items[w1.selItemId] or nil
		local w1Type = w1Item and w1Item.base and w1Item.base.type or nil
		if w1Type == "Bow" then
			if keys and keys.arcaneArchery then
				local e = gearUtil.bestWeaponBase("Wand", level, dmgKind, isCrit)
				if e then return e, "Wand", string.format("Wand for Arcane Archery at level %d", level) end
			end
			local e = gearUtil.bestWeaponBase("Quiver", level, dmgKind, isCrit)
			if e then return e, "Quiver", string.format("Quiver for Bow at level %d", level) end
			return nil, "no Quiver base at level " .. level
		end
		if w1Type == "Talisman" and keys and keys.lordOfTheWilds then
			local e = gearUtil.bestWeaponBase("Sceptre", level, "minion", false)
			if e then return e, "Sceptre", string.format("Sceptre for Lord of the Wilds at level %d", level) end
		end
		local w1TwoHanded = w1Type and not (data.weaponTypeInfo[w1Type] or {}).oneHand
		if w1TwoHanded and not gearUtil.hasGiantsBlood() then return nil, "two-handed weapon in Weapon 1" end
		if IS_POE2 and dmgKind == "spell" and not gearUtil.buildWantsShield() and w1Item and not w1TwoHanded then
			local e = gearUtil.bestArmourBase("Focus", level)
			if e then return e, "Focus", string.format("Focus for spell caster at level %d", level) end
		end
		if not (gearUtil.buildWantsShield() or gearUtil.hasGiantsBlood() or (w1Item and not w1TwoHanded)) then return nil, "no skill needs a shield" end
		local listName = gearUtil.SHIELD_LISTS[profile] or "Shield: " .. profile
		local e = gearUtil.bestArmourBase(listName, level)
		if not e then
			listName = gearUtil.SHIELD_LISTS.Armour or "Shield: Armour"
			e = gearUtil.bestArmourBase(listName, level)
		end
		if not e then return nil, "no shield base at level " .. level end
		return e, listName, string.format("shield, %s at level %d", gearUtil.hasGiantsBlood() and "Giant's Blood" or "one free hand", level)
	end
	local prefs = gearUtil.JEWELLERY_PREFERENCE[slotName]
	if prefs then
		local family = slotName:match("^Ring") and "Ring" or slotName
		for _, name in ipairs(prefs) do
			for _, e in ipairs(data.itemBaseLists[family] or {}) do
				if e.name == name and (e.base.req and e.base.req.level or 0) <= level then
					return e, family, string.format("%s at level %d", name, level)
				end
			end
		end
		return nil, "no " .. family .. " base at level " .. level
	end
	return nil, "slot is not optimized"
end

gearUtil.NATIVE_STATS = { Life = true, EnergyShield = true, Mana = true, Armour = true, Evasion = true, Str = true, Dex = true, Int = true, Ward = true, Accuracy = true, Spirit = IS_POE2 or nil }

-- Whether the native engine calculates every stat this run's score reads.
function gearUtil.nativeScoring(cfg)
	if not (gearUtil.gearOpt and gearUtil.gearOpt.native) then return false end
	if cfg.dpsStat ~= "CombinedDPS" and cfg.dpsStat ~= "FullDPS" then return false end
	for _, st in ipairs(cfg.identity and cfg.identity.stacks or {}) do
		if not gearUtil.NATIVE_STATS[st.stat] then return false end
	end
	return not (cfg.keys and cfg.keys.omniReq)
end

-- PoB's output for the item so far, moved by what the native engine says a candidate changes.
function gearUtil.movedOutput(reference, from, to)
	local function moved(own, a, b)
		local out = copyTable(own, true)
		for stat, value in pairs(b) do
			local was, now = own[stat], a[stat]
			if type(was) == "number" and type(now) == "number" then
				if stat:find("Resist$") or was <= 0 or now <= 0 then out[stat] = was + value - now else out[stat] = was * value / now end
			elseif was == nil then
				out[stat] = value
			end
		end
		return out
	end
	local out = moved(reference, from.player, to.player)
	if reference.SpiritUnreserved then out.SpiritUnreserved = reference.SpiritUnreserved + (out.Spirit or 0) - (reference.Spirit or 0) end
	if reference.Minion then out.Minion = moved(reference.Minion, from.minion, to.minion) end
	return out
end

gearUtil.CONFIRMED = 4

-- The candidates PoB should confirm: the best few by native score and those it cannot score. nil when PoB must score them all.
function gearUtil.likelyBest(item, slotName, fullDps, reference, eachCandidate, score, bestScore)
	item:Craft()
	local items, fams = array({ item:BuildRaw() }), {}
	eachCandidate(function(fam)
		item:Craft()
		items[#items + 1] = item:BuildRaw()
		fams[#fams + 1] = fam
	end)
	if #fams <= gearUtil.CONFIRMED then return nil end
	local results = coroutine.yield({ slot = slotName, items = items, fullDps = fullDps })
	if not results or type(results[1]) ~= "table" then return nil end
	local likely, ranked = { scored = #fams }, {}
	for i, fam in ipairs(fams) do
		local result = results[i + 1]
		-- The native engine does not calculate attribute requirements.
		if type(result) == "table" and not (fam.label or ""):lower():find("requirement", 1, true) then
			ranked[#ranked + 1] = { fam = fam, index = i, score = score(gearUtil.movedOutput(reference, results[1], result), fam) }
		else
			likely[fam] = true
		end
	end
	table.sort(ranked, function(a, b)
		if a.score ~= b.score then return a.score > b.score end
		return a.index < b.index
	end)
	if not ranked[1] or ranked[1].score <= bestScore + 1e-9 then return nil end
	for i = 1, math.min(gearUtil.CONFIRMED, #ranked) do likely[ranked[i].fam] = true end
	return likely
end

function gearUtil.optimiseSlot(slotName, cfg, w, base, itemLevel, range, title)
	local slot = build.itemsTab.slots[slotName]
	if not slot or not itemUtil.slotAvailable(slot) then return nil, "no such slot" end
	local keys = cfg.keys or {}
	if keys.hollowPalm and (slotName == "Weapon 1" or slotName == "Weapon 2") then
		return nil, "kept empty for Hollow Palm Technique"
	end
	if keys.smithMasterwork and slotName == "Body Armour" then
		return nil, "kept Normal for Smith's Masterwork"
	end
	local current = slot.selItemId and slot.selItemId ~= 0 and build.itemsTab.items[slot.selItemId] or nil
	local entry, itemType, baseReason
	local wanted = cfg.bases and cfg.bases[slotName]
	if wanted then
		local wantType = type(wanted) == "table" and wanted.type or (current and current.base.type) or slotName
		local wantName = type(wanted) == "table" and wanted.name or wanted
		entry, itemType = itemUtil.findBase(wantType, wantName)
	elseif current then
		if (current.rarity == "UNIQUE" or current.rarity == "RELIC") and not cfg.replaceUniques then return nil, "unique kept" end
		local ok, e, t = pcall(itemUtil.findBase, current.base.type, current.base.id or current.baseName)
		if not ok then
			if cfg.replaceUniques then
				local pe, pt, why = gearUtil.pickBaseForSlot(slotName, build.characterLevel or 1, build.calcsTab.mainOutput or {}, cfg.defenceProfile, cfg)
				if not pe then return nil, pt end
				entry, itemType, baseReason = pe, pt, why
			else
				return nil, "base not found: " .. tostring(e)
			end
		else
			entry, itemType = e, t
		end
	else
		local e, t, why = gearUtil.pickBaseForSlot(slotName, build.characterLevel or 1, build.calcsTab.mainOutput or {}, cfg.defenceProfile, cfg)
		if not e then return nil, t end
		entry, itemType, baseReason = e, t, why
	end
	local item = itemUtil.makeCraftedItem(entry, "RARE", title, range)
	if not item.affixes then return nil, "base takes no affixes" end
	item.itemLevel = itemLevel
	-- Runes carry over when the base is unchanged: the same sockets, the same
	-- rules for what fits.
	if current and current.runes and item.itemSocketCount and item.itemSocketCount > 0 and current.baseName == entry.name then
		for i = 1, item.itemSocketCount do item.runes[i] = current.runes[i] or "None" end
		item:UpdateRunes()
	end
	-- Carry over what the player can put on the new item again.
	local carried = array({})
	local implicitText = entry.base.implicit
	if current then
		for _, l in ipairs(current.enchantModLines or {}) do
			item.enchantModLines[#item.enchantModLines + 1] = copyTable(l, true)
			carried[#carried + 1] = l.line
		end
		if not IS_POE2 then
			for _, inf in ipairs(itemLib.influenceInfo.all) do item[inf.key] = current[inf.key] end
			-- Imports do not tag Eldritch implicits; the item's Exarch or Eater flag says they are.
			if current.cleansing or current.tangle then
				implicitText = nil
				item.implicitModLines = {}
				for _, l in ipairs(current.implicitModLines or {}) do
					item.implicitModLines[#item.implicitModLines + 1] = copyTable(l, true)
					carried[#carried + 1] = l.line
				end
			end
			local sockets = {}
			for _, s in ipairs(current.sockets or {}) do
				if s.color ~= "A" then sockets[#sockets + 1] = { color = s.color, group = s.group } end
			end
			if #sockets > 0 and #sockets <= (entry.base.socketLimit or 0) then item.sockets = sockets end
		end
	end
	-- PoB leaves a new PoE1 item at 0 quality; anything worn is at 20.
	if not IS_POE2 and (entry.base.armour or entry.base.weapon) then item.quality = 20 end
	item:BuildAndParseRaw()
	-- An abyssal socket mod rewrites the socket list, and removing the mod does not undo it.
	local baseSockets = copyTable(item.sockets or {})
	local pools = {
		prefixes = itemUtil.affixPool(item, itemLevel, "Prefix", nil),
		suffixes = itemUtil.affixPool(item, itemLevel, "Suffix", nil),
	}
	local profile = (cfg.defenceProfile and cfg.defenceProfile ~= "auto") and cfg.defenceProfile or gearUtil.identityDefenceProfile(cfg.identity, keys, slotName, base)
	if (keys.evasionToArmour or 0) > 0 and (profile == "Armour" or profile == "Evasion") then profile = "Armour/Evasion" end
	local unwanted = {}
	if profile ~= "any" then
		local wantArmour = profile:find("Armour", 1, true) ~= nil
		local wantEv = profile:find("Evasion", 1, true) ~= nil
		local wantEs = profile:find("Energy Shield", 1, true) ~= nil
		if not wantEv then unwanted[#unwanted + 1] = "evasion" end
		if not wantEs then unwanted[#unwanted + 1] = "energyshield" end
		if not wantArmour then unwanted[#unwanted + 1] = "armour" end
	end
	if (base.Mana or 0) <= 0 or keys.noMana then unwanted[#unwanted + 1] = "mana" end
	if keys.noEs then unwanted[#unwanted + 1] = "energyshield" end
	if keys.cannotEvade and (keys.evasionToArmour or 0) == 0 then unwanted[#unwanted + 1] = "evasion" end
	local function deadByConstraint(g, lbl)
		if keys.chaosImmune then
			if g:find("chaosresistance", 1, true) and not g:find("all", 1, true) then return true end
			if IS_POE2 and g:find("bleed", 1, true) and lbl:find("avoid", 1, true) then return true end
			if (keys.lifeToEs or 0) <= 0 and g:find("life", 1, true) then
				local keepLife = (keys.zealotsOath and (g:find("regen", 1, true) or lbl:find("regenerate", 1, true)))
					or (keys.lifeLeechToEs and g:find("leech", 1, true))
				if not keepLife then
					local mixed = false
					for _, other in ipairs({ "minion", "allies", "nolife", "beforelife", "energyshield", "armour", "evasion", "mana", "spirit" }) do
						if g:find(other, 1, true) then mixed = true; break end
					end
					if not mixed then return true end
				end
			end
		end
		if keys.noEsRecharge and (g:find("energyshieldrecharge", 1, true) or g:find("energyshielddelay", 1, true)) then return true end
		if keys.noLifeRecoveryOutsideLeech and (g:find("liferegen", 1, true) or g:find("liferecoup", 1, true)) then return true end
		if keys.neverCrit and (g:find("critical", 1, true) or lbl:find("critical", 1, true)) then return true end
		if keys.noExtraCritDamage and keys.keySet and keys.keySet["Elemental Overload"] and (g:find("criticalstrikemultiplier", 1, true) or g:find("criticaldamage", 1, true)) then return true end
		if (keys.noSpirit or keys.cannotGainSpiritFromEquipment) and g:find("spirit", 1, true) then return true end
		if keys.doryaniPrototype and g:find("lightningresistance", 1, true) and not g:find("all", 1, true) then return true end
		return false
	end
	local blockMods = cfg.blockMods or {}
	local requireMods = cfg.requireMods or {}
	for _, t in ipairs({ "prefixes", "suffixes" }) do
		local kept = array({})
		for _, fam in ipairs(pools[t]) do
			local g = (fam.group or ""):lower():gsub("physicaldamagereductionrating", "armour")
			local lbl = (fam.label or ""):lower()
			local drop = deadByConstraint(g, lbl) or (item.affixes[fam.modId].affix or ""):find("^Elevated") ~= nil
			local preferred = false
			for _, rk in ipairs(requireMods) do
				if gearUtil.affixMatches(rk, fam) then preferred, cfg.matchedMods[rk] = true, true end
			end
			for _, u in ipairs(unwanted) do
				if not preferred and g:find(u, 1, true) and not g:find("applies", 1, true) then drop = true end
			end
			for _, bk in ipairs(blockMods) do
				if gearUtil.affixMatches(bk, fam) then drop, cfg.matchedMods[bk] = true, true end
			end
			if not drop then kept[#kept + 1] = fam end
		end
		pools[t] = kept
	end
	local limits = {
		prefixes = item.prefixes.limit or (item.affixLimit / 2),
		suffixes = item.suffixes.limit or (item.affixLimit / 2),
	}
	local calcFunc = build.calcsTab:GetMiscCalculator()
	local useFullDPS = cfg.dpsStat == "FullDPS"
	local function evalRaw(arg)
		if useFullDPS then return calcFunc(arg, true) end
		return withoutFullDPS(calcFunc, arg, false)
	end
	local function evaluate()
		item.sockets = copyTable(baseSockets)
		item:Craft()
		item:BuildAndParseRaw()
		return evalRaw({ repSlotName = slotName, repItem = item })
	end
	-- Craft() reads every slot up to the limit, so empty ones hold "None".
	for _, t in ipairs({ "prefixes", "suffixes" }) do
		for i = 1, limits[t] do item[t][i] = { modId = "None" } end
	end
	local used, chosen = {}, { prefixes = {}, suffixes = {} }
	local tags = {}
	local satisfiedReq = {}
	local function take(fam)
		M._affix.use(used, item.affixes[fam.modId], fam.modId)
		for _, tag in ipairs(item.affixes[fam.modId].tags or {}) do tags[tag] = true end
		for _, rk in ipairs(requireMods) do
			if gearUtil.affixMatches(rk, fam) then satisfiedReq[rk] = true end
		end
	end
	local function reqBonus(fam)
		local bonus = 0
		for _, rk in ipairs(requireMods) do
			if not satisfiedReq[rk] and gearUtil.affixMatches(rk, fam) then bonus = bonus + gearUtil.PREFERRED_MOD_SCORE end
		end
		return bonus
	end
	-- How much better the new item covers the preferred mods than the current one.
	local function preferredGain()
		local gain = 0
		for _, rk in ipairs(requireMods) do
			if satisfiedReq[rk] then gain = gain + gearUtil.PREFERRED_MOD_SCORE end
			for _, line in ipairs(current and current.explicitModLines or {}) do
				if gearUtil.modMatches(rk, line.line) then
					gain = gain - gearUtil.PREFERRED_MOD_SCORE
					break
				end
			end
		end
		return gain
	end
	if slotName == "Boots" and (cfg.moveSpeed or 0) > 0 then
		for _, fam in ipairs(pools.prefixes) do
			if fam.group == "MovementVelocity" then
				chosen.prefixes[1] = fam
				take(fam)
				item.prefixes[1] = { modId = fam.modId, range = range }
				break
			end
		end
	end
	local reference = evaluate()
	local bestScore = gearUtil.optScore(reference, base, w, cfg)
	local bestOutput = nil
	local native = gearUtil.nativeScoring(cfg)
	local steps = limits.prefixes + limits.suffixes
	local evals = 0
	for step = 1, steps do
		local best, bestType, bestOut, bestRawScore = nil, nil, nil, nil
		local bestPickScore = bestScore
		local likely
		if native then
			likely = gearUtil.likelyBest(item, slotName, useFullDPS, reference, function(visit)
				for _, t in ipairs({ "prefixes", "suffixes" }) do
					local n = #chosen[t]
					for _, fam in ipairs(n < limits[t] and pools[t] or {}) do
						if not M._affix.blocked(used, item.affixes[fam.modId], fam.modId) and item:GetModSpawnWeight(item.affixes[fam.modId], tags) > 0 then
							item[t][n + 1] = { modId = fam.modId, range = range }
							item.sockets = copyTable(baseSockets)
							visit(fam)
							item[t][n + 1] = { modId = "None" }
						end
					end
				end
			end, function(out, fam) return gearUtil.optScore(out, base, w, cfg) + reqBonus(fam) end, bestScore)
			evals = evals + (likely and likely.scored or 0)
			gearUtil.optProgress(nil, nil, slotName, string.format("%s: affix %d of %d, %d candidates scored", slotName, step, steps, evals))
		end
		for _, t in ipairs({ "prefixes", "suffixes" }) do
			local n = #chosen[t]
			if n < limits[t] then
				for _, fam in ipairs(pools[t]) do
					if (not likely or likely[fam]) and not M._affix.blocked(used, item.affixes[fam.modId], fam.modId) and item:GetModSpawnWeight(item.affixes[fam.modId], tags) > 0 then
						item[t][n + 1] = { modId = fam.modId, range = range }
						local out = evaluate()
						if not likely then evals = evals + 1 end
						local rawSc = gearUtil.optScore(out, base, w, cfg)
						local sc = rawSc + reqBonus(fam)
						if sc > bestPickScore + 1e-9 then best, bestType, bestPickScore, bestRawScore, bestOut = fam, t, sc, rawSc, out end
						item[t][n + 1] = { modId = "None" }
						if evals % 8 == 0 then
							gearUtil.optProgress(nil, nil, slotName, string.format("%s: affix %d of %d, %d candidates scored", slotName, step, steps, evals))
							coroutine.yield()
						end
					end
				end
			end
		end
		if not best then break end
		chosen[bestType][#chosen[bestType] + 1] = best
		take(best)
		item[bestType][#chosen[bestType]] = { modId = best.modId, range = range }
		bestScore = bestRawScore
		bestOutput = bestOut
		reference = bestOut
	end
	if #chosen.prefixes + #chosen.suffixes == 0 then return nil, "no affix improved the build" end
	-- The search starts from an empty base, so it must also beat the current item.
	local gain = preferredGain()
	if current and bestScore + gain <= gearUtil.optScore(evalRaw({}), base, w, cfg) + 1e-9 then
		return nil, "the current item scores higher"
	end
	item.sockets = copyTable(baseSockets)
	item:Craft()
	item:BuildAndParseRaw()
	local lines = array({})
	for _, m in ipairs(item.explicitModLines) do lines[#lines + 1] = m.line end
	local affixes = array({})
	-- What to look for in game: the mod lines without their numbers, since
	-- a player shops by line, and the tier they find is what it is.
	local lookFor = array({})
	local seenLine = {}
	for _, t in ipairs({ "prefixes", "suffixes" }) do
		for _, fam in ipairs(chosen[t]) do
			affixes[#affixes + 1] = { slot = t == "prefixes" and "Prefix" or "Suffix", group = fam.group, modId = fam.modId, text = fam.label }
			for line in fam.label:gmatch("[^/]+") do
				local plain = line
					:gsub("%(?[%d%.]+%-?[%d%.]*%)?%%?%s+to%s+%(?[%d%.]+%-?[%d%.]*%)?%%?", "")
					:gsub("[%+%-]?%(?[%d%.]+%-?[%d%.]*%)?%%?", "")
					:gsub("^%s*to%s+", ""):gsub("%s+", " "):gsub("^%s+", ""):gsub("%s+$", "")
				if plain ~= "" and not seenLine[plain:lower()] then
					seenLine[plain:lower()] = true
					lookFor[#lookFor + 1] = plain
				end
			end
		end
	end
	return {
		slot = slotName,
		base = entry.name,
		type = itemType,
		title = title,
		replaces = current and current.name or null,
		baseReason = opt(baseReason),
		implicit = opt(implicitText),
		carried = carried,
		runes = strArray(item.runes or {}),
		affixes = affixes,
		lookFor = lookFor,
		mods = lines,
		requirements = { level = opt(item.requirements.level), str = opt(item.requirements.str), dex = opt(item.requirements.dex), int = opt(item.requirements.int) },
		raw = item.raw,
		evaluations = evals,
		preferredGain = gain,
		output = bestOutput and gearUtil.optHeadline(bestOutput) or null,
		item = item,
	}
end

function gearUtil.optDelta(before, after)
	local d = {}
	for _, k in ipairs(gearUtil.OPT_HEADLINE) do
		local x, y = before[k] or 0, after[k] or 0
		if math.abs(y - x) > 1e-6 then d[k] = math.floor((y - x) * 100 + 0.5) / 100 end
	end
	return d
end

-- PoB unequips charms for good when the charm limit drops, which a trial item or loadout must not do.
function itemUtil.holdCharms(hold)
	if IS_POE2 then build.itemsTab.ReconcileCharmSlots = hold and function() return false end or nil end
end

-- A swapped item takes the jewels in its abyssal sockets with it, and PoB drops the skill it granted.
function gearUtil.holdGear(slots)
	local held = { worn = {}, groups = {}, main = build.mainSocketGroup, calcs = build.calcsTab.input.skill_number }
	for _, name in ipairs(slots) do
		local slot = build.itemsTab.slots[name]
		held.worn[name] = slot and slot.selItemId or 0
		for i, socket in ipairs(slot and slot.abyssalSocketList or {}) do held.worn[socket.slotName] = socket.selItemId or 0 end
	end
	for i, group in ipairs(build.skillsTab.socketGroupList) do held.groups[i] = group end
	return held
end

function gearUtil.wearHeld(held, slotName)
	for name, id in pairs(held.worn) do
		local slot = build.itemsTab.slots[name]
		if slot and (not slotName or name == slotName or slot.parentSlot == build.itemsTab.slots[slotName]) then slot:SetSelItemId(id) end
	end
end

-- Puts dropped item skills back where they were, so the main skill's number still points at it.
function gearUtil.restoreGroups(held)
	local list, current, known = build.skillsTab.socketGroupList, {}, {}
	for i, group in ipairs(list) do current[i], known[group] = group, true end
	wipeTable(list)
	local kept = {}
	for i, group in ipairs(held.groups) do
		if known[group] or group.source then
			list[#list + 1], kept[group] = group, true
			if i == held.main then build.mainSocketGroup = #list end
			if i == held.calcs then build.calcsTab.input.skill_number = #list end
		end
	end
	for _, group in ipairs(current) do
		if not kept[group] and not group.source then list[#list + 1] = group end
	end
end

function gearUtil.restoreGear(held, added)
	gearUtil.wearHeld(held)
	for _, item in ipairs(added) do build.itemsTab:DeleteItem(item, true) end
	build.itemsTab:PopulateSlots()
	gearUtil.restoreGroups(held)
	refresh()
	itemUtil.holdCharms(false)
end

gearUtil.PREFERRED_MOD_SCORE = 0.35
gearUtil.FILLER_WORDS = { to = true, of = true, the = true, total = true }

-- Trade site wording carries "+#%" and "total", which PoB's mod lines do not.
function gearUtil.modMatches(keyword, line, group)
	line = line:lower()
	if keyword == "" then return false end
	if line:find(keyword, 1, true) or (group and group:lower():find(keyword, 1, true)) then return true end
	local words = 0
	for word in keyword:gmatch("%a+") do
		if not gearUtil.FILLER_WORDS[word] then
			words = words + 1
			if #word > 3 then word = word:gsub("s$", "") end
			if not line:find("%f[%a]" .. word) then return false end
		end
	end
	return words > 0
end

function gearUtil.affixMatches(keyword, fam)
	for line in (fam.label or ""):gmatch("[^/]+") do
		if gearUtil.modMatches(keyword, line, fam.group) then return true end
	end
	return false
end

function gearUtil.normKeywords(list)
	local out = {}
	if type(list) == "string" then
		for part in list:gmatch("[^,]+") do
			local s = part:gsub("^%s+", ""):gsub("%s+$", ""):lower()
			if s ~= "" then out[#out + 1] = s end
		end
	elseif type(list) == "table" then
		for _, v in ipairs(list) do
			local s = tostring(v or ""):gsub("^%s+", ""):gsub("%s+$", ""):lower()
			if s ~= "" then out[#out + 1] = s end
		end
	end
	return out
end

-- Runs inside a coroutine; yields for progress.
function gearUtil.runGearOpt(p)
	local w = gearUtil.OPT_PRESETS[p.preset or "balanced"] or gearUtil.OPT_PRESETS.balanced
	if type(p.weights) == "table" then
		w = { dps = tonumber(p.weights.dps) or w.dps, life = tonumber(p.weights.life) or w.life, ehp = tonumber(p.weights.ehp) or w.ehp }
	end
	local optKeys = keystone.profile()
	local cfg = {
		dpsStat = type(p.dpsStat) == "string" and p.dpsStat or "CombinedDPS",
		resist = p.resist ~= nil and (tonumber(p.resist) or 75) or 75,
		chaos = p.chaos ~= nil and (tonumber(p.chaos) or 0) or 0,
		moveSpeed = p.moveSpeed ~= nil and (tonumber(p.moveSpeed) or 0) or 1.0,
		maxEhpDrop = p.maxEhpDrop == false and 100 or (p.maxEhpDrop ~= nil and tonumber(p.maxEhpDrop) or nil),
		defenceProfile = type(p.defenceProfile) == "string" and p.defenceProfile or "auto",
		replaceUniques = p.replaceUniques == true,
		keepAttributes = p.keepAttributes ~= false,
		keepSpirit = p.keepSpirit == true,
		capSuppression = p.capSuppression == true,
		blockMods = gearUtil.normKeywords(p.blockMods),
		requireMods = gearUtil.normKeywords(p.requireMods),
		matchedMods = {},
		bases = type(p.bases) == "table" and p.bases or nil,
		keys = optKeys,
		identity = identityUtil.read(optKeys),
	}
	-- Mods need an item level the character could have found; past 82 (PoE1: 86) nothing
	-- new rolls.
	local itemLevel = tonumber(p.itemLevel) or math.min(IS_POE2 and 82 or 86, build.characterLevel or 86)
	local range = tonumber(p.range)
	if range == nil then range = 1 end
	range = math.max(0, math.min(1, range))
	local slots, unknownSlots = {}, {}
	if type(p.slots) == "table" and #p.slots > 0 then
		for _, s in ipairs(p.slots) do
			local ok, name = pcall(itemUtil.resolveSlotName, s)
			if ok and name then slots[#slots + 1] = name else unknownSlots[#unknownSlots + 1] = tostring(s) end
		end
	else
		local dmgKind = cfg.identity and cfg.identity.damage and cfg.identity.damage.kind
		local w2Wanted = gearUtil.buildWantsShield() or gearUtil.hasGiantsBlood() or optKeys.arcaneArchery or optKeys.lordOfTheWilds or (IS_POE2 and dmgKind == "spell")
		for _, s in ipairs(gearUtil.OPT_SLOTS) do
			local slot = build.itemsTab.slots[s]
			if slot and itemUtil.slotAvailable(slot) then
				local filled = slot.selItemId and slot.selItemId ~= 0
				local blocked = (optKeys.hollowPalm and (s == "Weapon 1" or s == "Weapon 2")) or (optKeys.smithMasterwork and s == "Body Armour")
				if not blocked and (filled or s ~= "Weapon 2" or w2Wanted) then slots[#slots + 1] = s end
			end
		end
	end
	local before = gearUtil.optHeadline(build.calcsTab.mainOutput or {})
	local held = gearUtil.holdGear(slots)
	local added = {}
	if gearUtil.gearOpt then gearUtil.gearOpt.restore = { held = held, added = added, itemsTab = build.itemsTab } end
	itemUtil.holdCharms(true)
	local proposals, skipped = array({}), array({})
	for _, name in ipairs(unknownSlots) do skipped[#skipped + 1] = { slot = name, reason = "not a gear slot" } end
	local ok, err = pcall(function()
		for i, slotName in ipairs(slots) do
			gearUtil.optProgress(i - 1, #slots, slotName, slotName)
			coroutine.yield()
			local stepBefore = gearUtil.optHeadline(build.calcsTab.mainOutput or {})
			local title = (p.titlePrefix or "Optimized") .. " " .. slotName
			local prop, why = gearUtil.optimiseSlot(slotName, cfg, w, before, itemLevel, range, title)
			if prop then
				-- Equip it for the rest of the run so the next slot is scored
				-- against the build as it will be.
				build.itemsTab:AddItem(prop.item, true)
				build.itemsTab.slots[slotName]:SetSelItemId(prop.item.id)
				build.itemsTab:PopulateSlots()
				added[#added + 1] = prop.item
				refresh()
				local after = gearUtil.optHeadline(build.calcsTab.mainOutput or {})
				-- The slot calculator still counts skills the old item grants; equipped, they are gone.
				if gearUtil.optScore(after, before, w, cfg) + prop.preferredGain <= gearUtil.optScore(stepBefore, before, w, cfg) + 1e-9 then
					gearUtil.wearHeld(held, slotName)
					build.itemsTab:PopulateSlots()
					refresh()
					skipped[#skipped + 1] = { slot = slotName, reason = "the current item scores higher once the new one is equipped" }
				else
					prop.delta = gearUtil.optDelta(stepBefore, after)
					prop.output = after
					prop.item, prop.preferredGain = nil, nil
					proposals[#proposals + 1] = prop
				end
			else
				skipped[#skipped + 1] = { slot = slotName, reason = why }
			end
		end
	end)
	local after = gearUtil.optHeadline(build.calcsTab.mainOutput or {})
	-- Put the original gear back; the proposals live on as raw text.
	gearUtil.restoreGear(held, added)
	if gearUtil.gearOpt then gearUtil.gearOpt.restore = nil end
	if not ok then error("gear optimizer failed: " .. tostring(err), 0) end
	gearUtil.optProgress(#slots, #slots, nil, "done")
	local d = gearUtil.optDelta(before, after)
	local parts = {}
	for _, k in ipairs({ "Life", "TotalEHP", "CombinedDPS", "Armour" }) do
		if d[k] then parts[#parts + 1] = string.format("%s %+d", k, math.floor(d[k] + 0.5)) end
	end
	local unmatchedMods = array({})
	for _, list in ipairs({ cfg.requireMods, cfg.blockMods }) do
		for _, keyword in ipairs(list) do
			if not cfg.matchedMods[keyword] then unmatchedMods[#unmatchedMods + 1] = keyword end
		end
	end
	local skippedText = {}
	for _, sk in ipairs(skipped) do skippedText[#skippedText + 1] = sk.slot .. " (" .. sk.reason .. ")" end
	local summary
	if #proposals == 0 then
		summary = "No items proposed. Skipped: " .. table.concat(skippedText, ", ")
	else
		summary = string.format("%d item%s proposed, not equipped yet: %s.", #proposals, #proposals == 1 and "" or "s", #parts > 0 and table.concat(parts, ", ") or "no change")
		if #skippedText > 0 then summary = summary .. " Skipped: " .. table.concat(skippedText, ", ") end
	end
	return {
		summary = summary,
		preset = p.preset or (p.weights and "custom" or "balanced"),
		dpsStat = cfg.dpsStat,
		weights = w,
		itemLevel = itemLevel,
		range = range,
		slots = strArray(slots),
		before = before,
		after = after,
		delta = gearUtil.optDelta(before, after),
		proposals = proposals,
		skipped = skipped,
		unmatchedMods = unmatchedMods,
		score = p.withScore and gearUtil.optScore(after, before, w, cfg) or nil,
	}
end

-- Highest gem level the character can have found: the tier ladder maps a
-- character level to the top uncut gem tier, and PoE2 gem levels match tiers.
function gearUtil.maxGemLevelFor(level)
	local best = 1
	for tier, req in ipairs(gemUtil.GEM_TIER_LEVEL) do
		if req <= level then best = tier end
	end
	return best
end

-- Cap every socketed gem at the level the character could have. Imported
-- planner files carry max-level gems whatever the stage, which inflates
-- attribute requirements and damage at low level.
M.set_gem_levels = function(p)
	ensureBuild()
	p = p or {}
	local level = tonumber(p.level) or build.characterLevel or 1
	local cap = IS_POE2 and gearUtil.maxGemLevelFor(level) or nil
	local changed = array({})
	for gi, group in ipairs(build.skillsTab.socketGroupList) do
		for gemIndex, gem in ipairs(group.gemList) do
			local gd = gem.gemData
			if gd and gd.grantedEffect and (not IS_POE2 or not gd.grantedEffect.support) and not gemUtil.isGenerated(group, gemIndex) then
				local want
				if IS_POE2 then
					want = math.min(cap, gd.naturalMaxLevel or 20)
					if not p.raise and gem.level < want then want = gem.level end
				else
					-- PoE1 gem levels, supports and corrupted 21s included, carry their own requirement; only lower.
					local levels = gd.grantedEffect.levels or {}
					want = gem.level
					if levels[gem.level] and (levels[gem.level].levelRequirement or 0) > level then
						want = 1
						for i = 1, gem.level do
							if levels[i] and (levels[i].levelRequirement or 0) <= level then want = i end
						end
					end
				end
				if gem.level ~= want then
					changed[#changed + 1] = { group = gi, gem = gd.name or gem.nameSpec, from = gem.level, to = want }
					gem.level = want
				end
			end
		end
		build.skillsTab:ProcessSocketGroup(group)
	end
	build.skillsTab:AddUndoState()
	refresh()
	return { level = level, gemLevelCap = opt(cap), changed = changed }
end

M.gear_opt_start = function(p)
	ensureBuild()
	p = p or {}
	M.gear_opt_cancel()
	gearUtil.gearOpt = { progress = { done = 0, total = 0, slot = null, note = "starting" }, result = nil, started = GetTime() }
	gearUtil.gearOpt.co = coroutine.create(function() return gearUtil.runGearOpt(p) end)
	return { done = false, progress = gearUtil.gearOpt.progress }
end

M.gear_opt_step = function(p)
	ensureBuild()
	local run = gearUtil.gearOpt
	if run and run.cancelled then return { done = true, cancelled = true, progress = run.progress } end
	if not run or not run.co then error("no gear optimization is running", 0) end
	local budget = tonumber(p and p.budgetMs) or 150
	local t0 = GetTime()
	run.native = p and p.native == true
	local answer = run.native and type(p.results) == "table" and p.results or nil
	if run.request and run.native and not answer then return { done = false, progress = run.progress, request = run.request } end
	run.request = nil
	while gearUtil.gearOpt.co and coroutine.status(gearUtil.gearOpt.co) ~= "dead" and GetTime() - t0 < budget do
		local ok, res = coroutine.resume(gearUtil.gearOpt.co, answer)
		answer = nil
		if not ok then
			gearUtil.gearOpt.co = nil
			error(tostring(res), 0)
		end
		if type(res) == "table" and coroutine.status(gearUtil.gearOpt.co) ~= "dead" then
			run.request = res
			return { done = false, progress = run.progress, request = res }
		end
		if coroutine.status(gearUtil.gearOpt.co) == "dead" then
			gearUtil.gearOpt.result = res
			gearUtil.gearOpt.result.ms = GetTime() - gearUtil.gearOpt.started
			gearUtil.gearOpt.co = nil
		end
	end
	return { done = gearUtil.gearOpt.co == nil, progress = gearUtil.gearOpt.progress }
end

-- A run stopped part way still has proposals equipped to score later slots.
M.gear_opt_cancel = function()
	local run = gearUtil.gearOpt
	if run and run.co then
		run.co = nil
		run.cancelled = true
		-- A build loaded since then has its own items.
		if run.restore and build and build.itemsTab == run.restore.itemsTab then
			gearUtil.restoreGear(run.restore.held, run.restore.added)
		end
		run.restore = nil
	end
	return { cancelled = true }
end

-- A run works on the open build and puts its old gear and gems back at the end, over anything imported meanwhile.
function gearUtil.endOptimiserRuns()
	M.gear_opt_cancel()
	M.skill_opt_cancel()
end

M.gear_opt_result = function()
	if not gearUtil.gearOpt or not gearUtil.gearOpt.result then error("no gear optimization result", 0) end
	return gearUtil.gearOpt.result
end

-- Blocking form for the CLI and the assistant.
M.optimise_gear = function(p)
	local r = M.gear_opt_start(p)
	while not r.done do
		r = M.gear_opt_step({ budgetMs = 1000 })
	end
	return M.gear_opt_result()
end

gemUtil.skillOpt = nil

function gemUtil.optProgress(done, total, groupName, note)
	if gemUtil.skillOpt then
		local prev = gemUtil.skillOpt.progress or {}
		gemUtil.skillOpt.progress = { done = done or prev.done or 0, total = total or prev.total or 0, group = opt(groupName), note = note or "" }
	end
end

function gemUtil.optMetric(o, metric)
	if not o then return 0 end
	if metric == "FullDPS" then
		local f = o.FullDPS or 0
		if f > 0 then return f end
		return math.max(o.CombinedDPS or 0, gearUtil.optMinionDps(o))
	elseif metric == "CombinedDPS" then
		return math.max(o.CombinedDPS or 0, gearUtil.optMinionDps(o))
	elseif metric == "TotalDPS" then
		return math.max(o.TotalDPS or 0, (o.Minion and o.Minion.TotalDPS) or 0)
	elseif metric == "AverageDamage" then
		return math.max(o.AverageDamage or 0, (o.Minion and o.Minion.AverageDamage) or 0)
	elseif metric == "TotalDot" then
		return o.TotalDot or o.TotalDotDPS or 0
	elseif metric == "BleedDPS" then
		return o.BleedDPS or 0
	elseif metric == "IgniteDPS" then
		return o.IgniteDPS or 0
	elseif metric == "TotalPoisonDPS" then
		return o.TotalPoisonDPS or 0
	elseif metric == "TotalEHP" then
		return o.TotalEHP or 0
	end
	return math.max(o.CombinedDPS or 0, gearUtil.optMinionDps(o))
end

function gemUtil.shortDesc(gemData)
	local ge = gemData and gemData.grantedEffect
	local d = ge and ge.description
	if type(d) ~= "string" or d == "" then return "" end
	d = d:gsub("%^x%x%x%x%x%x%x", ""):gsub("%^%d", ""):gsub("%s+", " "):gsub("^%s+", ""):gsub("%s+$", "")
	if #d > 220 then d = d:sub(1, 217) .. "..." end
	return d
end

function gemUtil.isSpecialSupport(gemData)
	local ge = gemData and gemData.grantedEffect
	if not ge then return false end
	if IS_POE2 then return ge.isLineage == true end
	local isLegacyAwakened = (ge.legacy and ge.plusVersionOf) ~= nil
	local isExc = (gemData.tagString or ""):match("Exceptional") ~= nil
	return isLegacyAwakened or isExc
end

function gemUtil.isConversionSupport(gemData)
	local ge = gemData and gemData.grantedEffect
	if not (ge and type(ge.addSkillTypes) == "table" and type(SkillType) == "table") then return false end
	for _, st in ipairs(ge.addSkillTypes) do
		if st == SkillType.Triggered
			or st == SkillType.SummonsTotem
			or st == SkillType.Trapped
			or st == SkillType.RemoteMined
			or st == SkillType.Mined
			or st == SkillType.Brand
			or st == SkillType.Aura
			or st == SkillType.HasReservation
		then
			return true
		end
	end
	return false
end

gemUtil.UTILITY_SUPPORT_PATTERNS = {
	{ role = "trigger", reason = "enables triggers, totems, traps, mines, brands, curses, or reservations", patterns = {
		"cast on", "cast when", "cast while", "automation", "autoexertion", "blasphemy", "cursed ground",
		"mark on hit", "hextouch", "spell cascade", "unleash", "generosity", "arrogance", "blessing",
		"manaforged", "impending doom", "battlemage's cry",
	} },
	{ role = "coverage", reason = "provides clear coverage (projectiles, chain, fork, pierce, area, or proliferation) not captured by single-target DPS", patterns = {
		"chain", "fork", "pierce", "ricochet", "melee splash", "ancestral call", "multiple projectiles",
		"multishot", "scattershot", "returning projectiles", "magnified area", "magnified effect",
		"increased area", "proliferation", "wildfire", "bursting plague", "astral projection", "volley", "bifurcate",
	} },
	{ role = "sustain", reason = "provides resource or recovery sustain (cost reduction, leech, or regeneration)", patterns = {
		"lifetap", "inspiration", "efficiency", "mana leech", "life leech", "blood magic", "cannibalism",
		"soul thief", "font of mana", "font of blood", "font of rage", "life gain on hit", "mana gain on hit",
		"clarity", "vitality",
	} },
	{ role = "defence", reason = "provides defensive or crowd-control utility (fortify, blind, maim, minion survival, or culling)", patterns = {
		"fortify", "blind", "maim", "hinder", "meat shield", "last gasp", "loyalty", "minion life",
		"elemental army", "knockback", "culling strike", "^stun", "on melee stun", "^pin",
	} },
	{ role = "uptime", reason = "provides buff duration, cooldown recovery, charge generation, or rarity utility", patterns = {
		"duration", "persistence", "second wind", "cooldown", "ingenuity", "feeding frenzy",
		"power charge on critical", "profusion", "arcane surge", "item rarity", "item quantity",
	} },
}

function gemUtil.utilitySupportRole(gemData)
	if not gemData then return nil, nil end
	if gemUtil.isConversionSupport(gemData) then
		return "trigger", "changes how the skill is delivered (trigger, totem, trap, mine, brand, or aura)"
	end
	local name = tostring(gemData.name or (gemData.grantedEffect and gemData.grantedEffect.name) or ""):lower()
	if name == "" then return nil, nil end
	for _, group in ipairs(gemUtil.UTILITY_SUPPORT_PATTERNS) do
		for _, pat in ipairs(group.patterns) do
			if name:find(pat) then return group.role, group.reason end
		end
	end
	return nil, nil
end

function gemUtil.isDeadCandidateSupport(gemData, keys)
	if not (gemData and keys) then return false end
	local name = tostring(gemData.name or (gemData.grantedEffect and gemData.grantedEffect.name) or ""):lower()
	if keys.neverCrit and name:find("critical") then return true end
	return false
end

function gemUtil.optSupportsFor(activeSkill, cfg, keys)
	local level = build.characterLevel or 100
	local out = {}
	for gemId, gemData in pairs(data.gems) do
		local ge = gemData.grantedEffect
		if ge and ge.support and not ge.hidden then
			local legacyBlocked = ge.legacy and not cfg.includeLegacy
			if not legacyBlocked and not gemUtil.isDeadCandidateSupport(gemData, keys) then
				local special = gemUtil.isSpecialSupport(gemData)
				local typeOk = cfg.supportTypes == "ALL"
					or (cfg.supportTypes == "NORMAL" and not special)
					or ((cfg.supportTypes == "LINEAGE" or cfg.supportTypes == "EXCEPTIONAL") and special)
				if typeOk then
					local tier = gemData.Tier and gemData.Tier > 0 and gemData.Tier or nil
					local reqLevel = gemUtil.gemReqLevel(tier, gemData)
					if not (reqLevel and reqLevel > level) then
						if gemUtil.canSupport(ge, activeSkill) then out[#out + 1] = gemId end
					end
				end
			end
		end
	end
	table.sort(out)
	return out
end

function gemUtil.conflictsWithGroup(gemData, group, excludeIdx, globalLineage)
	local ge = gemData and gemData.grantedEffect
	if not ge then return true end
	if IS_POE2 and ge.isLineage and (globalLineage[gemData.id] or 0) > 0 then
		return true
	end
	for i, other in ipairs(group.gemList) do
		if i ~= excludeIdx and other.enabled ~= false and other.gemData and other.gemData.grantedEffect then
			local ogd = other.gemData
			local oge = ogd.grantedEffect
			if ogd.id == gemData.id or oge.id == ge.id then return true end
			if ge.plusVersionOf and ge.plusVersionOf == oge.id then return true end
			if oge.plusVersionOf and oge.plusVersionOf == ge.id then return true end
			if type(ge.gemFamily) == "table" and type(oge.gemFamily) == "table" then
				for _, f1 in ipairs(ge.gemFamily) do
					for _, f2 in ipairs(oge.gemFamily) do
						if f1 == f2 then return true end
					end
				end
			end
		end
	end
	return false
end

function gemUtil.makeSupportInstance(gemData, currentGem, mode)
	local maxLvl = gemData.naturalMaxLevel or 20
	local lvl, qual
	if mode == "max" then
		lvl = maxLvl
		qual = 20
	elseif mode == "default" then
		lvl = build.skillsTab:ProcessGemLevel(gemData)
		qual = build.skillsTab.defaultGemQuality or 0
	else
		lvl = math.max(1, math.min(maxLvl, tonumber(currentGem and currentGem.level) or maxLvl))
		qual = math.max(0, math.min(20, tonumber(currentGem and currentGem.quality) or 0))
	end
	return {
		level = lvl,
		quality = qual,
		count = 1,
		enabled = true,
		enableGlobal1 = true,
		enableGlobal2 = true,
		gemId = gemData.id,
		nameSpec = gemData.name,
		skillId = gemData.grantedEffectId,
		gemData = gemData,
	}
end

function gemUtil.passesBudget(out, curOut, cfg)
	if cfg.respectAttributes then
		for _, a in ipairs({ "Str", "Dex", "Int" }) do
			local curShort = math.max(0, (curOut["Req" .. a] or 0) - (curOut[a] or 0))
			local newShort = math.max(0, (out["Req" .. a] or 0) - (out[a] or 0))
			if newShort > curShort then return false end
		end
	end
	if cfg.keepSustainable then
		if IS_POE2 then
			local curSp, newSp = curOut.SpiritUnreserved or 0, out.SpiritUnreserved or 0
			if newSp < 0 and newSp < curSp then return false end
		else
			local curMu, newMu = curOut.ManaUnreserved or 0, out.ManaUnreserved or 0
			if newMu < 0 and newMu < curMu then return false end
		end
		if out.ManaCostWarning and not curOut.ManaCostWarning then return false end
		if out.LifeCostWarning and not curOut.LifeCostWarning then return false end
	end
	if type(cfg.maxCostIncreasePct) == "number" then
		local curMana, newMana = curOut.ManaCost or 0, out.ManaCost or 0
		if curMana > 0 and ((newMana - curMana) / curMana * 100) > cfg.maxCostIncreasePct + 1e-6 then
			return false
		end
		local curLife, newLife = curOut.LifeCost or 0, out.LifeCost or 0
		if curLife > 0 and ((newLife - curLife) / curLife * 100) > cfg.maxCostIncreasePct + 1e-6 then
			return false
		end
	end
	return true
end

function gemUtil.skillOptHeadline(o, metric)
	return {
		metric = gemUtil.optMetric(o, metric),
		CombinedDPS = math.max(o.CombinedDPS or 0, gearUtil.optMinionDps(o)),
		FullDPS = o.FullDPS or 0,
		TotalEHP = o.TotalEHP or 0,
		ManaCost = o.ManaCost or 0,
		LifeCost = o.LifeCost or 0,
		SpiritReserved = o.SpiritReserved or 0,
		SpiritUnreserved = o.SpiritUnreserved or 0,
	}
end

function gemUtil.restoreSkills(restore)
	if not restore or not build or build.skillsTab ~= restore.skillsTab then return end
	for idx, origGems in pairs(restore.groups) do
		local g = build.skillsTab.socketGroupList[idx]
		if g then
			g.gemList = copyTable(origGems, true)
			build.skillsTab:ProcessSocketGroup(g)
		end
	end
	if restore.prevMain ~= nil then build.mainSocketGroup = restore.prevMain end
	refresh()
end

function gemUtil.runSkillOpt(p)
	p = p or {}
	local cfg = {
		metric = type(p.metric) == "string" and p.metric or "CombinedDPS",
		supportTypes = type(p.supportTypes) == "string" and p.supportTypes or "ALL",
		includeLegacy = p.includeLegacy == true,
		gemLevelMode = type(p.gemLevelMode) == "string" and p.gemLevelMode or "match",
		respectAttributes = p.respectAttributes ~= false,
		keepSustainable = p.keepSustainable ~= false,
		maxCostIncreasePct = p.maxCostIncreasePct ~= nil and tonumber(p.maxCostIncreasePct) or nil,
		minGainPct = p.minGainPct ~= nil and (tonumber(p.minGainPct) or 0) or 1,
		preserveUtility = p.preserveUtility == true,
		passes = math.max(1, math.min(2, tonumber(p.passes) or 2)),
		topK = math.max(1, math.min(8, tonumber(p.topK) or 5)),
	}
	local optKeys = keystone.profile()
	local locked = {}
	if type(p.locked) == "table" then
		for k, v in pairs(p.locked) do
			if type(k) == "number" and type(v) == "string" then locked[v] = true
			elseif v == true then locked[tostring(k)] = true end
		end
	end
	local groupIndices = {}
	if type(p.groups) == "table" and #p.groups > 0 then
		for _, idx in ipairs(p.groups) do
			local n = tonumber(idx)
			if n and build.skillsTab.socketGroupList[n] then groupIndices[#groupIndices + 1] = n end
		end
	elseif build.mainSocketGroup and build.skillsTab.socketGroupList[build.mainSocketGroup] then
		groupIndices[1] = build.mainSocketGroup
	end
	local origSnapshots = {}
	for _, idx in ipairs(groupIndices) do
		origSnapshots[idx] = copyTable(build.skillsTab.socketGroupList[idx].gemList, true)
	end
	local restore = { groups = origSnapshots, prevMain = build.mainSocketGroup, skillsTab = build.skillsTab }
	if gemUtil.skillOpt then gemUtil.skillOpt.restore = restore end
	local globalLineage = {}
	if IS_POE2 then
		for _, g in ipairs(build.skillsTab.socketGroupList) do
			if g.enabled ~= false then
				for _, gem in ipairs(g.gemList) do
					if gem.enabled ~= false and gem.gemData and gem.gemData.grantedEffect and gem.gemData.grantedEffect.isLineage then
						globalLineage[gem.gemData.id] = (globalLineage[gem.gemData.id] or 0) + 1
					end
				end
			end
		end
	end
	local groupReports, allSwaps, allPreserved, skipped = array({}), array({}), array({}), array({})
	local totalEvals = 0
	local totalSlots = 0
	local swappableByGroup = {}
	for _, idx in ipairs(groupIndices) do
		local g = build.skillsTab.socketGroupList[idx]
		local slots = {}
		for gi, gem in ipairs(g.gemList) do
			local ge = gem.gemData and gem.gemData.grantedEffect
			if gem.enabled ~= false and ge and ge.support and not gem.fromItem and not locked[idx .. ":" .. gi] then
				slots[#slots + 1] = gi
			end
		end
		swappableByGroup[idx] = slots
		totalSlots = totalSlots + #slots
	end
	local doneSlots = 0
	local ok, err = pcall(function()
		for _, groupIndex in ipairs(groupIndices) do
			local group = build.skillsTab.socketGroupList[groupIndex]
			local groupLabel = group.displayLabel or group.label or ("Group " .. groupIndex)
			local activeSkill = group.displaySkillList and group.displaySkillList[group.mainActiveSkill or 1]
			local activeName = activeSkill and activeSkill.activeEffect and activeSkill.activeEffect.grantedEffect and activeSkill.activeEffect.grantedEffect.name or groupLabel
			local slots = swappableByGroup[groupIndex] or {}
			if group.enabled == false then
				skipped[#skipped + 1] = { groupIndex = groupIndex, label = groupLabel, reason = "group is disabled" }
			elseif not activeSkill then
				skipped[#skipped + 1] = { groupIndex = groupIndex, label = groupLabel, reason = "no active skill in group" }
			elseif #slots == 0 then
				skipped[#skipped + 1] = { groupIndex = groupIndex, label = groupLabel, reason = "no unlocked support gems" }
			else
				local useFullDPS = cfg.metric == "FullDPS" and group.includeInFullDPS == true
				if not useFullDPS and build.mainSocketGroup ~= groupIndex then
					build.mainSocketGroup = groupIndex
					refresh()
				end
				local beforeHead = gemUtil.skillOptHeadline(build.calcsTab.mainOutput or {}, cfg.metric)
				local candidates = gemUtil.optSupportsFor(activeSkill, cfg, optKeys)
				local slotMeta = {}
				local evalSlots = {}
				local groupPreserved = array({})
				for _, gi in ipairs(slots) do
					local origGem = origSnapshots[groupIndex][gi]
					local unsup = gemUtil.unsupported(group, group.gemList[gi])
					local role, roleReason = gemUtil.utilitySupportRole(origGem.gemData)
					slotMeta[gi] = {
						unsupported = unsup,
						role = unsup == nil and role or nil,
						roleReason = unsup == nil and roleReason or nil,
						origGem = origGem,
						top = nil,
					}
					if cfg.preserveUtility and slotMeta[gi].role then
						local entry = {
							id = groupIndex .. ":" .. gi,
							groupIndex = groupIndex,
							groupLabel = activeName,
							gemIndex = gi,
							gemId = opt(origGem.gemData and origGem.gemData.id or origGem.gemId),
							name = (origGem.gemData and origGem.gemData.name) or origGem.nameSpec or "?",
							role = slotMeta[gi].role,
							reason = slotMeta[gi].roleReason,
						}
						groupPreserved[#groupPreserved + 1] = entry
						allPreserved[#allPreserved + 1] = entry
					else
						evalSlots[#evalSlots + 1] = gi
					end
				end
				local evals = 0
				for pass = 1, cfg.passes do
					local passChanged = false
					for _, gi in ipairs(evalSlots) do
						local curGem = group.gemList[gi]
						local curId = curGem.gemData and curGem.gemData.id or nil
						local curIsLineage = IS_POE2 and curGem.gemData and curGem.gemData.grantedEffect and curGem.gemData.grantedEffect.isLineage == true
						if curIsLineage and curId then globalLineage[curId] = math.max(0, (globalLineage[curId] or 1) - 1) end
						local needBudget = cfg.respectAttributes or cfg.keepSustainable or cfg.maxCostIncreasePct ~= nil
						local fastOpts = { nodeAlloc = true, requirementsItems = true, requirementsGems = true, skipEHP = cfg.metric ~= "TotalEHP", fullDPSOnly = useFullDPS and not needBudget }
						local fullOpts = { nodeAlloc = true, requirementsItems = true, requirementsGems = true, skipEHP = false, fullDPSOnly = false }
						local calcFunc = build.calcsTab:GetMiscCalculator(build)
						local function evalOnce(opts)
							local cok, cout
							if useFullDPS then
								cok, cout = pcall(calcFunc, nil, true, opts)
							else
								cok, cout = pcall(withoutFullDPS, calcFunc, nil, false, opts)
							end
							return cok and cout or nil
						end
						local curFull = evalOnce(fullOpts) or (build.calcsTab.mainOutput or {})
						local curVal = gemUtil.optMetric(curFull, cfg.metric)
						local curDead = gemUtil.unsupported(group, curGem) ~= nil
						local curConv = gemUtil.isConversionSupport(curGem.gemData)
						local ranked = {}
						for ci, candId in ipairs(candidates) do
							local gemData = data.gems[candId]
							if gemData and candId ~= curId and (curConv or not gemUtil.isConversionSupport(gemData)) and not gemUtil.conflictsWithGroup(gemData, group, gi, globalLineage) then
								local inst = gemUtil.makeSupportInstance(gemData, curGem, cfg.gemLevelMode)
								group.gemList[gi] = inst
								local out = evalOnce(fastOpts)
								group.gemList[gi] = curGem
								evals = evals + 1
								totalEvals = totalEvals + 1
								if out and gemUtil.passesBudget(out, curFull, cfg) then
									local val = gemUtil.optMetric(out, cfg.metric)
									local delta = val - curVal
									local pct = curVal > 0 and (delta / curVal * 100) or (val > 0 and 100 or 0)
									if delta > 1e-6 or (curDead and val >= curVal) then
										ranked[#ranked + 1] = { gemId = candId, val = val, delta = delta, pct = pct, inst = inst }
									end
								end
								if evals % 8 == 0 then
									gemUtil.optProgress(doneSlots, totalSlots * cfg.passes, activeName, string.format("%s: slot %d, pass %d/%d (%d/%d supports)", activeName, gi, pass, cfg.passes, ci, #candidates))
									coroutine.yield()
								end
							end
						end
						table.sort(ranked, function(a, b)
							if a.val ~= b.val then return a.val > b.val end
							return a.gemId < b.gemId
						end)
						local topList = array({})
						local curDps = math.max(curFull.CombinedDPS or 0, gearUtil.optMinionDps(curFull))
						local curEhp = curFull.TotalEHP or 0
						local curMana = curFull.ManaCost or 0
						local curLife = curFull.LifeCost or 0
						local curSpirit = curFull.SpiritReserved or 0
						local limitK = math.min(cfg.topK, #ranked)
						for k = 1, limitK do
							local r = ranked[k]
							local gd = data.gems[r.gemId]
							group.gemList[gi] = r.inst
							local fullOut = evalOnce(fullOpts)
							group.gemList[gi] = curGem
							if fullOut and gemUtil.passesBudget(fullOut, curFull, cfg) then
								local fVal = gemUtil.optMetric(fullOut, cfg.metric)
								local fDelta = fVal - curVal
								local fPct = curVal > 0 and (fDelta / curVal * 100) or (fVal > 0 and 100 or 0)
								local fDps = math.max(fullOut.CombinedDPS or 0, gearUtil.optMinionDps(fullOut))
								topList[#topList + 1] = {
									gemId = r.gemId,
									name = gd.name or r.gemId,
									level = r.inst.level,
									quality = r.inst.quality,
									special = gemUtil.isSpecialSupport(gd),
									tags = opt(gd.tagString),
									description = gemUtil.shortDesc(gd),
									metricValue = math.floor(fVal * 100 + 0.5) / 100,
									metricDelta = math.floor(fDelta * 100 + 0.5) / 100,
									metricPct = math.floor(fPct * 100 + 0.5) / 100,
									dpsDelta = math.floor((fDps - curDps) * 100 + 0.5) / 100,
									ehpDelta = math.floor(((fullOut.TotalEHP or 0) - curEhp) * 100 + 0.5) / 100,
									manaCostDelta = math.floor(((fullOut.ManaCost or 0) - curMana) * 100 + 0.5) / 100,
									lifeCostDelta = math.floor(((fullOut.LifeCost or 0) - curLife) * 100 + 0.5) / 100,
									spiritReservedDelta = math.floor(((fullOut.SpiritReserved or 0) - curSpirit) * 100 + 0.5) / 100,
									inst = r.inst,
								}
							end
						end
						table.sort(topList, function(a, b)
							if a.metricValue ~= b.metricValue then return a.metricValue > b.metricValue end
							return a.name < b.name
						end)
						local best = topList[1]
						local accept = best ~= nil and (best.metricPct >= cfg.minGainPct or (curDead and best.metricDelta >= 0))
						if accept then
							group.gemList[gi] = best.inst
							local newIsLineage = IS_POE2 and best.special
							if newIsLineage then globalLineage[best.gemId] = (globalLineage[best.gemId] or 0) + 1 end
							build.skillsTab:ProcessSocketGroup(group)
							refresh()
							slotMeta[gi].top = topList
							passChanged = true
						else
							if curIsLineage and curId then globalLineage[curId] = (globalLineage[curId] or 0) + 1 end
						end
						doneSlots = doneSlots + 1
					end
					if not passChanged then break end
				end
				local afterHead = gemUtil.skillOptHeadline(build.calcsTab.mainOutput or {}, cfg.metric)
				local groupSwaps = array({})
				for _, gi in ipairs(evalSlots) do
					local origGem = slotMeta[gi].origGem
					local finalGem = group.gemList[gi]
					local origId = origGem.gemData and origGem.gemData.id or origGem.gemId
					local finalId = finalGem.gemData and finalGem.gemData.id or finalGem.gemId
					if origId ~= finalId and slotMeta[gi].top and #slotMeta[gi].top > 0 then
						local cleanTop = array({})
						for _, c in ipairs(slotMeta[gi].top) do
							cleanTop[#cleanTop + 1] = {
								gemId = c.gemId,
								name = c.name,
								level = c.level,
								quality = c.quality,
								special = c.special,
								tags = c.tags,
								description = c.description,
								metricValue = c.metricValue,
								metricDelta = c.metricDelta,
								metricPct = c.metricPct,
								dpsDelta = c.dpsDelta,
								ehpDelta = c.ehpDelta,
								manaCostDelta = c.manaCostDelta,
								lifeCostDelta = c.lifeCostDelta,
								spiritReservedDelta = c.spiritReservedDelta,
							}
						end
						local fromName = (origGem.gemData and origGem.gemData.name) or origGem.nameSpec or "?"
						local uRole = slotMeta[gi].role
						local uWarn = uRole and string.format("Replaces %s support (%s): %s. Verify clear, uptime, or feel before applying.", uRole, fromName, slotMeta[gi].roleReason) or nil
						local swap = {
							id = groupIndex .. ":" .. gi,
							groupIndex = groupIndex,
							groupLabel = activeName,
							gemIndex = gi,
							fromGemId = opt(origId),
							fromName = fromName,
							fromLevel = origGem.level or 1,
							fromQuality = origGem.quality or 0,
							fromTags = opt(origGem.gemData and origGem.gemData.tagString),
							fromDescription = gemUtil.shortDesc(origGem.gemData),
							fromUnsupported = opt(slotMeta[gi].unsupported),
							fromRole = opt(uRole),
							utilityWarning = opt(uWarn),
							to = cleanTop[1],
							alternatives = cleanTop,
						}
						groupSwaps[#groupSwaps + 1] = swap
						allSwaps[#allSwaps + 1] = swap
					end
				end
				local pctTotal = beforeHead.metric > 0 and ((afterHead.metric - beforeHead.metric) / beforeHead.metric * 100) or 0
				groupReports[#groupReports + 1] = {
					groupIndex = groupIndex,
					label = activeName,
					before = beforeHead,
					after = afterHead,
					metricDelta = math.floor((afterHead.metric - beforeHead.metric) * 100 + 0.5) / 100,
					metricPct = math.floor(pctTotal * 100 + 0.5) / 100,
					evaluations = evals,
					swaps = groupSwaps,
					preserved = groupPreserved,
				}
			end
		end
	end)
	gemUtil.restoreSkills(restore)
	if gemUtil.skillOpt then gemUtil.skillOpt.restore = nil end
	if not ok then error("skill optimizer failed: " .. tostring(err), 0) end
	gemUtil.optProgress(totalSlots, totalSlots, nil, "done")
	return {
		metric = cfg.metric,
		supportTypes = cfg.supportTypes,
		gemLevelMode = cfg.gemLevelMode,
		groups = groupReports,
		swaps = allSwaps,
		preserved = allPreserved,
		skipped = skipped,
		evaluations = totalEvals,
	}
end

M.skill_opt_start = function(p)
	ensureBuild()
	if gemUtil.skillOpt and gemUtil.skillOpt.co then M.skill_opt_cancel() end
	gemUtil.skillOpt = {
		co = coroutine.create(function() return gemUtil.runSkillOpt(p or {}) end),
		progress = { done = 0, total = 0, group = null, note = "starting" },
		started = GetTime(),
	}
	return M.skill_opt_step({ budgetMs = 80 })
end

M.skill_opt_step = function(p)
	local run = gemUtil.skillOpt
	if run and run.cancelled then return { done = true, cancelled = true, progress = run.progress } end
	if not run or not run.co then error("no skill optimization is running", 0) end
	local budget = tonumber(p and p.budgetMs) or 150
	local t0 = GetTime()
	while gemUtil.skillOpt.co and coroutine.status(gemUtil.skillOpt.co) ~= "dead" and GetTime() - t0 < budget do
		local ok, res = coroutine.resume(gemUtil.skillOpt.co)
		if not ok then
			gemUtil.skillOpt.co = nil
			error(tostring(res), 0)
		end
		if coroutine.status(gemUtil.skillOpt.co) == "dead" then
			gemUtil.skillOpt.result = res
			gemUtil.skillOpt.result.ms = GetTime() - gemUtil.skillOpt.started
			gemUtil.skillOpt.co = nil
		end
	end
	return { done = gemUtil.skillOpt.co == nil, progress = gemUtil.skillOpt.progress }
end

M.skill_opt_cancel = function()
	local run = gemUtil.skillOpt
	if run and run.co then
		run.co = nil
		run.cancelled = true
		gemUtil.restoreSkills(run.restore)
		run.restore = nil
	end
	return { cancelled = true }
end

M.skill_opt_result = function()
	if not gemUtil.skillOpt or not gemUtil.skillOpt.result then error("no skill optimization result", 0) end
	return gemUtil.skillOpt.result
end

M.optimise_skills = function(p)
	local r = M.skill_opt_start(p)
	while not r.done do
		r = M.skill_opt_step({ budgetMs = 1000 })
	end
	return M.skill_opt_result()
end

M.apply_skill_swaps = function(p)
	ensureBuild()
	local swaps = p and p.swaps
	if type(swaps) ~= "table" or #swaps == 0 then error("swaps array required", 0) end
	local touched = {}
	for _, s in ipairs(swaps) do
		local gi = tonumber(s.groupIndex)
		local idx = tonumber(s.gemIndex)
		local group = gi and build.skillsTab.socketGroupList[gi]
		local gem = group and idx and group.gemList[idx]
		if not gem then error("unknown gem slot " .. tostring(gi) .. ":" .. tostring(idx), 0) end
		if s.gemId then
			gem.gemId = s.gemId
			gem.skillId = nil
			local gd = data.gems[s.gemId]
			if gd then gem.nameSpec = gd.name end
		end
		if s.level ~= nil then gem.level = tonumber(s.level) end
		if s.quality ~= nil then gem.quality = tonumber(s.quality) end
		touched[gi] = group
	end
	for _, group in pairs(touched) do
		build.skillsTab:ProcessSocketGroup(group)
	end
	build.skillsTab:AddUndoState()
	refresh()
	gemUtil.dropUnusableSets(true)
	return M.get_skills()
end

-- ---------------------------------------------------------------------------
-- Unique jewel suggestions. Every unique jewel PoB knows is scored in each
-- allocated socket through the slot-replacement override (the item compare
-- tooltip's path), so nothing is equipped and the build is untouched. A jewel
-- with variants is searched over the variants that can matter here: a
-- skill-level jewel over the skills the build runs, a notable jewel over
-- notables not yet allocated; a jewel with several picks is filled greedily,
-- best single pick first, partners from the top singles.
--
-- Three steps so the single-variant pass can run across the worker pool:
-- jewel_plan lists the (jewel, socket, variants) jobs, score_jewel_variants
-- runs one job on any engine holding the build, jewel_finish ranks and fills
-- partner picks on the main engine. suggest_unique_jewels runs all three in
-- one engine.
-- ---------------------------------------------------------------------------

jewelUtil.JEWEL_PARTNER_POOL = 24
jewelUtil.jewelRun = nil

function jewelUtil.variantLines(item, idx)
	local out = {}
	for _, ml in ipairs(item.explicitModLines or {}) do
		if ml.variantList and ml.variantList[idx] and (not ml.versionList or ml.versionList[item.selectedVersion]) then out[#out + 1] = ml.line end
	end
	return out
end

-- PoB fills every variant group when it parses; groups without a pick are emptied again so a score holds only the picks.
function jewelUtil.applyPicks(item, picks)
	if not itemUtil.setPicks(item, picks) then return false end
	item:BuildAndParseRaw()
	if itemUtil.usesGroups(item) then
		local wanted = {}
		for _, idx in ipairs(picks) do wanted[idx] = true end
		for group, idx in pairs(item.variantGroupSelections) do
			if not wanted[idx] then item.variantGroupSelections[group] = nil end
		end
		item:BuildModList()
	end
	return true
end

function jewelUtil.pickNames(item, picks)
	local names = array({})
	for _, idx in ipairs(picks) do names[#names + 1] = item.variantList[idx] end
	return names
end

function jewelUtil.rawJewelItem(raw, range)
	local item = new("Item"):Item(raw)
	if range then
		for _, ml in ipairs(item.explicitModLines or {}) do ml.range = range end
	end
	item:BuildAndParseRaw()
	return item
end

function jewelUtil.dbJewelItem(dbItem, range)
	return jewelUtil.rawJewelItem(dbItem:BuildRaw(), range)
end

function jewelUtil.activeJewelSockets()
	pcall(build.itemsTab.UpdateSockets, build.itemsTab)
	local out = {}
	for _, slot in ipairs(build.itemsTab.orderedSlots) do
		if slot.nodeId and not slot.inactive then
			local node = build.spec.nodes[slot.nodeId] or (build.spec.tree.nodes and build.spec.tree.nodes[slot.nodeId])
			out[#out + 1] = { slot = slot, node = node, label = slot.label or slot.slotName }
		end
	end
	return out
end

function jewelUtil.socketRow(sk)
	local item = sk.slot.selItemId and sk.slot.selItemId ~= 0 and build.itemsTab.items[sk.slot.selItemId] or nil
	return {
		socket = sk.label,
		slot = sk.slot.slotName,
		nodeId = sk.slot.nodeId,
		item = item and item.name or null,
		itemRarity = item and opt(item.rarity) or null,
		sinister = sk.node and sk.node.sinister == true or false,
	}
end

-- Sockets as callers name them: "Socket #2", "#2", 2, "Jewel 26725" or the node id.
function jewelUtil.resolveJewelSockets(sockets, wanted)
	if type(wanted) ~= "table" or #wanted == 0 then return sockets end
	local out, unknown = {}, {}
	for _, w in ipairs(wanted) do
		local s = tostring(w):lower():gsub("^%s+", ""):gsub("%s+$", "")
		local found
		for i, sk in ipairs(sockets) do
			local id = tostring(sk.slot.nodeId)
			if s == sk.slot.slotName:lower() or s == (sk.label or ""):lower() or s == id or s == tostring(i)
				or s == "#" .. i or s == "socket " .. i or s == "socket #" .. i or s == "jewel " .. id then
				found = sk
				break
			end
		end
		if found then out[#out + 1] = found else unknown[#unknown + 1] = tostring(w) end
	end
	if #unknown > 0 then
		local names = {}
		for _, sk in ipairs(sockets) do names[#names + 1] = sk.label .. " (" .. sk.slot.slotName .. ")" end
		error("unknown socket " .. table.concat(unknown, ", ") .. "; allocated sockets: " .. table.concat(names, ", "), 0)
	end
	return out
end

function jewelUtil.keystoneSet()
	local set = {}
	for _, name in ipairs(data.keystones or {}) do set[name] = true end
	return set
end

-- What each variant name counts as, and how many of a kind one item takes.
-- A pick marked required is filled even when every option costs something
-- (a Flesh Crucible always carries its price).
jewelUtil.JEWEL_PICK_RULES = {
	["Flesh Crucible"] = function()
		local ks = jewelUtil.keystoneSet()
		return {
			category = function(name) return ks[name] and "keystone" or "price" end,
			caps = { keystone = 1, price = 1 },
			required = { price = true },
		}
	end,
	["Heart of the Well"] = function()
		return {
			category = function(name) return name:match("^Prefix ") and "prefix" or name:match("^Suffix ") and "suffix" or "other" end,
			caps = { prefix = 2, suffix = 2 },
		}
	end,
}

function jewelUtil.jewelKind(item)
	local jd = item.jewelData or {}
	if item.baseName == "Timeless Jewel" or jd.conqueredBy then return "timeless" end
	-- PoB gives every jewel an empty fromNothingKeystones table.
	if (jd.fromNothingKeystones and next(jd.fromNothingKeystones)) or jd.alternateClassStart or jd.intuitiveLeapLike then return "tree" end
	for _, ml in ipairs(item.explicitModLines or {}) do
		local l = ml.line:lower()
		if l:find("can be allocated without being connected", 1, true) or l:find("sinister jewel socket", 1, true)
			or l:find("can allocate passive skills from", 1, true) then
			return "tree"
		end
	end
	return "stat"
end

function jewelUtil.buildSkillNames()
	local names = {}
	for _, group in ipairs(build.skillsTab.socketGroupList) do
		for _, gem in ipairs(group.gemList) do
			local gd = gem.gemData
			if gd and gd.grantedEffect and not gd.grantedEffect.support then
				names[gd.name:lower()] = true
				if gd.grantedEffect.name then names[gd.grantedEffect.name:lower()] = true end
			end
		end
	end
	return names
end

function jewelUtil.allocatedNodeNames()
	local names = {}
	for _, node in pairs(build.spec.allocNodes or {}) do
		if node.name then names[node.name:lower()] = true end
		if node.dn then names[node.dn:lower()] = true end
	end
	return names
end

-- Stat text of every notable by name, for judging what "Allocates X" gives.
function jewelUtil.notableStatText()
	local text = {}
	for _, node in pairs(build.spec.tree.nodes or {}) do
		if node.name and node.sd then text[node.name:lower()] = table.concat(node.sd, " "):lower() end
	end
	return text
end

-- Variants worth scoring on this build. A skill-level line for a skill the
-- build does not run, or a notable it already has, cannot change a number;
-- an old version of the item is not what drops. With no mana pool (Blood
-- Magic), no energy shield or life fixed at 1 (Chaos Inoculation), every line
-- naming that pool is dead, including "while not on Low Mana", which PoB does
-- not derive from the missing pool.
function jewelUtil.relevantVariants(item, ctx)
	local function namesDeadPool(text, pool)
		if pool == "life" then
			for _, alive in ipairs({ "full life", "minion", "allies", " ally", "before life", "energy shield", "mana" }) do
				if text:find(alive, 1, true) then return false end
			end
		end
		return text:find(pool, 1, true) ~= nil
	end
	local hasCurrent = false
	for _, name in ipairs(item.variantList) do
		if name == "Current" then hasCurrent = true end
	end
	local out = {}
	local slots = itemUtil.variantSlots(item)
	for idx, name in ipairs(item.variantList) do
		local keep = not (hasCurrent and name:match("^Pre "))
		if keep and itemUtil.usesGroups(item) then
			keep = false
			for _, slot in ipairs(slots) do keep = keep or item:IsVariantGroupOptionEligible(slot.group, idx) end
		end
		for _, line in ipairs(jewelUtil.variantLines(item, idx)) do
			local skill = line:match("to Level of all (.+) Skills$")
			if skill then keep = keep and ctx.skills[skill:lower()] == true end
			local notable = line:match("^Allocates (.+)$")
			if notable and ctx.allocated[notable:lower()] then keep = false end
			if #ctx.deadPools > 0 then
				local text = line:lower()
				if notable then text = ctx.notables[notable:lower()] or text end
				for _, pool in ipairs(ctx.deadPools) do
					if namesDeadPool(text, pool) then
						keep = false
						ctx.deadSkipped = (ctx.deadSkipped or 0) + 1
						break
					end
				end
			end
		end
		if keep then out[#out + 1] = idx end
	end
	return out
end

function jewelUtil.hasCorruptedMagicJewel(sockets)
	for _, sk in ipairs(sockets) do
		local item = sk.slot.selItemId and sk.slot.selItemId ~= 0 and build.itemsTab.items[sk.slot.selItemId] or nil
		if item and item.rarity == "MAGIC" and item.corrupted then return true end
	end
	return false
end

function jewelUtil.jewelDelta(before, after)
	local d = gearUtil.optDelta(before, after)
	local out = {}
	for k, v in pairs(d) do
		if not k:find("^Req") then out[k] = v end
	end
	return out
end

function jewelUtil.round3(x) return math.floor(x * 1000 + 0.5) / 1000 end

function jewelUtil.jewelHeadline(calcFunc, slotName, item)
	return gearUtil.optHeadline(withoutFullDPS(calcFunc, { repSlotName = slotName, repItem = item }, false))
end

-- Step 1: what to score. Keeps the run's state for jewel_finish.
M.jewel_plan = function(p)
	ensureBuild()
	itemUtil.ensureItemDb()
	p = p or {}
	local range = tonumber(p.range)
	if range == nil then range = main.defaultItemAffixQuality or 0.5 end
	range = math.max(0, math.min(1, range))
	local jewelKeys = keystone.profile()
	local run = {
		started = GetTime(),
		preset = p.preset or "balanced",
		w = gearUtil.OPT_PRESETS[p.preset or "balanced"] or gearUtil.OPT_PRESETS.balanced,
		cfg = { resist = tonumber(p.resist) or 75, chaos = tonumber(p.chaos) or 0, moveSpeed = 1.0, keys = jewelKeys, identity = identityUtil.read(jewelKeys) },
		range = range,
		limit = tonumber(p.limit) or 20,
		notScored = array({}),
		errors = array({}),
		jobs = {},
		items = {},
	}
	run.allSockets = jewelUtil.activeJewelSockets()
	run.socketRows = array({})
	for _, sk in ipairs(run.allSockets) do run.socketRows[#run.socketRows + 1] = jewelUtil.socketRow(sk) end
	run.sockets = {}
	for _, sk in ipairs(jewelUtil.resolveJewelSockets(run.allSockets, p.sockets)) do
		-- A sinister socket takes no unique.
		if not (sk.node and sk.node.sinister) then run.sockets[#run.sockets + 1] = sk end
	end
	jewelUtil.jewelRun = run
	if #run.sockets == 0 then
		return { jobs = array({}), sockets = run.socketRows }
	end

	local wanted = nil
	if type(p.names) == "table" and #p.names > 0 then
		wanted = {}
		for _, n in ipairs(p.names) do wanted[#wanted + 1] = tostring(n):lower() end
	end
	local candidates = {}
	for name, dbItem in pairs(main.uniqueDB.list) do
		if dbItem.type == "Jewel" then
			local keep = wanted == nil
			if wanted then
				for _, q in ipairs(wanted) do
					if name:lower():find(q, 1, true) then keep = true end
				end
			end
			if keep then candidates[#candidates + 1] = { name = name, dbItem = dbItem } end
		end
	end
	table.sort(candidates, function(a, b) return a.name < b.name end)
	if #candidates == 0 then error("no unique jewel matches " .. table.concat(wanted, ", "), 0) end

	local mainOut = build.calcsTab.mainOutput or {}
	local ctx = { skills = jewelUtil.buildSkillNames(), allocated = jewelUtil.allocatedNodeNames(), deadPools = {} }
	local keys = run.cfg.keys
	if (mainOut.Mana or 0) <= 0 then ctx.deadPools[#ctx.deadPools + 1] = "mana" end
	if (mainOut.EnergyShield or 0) <= 0 and keys.esToMana == 0 then ctx.deadPools[#ctx.deadPools + 1] = "energy shield" end
	if keys.chaosImmune and not keys.ciKeepsLife then ctx.deadPools[#ctx.deadPools + 1] = "life" end
	if #ctx.deadPools > 0 then ctx.notables = jewelUtil.notableStatText() end
	run.ctx = ctx
	local jobs = array({})
	for _, cand in ipairs(candidates) do
		local ok, err = pcall(function()
			local item = jewelUtil.dbJewelItem(cand.dbItem, range)
			local kind = jewelUtil.jewelKind(item)
			local mods = itemUtil.activeModLines(item)
			if kind == "timeless" then
				run.notScored[#run.notScored + 1] = { name = cand.name, reason = IS_POE2
					and "a Timeless Jewel changes the passives in its radius by seed; PoB needs the exact seed and socket, and a seed search is not available here"
					or "a Timeless Jewel changes the passives in its radius by seed; search_timeless_seeds finds seeds for one socket", mods = mods }
				return
			end
			if kind == "tree" then
				run.notScored[#run.notScored + 1] = { name = cand.name, reason = "changes what the tree can allocate rather than a stat; plan the tree around it, PoB's numbers do not capture it", mods = mods }
				return
			end
			if item.jewelData and item.jewelData.corruptedMagicJewelIncEffect and not jewelUtil.hasCorruptedMagicJewel(run.allSockets) then
				run.notScored[#run.notScored + 1] = { name = cand.name, reason = "multiplies corrupted magic jewels and none is socketed", mods = mods }
				return
			end
			local hasPicks = #itemUtil.variantSlots(item) > 0
			local variantIdx = hasPicks and jewelUtil.relevantVariants(item, ctx) or {}
			if hasPicks and #variantIdx == 0 then
				run.notScored[#run.notScored + 1] = { name = cand.name, reason = "none of its " .. #item.variantList .. " variants applies to this build (its skills or unallocated notables)", mods = mods }
				return
			end
			local radius = item.jewelRadiusIndex ~= nil or (item.jewelData and item.jewelData.radiusIndex ~= nil)
			local ruleMaker = jewelUtil.JEWEL_PICK_RULES[item.title or ""]
			run.items[cand.name] = { item = item, radius = radius, rules = ruleMaker and ruleMaker() or nil, variantIdx = variantIdx }
			local slots = radius and run.sockets or { run.sockets[1] }
			local raw = cand.dbItem:BuildRaw()
			for _, sk in ipairs(slots) do
				local job = { name = cand.name, slot = sk.slot.slotName, range = range, raw = raw, idx = null }
				if #variantIdx > 0 then
					job.idx = array({})
					for i, v in ipairs(variantIdx) do job.idx[i] = v end
				end
				jobs[#jobs + 1] = job
				run.jobs[#run.jobs + 1] = job
			end
		end)
		if not ok then run.errors[#run.errors + 1] = { name = cand.name, error = tostring(err) } end
	end
	return { jobs = jobs, sockets = run.socketRows }
end

-- Step 2: score one job's variants, singly. Any engine holding the build.
M.score_jewel_variants = function(chunk)
	ensureBuild()
	if not chunk or not chunk.name or not chunk.slot then error("params.name and params.slot are required", 0) end
	local item
	if type(chunk.raw) == "string" and chunk.raw ~= "" then
		item = jewelUtil.rawJewelItem(chunk.raw, tonumber(chunk.range))
	else
		itemUtil.ensureItemDb()
		local dbItem = main.uniqueDB.list[chunk.name]
		if not dbItem then error("unknown unique " .. tostring(chunk.name), 0) end
		item = jewelUtil.dbJewelItem(dbItem, tonumber(chunk.range))
	end
	local calcFunc = build.calcsTab:GetMiscCalculator()
	local results = array({})
	local idx = chunk.idx
	if type(idx) ~= "table" or #idx == 0 then
		results[1] = { idx = null, out = jewelUtil.jewelHeadline(calcFunc, chunk.slot, item) }
	else
		for _, i in ipairs(idx) do
			if not jewelUtil.applyPicks(item, { tonumber(i) }) then error("unknown variant " .. tostring(i) .. " of " .. item.name, 0) end
			results[#results + 1] = { idx = tonumber(i), out = jewelUtil.jewelHeadline(calcFunc, chunk.slot, item) }
		end
	end
	return { name = chunk.name, slot = chunk.slot, results = results }
end

-- Step 3: rank, fill partner picks, try stacks. Main engine only.
M.jewel_finish = function(p)
	ensureBuild()
	if p and p.abort then
		jewelUtil.jewelRun = nil
		return { aborted = true }
	end
	local run = jewelUtil.jewelRun
	if not run then error("call jewel_plan first", 0) end
	jewelUtil.jewelRun = nil
	if #run.sockets == 0 then
		return {
			summary = #run.allSockets == 0 and "No jewel socket is allocated on the tree, so no jewel can be socketed; allocate a socket node first."
				or "Every allocated socket is a Sinister socket, which takes no unique jewel.",
			sockets = run.socketRows, suggestions = array({}), notScored = array({}), errors = array({}), evaluations = 0,
		}
	end
	local calcFunc = build.calcsTab:GetMiscCalculator()
	local base = gearUtil.optHeadline(withoutFullDPS(calcFunc, {}, false))
	local w, cfg = run.w, run.cfg
	local baseScore = gearUtil.optScore(base, base, w, cfg)
	local function scoreOf(out) return gearUtil.optScore(out, base, w, cfg) - baseScore end
	local evals = 0
	local function score(slotName, item)
		evals = evals + 1
		local out = jewelUtil.jewelHeadline(calcFunc, slotName, item)
		return scoreOf(out), out
	end

	-- Singles per job, merged from however many chunks scored them.
	local singlesByJob = {}
	for _, r in ipairs(p and p.results or {}) do
		local key = r.name .. "\n" .. r.slot
		local list = singlesByJob[key] or {}
		singlesByJob[key] = list
		for _, s in ipairs(r.results or {}) do
			evals = evals + 1
			list[#list + 1] = { idx = s.idx ~= null and tonumber(s.idx) or nil, out = s.out, score = scoreOf(s.out) }
		end
	end

	local socketBySlot = {}
	for _, sk in ipairs(run.sockets) do socketBySlot[sk.slot.slotName] = sk end

	local function row(item, sk, picks, sc, out, extra)
		local current = sk and sk.slot.selItemId and sk.slot.selItemId ~= 0 and build.itemsTab.items[sk.slot.selItemId] or nil
		local r = {
			name = item.name,
			item = item.title or item.name,
			base = opt(item.baseName),
			socket = sk and sk.label or "any",
			slot = sk and sk.slot.slotName or null,
			replaces = current and current.name or null,
			variants = picks and jewelUtil.pickNames(item, picks) or array({}),
			mods = itemUtil.activeModLines(item),
			delta = jewelUtil.jewelDelta(base, out),
			score = jewelUtil.round3(sc),
			raw = item.raw,
		}
		for k, v in pairs(extra or {}) do r[k] = v end
		return r
	end

	-- The best row for one jewel in one socket from its scored singles;
	-- further picks are filled greedily from the top singles.
	local function bestInSocket(entry, sk, singles)
		local item, rules = entry.item, entry.rules
		local slotName = sk.slot.slotName
		if #singles == 0 then return nil end
		local picks, grouped = #itemUtil.variantSlots(item), itemUtil.usesGroups(item)
		if picks == 0 then
			return row(item, sk, nil, singles[1].score, singles[1].out)
		end
		table.sort(singles, function(a, b)
			if a.score ~= b.score then return a.score > b.score end
			return a.idx < b.idx
		end)
		local chosen, counts = {}, {}
		local function category(idx) return rules and rules.category(item.variantList[idx]) or "any" end
		local function allowed(idx)
			local c = category(idx)
			local cap = rules and rules.caps and rules.caps[c]
			return not cap or (counts[c] or 0) < cap
		end
		local function take(idx)
			chosen[#chosen + 1] = idx
			local c = category(idx)
			counts[c] = (counts[c] or 0) + 1
		end
		local first
		for _, s in ipairs(singles) do
			if allowed(s.idx) and not (rules and rules.required and rules.required[category(s.idx)]) then
				first = s
				break
			end
		end
		if not first then return nil end
		take(first.idx)
		local bestSc, bestOut = first.score, first.out
		local alternatives = array({})
		for _, s in ipairs(singles) do
			if #alternatives >= 3 then break end
			if s.idx ~= first.idx and category(s.idx) == category(first.idx) then
				alternatives[#alternatives + 1] = { variants = jewelUtil.pickNames(item, { s.idx }), score = jewelUtil.round3(s.score), delta = jewelUtil.jewelDelta(base, s.out) }
			end
		end
		if picks > 1 then
			local pool = {}
			for i = 1, math.min(jewelUtil.JEWEL_PARTNER_POOL, #singles) do pool[#pool + 1] = singles[i] end
			-- A required category is filled from every option, not only the top singles.
			if rules and rules.required then
				local seen = {}
				for _, s in ipairs(pool) do seen[s.idx] = true end
				for _, s in ipairs(singles) do
					if not seen[s.idx] and rules.required[category(s.idx)] then pool[#pool + 1] = s end
				end
			end
			for _ = 2, picks do
				local requiredLeft = nil
				if rules and rules.required then
					for c in pairs(rules.required) do
						if (counts[c] or 0) < (rules.caps and rules.caps[c] or 1) then requiredLeft = c end
					end
				end
				local best, bestEntrySc, bestEntryOut = nil, nil, nil
				for _, s in ipairs(pool) do
					local used = false
					for _, idx in ipairs(chosen) do
						if idx == s.idx then used = true end
					end
					if not used and allowed(s.idx) and (not requiredLeft or category(s.idx) == requiredLeft) then
						local trial = {}
						for _, idx in ipairs(chosen) do trial[#trial + 1] = idx end
						trial[#trial + 1] = s.idx
						if jewelUtil.applyPicks(item, trial) then
							local sc, out = score(slotName, item)
							local better = sc > bestSc + 1e-9
							if (better or requiredLeft or grouped) and (not bestEntrySc or sc > bestEntrySc) then
								best, bestEntrySc, bestEntryOut = s, sc, out
							end
						end
					end
				end
				if not best then break end
				take(best.idx)
				bestSc, bestOut = bestEntrySc, bestEntryOut
			end
		end
		jewelUtil.applyPicks(item, chosen)
		return row(item, sk, chosen, bestSc, bestOut, { alternatives = alternatives })
	end

	-- k copies of a stackable jewel: real copies in the other sockets, the
	-- last one through the override.
	-- Unsocketing a cluster jewel drops the passives inside it for good.
	local stackSockets = {}
	for i, sk in ipairs(run.sockets) do
		local current = sk.slot.selItemId and sk.slot.selItemId ~= 0 and build.itemsTab.items[sk.slot.selItemId] or nil
		if i == 1 or not (current and current.clusterJewel) then stackSockets[#stackSockets + 1] = sk end
	end
	local function stacked(item, k, fn)
		local added, saved = {}, {}
		for i = 2, k do
			local copy = new("Item"):Item(item.raw)
			build.itemsTab:AddItem(copy, true)
			saved[i] = stackSockets[i].slot.selItemId or 0
			stackSockets[i].slot:SetSelItemId(copy.id)
			added[#added + 1] = copy
		end
		local ok, a = pcall(fn)
		for i = 2, k do stackSockets[i].slot:SetSelItemId(saved[i]) end
		for _, c in ipairs(added) do build.itemsTab:DeleteItem(c, true) end
		if not ok then error(a, 0) end
		return a
	end

	local suggestions = array({})
	local names = {}
	for name in pairs(run.items) do names[#names + 1] = name end
	table.sort(names)
	for _, name in ipairs(names) do
		local entry = run.items[name]
		local ok, err = pcall(function()
			local best = nil
			for _, job in ipairs(run.jobs) do
				if job.name == name then
					local sk = socketBySlot[job.slot]
					local singles = singlesByJob[name .. "\n" .. job.slot]
					if sk and singles then
						local r = bestInSocket(entry, sk, singles)
						if r then
							if not entry.radius then
								r.socket = "any"
								r.slot = null
								r.replaces = null
							end
							if not best or r.score > best.score then best = r end
							if entry.radius then suggestions[#suggestions + 1] = r end
						end
					end
				end
			end
			if best and not entry.radius then suggestions[#suggestions + 1] = best end
			-- Copies of a stackable jewel, one per free socket.
			local item = entry.item
			local limitN = tonumber(item.limit) or 1
			if best and not entry.radius and limitN > 1 and #stackSockets > 1 then
				for k = 2, math.min(limitN, #stackSockets) do
					local r = stacked(item, k, function()
						local sc, out = score(stackSockets[1].slot.slotName, item)
						return row(item, nil, nil, sc, out, { copies = k, socket = k .. " sockets", note = k .. " copies, one per socket" })
					end)
					suggestions[#suggestions + 1] = r
				end
			end
		end)
		if not ok then run.errors[#run.errors + 1] = { name = name, error = tostring(err) } end
	end
	refresh()

	table.sort(suggestions, function(a, b) return a.score > b.score end)
	local kept = array({})
	for i = 1, math.min(run.limit, #suggestions) do kept[#kept + 1] = suggestions[i] end
	local gains = 0
	for _, s in ipairs(suggestions) do
		if s.score > 1e-6 then gains = gains + 1 end
	end
	local parts = {}
	for i = 1, math.min(3, #suggestions) do
		local s = suggestions[i]
		if s.score > 1e-6 then
			local bits = {}
			for _, k in ipairs({ "Life", "TotalEHP", "CombinedDPS" }) do
				if s.delta[k] then bits[#bits + 1] = string.format("%s %+d", k, math.floor(s.delta[k] + 0.5)) end
			end
			local what = s.item .. (#s.variants > 0 and " (" .. table.concat(s.variants, ", ") .. ")" or "") .. (s.copies and " x" .. s.copies or "")
			if s.slot ~= null then what = what .. " in " .. s.socket end
			parts[#parts + 1] = what .. (#bits > 0 and ": " .. table.concat(bits, ", ") or "")
		end
	end
	local summary
	if gains == 0 then
		summary = string.format("No unique jewel improves this build by PoB's numbers (%d options scored, %d not scored).", #suggestions, #run.notScored)
	else
		summary = string.format("%d of %d jewel options improve the build. Best: %s. Nothing is equipped.", gains, #suggestions, table.concat(parts, "; "))
	end
	local notes = array({})
	if run.ctx and #run.ctx.deadPools > 0 then
		notes[#notes + 1] = string.format("Lines about %s do nothing on this build (no such pool, or life fixed at 1 by Chaos Inoculation), so %d variants naming them were skipped, including \"while not on Low ...\" conditions.", table.concat(run.ctx.deadPools, " or "), run.ctx.deadSkipped or 0)
	end
	return {
		summary = summary,
		notes = notes,
		preset = run.preset,
		range = run.range,
		sockets = run.socketRows,
		baseline = { Life = base.Life, TotalEHP = base.TotalEHP, CombinedDPS = base.CombinedDPS, Armour = base.Armour },
		suggestions = kept,
		notScored = run.notScored,
		errors = run.errors,
		evaluations = evals,
		ms = GetTime() - run.started,
	}
end

-- One-engine form for the CLI and a pool-less host.
M.suggest_unique_jewels = function(p)
	local plan = M.jewel_plan(p)
	local results = array({})
	for _, job in ipairs(plan.jobs) do results[#results + 1] = M.score_jewel_variants(job) end
	return M.jewel_finish({ results = results })
end

M._cluster = {
	-- The fewest passives each size takes, so every notable is as cheap as it gets.
	sizes = {
		{ base = "Large Cluster Jewel", size = 2, nodes = 8, socketLine = "2 Added Passive Skills are Jewel Sockets", notables = 3, keep = 6 },
		{ base = "Medium Cluster Jewel", size = 1, nodes = 4, socketLine = "1 Added Passive Skill is a Jewel Socket", notables = 2, keep = 6 },
		{ base = "Small Cluster Jewel", size = 0, nodes = 2, notables = 1, keep = 6 },
	},
}

function M._cluster.raw(def, skill, names)
	local implicits = { "{crafted}Adds " .. def.nodes .. " Passive Skills" }
	if def.socketLine then implicits[#implicits + 1] = "{crafted}" .. def.socketLine end
	for _, line in ipairs(skill.enchant) do implicits[#implicits + 1] = "{crafted}" .. line end
	local lines = { "Rarity: RARE", "Suggested Cluster", def.base, "Item Level: 84", "Implicits: " .. #implicits }
	for _, line in ipairs(implicits) do lines[#lines + 1] = line end
	for _, name in ipairs(names) do lines[#lines + 1] = "1 Added Passive Skill is " .. name end
	return table.concat(lines, "\n")
end

function M._cluster.sockets(spec)
	local out = {}
	for id in pairs(spec.tree.sockets) do
		local node = spec.nodes[id]
		local ej = node and node.expansionJewel
		if ej and (spec.jewels[id] or 0) == 0 and build.itemsTab.sockets[id] then
			local allocated = spec.allocNodes[id] ~= nil
			if allocated or node.path then
				out[#out + 1] = { id = id, size = ej.size, allocated = allocated, cost = allocated and 0 or #node.path, outer = ej.parent == nil }
			end
		end
	end
	table.sort(out, function(a, b) return a.cost == b.cost and a.id < b.id or a.cost < b.cost end)
	return out
end

function M._cluster.subgraphNode(spec, socketId, name)
	for _, sg in pairs(spec.subGraphs) do
		if sg.parentSocket and sg.parentSocket.id == socketId then
			for _, node in ipairs(sg.nodes) do
				if node.dn == name then return spec.nodes[node.id] end
			end
		end
	end
end

function M._cluster.trial(socketId, raw, names, fn)
	local spec, tab = build.spec, build.itemsTab
	local slot = tab.sockets[socketId]
	local origSel = slot.selItemId
	local orig = {}
	for id in pairs(spec.allocNodes) do orig[id] = true end
	local ext = copyTable(spec.allocExtendedNodes)
	local socketWasAllocated = orig[socketId] == true
	local item = new("Item"):Item(raw)
	local ok, res = pcall(function()
		if not socketWasAllocated then spec:AllocNode(spec.nodes[socketId]) end
		tab:AddItem(item, true)
		slot:SetSelItemId(item.id)
		for _, name in ipairs(names) do
			local node = M._cluster.subgraphNode(spec, socketId, name)
			if not node then error("the jewel did not add " .. name, 0) end
			if not node.alloc then spec:AllocNode(node) end
		end
		local added = array({})
		for id in pairs(spec.allocNodes) do
			if not orig[id] then added[#added + 1] = id end
		end
		table.sort(added)
		return fn(added, item)
	end)
	slot:SetSelItemId(origSel)
	if tab.items[item.id] == item then tab:DeleteItem(item, true) end
	for id, node in pairs(spec.allocNodes) do
		if not orig[id] then
			node.alloc = false
			spec.allocNodes[id] = nil
		end
	end
	for id in pairs(orig) do
		local node = spec.nodes[id]
		if node then
			node.alloc = true
			spec.allocNodes[id] = node
		end
	end
	if not socketWasAllocated then spec:BuildClusterJewelGraphs() end
	spec.allocExtendedNodes = ext
	wipeTable(spec.allocSubgraphNodes)
	spec:BuildAllDependsAndPaths()
	if not ok then error(res, 0) end
	return res
end

M.suggest_cluster_jewels = function(p)
	ensureBuild()
	if IS_POE2 then error("cluster jewels are a Path of Exile 1 item", 0) end
	p = p or {}
	local started = GetTime()
	local spec = build.spec
	local w = gearUtil.OPT_PRESETS[p.preset or "balanced"] or gearUtil.OPT_PRESETS.balanced
	local clusterKeys = keystone.profile()
	local cfg = { resist = tonumber(p.resist) or 75, chaos = tonumber(p.chaos) or 0, moveSpeed = 1.0, keys = clusterKeys, identity = identityUtil.read(clusterKeys) }
	local limit = math.max(1, tonumber(p.limit) or 8)
	local sockets = M._cluster.sockets(spec)
	if #sockets == 0 then
		return { summary = "No empty cluster jewel socket is allocated or reachable on this tree.", suggestions = array({}), sockets = array({}), evaluations = 0, ms = 0 }
	end
	local calcFunc = build.calcsTab:GetMiscCalculator()
	local base = gearUtil.optHeadline(withoutFullDPS(calcFunc, {}, false))
	local baseScore = gearUtil.optScore(base, base, w, cfg)
	local evals = 0
	local function scoreOf(out)
		evals = evals + 1
		return gearUtil.optScore(out, base, w, cfg) - baseScore
	end

	local notables, single = {}, {}
	for modId, mod in pairs(data.itemMods.JewelCluster) do
		local name = mod[1] and mod[1]:match("^1 Added Passive Skill is (.+)$")
		local node = name and spec.tree.clusterNodeMap[name]
		if node then notables[#notables + 1] = { id = modId, mod = mod, name = name, node = node } end
	end
	table.sort(notables, function(a, b) return a.name < b.name end)
	local function singleScore(n)
		if single[n.name] == nil then single[n.name] = scoreOf(gearUtil.optHeadline(withoutFullDPS(calcFunc, { addNodes = { [n.node] = true } }, false))) end
		return single[n.name]
	end

	-- Full trials are slow, so only the enchants with the best summed notable scores get one.
	local candidates = {}
	for _, def in ipairs(M._cluster.sizes) do
		local where
		for _, s in ipairs(sockets) do
			if s.size >= def.size then
				where = s
				break
			end
		end
		local jewel = where and data.clusterJewels.jewels[def.base]
		if jewel then
			local ranked = {}
			for skillId, skill in pairs(jewel.skills) do
				if not tostring(skill.tag):find("^old_do_not_use") then
					local probe = new("Item"):Item(M._cluster.raw(def, skill, {}))
					local tags = { [skill.tag] = true }
					local eligible = {}
					for _, n in ipairs(notables) do
						if probe:CanHaveMod(n.mod, tags) then eligible[#eligible + 1] = n end
					end
					for _, n in ipairs(eligible) do singleScore(n) end
					table.sort(eligible, function(a, b) return single[a.name] > single[b.name] end)
					local chosen, prefixes, estimate = {}, 0, 0
					for _, n in ipairs(eligible) do
						if #chosen >= def.notables or single[n.name] <= 0 then break end
						local pick = { [skill.tag] = true }
						for _, c in ipairs(chosen) do
							for _, t in ipairs(c.mod.tags or {}) do pick[t] = true end
						end
						if (n.mod.type ~= "Prefix" or prefixes < 2) and probe:CanHaveMod(n.mod, pick) then
							chosen[#chosen + 1] = n
							if n.mod.type == "Prefix" then prefixes = prefixes + 1 end
							estimate = estimate + single[n.name]
						end
					end
					ranked[#ranked + 1] = { def = def, skillId = skillId, skill = skill, chosen = chosen, estimate = estimate, socket = where }
				end
			end
			table.sort(ranked, function(a, b) return a.estimate == b.estimate and a.skillId < b.skillId or a.estimate > b.estimate end)
			for i = 1, math.min(def.keep, #ranked) do candidates[#candidates + 1] = ranked[i] end
		end
	end

	local suggestions, errors = array({}), array({})
	for _, c in ipairs(candidates) do
		local names = {}
		for _, n in ipairs(c.chosen) do names[#names + 1] = n.name end
		local raw = M._cluster.raw(c.def, c.skill, names)
		local ok, res = pcall(M._cluster.trial, c.socket.id, raw, names, function(added)
			local out = gearUtil.optHeadline(withoutFullDPS(calcFunc, {}, false))
			return { out = out, score = scoreOf(out), nodes = added }
		end)
		if not ok then
			errors[#errors + 1] = c.def.base .. " (" .. c.skill.name .. "): " .. tostring(res)
		elseif res.score > 0 then
			local points = #res.nodes
			suggestions[#suggestions + 1] = {
				base = c.def.base,
				size = c.def.size,
				enchant = c.skill.name,
				enchantText = strArray(c.skill.enchant),
				notables = strArray(names),
				socket = c.socket.id,
				slot = "Jewel " .. c.socket.id,
				socketAllocated = c.socket.allocated,
				points = points,
				score = jewelUtil.round3(res.score),
				perPoint = jewelUtil.round3(res.score / math.max(1, points)),
				delta = jewelUtil.jewelDelta(base, res.out),
				raw = raw,
				nodes = res.nodes,
			}
		end
	end
	table.sort(suggestions, function(a, b) return a.perPoint == b.perPoint and a.score > b.score or a.perPoint > b.perPoint end)
	-- The same jewel under enchants that add nothing for this build is one suggestion.
	local merged, seen = array({}), {}
	for _, s in ipairs(suggestions) do
		local key = s.base .. "|" .. table.concat(s.notables, "|") .. "|" .. s.score
		if seen[key] then
			table.insert(seen[key].alsoEnchants, s.enchant)
		else
			s.alsoEnchants = array({})
			seen[key] = s
			merged[#merged + 1] = s
		end
	end
	suggestions = merged
	while #suggestions > limit do table.remove(suggestions) end
	local rows = array({})
	for _, s in ipairs(sockets) do rows[#rows + 1] = { id = s.id, slot = "Jewel " .. s.id, size = s.size, allocated = s.allocated, points = s.cost } end
	return {
		summary = #suggestions == 0 and "No cluster jewel gains anything for this build at the points it costs."
			or string.format("%d suggestion(s) from %d full trials; ranked by gain per point.", #suggestions, #candidates),
		before = base,
		suggestions = suggestions,
		sockets = rows,
		errors = errors,
		evaluations = evals,
		ms = math.floor(GetTime() - started),
	}
end

M.apply_cluster_jewel = function(p)
	ensureBuild()
	if IS_POE2 then error("cluster jewels are a Path of Exile 1 item", 0) end
	local spec = build.spec
	local socketId = tonumber(p and p.socket)
	local node = socketId and spec.nodes[socketId]
	if not node or not node.expansionJewel then error("not a cluster jewel socket", 0) end
	if (spec.jewels[socketId] or 0) ~= 0 then error("that socket already holds a jewel", 0) end
	if type(p.raw) ~= "string" then error("params.raw (the jewel's item text) is required", 0) end
	local item = new("Item"):Item(p.raw)
	if not item.base or not item.clusterJewel then error("the item text is not a cluster jewel", 0) end
	if not build.itemsTab:IsItemValidForSlot(item, "Jewel " .. socketId) then error(item.baseName .. " does not fit that socket", 0) end
	if not spec.allocNodes[socketId] then spec:AllocNode(node) end
	build.itemsTab:AddItem(item, true)
	build.itemsTab.sockets[socketId]:SetSelItemId(item.id)
	for _, name in ipairs(type(p.notables) == "table" and p.notables or {}) do
		local n = M._cluster.subgraphNode(spec, socketId, name)
		if n and not n.alloc then spec:AllocNode(n) end
	end
	spec:AddUndoState()
	build.itemsTab:AddUndoState()
	refresh()
	return { ok = true, itemId = item.id, slot = "Jewel " .. socketId }
end

-- Exposed for `pobctl eval` scripting: __bridge.tree_click({ id = 123 })
_G.__bridge = M

-- Whole-build snapshots, kept in memory for the session. Tree edits have undo;
-- gear, gems and config do not, so this is the way back from a change that
-- made things worse.
local checkpoints, checkpointOrder = {}, {}

M.checkpoint = function(p)
	ensureBuild()
	local label = p and p.label and tostring(p.label) or ("checkpoint " .. (#checkpointOrder + 1))
	if not checkpoints[label] then checkpointOrder[#checkpointOrder + 1] = label end
	local o = build.calcsTab.mainOutput or {}
	checkpoints[label] = {
		xml = build:SaveDB("checkpoint"),
		name = build.buildName,
		file = build.dbFileName,
		fileModified = build.__reduxFileModified,
		unsaved = build.unsaved == true,
		scope = M._scope,
		life = o.Life or 0,
		dps = o.CombinedDPS or o.TotalDPS or 0,
		ehp = o.TotalEHP or 0,
	}
	return { label = label, checkpoints = strArray(checkpointOrder) }
end

M.rollback = function(p)
	ensureBuild()
	local label = p and p.label and tostring(p.label)
	if not label then
		for _, l in ipairs(checkpointOrder) do
			if checkpoints[l].scope.build == M._scope.build then label = l end
		end
		if not label then error("the open build has no checkpoint; existing: " .. table.concat(checkpointOrder, ", "), 0) end
	end
	local cp = checkpoints[label]
	if not cp then error("no checkpoint " .. label .. "; existing: " .. table.concat(checkpointOrder, ", "), 0) end
	if cp.scope.root ~= M._scope.root then
		error("checkpoint " .. label .. " is from another build, and restoring it would replace the open build", 0)
	end
	-- A save made after the checkpoint leaves the file newer than what comes back.
	local savedSince = cp.file and build.dbFileName == cp.file and build.__reduxFileModified ~= cp.fileModified
	local stamp = savedSince and build.__reduxFileModified or cp.fileModified
	M.load_build_xml({ xml = cp.xml, name = cp.name, unsaved = cp.unsaved or savedSince or false })
	build.dbFileName = cp.file
	build.__reduxFileModified = stamp
	M._scope = cp.scope
	return { restored = label, life = cp.life, dps = cp.dps, ehp = cp.ehp }
end

M.list_checkpoints = function()
	local out = array({})
	for _, label in ipairs(checkpointOrder) do
		local cp = checkpoints[label]
		out[#out + 1] = { label = label, life = cp.life, dps = cp.dps, ehp = cp.ehp }
	end
	return { checkpoints = out }
end

M.build_summary = function(p)
	ensureBuild()
	local o = build.calcsTab.mainOutput or {}
	local keys = keystone.profile()
	local spec = build.spec
	local used, ascUsed, _, socketCount, ws1, ws2, ws3 = countAllocNodes(spec)
	local level = build.characterLevel or 1
	local questLow, questHigh, extraLow, extraHigh = questPointsForLevel(level, o.ExtraPoints)

	local active, persistent, trigger, meta = 0, 0, 0, 0
	local mainSupports, mainName = 0, null
	local skills = array({})
	local deadSupports = array({})
	local granted = 0
	local calculated = {}
	local env = build.calcsTab.mainEnv
	for _, activeSkill in ipairs(env and env.player and env.player.activeSkillList or {}) do
		local src = activeSkill.activeEffect and activeSkill.activeEffect.srcInstance
		if src and not calculated[src] then calculated[src] = activeSkill end
	end
	for gi, group in ipairs(build.skillsTab.socketGroupList) do
		local slot = group.slot and build.itemsTab.slots[group.slot]
		local groupActive = group.enabled ~= false and not (slot and slot.inactive)
		local supports, picked = 0, {}
		for _, gem in ipairs(group.gemList) do
			local gd = gem.gemData
			if gd and gd.grantedEffect and gd.grantedEffect.support then
				if gem.enabled ~= false then
					local why = groupActive and gemUtil.unsupported(group, gem) or nil
					if why then
						deadSupports[#deadSupports + 1] = { group = gi, gem = gd.name or gem.nameSpec, reason = why }
					else
						supports = supports + 1
					end
				end
			elseif IS_POE2 and #picked == 0 then
				picked[1] = gem
			elseif not IS_POE2 and gem.enabled ~= false then
				-- A PoE1 link can carry several skills, e.g. three auras on Enlighten.
				picked[#picked + 1] = gem
			end
		end
		if #picked == 0 and group.source then picked[1] = false end
		local isMain = gi == build.mainSocketGroup
		local mainIndex = math.max(1, math.min(#picked, group.mainActiveSkill or 1))
		for pi, gem in ipairs(picked) do
			local gd = gem and gem.gemData
			local skillName = gem and (gd and gd.name or gem.nameSpec) or nil
			local press = gem and gemUtil.gemPressClass(gd, calculated[gem]) or nil
			local gemNote = gem and gemUtil.grantedGemNote(gd) or nil
			-- Item-granted groups (group.source) are not something the player socketed
			-- or presses.
			if group.source then
				skillName = (skillName and skillName ~= "") and skillName or group.displayLabel or "granted"
				press = "granted"
			end
			if group.mercenary then press = "mercenary" end
			if skillName and skillName ~= "" then
				local counted = group.enabled ~= false and press ~= "granted" and press ~= "mercenary"
				-- A default weapon attack or Raise Shield is there because of the
				-- weapon; it is a button only if the build plays it, so it is
				-- counted apart from the skills the player chose.
				if counted and gemNote then
					granted = granted + 1
				elseif counted then
					if press == "active" then active = active + 1
					elseif press == "persistent" then persistent = persistent + 1
					elseif press == "trigger" then trigger = trigger + 1
					else meta = meta + 1 end
				end
				local main = isMain and pi == mainIndex
				if main then mainSupports, mainName = supports, skillName end
				skills[#skills + 1] = {
					group = gi,
					skill = skillName,
					press = press,
					supports = supports,
					enabled = group.enabled ~= false,
					main = main,
					grantedBy = gemUtil.grantedBy(group),
					granted = opt(gemNote),
				}
			end
		end
	end
	-- Mark an item's copy of a skill that is also socketed with supports.
	local byName = {}
	for _, k in ipairs(skills) do
		if k.grantedBy == null then byName[k.skill] = k.group end
	end
	for _, k in ipairs(skills) do
		if k.grantedBy ~= null and byName[k.skill] then k.duplicateOf = byName[k.skill] end
	end

	local resists = {}
	for _, r in ipairs({ "FireResist", "ColdResist", "LightningResist", "ChaosResist" }) do
		resists[r] = o[r] or 0
	end
	local out = {
		characterLevel = level,
		className = spec.curClassName,
		ascendancyName = opt(spec.curAscendClassName),
		mainSkill = mainName,
		mainSkillGroup = build.mainSocketGroup,
		mainSkillSupports = mainSupports,
		mainSkillDisabled = M.build_warnings().mainSkillDisabled,
		deadSupports = deadSupports,
		-- Only `active` skills cost the player a keypress. See the buttons file in
		-- library/ for why this matters more than total gem count.
		activeSkills = active,
		persistentSkills = persistent,
		triggerSkills = trigger,
		metaSkills = meta,
		-- Skills the weapon or an item hands out (default attacks, Raise
		-- Shield): present because of the item, not chosen, not counted above.
		grantedSkills = granted,
		skills = skills,
		pointsUsed = used,
		passivePointsSpent = nodeUtil.passivePointsSpent(used, ws1, ws2, ws3),
		extraPoints = o.ExtraPoints or 0,
		pointsAvailableMin = math.max(0, level - 1) + questLow + extraLow,
		pointsAvailableMax = math.max(0, level - 1) + questHigh + extraHigh,
		ascendancyPointsUsed = ascUsed,
		jewelSocketsUsed = socketCount,
		life = o.Life or 0,
		energyShield = o.EnergyShield or 0,
		mana = o.Mana or 0,
		fireResist = resists.FireResist,
		coldResist = resists.ColdResist,
		lightningResist = resists.LightningResist,
		chaosResist = resists.ChaosResist,
		str = o.Str or 0,
		dex = o.Dex or 0,
		int = o.Int or 0,
		-- need is the highest single source (item, skill gem, or the shared
		-- support-gem source), as PoB computes it. Never add sources together.
		requirements = gemUtil.requirementSummary(),
		limits = gemUtil.stageLimits(level),
		movementSpeedMod = o.MovementSpeedMod or 0,
		totalDPS = o.CombinedDPS or o.TotalDPS or 0,
		-- A minion skill's damage is the minions', not the player's.
		minionDPS = o.Minion and opt(o.Minion.CombinedDPS or o.Minion.TotalDPS) or null,
		keystones = keystone.names(),
		keystoneRules = keystone.rules(keys),
		identity = p and p.identity and identityUtil.read(keys) or null,
	}
	if IS_POE2 then
		local charmLimit = o.CharmLimit or 0
		local emptyCharms, charmsEquipped, charmsActive = 0, 0, 0
		for i = 1, 6 do
			local slot = build.itemsTab.slots["Charm " .. i]
			local filled = slot and slot.selItemId and slot.selItemId ~= 0
			if filled then charmsEquipped = charmsEquipped + 1 end
			if filled and slot.active then charmsActive = charmsActive + 1 end
			if i <= charmLimit and not filled then emptyCharms = emptyCharms + 1 end
		end
		out.weaponSetPointsUsed = ws1 + ws2 + ws3
		out.spirit = o.Spirit or 0
		out.spiritReserved = o.SpiritReserved or 0
		out.spiritUnreserved = o.SpiritUnreserved or 0
		out.charmLimit = charmLimit
		out.emptyCharms = emptyCharms
		out.charmsEquipped = charmsEquipped
		-- PoB only applies a charm the user has toggled active, as with flasks.
		out.charmsActive = math.min(charmLimit, charmsActive)
	else
		local flasksEquipped, flasksActive = 0, 0
		for i = 1, 5 do
			local slot = build.itemsTab.slots["Flask " .. i]
			if slot and slot.selItemId and slot.selItemId ~= 0 then
				flasksEquipped = flasksEquipped + 1
				if slot.active then flasksActive = flasksActive + 1 end
			end
		end
		out.manaReserved = o.ManaReserved or 0
		out.manaReservedPercent = o.ManaReservedPercent or 0
		out.manaUnreserved = o.ManaUnreserved or 0
		out.lifeReserved = o.LifeReserved or 0
		out.lifeReservedPercent = o.LifeReservedPercent or 0
		out.lifeUnreserved = o.LifeUnreserved or 0
		out.flasksEquipped = flasksEquipped
		out.flasksActive = flasksActive
		-- The config holds what set_config changed; build.bandit and the god fields are only set on load.
		local input = build.configTab and build.configTab.input or {}
		local bandit = input.bandit or build.bandit
		out.bandit = opt((bandit == "None" or bandit == "Eramir") and "Kill all" or bandit)
		local function pickGod(a, b)
			if a and a ~= "None" then return a end
			if b and b ~= "None" then return b end
			return "None"
		end
		out.pantheonMajorGod = opt(pickGod(input.pantheonMajorGod, build.pantheonMajorGod))
		out.pantheonMinorGod = opt(pickGod(input.pantheonMinorGod, build.pantheonMinorGod))
	end
	return out
end

M.community_facets = function()
	ensureBuild()
	local summary = M.build_summary()
	local out = {
		mainSkill = summary.mainSkill,
		supports = array({}),
		skills = array({}),
		spirit = array({}),
		keystones = array({}),
		notables = array({}),
		anoints = array({}),
		uniques = array({}),
		weapon = null,
	}
	local seen = {}
	local function add(kind, value)
		if type(value) ~= "string" or value == "" or seen[kind .. "\0" .. value] then return end
		seen[kind .. "\0" .. value] = true
		out[kind][#out[kind] + 1] = value
	end
	-- Item-granted skills and weapon attacks come with the gear, so they are not what the build plays.
	for _, s in ipairs(summary.skills) do
		if s.enabled and s.press ~= "granted" and s.granted == null and not s.duplicateOf then
			add("skills", s.skill)
			if IS_POE2 and (s.press == "persistent" or s.press == "meta") then add("spirit", s.skill) end
		end
	end
	local main = build.skillsTab.socketGroupList[build.mainSocketGroup]
	for _, gem in ipairs(main and main.gemList or {}) do
		local gd = gem.gemData
		if gem.enabled ~= false and gd and gd.grantedEffect and gd.grantedEffect.support and not gemUtil.unsupported(main, gem) then
			add("supports", gd.name or gem.nameSpec)
		end
	end
	local keystoneNode, notables = {}, {}
	for id, node in pairs(build.spec.allocNodes) do
		if node.type == "Keystone" then keystoneNode[node.dn] = id end
		if node.type == "Notable" and not node.ascendancyName and node.dn and not seen["notable\0" .. node.dn] then
			seen["notable\0" .. node.dn] = true
			notables[#notables + 1] = { name = node.dn, node = id }
		end
	end
	table.sort(notables, function(a, b) return a.name < b.name end)
	for _, n in ipairs(notables) do out.notables[#out.notables + 1] = n end
	for _, name in ipairs(summary.keystones) do
		out.keystones[#out.keystones + 1] = { name = name, node = keystoneNode[name] or null }
	end
	local amuletSlot = build.itemsTab.slots["Amulet"]
	local amulet = amuletSlot and build.itemsTab.items[amuletSlot.selItemId or 0]
	for _, name in ipairs(amulet and build.itemsTab:getAnoint(amulet) or {}) do add("anoints", name) end
	for _, slot in ipairs(build.itemsTab.orderedSlots) do
		local item = not slot.inactive and (not slot.nodeId or build.spec.allocNodes[slot.nodeId]) and build.itemsTab.items[slot.selItemId or 0]
		if item and (item.rarity == "UNIQUE" or item.rarity == "RELIC") then add("uniques", item.title or item.name) end
	end
	local function weaponType(slotName)
		local slot = build.itemsTab.slots[slotName]
		local item = slot and build.itemsTab.items[slot.selItemId or 0]
		return item and item.base and item.base.type or nil
	end
	local w1, w2 = weaponType("Weapon 1"), weaponType("Weapon 2")
	if w1 and w2 then
		out.weapon = w1 .. " / " .. w2
	elseif w1 or w2 then
		out.weapon = w1 or w2
	end
	return out
end

local TELEPORT_TRAVEL_SKILLS = {
	["Flicker Strike"] = true,
	["Flicker Strike of Power"] = true,
	["Lightning Warp"] = true,
	["Bodyswap"] = true,
	["Bodyswap of Sacrifice"] = true,
	["Frostblink of Wintry Blast"] = true,
	["Blink"] = true,
}

local ATTACK_TRAVEL_SKILLS = {
	["Leap Slam"] = true,
	["Leap Slam of Groundbreaking"] = true,
	["Whirling Blades"] = true,
	["Shield Charge"] = true,
}

local function itemPseudoSupportCount(slotName)
	local slot = slotName and build.itemsTab.slots[slotName]
	local item = slot and slot.selItemId and slot.selItemId ~= 0 and build.itemsTab.items[slot.selItemId]
	if not item then return 0 end
	local count = 0
	for _, mod in ipairs(item.explicitModLines or {}) do
		if not mod.disabled then
			local l = (mod.line or ""):lower()
			if l:find("socketed gems deal", 1, true) and l:find("more", 1, true) then
				count = count + 1
			elseif l:find("socketed gems have +", 1, true) and l:find("critical strike chance", 1, true) then
				count = count + 1
			end
		end
	end
	return count
end

local function effectiveSupportCount(activeSkill, fallbackSupports, slotName)
	local count = 0
	if activeSkill and activeSkill.effectList then
		local seen = {}
		for _, eff in ipairs(activeSkill.effectList) do
			local ge = eff.grantedEffect
			if ge and ge.support and not seen[ge.id or ge.name] then
				seen[ge.id or ge.name] = true
				count = count + 1
			end
		end
	end
	local pseudo = itemPseudoSupportCount(slotName)
	return math.max(fallbackSupports or 0, count + pseudo)
end

local function maxEquippableLinkSockets(keys)
	local maxSockets = 4
	local bodySlot = build.itemsTab.slots["Body Armour"]
	local bodyDisabled = keys.disabledSlots and keys.disabledSlots["Body Armour"]
	if bodySlot and not bodyDisabled then
		local body = bodySlot.selItemId and bodySlot.selItemId ~= 0 and build.itemsTab.items[bodySlot.selItemId]
		local noSockets = false
		if body then
			for _, mod in ipairs(body.explicitModLines or {}) do
				if (mod.line or ""):lower():find("has no sockets", 1, true) then noSockets = true; break end
			end
		end
		if not noSockets then maxSockets = 6 end
	end
	local w1Slot = build.itemsTab.slots["Weapon 1"]
	local w1 = w1Slot and w1Slot.selItemId and w1Slot.selItemId ~= 0 and build.itemsTab.items[w1Slot.selItemId]
	if w1 and w1.base and w1.base.weapon and (w1.base.type == "Bow" or w1.base.type == "Staff" or w1.base.type == "Two Handed Axe" or w1.base.type == "Two Handed Mace" or w1.base.type == "Two Handed Sword") then
		maxSockets = 6
	end
	return maxSockets
end

M.sanity_check = function()
	ensureBuild()
	local o = build.calcsTab.mainOutput or {}
	local env = build.calcsTab and build.calcsTab.mainEnv
	local s = M.build_summary()
	local keys = keystone.profile()
	local findings = array({})
	local function add(id, severity, area, message, fix, tools)
		findings[#findings + 1] = { id = id, severity = severity, area = area, message = message, fix = opt(fix), tools = tools and array(tools) or nil }
	end

	local input = build.configTab and build.configTab.input or {}
	local camp = M._enemy.campaign(s.characterLevel)
	local enemy = M._enemy.summary()
	local campaignPenaltyMismatch = enemy.monster == null and (IS_POE2 and camp ~= nil or not IS_POE2 and s.characterLevel < 40) and (tonumber(input.resistancePenalty) or -60) == -60
	if camp and enemy.monster == null then
		if enemy.boss == "Pinnacle" or enemy.boss == "Uber" then
			add("enemy.campaign", "low", "enemy",
				string.format("damage is measured against a level %d pinnacle boss, but a level %d character is likely in Act %d", enemy.level, s.characterLevel, camp.act),
				string.format("PoB's default enemy is an endgame boss with high resistances, armour and evasion, so campaign DPS looks far below the in-game skill panel. Open the enemy picker under the main skill in the sidebar and choose Use Act %d settings, or set \"Is the enemy a Boss?\" on the Config tab.", camp.act))
		end
	end
	local uncapped, dotOnlyLow = {}, {}
	local worstGap, minHitKeep, anyLowerCap = 0, 100, false
	for _, r in ipairs({
		{ "Fire", "fire", s.fireResist },
		{ "Cold", "cold", s.coldResist },
		{ "Lightning", "lightning", s.lightningResist },
	}) do
		local elem, label, val = r[1], r[2], r[3]
		local ri = keys.resists and keys.resists[elem]
		if ri and ri.skip then
			-- 100% converted, ignored (Doryani's), or overridden (Veil of the Night).
		elseif ri and ri.dotOnly then
			if val < 0 then
				dotOnlyLow[#dotOnlyLow + 1] = string.format("%s %.0f%% (%.0f%% of DoT)", label, val, ri.dotKeep)
			end
		else
			local cap = ri and ri.target or 75
			if val < cap then
				if cap < 75 then
					anyLowerCap = true
					uncapped[#uncapped + 1] = string.format("%s %.0f%% (cap %.0f%%)", label, val, cap)
				else
					uncapped[#uncapped + 1] = string.format("%s %.0f%%", label, val)
				end
				worstGap = math.max(worstGap, cap - val)
				minHitKeep = math.min(minHitKeep, ri and ri.hitKeep or 100)
			end
		end
	end
	if #uncapped > 0 then
		local sev = worstGap > 25 and "high" or "medium"
		if minHitKeep <= 30 and sev == "high" then sev = "medium" end
		if campaignPenaltyMismatch then sev = worstGap > 55 and "medium" or "low" end
		local fix = IS_POE2
			and "Characters start at -50%. Quest rewards first, then suffixes on belt, boots, rings and body armour. An elemental rune in an armour piece is +14%."
			or (keys.fireResToColdLightning
				and "Your fire resistance also raises cold and lightning resistance. Stack fire resistance on gear or a Ruby Flask to cap all three."
				or "The campaign leaves -60% after Act 10. Resistance suffixes on rings, amulet, belt, boots, gloves and helmet close it; a Purity aura or a resistance flask covers a gap.")
		if campaignPenaltyMismatch then
			fix = fix .. (IS_POE2 and camp
				and string.format(" Note: PoB defaults to the endgame -60%% penalty. At level %d the character is likely in Act %d (%d%%); set it with the enemy picker in the sidebar or on the Config tab.", s.characterLevel, camp.act, camp.penalty)
				or " Note: PoB defaults to the Act 10 -60% penalty; lower it on the Config tab if still in the campaign.")
		end
		local msg = anyLowerCap
			and string.format("below cap: %s", table.concat(uncapped, ", "))
			or string.format("below the 75%% cap: %s", table.concat(uncapped, ", "))
		add("res.elemental", sev, "resistances", msg, fix)
	end
	if #dotOnlyLow > 0 then
		add("res.dot", "low", "resistances",
			string.format("hits converted, but negative resistance still applies to damage over time: %s", table.concat(dotOnlyLow, ", ")),
			"Hit damage is fully shifted away from these elements, so only matching ground effects or DoTs still use this resistance.")
	end

	local ci = keys.resists and keys.resists.Chaos
	if not keys.chaosImmune and not (ci and ci.skip) then
		if (keys.eleToChaos or 0) >= 25 then
			local cap = ci and ci.target or 75
			if s.chaosResist < cap then
				add("res.chaos-taken", s.chaosResist < 50 and "high" or "medium", "resistances",
					string.format("chaos resistance is %.0f%% (%.0f%% of elemental damage is taken as chaos)", s.chaosResist, keys.eleToChaos),
					"Elemental damage shifted to chaos uses chaos resistance instead of elemental resistance. Cap chaos resistance first.")
			end
		elseif ci and ci.dotOnly then
			if s.chaosResist < 0 then
				add("res.chaos-dot", "low", "resistances",
					string.format("chaos hits are converted, but chaos resistance is %.0f%% against chaos DoT (%.0f%%)", s.chaosResist, ci.dotKeep),
					"Chaos hits are fully shifted away, so only chaos damage over time still uses chaos resistance.")
			end
		elseif s.chaosResist < 0 then
			local fix = IS_POE2
				and "Chaos damage removes twice as much energy shield, and poison bypasses it entirely."
				or (keys.chaosNotBypassEs
					and "Chaos damage is blocked by energy shield on this build, but negative chaos resistance still multiplies hits against your pool."
					or "Chaos damage bypasses energy shield and hits life directly.")
			add("res.chaos", "low", "resistances", string.format("chaos resistance is %.0f%%", s.chaosResist), fix)
		end
	end

	-- An imported character can hold an optional point that Config does not have ticked.
	if s.passivePointsSpent > s.pointsAvailableMax + 1 then
		add("points.over", "high", "passive points", string.format("%d passive points spent but at level %d the maximum is %d", s.passivePointsSpent, s.characterLevel, s.pointsAvailableMax),
			"Check the character level on the Tree tab. If it is right, refund the extra points.", { "set_level" })
	elseif s.passivePointsSpent < s.pointsAvailableMin then
		add("points.unspent", "low", "passive points", string.format("%d of %d available passive points spent", s.passivePointsSpent, s.pointsAvailableMin),
			"Spend the rest on the Tree tab.")
	end
	local ascended = s.ascendancyName ~= null and s.ascendancyName ~= "None"
	local expectedAsc = gemUtil.expectedAscendancy(s.characterLevel)
	if expectedAsc == 0 then
		if ascended or s.ascendancyPointsUsed > 0 then
			add("asc.early", "high", "ascendancy",
				string.format("ascendancy (%s, %d point(s)) is not obtainable at level %d", tostring(s.ascendancyName ~= null and s.ascendancyName or "chosen"), s.ascendancyPointsUsed, s.characterLevel),
				IS_POE2 and "The first Trial of the Sekhemas unlocks in Act 2 around level 22. Clear the ascendancy or raise the character level."
					or "The Normal Labyrinth unlocks in Act 3 around level 33. Clear the ascendancy or raise the character level.")
		end
	elseif expectedAsc > 0 then
		if not ascended then
			add("asc.none", "medium", "ascendancy", "no ascendancy chosen",
				"Ascendancies carry 8 points of build-defining bonuses and are usually the reason to pick a class.")
		elseif s.ascendancyPointsUsed > expectedAsc then
			add("asc.over", "high", "ascendancy", string.format("%d ascendancy points allocated, but level %d expects at most %d", s.ascendancyPointsUsed, s.characterLevel, expectedAsc),
				"Lower ascendancy points to match the trials/labyrinths available at this level, or raise character level.")
		elseif s.ascendancyPointsUsed < expectedAsc then
			add("asc.under", "medium", "ascendancy", string.format("%d of %d expected ascendancy points allocated (level %d)", s.ascendancyPointsUsed, expectedAsc, s.characterLevel))
		end
	end

	local mainSkillObj = env and env.player and env.player.mainSkill
	local mainGroup = build.skillsTab.socketGroupList[s.mainSkillGroup]
	local mainEffectiveSupports = effectiveSupportCount(mainSkillObj, s.mainSkillSupports, mainGroup and mainGroup.slot)
	local mainDealsDamage = (o.CombinedDPS or 0) > 0 or (o.TotalDPS or 0) > 0 or (o.TotalDotDPS or 0) > 0 or (o.AverageDamage or 0) > 0
		or (o.Minion and ((o.Minion.CombinedDPS or 0) > 0 or (o.Minion.TotalDPS or 0) > 0))
	local function anotherSkillHasTargetSupports(target)
		for gi, group in ipairs(build.skillsTab.socketGroupList) do
			local slot = group.slot and build.itemsTab.slots[group.slot]
			if gi ~= s.mainSkillGroup and group.enabled ~= false and not (slot and slot.inactive) then
				for _, skill in ipairs(group.displaySkillList or {}) do
					local st = skill.skillTypes or {}
					local isUtil = st[SkillType.Aura] or st[SkillType.Curse] or st[SkillType.Guard] or st[SkillType.Travel]
					if not isUtil and effectiveSupportCount(skill, 0, group.slot) >= target then
						return true
					end
				end
			end
		end
		return false
	end

	if IS_POE2 and s.mainSkill ~= null and mainDealsDamage then
		local target = s.characterLevel >= 65 and 4 or (s.characterLevel >= 45 and 3 or (s.characterLevel >= 25 and 2 or 0))
		if target > 0 and mainEffectiveSupports < target and not anotherSkillHasTargetSupports(target) then
			add("supports.main", target >= 4 and mainEffectiveSupports <= 2 and "high" or "medium", "supports",
				string.format("main skill %s has %d support(s) (expected %d+ at level %d)", tostring(s.mainSkill), mainEffectiveSupports, target, s.characterLevel),
				"Most published builds add supports with Jeweller's Orbs through the campaign and use 4 or 5 in the endgame. The Skills tab lists the supports that fit.", { "list_valid_supports" })
		end
	end
	local linkSkills, itemSkill = 0, false
	for _, k in ipairs(s.skills) do
		if k.group == s.mainSkillGroup then
			linkSkills = linkSkills + 1
			itemSkill = itemSkill or k.grantedBy ~= null
		end
	end
	local isSupportOrMerc = not IS_POE2 and ((s.ascendancyName == "Luminary") or ((s.manaReservedPercent or 0) >= 85 and (s.totalDPS or 0) < 50000 and (s.minionDPS == null or (s.minionDPS or 0) < 50000)))
	local mainIsTravel = s.mainSkill ~= null and (TELEPORT_TRAVEL_SKILLS[tostring(s.mainSkill)] or ATTACK_TRAVEL_SKILLS[tostring(s.mainSkill)])
	-- A PoE1 link that holds several skills (Bane and its curses) or an item's skill says nothing about supports.
	if not IS_POE2 and s.mainSkill ~= null and mainDealsDamage and linkSkills == 1 and not itemSkill and s.characterLevel >= 68 and not (isSupportOrMerc and mainIsTravel) then
		local maxLinks = maxEquippableLinkSockets(keys)
		local target = math.min(s.characterLevel >= 85 and 5 or 4, maxLinks - 1)
		if mainEffectiveSupports < target and not anotherSkillHasTargetSupports(target) then
			add("supports.main", mainEffectiveSupports < 3 and "high" or "medium", "supports",
				string.format("main skill %s has %d effective support(s)", tostring(s.mainSkill), mainEffectiveSupports),
				"246 of the 324 ladder characters we checked have 5 supports on their largest link. The Skills tab lists the supports that fit.", { "list_valid_supports" })
		end
	end
	for _, d in ipairs(s.deadSupports) do
		add("supports.dead:" .. tostring(d.gem) .. ":" .. tostring(d.group), d.group == s.mainSkillGroup and "high" or "medium", "supports", string.format("%s in group %d does nothing: %s", tostring(d.gem), d.group, d.reason),
			"Swap it for a support that works with this skill. The Skills tab lists the ones that fit.", { "list_valid_supports" })
	end
	if IS_POE2 and s.characterLevel < 25 then
		local baseSockets = s.limits and s.limits.baseSupportSockets or 2
		for _, k in ipairs(s.skills) do
			if k.enabled and k.grantedBy == null and (k.supports or 0) > baseSockets then
				add("supports.early:" .. tostring(k.skill), "medium", "supports",
					string.format("%s has %d supports at level %d (base sockets: %d; Lesser Jeweller's Orbs drop around Act 3 / level 25+)", tostring(k.skill), k.supports, s.characterLevel, baseSockets),
					"Trim to 2 supports per skill for Act 1–2, or note that extra sockets require traded Jeweller's Orbs.")
			end
		end
	end

	local hasMainCostWarning = o.ManaCostWarning or o.LifeCostWarning or o.ESCostWarning
	if hasMainCostWarning then
		local pool = o.ManaCostWarning and "mana" or (o.LifeCostWarning and "life" or "energy shield")
		local fix = "PoB counts the skill as unusable. Drop or swap a reservation, move a reservation to another pool, add reservation efficiency, or enable any reduced-cost flask or Inspiration charges on Config."
		add("cost.main", "high", "reservation", string.format("the main skill costs more %s than is left unreserved", pool), fix)
	end

	local pobWarnings = M.build_warnings()
	for _, line in ipairs(pobWarnings.warnings) do
		-- These have their own structured findings above or below.
		local lower = line:lower()
		local isDupMainCost = hasMainCostWarning and lower:find("you do not have enough ", 1, true)
			and s.mainSkill ~= null and line:find(tostring(s.mainSkill), 1, true) and not line:find(",", 1, true)
		if not line:find("passive points allocated", 1, true) and not lower:find("requirement", 1, true) and not isDupMainCost then
			add("pob:" .. (line:gsub("%d+", "#")), line:find("available", 1, true) and "low" or "high", "pob warning", line, "Path of Building shows this warning in its sidebar. Fix it before judging the numbers.")
		end
	end
	if pobWarnings.mainSkillDisabled ~= null then
		add("main.disabled", "high", "main skill", "PoB disables the main skill: " .. pobWarnings.mainSkillDisabled,
			"Equip what the skill needs, or pick another main skill in the sidebar.", { "set_main_skill" })
	end
	if s.activeSkills > (IS_POE2 and 6 or 10) then
		add("buttons", "low", "buttons", string.format("%d skills need a keypress", s.activeSkills),
			IS_POE2 and "Most builds settle at 4-5. Extra power is usually better spent on a persistent buff, trigger or meta gem."
				or "Nine in ten PoE1 builds we checked use 10 skills or fewer. An aura, a trigger setup or a guard skill usually adds more.")
	end

	if not IS_POE2 then
		-- Flasks are a PoE1 build's cheapest defence and utility, unless The Traitor scales off empty slots.
		if s.characterLevel >= 10 and not keys.emptyFlaskCharges then
			local usableFlasks, emptyFlasks = 0, 0
			for i = 1, 5 do
				local slotName = "Flask " .. i
				local slot = build.itemsTab.slots[slotName]
				if slot and not (keys.disabledSlots and keys.disabledSlots[slotName]) then
					usableFlasks = usableFlasks + 1
					if not slot.selItemId or slot.selItemId == 0 then emptyFlasks = emptyFlasks + 1 end
				end
			end
			if emptyFlasks > 0 then
				local fix = (keys.chaosImmune or keys.noLifeRecoveryOutsideLeech)
					and "Utility flasks (resistance, armour, evasion or quicksilver) cover most gaps. Flasks with 'used when' enchants need no keypress."
					or "A life flask, a resistance or armour utility flask and a quicksilver flask cover most gaps. Flasks with 'used when' enchants need no keypress."
				add("flasks.empty", emptyFlasks >= 3 and "medium" or "low", "flasks", string.format("%d of %d flask slots empty", emptyFlasks, usableFlasks), fix)
			end
		end
		local major = (input.pantheonMajorGod and input.pantheonMajorGod ~= "None") and input.pantheonMajorGod or build.pantheonMajorGod
		local minor = (input.pantheonMinorGod and input.pantheonMinorGod ~= "None") and input.pantheonMinorGod or build.pantheonMinorGod
		if s.characterLevel >= 60 and (major == nil or major == "None") and (minor == nil or minor == "None") then
			add("pantheon", "low", "pantheon", "no pantheon gods chosen",
				"Pantheon powers are free defences unlocked in the campaign; set them on the Config tab so the calculation includes them.")
		end
	end

	if IS_POE2 then
		if s.spiritUnreserved < 0 and not keys.noSpirit then
			local missingQuestSpirit = s.characterLevel >= 35 and s.spirit < 30 and not keys.cannotGainSpiritFromEquipment
			add("spirit.over", "high", "spirit",
				string.format("spirit is over-reserved by %d (%d reserved of %d)", -s.spiritUnreserved, s.spiritReserved, s.spirit),
				missingQuestSpirit
					and "Imported builds sometimes omit campaign quest Spirit (30 after Act 1, 60 after Act 3, 100 after Act 5). On a 1.0 tree, take the campaign rewards around the class start, or trim reservations / add Spirit on sceptre, amulet or body armour."
					or "Disable or trim a persistent buff, minion or meta gem, or add spirit on sceptre, amulet or body armour.")
		elseif s.characterLevel >= 15 and s.spiritUnreserved >= 30 and not keys.ancestralBond and not keys.noSpirit then
			-- 30 spirit is the cheapest herald, so below that there is nothing to spend on.
			add("spirit.unused", s.spiritReserved == 0 and "medium" or "low", "spirit",
				string.format("%d of %d spirit unreserved", s.spiritUnreserved, s.spirit),
				"Spirit is only useful when spent. A herald reserves 30; meta gems reserve more.")
		end
		if s.characterLevel >= 15 and s.charmLimit > 0 and s.emptyCharms > 0 and not keys.emptyCharmScaling and not keys.charmLimitOverrideZero then
			add("charms.empty", "medium", "charms", string.format("%d of %d charm slots empty", s.emptyCharms, s.charmLimit),
				"Charms trigger automatically and are the cheapest answer to a specific ailment. Unique charms add a large rider on top.")
		end
		if s.charmsEquipped > s.charmLimit then
			local fix = keys.charmLimitOverrideZero
				and "Oasis sets your charm limit to 0, so equipped charms do nothing."
				or "The extra charms do nothing. Charm slots are a belt property; a Heavy Belt base can carry up to 3."
			add("charms.over", "low", "charms", string.format("%d charms equipped but the character allows %d charm slot(s)", s.charmsEquipped, s.charmLimit), fix)
		end
	end

	for _, anti in ipairs(identityUtil.antiSynergies(keys, o)) do
		add(anti.id, anti.severity, "interactions", anti.message, anti.fix)
	end

	local lifePool = keys.chaosImmune and 0 or s.life
	local esPool = (not IS_POE2 and keys.esProtectsMana and keys.manaFirst == 0) and 0 or s.energyShield
	local momPool = keys.manaFirst > 0 and ((o.ManaUnreserved or 0) + ((not IS_POE2 and keys.esProtectsMana) and s.energyShield or 0)) or 0
	local wardPool = IS_POE2 and (o.RunicWard or 0) or (o.Ward or 0)
	if s.characterLevel >= 30 and lifePool < 500 and esPool < 500 and momPool < 500 and wardPool < 500 then
		if keys.chaosImmune then
			add("pool.low", "high", "survivability", string.format("energy shield %.0f at level %d (Chaos Inoculation)", s.energyShield, s.characterLevel),
				"Chaos Inoculation sets maximum life to 1, so energy shield is your entire hit pool.")
		elseif not IS_POE2 and keys.esProtectsMana and keys.manaFirst == 0 and s.energyShield >= 500 then
			add("pool.low", "high", "survivability", string.format("life %.0f at level %d (Eldritch Battery moves energy shield to mana)", s.life, s.characterLevel),
				"Without Mind Over Matter, energy shield under Eldritch Battery does not protect life against hits.")
		else
			add("pool.low", "high", "survivability", string.format("life %.0f and energy shield %.0f at level %d", s.life, s.energyShield, s.characterLevel),
				"Defensive pools are very low for this level.")
		end
	end

	if not IS_POE2 and env and env.skillsUsed and (env.skillsUsed["Righteous Fire"] or env.skillsUsed["Righteous Fire of Arcane Devotion"]) then
		if keys.chaosImmune then
			add("rf.ci", "high", "survivability", "Righteous Fire cannot run with Chaos Inoculation",
				"Righteous Fire shuts off at 1 life. Drop Chaos Inoculation or swap Righteous Fire.")
		elseif (o.FireBuildDegen or 0) > 0 and not keys.noLifeRecoveryOutsideLeech and not keys.dissolution and not keys.agnostic then
			local net
			if keys.manaFirst > 0 then
				net = (o.NetLifeRegen or 0) + (o.NetEnergyShieldRegen or 0) + (o.NetManaRegen or 0)
			elseif (o.EnergyShieldRegenRecovery or 0) > 0 and not keys.esProtectsMana then
				net = (o.NetLifeRegen or 0) + (o.NetEnergyShieldRegen or 0)
			else
				net = o.NetLifeRegen or 0
			end
			if net < -1 then
				add("rf.degen", net < -100 and "high" or "medium", "survivability",
					string.format("Righteous Fire outburns recovery (net %.0f/s)", net),
					"Raise maximum fire resistance, add life or energy shield regeneration, or enable active recovery buffs on the Config tab.")
			end
		end
	end

	-- movementSpeedMod is a multiplier, so 1.0 is no bonus.
	if s.characterLevel >= 15 and s.movementSpeedMod < 1.15 then
		local mainTeleport = s.mainSkill ~= null and TELEPORT_TRAVEL_SKILLS[tostring(s.mainSkill)]
		local hasTravel, untickedQuicksilver, kaomsRoots = false, false, false
		for _, sk in ipairs(s.skills) do
			if sk.enabled and (TELEPORT_TRAVEL_SKILLS[sk.skill] or ATTACK_TRAVEL_SKILLS[sk.skill]) then
				hasTravel = true
				break
			end
		end
		if not IS_POE2 then
			for i = 1, 5 do
				local slot = build.itemsTab.slots["Flask " .. i]
				local item = slot and slot.selItemId and slot.selItemId ~= 0 and build.itemsTab.items[slot.selItemId]
				if item and not slot.active and item.baseName and item.baseName:lower():find("quicksilver", 1, true) then
					untickedQuicksilver = true
					break
				end
			end
			local bootsSlot = build.itemsTab.slots["Boots"]
			local boots = bootsSlot and bootsSlot.selItemId and bootsSlot.selItemId ~= 0 and build.itemsTab.items[bootsSlot.selItemId]
			if boots and (boots.title or boots.name or "") == "Kaom's Roots" then kaomsRoots = true end
		end
		if not mainTeleport then
			if untickedQuicksilver then
				add("movement", "low", "movement", string.format("movement speed is %+.0f%% (Quicksilver Flask not active in PoB)", (s.movementSpeedMod - 1) * 100),
					"Toggle your Quicksilver Flask active on the Items tab to include its movement speed, or add movement speed on boots.")
			elseif kaomsRoots or hasTravel then
				add("movement", "low", "movement", string.format("movement speed is %+.0f%%", (s.movementSpeedMod - 1) * 100),
					kaomsRoots and "Kaom's Roots carries no movement speed by design; rely on travel skills or a Quicksilver Flask."
						or "Your travel skill covers movement, though boots movement speed still speeds up dodging and Shield Charge.")
			else
				add("movement", "medium", "movement", string.format("movement speed is %+.0f%%", (s.movementSpeedMod - 1) * 100),
					IS_POE2 and "57 of 63 published builds have movement speed on their boots, usually 20-35%. It makes the campaign faster and helps you avoid hits."
						or "317 of the 327 ladder characters we checked have at least +15%, and 302 have at least +30%, with their flasks active. It makes the campaign faster and helps you avoid hits.")
			end
		end
	end

	local reqAttrs = keys.omniReq and { "omni", "str", "dex", "int" } or { "str", "dex", "int" }
	local bindingSources = {}
	for _, attr in ipairs(reqAttrs) do
		local r = s.requirements[attr]
		if r and r.from ~= null then bindingSources[tostring(r.from)] = true end
		if r and not r.met then
			add("req." .. attr, "high", "requirements", string.format("%s %d needed, %d available (from %s)", attr, r.need, r.have, r.from ~= null and r.from or "?"),
				"Only the highest requirement counts; they do not add up. Get more of the attribute from the tree or gear, lower the gem's level, or swap the item or gem that needs it.")
		end
	end
	local overLevel = s.requirements.overLevel or {}
	if #overLevel > 0 then
		for _, ov in ipairs(overLevel) do
			local what
			if ov.kind == "item" then
				what = string.format("item %s (%s)", tostring(ov.name), tostring(ov.slot or "?"))
			elseif ov.lineage then
				what = string.format("lineage support %s (group %d)", tostring(ov.name), ov.group or 0)
			elseif type(ov.tier) == "number" then
				what = string.format("%s %s (tier %d, group %d)", tostring(ov.kind), tostring(ov.name), ov.tier, ov.group or 0)
			else
				what = string.format("%s %s %d (group %d)", tostring(ov.kind), tostring(ov.name), ov.gemLevel or 0, ov.group or 0)
			end
			add("req.level:" .. tostring(ov.kind) .. ":" .. tostring(ov.name), "high", "requirements",
				string.format("character level %d needed, the build is level %d (from %s)", ov.need, s.characterLevel, what),
				"Use an item or gem you can have at this level, or lower the gem's level. If you are planning for a higher level, raise the character level on the Tree tab.", { "list_gems", "list_valid_supports", "list_bases", "set_gem_levels", "set_level" })
		end
	else
		local lr = s.requirements.level
		if lr and not lr.met then
			add("req.level", "high", "requirements", string.format("character level %d needed, the build is level %d (from %s)", lr.need, lr.have, lr.from ~= null and lr.from or "?"),
				"Use an item or gem you can have at this level, or lower the gem's level. If you are planning for a higher level, raise the character level on the Tree tab.", { "set_gem_levels", "set_level" })
		end
	end

	-- Affixes that spend a rare suffix slot on nothing the build needs.
	local deadLines = {}
	for slotName, slot in pairs(build.itemsTab.slots) do
		local item = not slot.inactive and slot.selItemId and slot.selItemId ~= 0 and build.itemsTab.items[slot.selItemId]
		if item and not slot.nodeId and item.rarity ~= "UNIQUE" and item.rarity ~= "RELIC" then
			local sourceKey = string.format("item %s (%s)", item.name or "?", slotName)
			local isGiantsWeapon = keys.giantsBlood and (slotName == "Weapon 1" or slotName == "Weapon 2")
			if not bindingSources[sourceKey] and not isGiantsWeapon then
				for _, mod in ipairs(item.explicitModLines or {}) do
					local line = (mod.line or ""):lower()
					if line:find("reduced attribute requirements", 1, true) then
						deadLines[#deadLines + 1] = string.format("%s (%s): %s", item.name or "?", slotName, (mod.line:gsub("^{.-}", "")))
					end
				end
			end
		end
	end
	if #deadLines > 0 then
		add("gear.reduced-req", "low", "gear", string.format("%d affix(es) spent on reduced attribute requirements: %s", #deadLines, table.concat(deadLines, "; ")),
			"This affix is usually wasted. Resistance, life or the attribute itself would help more in the same place. Keep it only if the item is the best you can get and nothing else meets the requirement.")
	end

	-- Attribute shortfalls surface as per-gem errors from PoB itself.
	local gemErrors = {}
	for _, group in ipairs(build.skillsTab.socketGroupList) do
		local slot = group.slot and build.itemsTab.slots[group.slot]
		if group.enabled ~= false and not (slot and slot.inactive) then
			for _, gem in ipairs(group.gemList) do
				if gem.enabled ~= false and gem.errMsg then
					gemErrors[#gemErrors + 1] = (gem.nameSpec or "gem") .. ": " .. tostring(gem.errMsg)
				end
			end
		end
	end
	if #gemErrors > 0 then
		add("gems.errors", "high", "gems", string.format("%d gem problem(s): %s", #gemErrors, table.concat(gemErrors, "; ")),
			"PoB does not recognise the gem's name, or a support sits where an active skill is needed. Fix the name or replace the gem.")
	end

	local order = { high = 1, medium = 2, low = 3 }
	table.sort(findings, function(a, b)
		if order[a.severity] ~= order[b.severity] then return order[a.severity] < order[b.severity] end
		return a.area < b.area
	end)
	local ignoredAt = M._health.state()
	local counts, ignored = { high = 0, medium = 0, low = 0 }, 0
	for _, f in ipairs(findings) do
		local at = ignoredAt[f.id]
		f.ignored = at ~= nil and M._health.RANK[at] >= M._health.RANK[f.severity]
		if f.ignored then ignored = ignored + 1 else counts[f.severity] = counts[f.severity] + 1 end
	end
	return { findings = findings, high = counts.high, medium = counts.medium, low = counts.low, ignored = ignored }
end

function M._health.set(p, severity)
	ensureBuild()
	local id = p and p.id
	if type(id) ~= "string" or id == "" then error("finding id required", 0) end
	M._health.state()[id] = severity
	M._health.state()
	M._health.rev = M._health.rev + 1
	build.modFlag = true
	frame()
	return M.sanity_check()
end

M.ignore_finding = function(p)
	local severity = p and p.severity
	if not M._health.RANK[severity] then error("severity must be high, medium or low", 0) end
	return M._health.set(p, severity)
end

M.restore_finding = function(p)
	return M._health.set(p, nil)
end

M.stage_limits = function(p)
	ensureBuild()
	return gemUtil.stageLimits(p and p.level or build.characterLevel)
end

return M
