local OUT = os.getenv("REDUX_ITEMS_OUT")
local IS_POE2 = data.itemBasesByName ~= nil
local fmt, rep, concat = string.format, string.rep, table.concat

local escapes = { ['"'] = '\\"', ["\\"] = "\\\\", ["\n"] = "\\n", ["\r"] = "\\r", ["\t"] = "\\t" }
local function str(s)
	return '"' .. s:gsub('[%c"\\]', function(c) return escapes[c] or fmt("\\u%04x", c:byte()) end) .. '"'
end
local function num(n)
	if n ~= n then return '"nan"' end
	if n == math.huge then return "1e308" end
	if n == math.floor(n) and math.abs(n) < 1e15 then return fmt("%d", n) end
	return fmt("%.17g", n)
end
local encode
function encode(v, buf, depth)
	local t = type(v)
	if t == "string" then buf[#buf + 1] = str(v)
	elseif t == "number" then buf[#buf + 1] = num(v)
	elseif t == "boolean" then buf[#buf + 1] = tostring(v)
	elseif t == "table" then
		if depth > 24 then buf[#buf + 1] = "null" return end
		local n = #v
		local keys = {}
		for k in pairs(v) do
			if not (type(k) == "number" and k >= 1 and k <= n and k == math.floor(k)) then keys[#keys + 1] = k end
		end
		if #keys == 0 and (n > 0 or next(v) == nil) then
			buf[#buf + 1] = "["
			for i = 1, n do if i > 1 then buf[#buf + 1] = "," end encode(v[i], buf, depth + 1) end
			buf[#buf + 1] = "]"
			return
		end
		table.sort(keys, function(a, b)
			if type(a) == type(b) and type(a) ~= "boolean" then return a < b end
			return tostring(a) < tostring(b)
		end)
		buf[#buf + 1] = "{"
		local first = true
		if n > 0 then
			buf[#buf + 1] = '"#":['
			for i = 1, n do if i > 1 then buf[#buf + 1] = "," end encode(v[i], buf, depth + 1) end
			buf[#buf + 1] = "]"
			first = false
		end
		for _, k in ipairs(keys) do
			local x = v[k]
			if type(x) ~= "function" and type(x) ~= "userdata" and k ~= "_grantedEffect" then
				if not first then buf[#buf + 1] = "," end
				first = false
				buf[#buf + 1] = str(type(k) == "number" and "@" .. num(k) or tostring(k)) .. ":"
				encode(x, buf, depth + 1)
			end
		end
		buf[#buf + 1] = "}"
	else buf[#buf + 1] = "null" end
end
local function toJson(v) local buf = {} encode(v, buf, 0) return concat(buf) end

local tables = {}
do
	local seen = {}
	local function walk(f)
		if seen[f] then return end
		seen[f] = true
		for i = 1, 250 do
			local n, v = debug.getupvalue(f, i)
			if not n then break end
			if type(v) == "table" then tables[n] = tables[n] or v
			elseif type(v) == "function" then
				if n == "parseMod" then tables.parseModRaw = v end
				local info = debug.getinfo(v)
				if info.what ~= "C" and info.source:find("ModParser") then walk(v) end
			end
		end
	end
	walk(modLib.parseMod)
end

local lines, lineSet = {}, {}
local function addLine(line)
	line = line:gsub("%b{}", ""):gsub(" ?%(%l+%)$", "")
	for _, l in ipairs({ line, (line:gsub("\n", " ")) }) do
		if #l > 0 and not lineSet[l] then lineSet[l] = true lines[#lines + 1] = l end
	end
end
local function addRanged(line)
	line = line:gsub("%b{}", "")
	for _, r in ipairs({ 0, 0.5, 1 }) do
		local ok, l = pcall(itemLib.applyRange, line, r)
		if ok then addLine(l) end
	end
	addLine(line)
end
for line in pairs(modLib.parseModCache) do addLine(line) end
for name, pool in pairs(data.itemMods) do
	if not (name == "Item" and not IS_POE2) then
		for _, mod in pairs(pool) do
			if type(mod) == "table" then
				for _, line in ipairs(mod) do if type(line) == "string" then addRanged(line) end end
				for _, sub in pairs(mod) do
					if type(sub) == "table" then
						local all = {}
						for _, line in ipairs(sub) do if type(line) == "string" then addRanged(line) all[#all + 1] = line end end
					end
				end
				if type(mod[1]) == "string" and mod[2] then addRanged(concat(mod, " ")) end
			end
		end
	end
end
for _, list in pairs(data.uniques) do
	for _, raw in pairs(list) do for line in raw:gmatch("[^\r\n]+") do addRanged(line:gsub("^%s+", "")) end end
end
for text in pairs(data.modScalability) do
	addLine((text:gsub("#", "10")))
	for line in text:gmatch("[^\n]+") do addLine((line:gsub("#", "10"))) end
end
local function addAll(t)
	for _, v in pairs(t) do
		if type(v) == "table" then addAll(v) elseif type(v) == "string" and v:find(" ") then addRanged(v) end
	end
end
if data.enchantments then addAll(data.enchantments) end
local function upvalue(f, name, depth)
	for i = 1, 250 do
		local n, v = debug.getupvalue(f, i)
		if not n then return end
		if n == name then return v end
		local found = depth > 0 and type(v) == "function" and upvalue(v, name, depth - 1)
		if found then return found end
	end
end
local function shared(name)
	for _, v in pairs(tables.specialModList) do
		local found = type(v) == "function" and upvalue(v, name, 1)
		if found then return found end
	end
	return {}
end
for name in pairs(shared("gemIdLookup")) do
	for _, before in ipairs(IS_POE2 and { "Grants Skill: Level 10 ", "Grants Skill: " } or { "Grants Level 10 ", "Grants " }) do
		addLine(before .. name)
		if not IS_POE2 then addLine(before .. name .. " Skill") end
	end
	addLine("Socketed Gems are Supported by Level 10 " .. name)
end
local function complete(pattern) return pattern:find("^%^?grants ") or pattern:find("supported by level", 1, true) end
local conquerors = {}
for _, v in pairs(tables.specialModList) do
	conquerors = type(v) == "function" and upvalue(v, "conquerorList", 1) or conquerors
end
for _, list in pairs(data.uniques) do
	for _, raw in pairs(list) do
		for line in raw:gmatch("[^\r\n]+") do
			local first, name = line:match("^(.*%d.* )(%S+)$")
			local known = name and conquerors[name:lower()]
			for other, conqueror in pairs(known and conquerors or {}) do
				if conqueror.type == known.type then addRanged(first .. other:gsub("^%l", string.upper)) end
			end
		end
	end
end
local extra = os.getenv("REDUX_ITEMS_LINES")
if extra then for line in io.lines(extra) do addLine(line) end end
table.sort(lines)

local function fullKey(caps)
	local out = {}
	for i = 1, 5 do if type(caps[i]) == "string" then out[#out + 1] = caps[i] end end
	return concat(out, "\1")
end
local records = {}
local originals = {}
local function wrap(list, listName)
	for pattern, fn in pairs(list) do
		if type(fn) == "function" then
			local rec = { fn = fn, samples = {}, seen = {}, calls = {} }
			records[listName .. "\0" .. pattern] = rec
			originals[#originals + 1] = { list, pattern, fn }
			rec.numericFirst = listName ~= "preFlagList"
			list[pattern] = function(...)
				local n = select("#", ...)
				local caps = { ... }
				if rec.numericFirst then table.remove(caps, 1) n = n - 1 end
				local shape = {}
				for i = 1, 5 do
					local c = caps[i]
					if type(c) == "string" and not tonumber(c) then shape[#shape + 1] = c end
				end
				local key = concat(shape, "\1")
				if #shape < #caps then rec.calls[fullKey(caps)] = { key = key, caps = caps } end
				if not rec.seen[key] then
					rec.seen[key] = true
					rec.samples[#rec.samples + 1] = { key = key, caps = caps }
				end
				return fn(...)
			end
		end
	end
end
wrap(tables.specialModList, "specialModList")
wrap(tables.preFlagList, "preFlagList")
wrap(tables.modTagList, "modTagList")
local failures = 0
for _, line in ipairs(lines) do
	for order = 1, 2 do
		if not pcall(tables.parseModRaw, line, order) then failures = failures + 1 end
		if not IS_POE2 and line:find("within [%d%.]+ metre") then
			local near = line:lower()
			for _, rewrite in ipairs(tables.nearbyRewrites) do near = near:gsub(rewrite[1], rewrite[2]) end
			pcall(tables.parseModRaw, near, order)
		end
	end
end
for _, o in ipairs(originals) do o[1][o[2]] = o[3] end

local function callWith(rec, caps)
	local args = {}
	for i = 1, 5 do args[i] = caps[i] end
	local ok, a, b
	if rec.numericFirst then
		local first = caps[1]
		if rec.tag then first = (caps[1] or ""):match("%d+") and tonumber(caps[1]) or caps[1]
		else first = tonumber(caps[1]) end
		ok, a, b = pcall(rec.fn, first, unpack(args, 1, 5))
	else
		ok, a, b = pcall(rec.fn, unpack(args, 1, 5))
	end
	if not ok then return false end
	return true, { a, b }
end

local function same(a, b) return math.abs(a - b) <= 1e-9 * math.max(1, math.abs(a), math.abs(b)) end
local opaque = 0
local function fitProduct(base, shifted)
	local terms, scale = {}, base
	for i, pair in pairs(shifted) do
		if base == 0 or pair.at == 0 or type(pair[1]) ~= "number" or type(pair[2]) ~= "number" then return nil end
		if not (same(pair[1], base) and same(pair[2], base)) then
			local power
			for _, p in ipairs({ 1, -1 }) do
				if same(pair[1], base * ((pair.at + 1) / pair.at) ^ p) and same(pair[2], base * ((pair.at + 3) / pair.at) ^ p) then power = p end
			end
			if not power then return nil end
			terms[#terms + 1] = { i, power }
			scale = scale / pair.at ^ power
		end
	end
	return { ["$q"] = terms, ["$k"] = scale }
end
local function fit(base, shifted, depth)
	if type(base) == "number" then
		local linear, moving = true, 0
		for _, pair in pairs(shifted) do
			if type(pair[1]) == "number" and type(pair[2]) == "number" then
				if not same(pair[2] - base, 3 * (pair[1] - base)) then linear = false end
				if not same(pair[1], base) then moving = moving + 1 end
			end
		end
		local product = (not linear or moving > 1) and fitProduct(base, shifted)
		if product then return product end
		local terms, sum = {}, base
		for i, pair in pairs(shifted) do
			if type(pair[1]) ~= "number" or type(pair[2]) ~= "number" then opaque = opaque + 1 return base end
			local slope = pair[1] - base
			if not same(pair[2] - base, 3 * slope) then opaque = opaque + 1 return base end
			if math.abs(slope) > 1e-12 then terms[#terms + 1] = { i, slope } sum = sum - slope * pair.at end
		end
		if #terms == 0 then return base end
		if math.abs(sum) < 1e-9 then sum = 0 end
		return { ["$n"] = terms, ["$b"] = sum }
	elseif type(base) == "string" then
		for i, pair in pairs(shifted) do
			if type(pair[1]) == "string" and pair[1] ~= base then
				local s = tostring(pair.at)
				local a, b = base:find(s, 1, true)
				if a then return { ["$s"] = base:sub(1, a - 1) .. "\1" .. i .. "r\1" .. base:sub(b + 1) } end
				opaque = opaque + 1
			end
		end
		return base
	elseif type(base) == "table" then
		if depth > 8 then return nil end
		local out = {}
		for k, v in pairs(base) do
			local sub = {}
			for i, pair in pairs(shifted) do
				sub[i] = { type(pair[1]) == "table" and pair[1][k], type(pair[2]) == "table" and pair[2][k], at = pair.at }
			end
			out[k] = fit(v, sub, depth + 1)
		end
		return out
	elseif type(base) == "function" then return "function"
	end
	return base
end
local function titleCase(s) return (s:gsub("(%a)([%w']*)", function(a, b) return a:upper() .. b end)) end
local function generalise(v, caps)
	if type(v) == "string" then
		for i = 1, 5 do
			local c = caps[i]
			if type(c) == "string" and not tonumber(c) and #c > 1 then
				for _, form in ipairs({ { "r", c }, { "t", titleCase(c) }, { "n", (titleCase(c):gsub(" ", "")) }, { "u", c:sub(1, 1):upper() .. c:sub(2) } }) do
					local a, b = v:find(form[2], 1, true)
					if a then return { ["$s"] = v:sub(1, a - 1) .. "\1" .. i .. form[1] .. "\1" .. v:sub(b + 1) } end
				end
			end
		end
		return v
	elseif type(v) == "table" and not v["$n"] and not v["$s"] and not v["$q"] then
		local out = {}
		for k, x in pairs(v) do out[k] = generalise(x, caps) end
		return out
	end
	return v
end
local function template(rec, caps)
	local ok, base = callWith(rec, caps)
	if not ok then return nil end
	local shifted = {}
	for i = 1, 5 do
		local n = type(caps[i]) == "string" and tonumber(caps[i])
		if n then
			local c1, c3 = {}, {}
			for j = 1, 5 do c1[j] = caps[j] c3[j] = caps[j] end
			c1[i], c3[i] = tostring(n + 1), tostring(n + 3)
			local ok1, r1 = callWith(rec, c1)
			local ok3, r3 = callWith(rec, c3)
			if ok1 and ok3 then shifted[i] = { r1, r3, at = n } end
		end
	end
	local out = fit(base, shifted, 0)
	return { r = out[1], x = out[2] }
end
local function filled(v, caps)
	if type(v) ~= "table" then return v end
	if v["$n"] then
		local sum = v["$b"]
		for _, term in ipairs(v["$n"]) do sum = sum + term[2] * tonumber(caps[term[1]]) end
		return sum
	elseif v["$q"] then
		local product = v["$k"]
		for _, term in ipairs(v["$q"]) do product = product * tonumber(caps[term[1]]) ^ term[2] end
		return product
	elseif v["$s"] then return (v["$s"]:gsub("\1(%d)r\1", function(i) return caps[tonumber(i)] end))
	end
	local out = {}
	for k, x in pairs(v) do out[k] = filled(x, caps) end
	return out
end
local function alike(a, b)
	if type(a) == "number" and type(b) == "number" then return a == b or same(a, b) end
	if type(a) ~= "table" or type(b) ~= "table" then return a == b end
	for k, v in pairs(a) do if not alike(v, b[k]) then return false end end
	for k in pairs(b) do if a[k] == nil then return false end end
	return true
end
local exact = 0
local function exceptions(rec, templates)
	for _, s in ipairs(rec.samples) do
		local at
		for i = 1, 5 do if type(s.caps[i]) == "string" and tonumber(s.caps[i]) then at = not at and i or 0 end end
		for n = 1, at and at > 0 and 100 or 0 do
			local caps = {}
			for i, c in pairs(s.caps) do caps[i] = i == at and tostring(n) or c end
			rec.calls[fullKey(caps)] = { key = s.key, caps = caps }
		end
	end
	local out = {}
	for full, call in pairs(rec.calls) do
		local t = templates[call.key]
		local ok, result = callWith(rec, call.caps)
		if ok and t then
			local real = fit({ r = result[1], x = result[2] }, {}, 0)
			if not alike(filled(t, call.caps), real) then out[full] = real exact = exact + 1 end
		end
	end
	return next(out) and out
end
local unsampled, uncallable = 0, 0
local function encodeList(list, listName)
	local out = {}
	for pattern, v in pairs(list) do
		if type(v) == "function" then
			local rec = records[listName .. "\0" .. pattern]
			rec.tag = listName == "modTagList"
			local entry = { p = pattern, by = {} }
			local templates = {}
			for _, s in ipairs(rec.samples) do
				local t = template(rec, s.caps)
				if t then
					templates[s.key] = t
					if not entry.default then entry.default = generalise(t, s.caps) end
					if s.key ~= "" then entry.by[s.key] = t end
				end
			end
			for _, s in ipairs(rec.samples) do
				if s.key ~= "" and complete(pattern) then
					local caps = {}
					for i, c in pairs(s.caps) do caps[i] = type(c) == "string" and not tonumber(c) and "zqxv" or c end
					local ok, unknown = callWith(rec, caps)
					if ok and (unknown[1] == nil or type(unknown[1]) == "table" and next(unknown[1]) == nil) then
						entry.default = { r = unknown[1], x = unknown[2] }
					end
					break
				end
			end
			if not entry.default then
				unsampled = unsampled + 1
				local kinds = {}
				for cap in pattern:gmatch("%b()") do kinds[#kinds + 1] = cap:find("%%d") and "10" or false end
				for _, word in ipairs({ "fire", "strength", "life", "power", "helmet", "physical damage" }) do
					local caps = {}
					for i, k in ipairs(kinds) do caps[i] = k or word end
					local t = template(rec, caps)
					if t then entry.default = generalise(t, caps) break end
				end
				if not entry.default then uncallable = uncallable + 1 entry.default = { r = { { name = "Unknown", type = "LIST", value = pattern, flags = 0, keywordFlags = 0 } } } end
			end
			entry.at = exceptions(rec, templates) or nil
			if next(entry.by) == nil then entry.by = nil end
			out[#out + 1] = entry
		else
			out[#out + 1] = { p = pattern, v = v }
		end
	end
	table.sort(out, function(a, b) return a.p < b.p end)
	return out
end

local parser = { special = encodeList(tables.specialModList, "specialModList"), preFlag = encodeList(tables.preFlagList, "preFlagList"), tag = encodeList(tables.modTagList, "modTagList") }
for _, pair in ipairs({ { "form", "formList" }, { "preSkill", "preSkillNameList" }, { "skill", "skillNameList" }, { "pen", "penTypes" }, { "name", "modNameList" },
	{ "baseCost", "baseCostTypes" }, { "cost", "costTypes" }, { "flagType", "flagTypes" }, { "flag", "modFlagList" }, { "suffix", "suffixTypes" } }) do
	parser[pair[1]] = encodeList(tables[pair[2]], pair[2])
end
parser.regen, parser.degen, parser.damage = tables.regenTypes, tables.degenTypes, tables.dmgTypes
parser.status = tables.statusToEffectMap
parser.unsupported = tables.unsupportedModList
parser.jewel = {}
for pattern, entry in pairs(tables.jewelFuncList) do parser.jewel[pattern] = entry.type end
if tables.clusterJewelSkills then
	parser.cluster = {}
	for line, mods in pairs(tables.clusterJewelSkills) do parser.cluster[line] = mods end
end
parser.nearby = tables.nearbyRewrites
parser.consts = { attack = KeywordFlag.Attack, spell = KeywordFlag.Spell, thorns = ModFlag.Thorns or 0, banner = SkillType.Banner }

local d = { parser = parser }
local function baseRef(base) return base.id or base.name end
local bases = {}
for id, base in pairs(data.itemBases) do
	local copy = {}
	for k, v in pairs(base) do copy[k] = v end
	local tags = {}
	for t, on in pairs(base.tags or {}) do if on then tags[#tags + 1] = t end end
	table.sort(tags)
	copy.tags = tags
	copy.implicitLines = nil
	copy.id = nil
	bases[id] = copy
end
d.bases = bases
local keyOf = {}
for id, base in pairs(data.itemBases) do keyOf[base] = id end
if IS_POE2 then
	d.basesByName = {}
	for name, list in pairs(data.itemBasesByName) do
		local ids = {}
		for i, base in ipairs(list) do ids[i] = keyOf[base] end
		d.basesByName[name] = ids
	end
	d.renamedBases = data.renamedBases
	d.renamedUniques = data.renamedUniques
	d.runeforgingCrafts = data.runeforgingCrafts
	d.characterSkillDisplayMods = data.characterSkillDisplayMods
	d.emotions = data.emotions
	d.affinities = data.affinities
	d.charmEmpowerments = data.charmEmpowerments
	d.runeInfluences = data.runeInfluences
	d.statLookups = data.statLookups
	d.incursionBases = data.incursionBases
end
d.baseLists = {}
for type, list in pairs(data.itemBaseLists) do
	local out = {}
	for i, e in ipairs(list) do out[i] = { label = e.label, name = e.name, search = e.searchFilter, id = keyOf[e.base] } end
	d.baseLists[type] = out
end
d.baseTypes = data.itemBaseTypeList
d.pools = {}
for name, pool in pairs(data.itemMods) do
	if IS_POE2 or name ~= "Item" then d.pools[name] = pool end
end
if not IS_POE2 then
	d.pools.Vestigial = nil
	d.masterMods = data.masterMods
	d.enchantments = data.enchantments
	d.enchantmentSource = data.enchantmentSource
	d.veiledMods = data.veiledMods
	d.beastCraft = data.beastCraft
	d.necropolisMods = data.necropolisMods
	d.crucible = data.crucible
	d.foulbornMap = data.foulbornMap
	d.vestigialModMappings = data.vestigialModMappings
	d.vestigialUniqueBaseTypes = data.vestigialUniqueBaseTypes
	d.clusterJewels = data.clusterJewels
	d.viscera = data.viscera
	d.casterTagCrucibleUniques = data.casterTagCrucibleUniques
	d.minionTagCrucibleUniques = data.minionTagCrucibleUniques
	d.rareLikeUniques = {}
	for name, u in pairs(data.rareLikeUniques) do
		local ids = {}
		for id in pairs(u.affixes) do ids[#ids + 1] = id end
		table.sort(ids)
		local tags
		if u.validBases then
			tags = {}
			for i, b in ipairs(u.validBases) do
				tags[i] = {}
				for t, on in pairs(b.base.tags) do if on then table.insert(tags[i], t) end end
				table.sort(tags[i])
			end
		end
		d.rareLikeUniques[name] = { ids = ids, baseTags = tags, prefixLimit = u.prefixLimit, suffixLimit = u.suffixLimit, ignoreModType = u.ignoreModType,
			allowDuplicateGroups = u.allowDuplicateGroups, supportsCustomModifiers = u.supportsCustomModifiers }
	end
end
d.essences = data.essences
d.uniques = {}
for type, list in pairs(data.uniques) do
	local out = {}
	for _, raw in pairs(list) do out[#out + 1] = raw end
	d.uniques[type] = out
end
d.rares = data.rares
d.modScalability = data.modScalability
d.highPrecisionMods = data.highPrecisionMods
d.defaultHighPrecision = data.defaultHighPrecision
d.jewelRadius = data.jewelRadius
d.itemTagSpecial = data.itemTagSpecial
d.itemTagSpecialExclusionPattern = data.itemTagSpecialExclusionPattern
d.weaponTypes = data.weaponTypeInfo
d.keystones = data.keystones
d.modFamilies = (__mod_families or {})[IS_POE2 and "poe2" or "poe1"]
d.affinities = data.affinities
d.charmEmpowerments = data.charmEmpowerments
d.flavour = {}
for _, entry in pairs(data.flavourText) do
	if entry.name and entry.id and entry.text then
		local text = type(entry.text) == "table" and entry.text or { entry.text }
		d.flavour[entry.name] = d.flavour[entry.name] or {}
		d.flavour[entry.name][entry.id] = { text = text, origin = entry.origin }
	end
end
for _, list in pairs(d.flavour) do
	for id in pairs(list) do list.first = id break end
end
if not IS_POE2 then
	local function categories(name)
		local out = {}
		for id, entry in pairs(require(name)) do out[id] = entry.categories end
		return out
	end
	d.delveDrop = categories("Data.DelveDropOnly")
	d.incursionDrop = categories("Data.IncursionDropOnly")
end

local f = assert(io.open(OUT, "wb"))
f:write(toJson(d))
f:close()

local expected = os.getenv("REDUX_ITEMS_EXPECT")
if expected then
	local e = assert(io.open(expected, "wb"))
	local cache = modLib.parseModCache
	for _, line in ipairs(lines) do
		cache[line] = nil
		local ok, mods, rest = pcall(modLib.parseMod, line)
		if ok then
			e:write("[", str(line), ",", mods and toJson(mods) or "null", ",", rest and str(rest) or "null", "]\n")
		else e:write("[", str(line), ',"error",', str(tostring(mods)), "]\n") end
	end
	e:close()
end
return { lines = #lines, failures = failures, unsampled = unsampled, uncallable = uncallable, opaque = opaque, exact = exact }
