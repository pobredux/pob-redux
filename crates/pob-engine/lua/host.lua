-- Headless SimpleGraphic host for pob-engine.
--
-- Path of Building is written against "SimpleGraphic", a small C++ host that
-- provides rendering, input, file search, compression and a few process
-- services as Lua globals. This file provides the same globals for a headless
-- process: rendering and input are no-ops, everything else delegates to Rust
-- through the `__native` table. Mirrors src/_SimpleGraphic.def.lua upstream.
--
-- Rust sets `__pob_root`, `__user_dir`, `__data_dir` (optional) and `__native` before running this.

local root, userDir, dataDir, native = __pob_root, __user_dir, __data_dir, __native
local cache = native.cache

local function norm(p)
	return (p:gsub("\\", "/"))
end

root = norm(root):gsub("/+$", "")
userDir = norm(userDir):gsub("/+$", "")
if dataDir then dataDir = norm(dataDir):gsub("/+$", "") end

local function isAbsolute(p)
	local c = p:sub(1, 1)
	return c == "/" or c == "\\" or p:match("^%a:[/\\]") ~= nil
end

local function resolve(p)
	if type(p) ~= "string" or p == "" then
		return p
	end
	p = norm(p)
	if isAbsolute(p) then
		return p
	end
	return root .. "/" .. p
end

-- PoB addresses its own files relative to the runtime's working directory.
-- Redirect relative paths to the vendored PoB root so the host process keeps
-- its own CWD. The vendored tree is read-only once installed, so writes into
-- it (PoB's runtime caches, e.g. Data/QueryMods.lua) land in a per-user
-- overlay directory instead; reads fall back to the overlay.
do
	local io_open, io_lines, os_remove, os_rename = io.open, io.lines, os.remove, os.rename
	local l_loadfile, l_dofile = loadfile, dofile
	local rootTag = root:match("([^/]+)$") or "pob"
	local cacheDir = userDir .. "/pob-redux-cache/" .. rootTag
	local function underRoot(abs)
		return type(abs) == "string" and abs:sub(1, #root) == root and (#abs == #root or abs:sub(#root + 1, #root + 1) == "/")
	end
	local function cachePath(abs)
		return cacheDir .. abs:sub(#root + 1)
	end
	local function dataPath(abs)
		return dataDir and (dataDir .. abs:sub(#root + 1)) or nil
	end
	local function preferOverlay(abs)
		return abs:sub(-4) == ".bin" or abs:sub(-14) == "/QueryMods.lua" or abs:sub(-19) == "/TradeSiteStats.lua"
	end
	-- The C runtime words an open failure in the process locale (GTK sets it
	-- from the desktop), and PoB matches the English text to tell a missing
	-- Settings.xml from a broken one.
	local function openError(abs, err)
		if not native.file_exists(abs) then
			return abs .. ": No such file or directory"
		end
		return err
	end
	io.open = function(p, mode, ...)
		local abs = resolve(p)
		mode = mode or "r"
		if underRoot(abs) then
			if mode:find("[wa]") then
				local cp = cachePath(abs)
				native.make_dir(cp:match("^(.*)[/\\][^/\\]*$") or cacheDir)
				return io_open(cp, mode, ...)
			end
			if preferOverlay(abs) then
				local cf = io_open(cachePath(abs), mode, ...)
				if cf then return cf end
			end
			local f, err = io_open(abs, mode, ...)
			if f then return f end
			local cf = io_open(cachePath(abs), mode, ...)
			if cf then return cf end
			local dp = dataPath(abs)
			local df = dp and io_open(dp, mode, ...)
			if df then return df end
			return nil, openError(abs, err)
		end
		local f, err = io_open(abs, mode, ...)
		if f then return f end
		return nil, openError(abs, err)
	end
	io.lines = function(p, ...)
		local abs = resolve(p)
		if underRoot(abs) then
			if preferOverlay(abs) then
				local ok, it = pcall(io_lines, cachePath(abs), ...)
				if ok then return it end
			end
			local ok, it = pcall(io_lines, abs, ...)
			if ok then return it end
			return io_lines(cachePath(abs), ...)
		end
		return io_lines(abs, ...)
	end
	os.remove = function(p)
		local abs = resolve(p)
		local ok, err = os_remove(abs)
		if not ok and underRoot(abs) then
			return os_remove(cachePath(abs))
		end
		return ok, err
	end
	os.rename = function(a, b) return os_rename(resolve(a), resolve(b)) end
	local l_loadstring, dump = loadstring, string.dump
	local function compile(abs, ...)
		if not cache or not underRoot(abs) or select("#", ...) > 0 then
			return l_loadfile(abs, ...)
		end
		local code = cache.lookup(abs)
		local f = code and l_loadstring(code)
		if f then return f end
		local err
		f, err = l_loadfile(abs)
		if f then cache.store(abs, dump(f)) end
		return f, err
	end
	loadfile = function(p, ...)
		local abs = resolve(p)
		if underRoot(abs) and preferOverlay(abs) then
			local cf = l_loadfile(cachePath(abs), ...)
			if cf then return cf end
		end
		local f, err = compile(abs, ...)
		if f == nil and underRoot(abs) then
			local cf = l_loadfile(cachePath(abs), ...)
			if cf then return cf end
		end
		return f, err
	end
	__host_under_root = underRoot
	__host_cache_path = cachePath
	__host_data_path = dataPath
	dofile = function(p)
		local f, err = loadfile(p)
		if not f then error(err, 2) end
		return f()
	end
	package.path = table.concat({
		root .. "/?.lua", root .. "/?/init.lua",
		root .. "/lua/?.lua", root .. "/lua/?/init.lua",
	}, ";")
	package.cpath = ""
	-- require compiles through C; this loader sends PoB's modules through the cache.
	if cache then
		table.insert(package.loaders, 2, function(name)
			local path = package.searchpath(name, package.path)
			if not path then return end
			local f, err = loadfile(path)
			if not f then
				error(("error loading module '%s' from file '%s':\n\t%s"):format(name, path, err), 0)
			end
			return f
		end)
	end
end

-- Native modules shipped with the SimpleGraphic runtime. Network and profiling
-- libraries are simply absent; lua-utf8 gets a byte-wise shim because PoB only
-- uses it with ASCII separators in number formatting. lcurl.safe gets a
-- GET-only shim over native.http_get — enough for PoB's synchronous cache
-- fills (trade-stats download); everything else stays unsupported.
do
	local absent = {
		lcurl = true, lzip = true, socket = true, ["lua-profiler"] = true,
	}
	package.preload["lua-utf8"] = function()
		return setmetatable({}, { __index = string })
	end
	package.preload["lcurl.safe"] = function()
		local M = {}
		function M.easy()
			local h = { _post = false }
			local function noop() end
			return setmetatable({}, { __index = function(t, k)
				if k == "setopt_url" then return function(self, u) h._url = u end end
				if k == "setopt_useragent" then return function(self, ua) h._ua = ua end end
				if k == "setopt_writefunction" then return function(self, f) h._write = f end end
				if k == "perform" then
					return function(self)
						if h._post or not h._url then return nil, "only GET is supported headless" end
						local body, err = native.http_get(h._url, h._ua)
						if not body then return nil, err or "download failed" end
						if h._write then h._write(body) end
						return self
					end
				end
				if k == "close" then return noop end
				if k:match("^setopt_post") or k == "setopt_httppost" then
					return function(self, ...) h._post = true end
				end
				if k:match("^setopt") or k:match("^getinfo") then return noop end
				return nil
			end })
		end
		return M
	end
	local l_require = require
	function require(name)
		if absent[name] then
			return nil
		end
		return l_require(name)
	end
end

-- The lua CLI defines `arg`; Main.lua indexes it unguarded.
arg = arg or {}

-- ---------------------------------------------------------------------------
-- Callbacks / main object
-- ---------------------------------------------------------------------------
local callbackTable, mainObject = {}, nil
function runCallback(name, ...)
	if callbackTable[name] then
		return callbackTable[name](...)
	elseif mainObject and mainObject[name] then
		return mainObject[name](mainObject, ...)
	end
end
function SetCallback(name, func) callbackTable[name] = func end
function GetCallback(name) return callbackTable[name] end
function SetMainObject(obj) mainObject = obj end

-- ---------------------------------------------------------------------------
-- Console / logging
-- ---------------------------------------------------------------------------
function ConPrintf(fmt, ...)
	local ok, msg = pcall(string.format, tostring(fmt), ...)
	native.log("debug", ok and msg or tostring(fmt))
end
function ConPrintTable() end
function ConExecute() end
function ConClear() end
function print(...)
	local parts = {}
	for i = 1, select("#", ...) do
		parts[i] = tostring((select(i, ...)))
	end
	native.log("debug", table.concat(parts, "\t"))
end

-- ---------------------------------------------------------------------------
-- Rendering (no-ops) and images
-- ---------------------------------------------------------------------------
local imageHandleClass = {}
imageHandleClass.__index = imageHandleClass
function NewImageHandle() return setmetatable({}, imageHandleClass) end
function imageHandleClass:Load() self.valid = true end
function imageHandleClass:LoadArtRectangle() self.valid = true end
function imageHandleClass:LoadArtArcBand() self.valid = true end
function imageHandleClass:Unload() self.valid = false end
function imageHandleClass:IsValid() return self.valid == true end
function imageHandleClass:IsLoading() return false end
function imageHandleClass:SetLoadingPriority() end
function imageHandleClass:ImageSize() return 1, 1 end
function NewArtHandle() return { Size = function() return 1, 1 end } end

function RenderInit() end
function GetScreenSize() return 1920, 1080 end
function GetVirtualScreenSize() return 1920, 1080 end
function GetScreenScale() return 1 end
function GetDPIScaleOverridePercent() return 0 end
function SetDPIScaleOverridePercent() end
function SetClearColor() end
function SetDrawLayer() end
function GetDrawLayer() return 0 end
function SetViewport() end
function SetBlendMode() end
function SetDrawColor() end
function GetDrawColor() return 1, 1, 1, 1 end
function DrawImage() end
function DrawImageQuad() end
function DrawString() end
function DrawStringWidth(height, font, text) return 1 end
function DrawStringCursorIndex() return 0 end
function StripEscapes(text)
	local s = text:gsub("%^%d", ""):gsub("%^x%x%x%x%x%x%x", "")
	return s
end
function GetAsyncCount() return 0 end
function SetProfiling() end
function TakeScreenshot() end

-- ---------------------------------------------------------------------------
-- Input / window
-- ---------------------------------------------------------------------------
__window_title = ""
function SetWindowTitle(title) __window_title = title end
function GetCursorPos() return 0, 0 end
function SetCursorPos() end
function ShowCursor() end
function IsKeyDown() return false end
function SetForeground() end

-- Clipboard is owned by the UI; PoB's Copy/Paste go through these buffers.
__clipboard, __paste = nil, nil
function Copy(text) __clipboard = text end
function Paste()
	local t = __paste
	__paste = nil
	return t
end

-- ---------------------------------------------------------------------------
-- Compression
-- ---------------------------------------------------------------------------
function Deflate(data, isGzip)
	local r = native.deflate(data, isGzip and true or false)
	if r then return r end
	return nil, "deflate failed"
end
function Inflate(data)
	local r = native.inflate(data)
	if r then return r end
	return nil, "inflate failed"
end

-- ---------------------------------------------------------------------------
-- Time / process
-- ---------------------------------------------------------------------------
function GetTime() return native.time() end
function SpawnProcess() end
function OpenURL(url) __last_url = url end
function Restart() end
function Exit() end

-- ---------------------------------------------------------------------------
-- Filesystem
-- ---------------------------------------------------------------------------
function GetScriptPath() return root end
-- Differs from the script path on purpose: Main.lua treats equal paths as a
-- portable install and would put user data inside the resources directory.
function GetRuntimePath() return root .. "/runtime" end
function GetUserPath() return userDir end
function GetWorkDir() return root end
function SetWorkDir() end
function GetCloudProvider() return nil, nil, nil end
function MakeDir(path)
	local ok, err = native.make_dir(resolve(path))
	if ok then return true end
	return nil, err
end
function RemoveDir(path, recurse) native.remove_dir(resolve(path), recurse and true or false) end

local fileSearchClass = {}
fileSearchClass.__index = fileSearchClass
function fileSearchClass:NextFile()
	self.i = self.i + 1
	return self.i <= #self.list
end
function fileSearchClass:GetFileName() return self.list[self.i].name end
function fileSearchClass:GetFileSize() return self.list[self.i].size end
function fileSearchClass:GetFileModifiedTime() return self.list[self.i].mtime end
function NewFileSearch(spec, findDirectories)
	local abs = resolve(spec)
	local dirs = findDirectories and true or false
	local list = nil
	if __host_under_root and __host_under_root(abs) then
		list = native.file_search(__host_cache_path(abs), dirs)
		if not list then list = native.file_search(abs, dirs) end
		if not list then
			local dp = __host_data_path(abs)
			if dp then list = native.file_search(dp, dirs) end
		end
	else
		list = native.file_search(abs, dirs)
	end
	if not list then return nil end
	return setmetatable({ list = list, i = 1 }, fileSearchClass)
end

-- ---------------------------------------------------------------------------
-- Sub-scripts (PoB uses these for network I/O and update checks; none here)
-- ---------------------------------------------------------------------------
function LaunchSubScript() return nil end
function AbortSubScript() end
function IsSubScriptRunning() return false end

-- ---------------------------------------------------------------------------
-- Module loading
-- ---------------------------------------------------------------------------
-- Data/ModCache.lua lacks some lines every boot parses (rune mods, mastery effects), so their parses are kept between runs.
local bootMods
local function withBootMods(base)
	bootMods = { base = base, sources = cache.fingerprint(), lines = { } }
	local code = cache.read("mods.lua")
	local f = code and loadstring(code, "=mods")
	if f then
		local ok, sources, lines = pcall(f)
		if ok and sources == bootMods.sources then
			bootMods.lines = lines
			for line, entry in pairs(lines) do
				if entry then base[line] = entry end
			end
		end
	end
	return base
end
local function serialise(v, out, depth)
	local t = type(v)
	if t == "table" and depth < 16 then
		out[#out + 1] = "{"
		for k, x in pairs(v) do
			out[#out + 1] = "["
			serialise(k, out, depth + 1)
			out[#out + 1] = "]="
			serialise(x, out, depth + 1)
			out[#out + 1] = ","
		end
		out[#out + 1] = "}"
	elseif t == "string" then
		out[#out + 1] = ("%q"):format(v)
	elseif t == "number" and v == v and v ~= math.huge and v ~= -math.huge then
		out[#out + 1] = ("%.17g"):format(v)
	elseif t == "boolean" then
		out[#out + 1] = tostring(v)
	else
		error("not plain data")
	end
end
local function saveBootMods()
	local st = bootMods
	bootMods = nil
	if not st or not modLib or not modLib.parseModCache then return end
	local base, lines, found = st.base, st.lines, false
	for line, entry in pairs(modLib.parseModCache) do
		if base[line] == nil and lines[line] == nil then
			lines[line] = entry
			found = true
		end
	end
	if not found then return end
	local out, count = { "local c={}\n(function()\n" }, 0
	for line, entry in pairs(lines) do
		local part = { }
		-- A parse that holds a function cannot be written; false stops it counting as new next boot.
		local text = entry and pcall(serialise, entry, part, 0) and table.concat(part) or "false"
		count = count + 1
		-- LuaJIT limits the constants in one function.
		if count % 500 == 0 then out[#out + 1] = "end)()\n(function()\n" end
		out[#out + 1] = ("c[%q]=%s\n"):format(line, text)
	end
	out[#out + 1] = ("end)()\nreturn %q,c\n"):format(st.sources)
	cache.write("mods.lua", table.concat(out))
end

local function replacePlain(s, from, to)
	local i, j = s:find(from, 1, true)
	return i and (s:sub(1, i - 1) .. to .. s:sub(j + 1)) or s
end

-- pob-sync can add trees (trees/<game>/) that GameVersions.lua does not list yet. Each copies the newest listed entry with the same suffix.
local function registerAddedTrees()
	local added = { }
	local listFunc = loadfile("TreeData/versions.lua")
	local list = listFunc and listFunc() or { }
	local previews = list.preview or { }
	for _, name in ipairs(list) do
		local major, minor, variant = name:match("^(%d+)_(%d+)(.*)$")
		if major and not treeVersions[name] then
			table.insert(added, { name = name, major = tonumber(major), minor = tonumber(minor), variant = variant })
		end
	end
	table.sort(added, function(a, b)
		if a.major ~= b.major then return a.major < b.major end
		if a.minor ~= b.minor then return a.minor < b.minor end
		if (a.variant == "") ~= (b.variant == "") then return b.variant == "" end
		return a.variant < b.variant
	end)
	for _, tree in ipairs(added) do
		local entry = { display = tree.name, num = tree.major + tree.minor / 100 }
		for i = #treeVersionList, 1, -1 do
			local prevName = treeVersionList[i]
			local pMajor, pMinor, pVariant = prevName:match("^(%d+)_(%d+)(.*)$")
			local prev = treeVersions[prevName]
			if pVariant == tree.variant and prev and tonumber(pMinor) > 0 then
				local step = (prev.num - tonumber(pMajor)) / tonumber(pMinor)
				entry.num = math.floor((tree.major + tree.minor * step) * 1e6 + 0.5) / 1e6
				local oldDot, newDot = pMajor .. "." .. pMinor, tree.major .. "." .. tree.minor
				entry.display = replacePlain(replacePlain(prev.display, pMajor .. "_" .. pMinor, tree.major .. "_" .. tree.minor), oldDot, newDot)
				entry.url = prev.url and replacePlain(prev.url, oldDot, newDot)
				break
			end
		end
		treeVersions[tree.name] = entry
		table.insert(treeVersionList, tree.name)
	end
	-- A tree stays a preview while trees/<game>/<version>/preview.json exists, even once upstream lists it.
	for name in pairs(previews) do
		local entry = treeVersions[name]
		if entry and not entry.preview then
			entry.preview = true
			entry.display = entry.display .. " (preview)"
		end
	end
	for i = #treeVersionList, 1, -1 do
		if not treeVersions[treeVersionList[i]].preview then
			latestTreeVersion = treeVersionList[i]
			break
		end
	end
end

-- PoE 2 1.0 renamed these bases and kept their ids; builds saved before, and PoB's own uniques, still name them the old way.
local renamedBases = {
	["Ancient Greatblade"] = { "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword10" },
	["Arcane Dirk"] = { "Metadata/Items/Weapons/OneHandWeapons/Daggers/FourDagger12" },
	["Arced Longsword"] = { "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword6" },
	["Armoured Cap"] = { "Metadata/Items/Armours/Helmets/FourHelmetDex11" },
	["Armoured Vest"] = { "Metadata/Items/Armours/BodyArmours/FourBodyDex15" },
	["Blessed Claymore"] = { "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword3" },
	["Broad Greatsword"] = { "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword4" },
	["Devout Garb"] = { "Metadata/Items/Armours/BodyArmours/FourBodyDexInt12" },
	["Elegant Focus"] = { "Metadata/Items/Armours/Focii/FourFocus11" },
	["Flanged Greatblade"] = { "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword11" },
	["Grand Mitts"] = { "Metadata/Items/Armours/Gloves/FourGlovesStr8" },
	["Iron Greatsword"] = { "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword2" },
	["Keen Greatsword"] = { "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword9" },
	["Kris Knife"] = { "Metadata/Items/Weapons/OneHandWeapons/Daggers/FourDagger10" },
	["Magus Focus"] = { "Metadata/Items/Armours/Focii/FourFocus13" },
	["Mail Coat"] = { "Metadata/Items/Armours/BodyArmours/FourBodyDex14" },
	["Obsidian Greatsword"] = { "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword8" },
	["Pious Sceptre"] = { "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre12" },
	["Plated Raiment"] = { "Metadata/Items/Armours/BodyArmours/FourBodyInt12" },
	["Rippled Greatsword"] = { "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword5" },
	["Runeforged Armoured Cap"] = { "Metadata/Items/Armours/Helmets/FourHelmetDex11Verisium" },
	["Runeforged Armoured Vest"] = { "Metadata/Items/Armours/BodyArmours/FourBodyDex15Verisium" },
	["Runeforged Devout Garb"] = { "Metadata/Items/Armours/BodyArmours/FourBodyDexInt12Verisium" },
	["Runeforged Grand Mitts"] = { "Metadata/Items/Armours/Gloves/FourGlovesStr8Verisium" },
	["Runeforged Mail Coat"] = { "Metadata/Items/Armours/BodyArmours/FourBodyDex14Verisium" },
	["Runeforged Plated Raiment"] = { "Metadata/Items/Armours/BodyArmours/FourBodyInt12Verisium" },
	["Runeforged Slayer Armour"] = { "Metadata/Items/Armours/BodyArmours/FourBodyStrDex13Verisium" },
	["Runeforged Steeltoe Boots"] = { "Metadata/Items/Armours/Boots/FourBootsDex4Verisium" },
	["Runeforged Torment Jacket"] = { "Metadata/Items/Armours/BodyArmours/FourBodyDexInt11Verisium" },
	["Runemastered Armoured Cap"] = { "Metadata/Items/Armours/Helmets/FourHelmetDex11VerisiumUnique1" },
	["Runemastered Armoured Vest"] = { "Metadata/Items/Armours/BodyArmours/FourBodyDex15VerisiumUnique1" },
	["Runemastered Enlightened Robe"] = { "Metadata/Items/Armours/BodyArmours/FourBodyInt14VerisiumUnique1" },
	["Runemastered Plated Raiment"] = { "Metadata/Items/Armours/BodyArmours/FourBodyInt12VerisiumUnique1" },
	["Runemastered Steeltoe Boots"] = { "Metadata/Items/Armours/Boots/FourBootsDex4VerisiumUnique1" },
	["Slayer Armour"] = { "Metadata/Items/Armours/BodyArmours/FourBodyStrDex13" },
	["Spriggan Staff"] = { "Metadata/Items/Weapons/TwoHandWeapons/Staves/FourStaff4" },
	["Steeltoe Boots"] = { "Metadata/Items/Armours/Boots/FourBootsDex4" },
	["Stone Greatsword"] = { "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword7" },
	["Sword Spear"] = { "Metadata/Items/Weapons/OneHandWeapons/OneHandSpears/FourSpear11" },
	["Torment Jacket"] = { "Metadata/Items/Armours/BodyArmours/FourBodyDexInt11" },
	["Ultra Greatsword"] = { "Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword13" },
	["Vampiric Blade"] = { "Metadata/Items/Weapons/OneHandWeapons/OneHandSwords/FourOneHandSword3" },
	["Wyrm Quarterstaff"] = { "Metadata/Items/Weapons/TwoHandWeapons/Staves/FourQuarterstaff13" },
}
local function addRenamedBases()
	local byName = data.itemBasesByName
	if not byName then return end
	for name, ids in pairs(renamedBases) do
		if not byName[name] then
			local bases = {}
			for _, id in ipairs(ids) do
				bases[#bases + 1] = data.itemBases[id]
			end
			if bases[1] then
				byName[name] = bases
			end
		end
	end
end

function LoadModule(name, ...)
	if not name:match("%.lua$") then
		name = name .. ".lua"
	end
	local func, err = loadfile(name)
	if not func then
		error("LoadModule() error loading '" .. name .. "': " .. tostring(err))
	end
	if cache and name == "Data/ModCache.lua" then
		return withBootMods(func(...))
	end
	if name == "GameVersions.lua" then
		func(...)
		return registerAddedTrees()
	end
	if name == "Modules/Data.lua" then
		local results = { func(...) }
		addRenamedBases()
		return unpack(results)
	end
	return func(...)
end
function PLoadModule(name, ...)
	if not name:match("%.lua$") then
		name = name .. ".lua"
	end
	local func, err = loadfile(name)
	if not func then
		error("PLoadModule() error loading '" .. name .. "': " .. tostring(err))
	end
	return PCall(func, ...)
end
function PCall(func, ...)
	local ret = { xpcall(func, function(e) return debug.traceback(tostring(e), 2) end, ...) }
	if ret[1] then
		table.remove(ret, 1)
		return nil, unpack(ret)
	end
	return ret[2]
end

-- ---------------------------------------------------------------------------
-- Upstream fixes
-- ---------------------------------------------------------------------------
-- PoB's copyTableSafe sets the copy's metatable before filling it. A class
-- object's parent proxy (ModList.ModStore) is its own metatable with
-- `__newindex` aimed at the object, so filling the proxy's copy writes the
-- copy's fields into the ORIGINAL object instead. SwitchAttributeNode deep
-- copies a shared tree node on every build load, so the tree's ModLists end up
-- pointing at each previous copy and the next copy carries all of them: an
-- engine that reloads builds grows without bound. Fill first, then set the
-- metatable; a self-metatable table's copy becomes its own metatable.
local function fixCopyTableSafe()
	local subTableMap = {}
	local function copy(tbl, noRecurse, preserveMeta, isSubTable)
		local out = {}
		if not noRecurse then
			subTableMap[tbl] = out
		end
		for k, v in pairs(tbl) do
			if not noRecurse and type(v) == "table" then
				out[k] = subTableMap[v] or copy(v, false, preserveMeta, true)
			else
				out[k] = v
			end
		end
		if preserveMeta then
			local mt = getmetatable(tbl)
			if mt ~= nil then
				setmetatable(out, mt == tbl and out or mt)
			end
		end
		if not noRecurse and not isSubTable then
			for k in pairs(subTableMap) do
				subTableMap[k] = nil
			end
		end
		return out
	end
	copyTableSafe = copy
end

-- The trade site's item popup copied as text has no Rarity line or separators, and glues tier notes to each mod.
local tradeTags = { Fractured = "fractured", Crafted = "crafted", Desecrated = "desecrated", Mutated = "mutated" }
local tradeTagOrder = { "fractured", "crafted", "desecrated", "mutated" }
local tradeEndLines = { Corrupted = true, Mirrored = true, Unidentified = true, Sanctified = true, Unmodifiable = true }
local tradeAtLeast = "\226\137\165"
local tradeTemplates, tradeUniqueNames

local function modTemplate(line)
	return (line:gsub("{[^}]*}", ""):gsub("%b()", "0"):gsub("[%+%-]?%d+%.?%d*", "#"))
end

local function tradeTemplateSets()
	if tradeTemplates then return tradeTemplates end
	tradeTemplates = { rune = {}, enchant = {} }
	local mods = data.itemMods or {}
	for _, slots in pairs(mods.Runes or {}) do
		for _, slotMod in pairs(slots) do
			for _, line in ipairs(slotMod) do tradeTemplates.rune[modTemplate(line)] = true end
		end
	end
	for _, mod in pairs(mods.Corruption or {}) do
		for _, line in ipairs(mod) do tradeTemplates.enchant[modTemplate(line)] = true end
	end
	return tradeTemplates
end

local function isUniqueName(name)
	if not tradeUniqueNames then
		tradeUniqueNames = {}
		for _, list in pairs(data.uniques or {}) do
			for _, text in ipairs(list) do
				local uniqueName = text:match("^%s*([^\r\n]-)%s*\r?\n")
				if uniqueName then tradeUniqueNames[uniqueName] = true end
			end
		end
	end
	return tradeUniqueNames[name]
end

local function tradeBase(name)
	if not name then return nil end
	if data.getItemBase then return data.getItemBase(name) end
	return data.itemBases[name]
end

local function tradeBaseWithin(name)
	local best, bestLen = nil, 0
	for key, base in pairs(data.itemBases) do
		local baseName = base.name or key
		if #baseName > bestLen and name:find(baseName, 1, true) then
			best, bestLen = base, #baseName
		end
	end
	return best
end

local function tradeParenTags(inner, tags)
	for part in inner:gmatch("[^,]+") do
		part = part:match("^%s*(.-)%s*$")
		if tradeTags[part] then
			tags[tradeTags[part]] = true
		elseif not (part:match("^" .. tradeAtLeast .. "%d+$") or part == "Vestigial" or part == "Rare-only") then
			return false
		end
	end
	return true
end

local function splitTradeLine(line)
	local cut = line:find("[", 1, true)
	if cut then
		cut = line:sub(1, cut - 1):find("[PS]%d+ $") or cut
	else
		local parenAt, inner = line:match("()%(([^()]*)%)$")
		if parenAt and tradeParenTags(inner, {}) then
			local tierAt = line:find("[%w%%%)][PS]%d+")
			cut = tierAt and tierAt + 1 or parenAt
		end
	end
	if not cut then return line, false, {}, false end
	local note = line:sub(cut)
	local tags = {}
	for inner in note:gmatch("%(([^()]*)%)") do tradeParenTags(inner, tags) end
	return line:sub(1, cut - 1):match("^(.-)%s*$"), note:match("^[PS]%d") ~= nil, tags, true
end

local function poe1Requirements(lines)
	local out = { "Requirements:" }
	for _, line in ipairs(lines) do
		for part in line:gsub("^Requires:? ", ""):gmatch("[^,]+") do
			part = part:match("^%s*(.-)%s*$")
			local level = part:match("^Level (%d+)$")
			local value, stat = part:match("^(%d+) (%a+)$")
			out[#out + 1] = level and "Level: " .. level or value and stat .. ": " .. value or part
		end
	end
	return out
end

local function tradeTextToGameText(raw, socketCount)
	if raw:find("Rarity:", 1, true) or raw:find("--------", 1, true) or not raw:find("\nItem Level: %d") then
		return nil
	end
	local lines = {}
	for line in raw:gmatch("[^\r\n]+") do
		line = line:match("^%s*(.-)%s*$")
		if line ~= "" then lines[#lines + 1] = line end
	end
	local nameLines, base = 2, tradeBase(lines[2])
	if not base or base.name == base.type then
		nameLines, base = 1, tradeBase(lines[1])
	end
	local magic = not base
	base = base or tradeBaseWithin(lines[1])
	if not base then return nil end
	local first = nameLines + 1
	local classLine = lines[first]
	if classLine and (classLine == base.type or not classLine:find("[:%d]")) then
		first = first + 1
	end
	local last
	for i = first, #lines do
		if lines[i]:find("[", 1, true) or lines[i]:find(tradeAtLeast, 1, true) then break end
		if lines[i]:match("^Item Level: %d+$") or lines[i]:match("^Requires:? ") then last = i end
	end
	if not last then return nil end
	local props, reqs, levels = {}, {}, {}
	for i = first, last do
		local line = lines[i]
		local list = line:match("^Item Level: ") and levels or line:match("^Requires") and reqs or props
		list[#list + 1] = line
	end
	local finish, ends = #lines, {}
	while finish > last and (tradeEndLines[lines[finish]] or lines[finish]:match("^~") or lines[finish]:match("^Note:")) do
		if tradeEndLines[lines[finish]] then table.insert(ends, 1, lines[finish]) end
		finish = finish - 1
	end
	local implicits = {}
	for line in (base.implicit or ""):gmatch("[^\n]+") do implicits[#implicits + 1] = modTemplate(line) end
	local templates = tradeTemplateSets()
	local enchant, rune, granted, implicit, explicit = {}, {}, {}, {}, {}
	local stage, nextImplicit, tiered, annotated, runeCount = "pre", 1, false, false, 0
	for i = last + 1, finish do
		local text, isTiered, tags, hasNote = splitTradeLine(lines[i])
		local template = modTemplate(text)
		local skill = text:match("^Grants Skill:? (.+)$")
		tiered, annotated = tiered or isTiered, annotated or hasNote
		if stage ~= "explicit" and skill then
			granted[#granted + 1] = "Grants Skill: " .. skill
		elseif stage == "pre" and text:match("^Bonded: ") then
			rune[#rune + 1] = text .. " (rune)"
		elseif stage ~= "explicit" and not isTiered and implicits[nextImplicit] == template then
			stage, nextImplicit = "implicit", nextImplicit + 1
			implicit[#implicit + 1] = text .. " (implicit)"
		elseif stage == "pre" and not hasNote and templates.rune[template] then
			runeCount = runeCount + 1
			rune[#rune + 1] = text .. " (rune)"
		elseif stage == "pre" and not isTiered and templates.enchant[template] then
			enchant[#enchant + 1] = text .. " (enchant)"
		else
			stage = "explicit"
			for _, tag in ipairs(tradeTagOrder) do
				if tags[tag] then text = text .. " (" .. tag .. ")" end
			end
			explicit[#explicit + 1] = text
		end
	end
	local rarity = magic and "Magic" or nameLines == 1 and "Normal" or isUniqueName(lines[1]) and "Unique"
		or not tiered and annotated and "Unique" or "Rare"
	local out = { "Rarity: " .. rarity }
	for i = 1, nameLines do out[#out + 1] = lines[i] end
	local sockets = runeCount > 0 and (socketCount or base.socketLimit or runeCount) or nil
	local socketLine = sockets and { "Sockets: " .. ("S "):rep(sockets):sub(1, -2) } or {}
	if not (tostring(APP_NAME or ""):find("PoE2", 1, true) or tostring(liveTargetVersion or ""):match("^0_")) then
		reqs = poe1Requirements(reqs)
	end
	for _, list in ipairs({ props, reqs, socketLine, levels, enchant, rune, granted, implicit, explicit, ends }) do
		if #list > 0 then
			out[#out + 1] = "--------"
			for _, line in ipairs(list) do out[#out + 1] = line end
		end
	end
	return table.concat(out, "\n"), sockets
end

local function readTradeItemText()
	if not common.classes.Item then
		LoadModule("Classes/Item")
	end
	local itemClass = common.classes.Item
	local construct = itemClass.Item
	itemClass.Item = function(self, raw, ...)
		local text, sockets
		if type(raw) == "string" then
			text, sockets = tradeTextToGameText(raw)
		end
		if not text then
			return construct(self, raw, ...)
		end
		if sockets then
			local placed = 0
			for _, name in ipairs(construct(new("Item"), text).runes or {}) do
				if name ~= "None" then placed = placed + 1 end
			end
			if placed > 0 and placed < sockets then
				text = tradeTextToGameText(raw, placed)
			end
		end
		return construct(self, text, ...)
	end
end

-- ---------------------------------------------------------------------------
-- Boot
-- ---------------------------------------------------------------------------
function __pob_boot()
	dofile("Launch.lua")
	runCallback("OnInit")
	if launch.promptMsg then
		error("PoB startup failed: " .. tostring(launch.promptMsg), 0)
	end
	fixCopyTableSafe()
	readTradeItemText()
	-- Settings.xml may queue "reopen the last build"; the app manages builds itself.
	launch.main:SetMode("BUILD", false, "Unnamed build")
	-- PoB parses the item database a slice per frame; boot leaves every slice for later.
	local frameFuncs = launch.main.onFrameFuncs
	local loadItems = frameFuncs.LoadItems
	frameFuncs.LoadItems = nil
	-- Nothing is drawn headless, yet the tree viewer would lay out every node on each refresh.
	if not common.classes.PassiveTreeView then
		LoadModule("Classes/PassiveTreeView")
	end
	common.classes.PassiveTreeView.Draw = function() end
	runCallback("OnFrame")
	frameFuncs.LoadItems = loadItems
	if launch.promptMsg then
		error("PoB startup failed: " .. tostring(launch.promptMsg), 0)
	end
	if cache then
		saveBootMods()
		cache.finish()
		cache = nil
	end
end
