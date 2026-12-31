local LIST, OUT, MODE = os.getenv("REDUX_ITEMS_LIST"), os.getenv("REDUX_ITEMS_EXPECT"), os.getenv("REDUX_ITEMS_MODE") or "builds"
local IS_POE2 = data.itemBasesByName ~= nil
local fmt, concat = string.format, table.concat
local escapes = { ['"'] = '\\"', ["\\"] = "\\\\", ["\n"] = "\\n", ["\r"] = "\\r", ["\t"] = "\\t" }
local function str(s) return '"' .. s:gsub('[%c"\\]', function(c) return escapes[c] or fmt("\\u%04x", c:byte()) end) .. '"' end
local function num(n)
	if n ~= n then return '"nan"' end
	if n == math.huge then return "1e308" end
	if n == -math.huge then return "-1e308" end
	return fmt("%.17g", n)
end
local function encode(v, buf, depth)
	local t = type(v)
	if t == "string" then buf[#buf + 1] = str(v)
	elseif t == "number" then buf[#buf + 1] = num(v)
	elseif t == "boolean" then buf[#buf + 1] = tostring(v)
	elseif t == "table" and depth < 6 then
		if #v > 0 or next(v) == nil then
			buf[#buf + 1] = "["
			for i = 1, #v do if i > 1 then buf[#buf + 1] = "," end encode(v[i], buf, depth + 1) end
			buf[#buf + 1] = "]"
			return
		end
		local first = true
		buf[#buf + 1] = "{"
		for k, x in pairs(v) do
			if type(k) == "string" and type(x) ~= "function" then
				if not first then buf[#buf + 1] = "," end
				first = false
				buf[#buf + 1] = str(k) .. ":"
				encode(x, buf, depth + 1)
			end
		end
		buf[#buf + 1] = "}"
	else buf[#buf + 1] = "null" end
end

local function numbers(t)
	local r = { ["?"] = true }
	for k, v in pairs(t or {}) do
		if type(k) == "string" and (type(v) == "number" or type(v) == "boolean" or type(v) == "string") then r[k] = k == "clusterJewelValid" and (v and true or false) or v end
	end
	return r
end
local function modNames(list)
	local r = {}
	for _, line in ipairs(list or {}) do
		local names = {}
		for _, m in ipairs(line.modList or {}) do names[#names + 1] = m.name .. "=" .. (type(m.value) == "number" and fmt("%.8g", m.value) or type(m.value)) end
		r[#r + 1] = concat(names, "|")
	end
	return r
end
local function state(item)
	local req = item.requirements or {}
	local weapon = item.weaponData or {}
	return {
		name = item.name or "", base = item.base and (item.base.id or item.base.baseId or item.baseName) or "",
		quality = item.quality or false, crafted = item.crafted and true or false,
		level = req.level or false, natural = req.naturalLevel or false,
		str = req.strMod or false, dex = req.dexMod or false, int = req.intMod or false,
		weapon1 = numbers(weapon[1]), weapon2 = numbers(weapon[2]),
		armour = numbers(item.armourData), flask = numbers(item.flaskData), charm = numbers(item.charmData),
		tincture = numbers(item.tinctureData), jewel = numbers(item.jewelData), socketed = item.socketedJewelEffectModifier or false,
		spirit = item.spiritValue or false, charms = item.charmLimit or false,
		radius = item.jewelRadiusIndex or false, sockets = #(item.sockets or {}),
		affixLimit = item.affixLimit or false,
		prefixLimit = item.prefixes and item.prefixes.limit or false, suffixLimit = item.suffixes and item.suffixes.limit or false,
		anoint = item.canBeAnointed and true or false, corruptible = item.corruptible and true or false,
		explicit = modNames(item.explicitModLines), implicit = modNames(item.implicitModLines),
		enchant = modNames(item.enchantModLines), rune = modNames(item.runeModLines),
	}
end

local out = assert(io.open(OUT, "w"))
local seen, count = {}, 0
local function emit(source, how, ok, item, text)
	count = count + 1
	local buf = {}
	encode({ source, how, ok and text or "error: " .. tostring(text), ok and state(item) or {} }, buf, 0)
	out:write(concat(buf), "\n")
end

local function saved(list)
	local n = 0
	for _, line in ipairs(list) do if not line.addedFromBase then n = n + 1 end end
	return n
end
local ALTS = { "variantAlt", "variantAlt2", "variantAlt3", "variantAlt4", "variantAlt5" }
local HAS = { "hasAltVariant", "hasAltVariant2", "hasAltVariant3", "hasAltVariant4", "hasAltVariant5" }

local function load(node)
	local item = new("Item"):Item("")
	item.variant = tonumber(node.attrib.variant)
	for i, key in ipairs(ALTS) do
		if node.attrib[key] then item[HAS[i]] = true item[key] = tonumber(node.attrib[key]) end
	end
	local ranges, ignore = 0, false
	for _, child in ipairs(node) do if type(child) == "table" and child.elem == "ModRange" then ranges = ranges + 1 end end
	for _, child in ipairs(node) do
		if type(child) == "string" then
			item:ParseRaw(child)
			if not IS_POE2 then
				ignore = ranges > saved(item.enchantModLines) + #item.scourgeModLines + #item.implicitModLines + #item.explicitModLines + #item.crucibleModLines
			end
		elseif child.elem == "ModRange" and not ignore then
			local id, range = tonumber(child.attrib.id) or 0, tonumber(child.attrib.range) or 1
			local lists = IS_POE2 and { item.buffModLines, item.enchantModLines, item.runeModLines, item.implicitModLines, item.explicitModLines }
				or { item.buffModLines, item.enchantModLines, item.scourgeModLines, item.implicitModLines, item.explicitModLines, item.crucibleModLines }
			for _, list in ipairs(lists) do
				local n = IS_POE2 and #list or saved(list)
				if id <= n then
					if not list[id].rangeFromValue then list[id].range = range end
					break
				end
				id = id - n
			end
		end
	end
	if item.base then
		if IS_POE2 and item.jewelSocketCount == 0 then
			item.jewelSocketCount = ({ ["Tabula Rasa"] = 6, ["Sekhema's Resolve"] = 1 })[item.title] or 0
		end
		item:BuildModList()
	end
	return item
end

if MODE == "builds" then
	for path in io.lines(LIST) do
		local root = common.xml.LoadXMLFile(path)
		for _, section in ipairs(root and root[1] or {}) do
			if type(section) == "table" and section.elem == "Items" then
				for _, node in ipairs(section) do
					if type(node) == "table" and node.elem == "Item" then
						local parts, variants = {}, {}
						for _, child in ipairs(node) do
							if type(child) == "string" then parts[#parts + 1] = child
							elseif child.elem == "ModRange" then parts[#parts + 1] = { child.attrib.id or "", child.attrib.range or "" } end
						end
						variants[1] = node.attrib.variant or ""
						for i, key in ipairs(ALTS) do variants[i + 1] = node.attrib[key] or "" end
						local key = {}
						encode({ variants, parts }, key, 0)
						key = concat(key):gsub("Unique ID: %x+", "")
						if not seen[key] then
							seen[key] = true
							local item
							local ok, text = pcall(function() item = load(node) return item.base and item:BuildRaw() or "" end)
							emit(path:match("([^/\\]+)%.xml$") .. "#" .. (node.attrib.id or ""), { variants, parts }, ok, item, text)
						end
					end
				end
			end
		end
	end
else
	local raws = {}
	if MODE == "database" then
		for _ = 1, 100000 do
			if not (main.uniqueDB.loading or main.rareDB.loading) then break end
			main.onFrameFuncs.LoadItems()
		end
		for _, kind in ipairs({ "uniqueDB", "rareDB" }) do
			for name, item in pairs(main[kind].list) do
				local ok, text = pcall(item.BuildRaw, item)
				emit(kind .. ":" .. name, {}, ok, item, text)
			end
		end
	else
		local file = assert(io.open(LIST, "rb"))
		local all, n = file:read("*a"), 0
		file:close()
		for raw in all:gmatch("([^\1]+)\1") do
			n = n + 1
			local path = "text" .. n
			local item
			local ok, text = pcall(function() item = new("Item"):Item(raw) return item.base and item:BuildRaw() or "" end)
			emit(path, { raw }, ok, item, text)
		end
	end
end
out:close()
return { items = count }
