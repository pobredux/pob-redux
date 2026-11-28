use std::path::{Path, PathBuf};
use std::time::Instant;

use mlua::serde::{DeserializeOptions, SerializeOptions};
use mlua::{Function, Lua, LuaOptions, LuaSerdeExt, StdLib, Table, Value as LuaValue};
use serde_json::Value;

use crate::cache::{self, LuaCache};
use crate::native;
use crate::{Error, Result};

const HOST_LUA: &str = include_str!("../lua/host.lua");
const BRIDGE_LUA: &str = include_str!("../lua/bridge.lua");
const RU_TRANSLATIONS_LUA: &str = include_str!("../lua/ru_translations.lua");
const MOD_FAMILIES_LUA: &str = include_str!("../lua/mod_families.lua");

// Display-only Russian dictionaries from the PoE2 fork. They are embedded so
// the engine works without a second checkout, and loaded into
// __item_dicts["RU"][moduleName] at boot. The structure is language-agnostic:
// adding a new language means adding its include_str! constants here and a
// matching entry in the load loop below.
const RU_CONFIG_TOOLTIPS_LUA: &str = include_str!("../lua/ru/poe2/ConfigTooltipsRU.lua");
const RU_CALC_BREAKDOWN_LUA: &str = include_str!("../lua/ru/poe2/CalcBreakdownRU.lua");
const RU_GEM_NAMES_LUA: &str = include_str!("../lua/ru/poe2/GemNamesRU.lua");
const RU_TREE_NODES_LUA: &str = include_str!("../lua/ru/poe2/TreeNodesRU.lua");
const RU_ITEM_NAMES_LUA: &str = include_str!("../lua/ru/poe2/ItemNamesRU.lua");
const RU_UI_TRANSLATIONS_LUA: &str = include_str!("../lua/ru/poe2/UITranslationsRU.lua");
const RU_MOD_TRANSLATIONS_LUA: &str = include_str!("../lua/ru/poe2/ModTranslationsRU.lua");

// Display-only Russian dictionaries from the PoE1 fork (PoB1Fork/PathOfBuilding).
// Same module names as PoE2, loaded into the same __item_dicts["RU"] table.
const RU1_CONFIG_TOOLTIPS_LUA: &str = include_str!("../lua/ru/poe1/ConfigTooltipsRU.lua");
const RU1_CALC_BREAKDOWN_LUA: &str = include_str!("../lua/ru/poe1/CalcBreakdownRU.lua");
const RU1_GEM_NAMES_LUA: &str = include_str!("../lua/ru/poe1/GemNamesRU.lua");
const RU1_TREE_NODES_LUA: &str = include_str!("../lua/ru/poe1/TreeNodesRU.lua");
const RU1_ITEM_NAMES_LUA: &str = include_str!("../lua/ru/poe1/ItemNamesRU.lua");
const RU1_UI_TRANSLATIONS_LUA: &str = include_str!("../lua/ru/poe1/UITranslationsRU.lua");
const RU1_MOD_TRANSLATIONS_LUA: &str = include_str!("../lua/ru/poe1/ModTranslationsRU.lua");
const RU1_TREE_PASSIVES_LUA: &str = include_str!("../lua/ru/poe1/TreePassivesRU.lua");
const RU1_REMINDER_TEXTS_LUA: &str = include_str!("../lua/ru/poe1/ReminderTextsRU.lua");
const RU1_SKILL_DESCRIPTIONS_LUA: &str = include_str!("../lua/ru/poe1/SkillDescriptionsRU.lua");
const RU1_FLAVOR_TEXT_LUA: &str = include_str!("../lua/ru/poe1/FlavorTextRU.lua");

// PoE2-only dictionaries (no PoE1 counterpart in this checkout).
const RU2_SKILL_DESCRIPTIONS_LUA: &str = include_str!("../lua/ru/poe2/SkillDescriptionsRU.lua");
const RU2_FLAVOR_TEXT_LUA: &str = include_str!("../lua/ru/poe2/FlavorTextRU.lua");
const RU2_STAT_DESCRIPTIONS_LUA: &str = include_str!("../lua/ru/poe2/StatDescriptionsRU.lua");

#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// Directory containing PoB's `Launch.lua`, `Modules/`, `Data/`, `TreeData/`, `lua/`.
    pub pob_root: PathBuf,
    /// PoB appends `/Path of Building (PoE2)/` to this and keeps `Builds/` and
    /// `Settings.xml` under it. Pointing it at the user's Documents folder makes
    /// builds interoperate with an installed Path of Building.
    pub user_dir: PathBuf,
    /// Builds directory that `save_build_file` is confined to. `None` disables the check (tests).
    pub builds_dir: Option<PathBuf>,
    /// Where compiled Lua is kept between runs. `None` compiles every source on every boot.
    pub cache_dir: Option<PathBuf>,
    /// Files the app downloads instead of shipping, by PoB path. `None` uses `<pob_root>-data` when it exists.
    pub data_dir: Option<PathBuf>,
}

/// A booted PoB instance. Not `Send`: keep it on one thread (see [`crate::EngineHandle`]).
pub struct Engine {
    lua: Lua,
    methods: Table,
    started: Instant,
    pub boot_ms: u128,
}

/// Forward-slash form without a trailing slash. Windows verbatim prefixes
/// (`\\?\C:\...`, as returned by canonicalize) are removed: Lua's package
/// searcher would otherwise substitute the `?`.
fn slash(p: &Path) -> String {
    let s = p.to_string_lossy();
    let s = s
        .strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .or_else(|| s.strip_prefix(r"\\?\").map(str::to_string))
        .unwrap_or_else(|| s.to_string());
    s.replace('\\', "/").trim_end_matches('/').to_string()
}

/// Loads all embedded item-display dictionaries into `__item_dicts[lang][module]`
/// at engine boot. The fork's modules reach each other through `LoadModule`,
/// so a small registry is consulted first and the host's real loader handles
/// everything else. (Replacing `LoadModule` outright would break PoB's own
/// module loading.)
///
/// Only Russian dictionaries exist today; the table is keyed by language so
/// additional languages can be embedded here later without changing bridge.lua.
fn load_item_dictionaries(lua: &Lua, game_poe1: bool) -> Result<()> {
    lua.load(
        r#"
        __item_dicts = {}
        __item_dicts["ru"] = {}
        __item_load_module = LoadModule
        function LoadModule(name, ...)
            if not name:match("%.lua$") then
                name = name .. ".lua"
            end
            -- 1. Stub for PoB's RULogger (not shipped in this checkout).
            if name == "Modules/RULogger.lua" then
                return { Log = function() end }
            end
            -- 2. Embedded dictionaries: Data/ConfigTooltipsRU.lua -> "ConfigTooltips".
            local core = name:gsub("^Data/", ""):gsub("%.lua$", "")
            core = core:gsub("RU$", "")
            local dicts = __item_dicts["ru"]
            if dicts and dicts[core] then
                return dicts[core]
            end
            -- 3. Fall back to PoB's real loader.
            return __item_load_module(name, ...)
        end
        "#,
    )
    .set_name("item_dicts_bootstrap.lua")
    .exec()?;

    fn load(
        lua: &Lua,
        lang: &str,
        name: &str,
        source: &str,
        module_key: &str,
    ) -> Result<()> {
        let table: Table = lua.load(source).set_name(name).eval()?;
        let globals = lua.globals();
        let dicts: Table = globals.get("__item_dicts")?;
        let lang_dict: Table = dicts.get(lang)?;
        lang_dict.set(module_key, table.clone())?;
        Ok(())
    }

    // Order matters: the UI module reads ConfigTooltips/CalcBreakdown at load
    // time, and ModTranslations looks up GemNames/TreeNodes.
    let (cfg_tooltips, calc_breakdown, gem_names, tree_nodes, item_names, ui, mod_translations) =
        if game_poe1 {
            (
                RU1_CONFIG_TOOLTIPS_LUA,
                RU1_CALC_BREAKDOWN_LUA,
                RU1_GEM_NAMES_LUA,
                RU1_TREE_NODES_LUA,
                RU1_ITEM_NAMES_LUA,
                RU1_UI_TRANSLATIONS_LUA,
                RU1_MOD_TRANSLATIONS_LUA,
            )
        } else {
            (
                RU_CONFIG_TOOLTIPS_LUA,
                RU_CALC_BREAKDOWN_LUA,
                RU_GEM_NAMES_LUA,
                RU_TREE_NODES_LUA,
                RU_ITEM_NAMES_LUA,
                RU_UI_TRANSLATIONS_LUA,
                RU_MOD_TRANSLATIONS_LUA,
            )
        };
    load(lua, "ru", "ConfigTooltipsRU.lua", cfg_tooltips, "ConfigTooltips")?;
    load(lua, "ru", "CalcBreakdownRU.lua", calc_breakdown, "CalcBreakdown")?;
    load(lua, "ru", "GemNamesRU.lua", gem_names, "GemNames")?;
    load(lua, "ru", "TreeNodesRU.lua", tree_nodes, "TreeNodes")?;
    load(lua, "ru", "ItemNamesRU.lua", item_names, "ItemNames")?;
    load(lua, "ru", "UITranslationsRU.lua", ui, "UITranslations")?;
    load(lua, "ru", "ModTranslationsRU.lua", mod_translations, "ModTranslations")?;
    // PoE1-only dictionaries with no PoE2 counterpart.
    if game_poe1 {
        load(lua, "ru", "TreePassivesRU.lua", RU1_TREE_PASSIVES_LUA, "TreePassives")?;
        load(lua, "ru", "ReminderTextsRU.lua", RU1_REMINDER_TEXTS_LUA, "ReminderTexts")?;
        load(lua, "ru", "SkillDescriptionsRU.lua", RU1_SKILL_DESCRIPTIONS_LUA, "SkillDescriptions")?;
        load(lua, "ru", "FlavorTextRU.lua", RU1_FLAVOR_TEXT_LUA, "FlavorText")?;
    }
    // PoE2-only dictionaries with no PoE1 counterpart in this checkout.
    if !game_poe1 {
        load(lua, "ru", "SkillDescriptionsRU.lua", RU2_SKILL_DESCRIPTIONS_LUA, "SkillDescriptions")?;
        load(lua, "ru", "FlavorTextRU.lua", RU2_FLAVOR_TEXT_LUA, "FlavorText")?;
        load(lua, "ru", "StatDescriptionsRU.lua", RU2_STAT_DESCRIPTIONS_LUA, "StatDescriptions")?;
    }
    Ok(())
}

impl Engine {
    pub fn boot(cfg: EngineConfig) -> Result<Self> {
        let t0 = Instant::now();
        if !cfg.pob_root.join("Launch.lua").is_file() {
            return Err(Error::Other(format!(
                "PoB root {} does not contain Launch.lua",
                cfg.pob_root.display()
            )));
        }
        std::fs::create_dir_all(&cfg.user_dir)?;

        // PoB's own runtime is a full, unsandboxed LuaJIT; mirror it.
        let lua = unsafe { Lua::unsafe_new_with(StdLib::ALL, LuaOptions::default()) };

        let globals = lua.globals();
        // PoB joins GetScriptPath() onto its own paths, so the root must be
        // absolute whatever the caller passed.
        let pob_root = cfg.pob_root.canonicalize().unwrap_or_else(|_| cfg.pob_root.clone());
        let user_dir = cfg.user_dir.canonicalize().unwrap_or_else(|_| cfg.user_dir.clone());
        globals.set("__pob_root", slash(&pob_root))?;
        globals.set("__user_dir", slash(&user_dir))?;
        let sibling = || pob_root.file_name().map(|n| pob_root.with_file_name(format!("{}-data", n.to_string_lossy()))).filter(|d| d.is_dir());
        if let Some(dir) = cfg.data_dir.clone().or_else(sibling) {
            globals.set("__data_dir", slash(&dir))?;
        }
        let native = native::build_table(&lua, t0, cfg.builds_dir.clone())?;
        if let Some(dir) = &cfg.cache_dir {
            let runtime: String = lua.load("return jit.version .. ' ' .. jit.arch").eval()?;
            native.set("cache", cache::table(&lua, LuaCache::open(dir, &slash(&pob_root), &runtime))?)?;
        }
        globals.set("__native", native)?;

        lua.load(HOST_LUA).set_name("host.lua").exec()?;
        let boot: Function = globals.get("__pob_boot")?;
        boot.call::<()>(())?;

        let families: Table = lua.load(MOD_FAMILIES_LUA).set_name("mod_families.lua").eval()?;
        globals.set("__mod_families", families)?;
        // Load Russian display-only translations into a global table so bridge.lua
        // can use them in translate_for_render without touching internal identifiers.
        lua.load(RU_TRANSLATIONS_LUA).set_name("ru_translations.lua").exec()?;
        let is_poe1 = cfg
            .pob_root
            .file_name()
            .map(|n| n == "pob1")
            .unwrap_or(false);
        load_item_dictionaries(&lua, is_poe1)?;
        let methods: Table = lua.load(BRIDGE_LUA).set_name("bridge.lua").eval()?;

        let boot_ms = t0.elapsed().as_millis();
        log::info!("pob-engine booted in {boot_ms} ms");
        Ok(Self { lua, methods, started: t0, boot_ms })
    }

    pub fn uptime_ms(&self) -> u128 {
        self.started.elapsed().as_millis()
    }

    pub fn method_names(&self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        for pair in self.methods.pairs::<String, LuaValue>() {
            let (k, _) = pair?;
            out.push(k);
        }
        out.sort();
        Ok(out)
    }

    /// Invoke a bridge method with JSON params; returns its JSON result.
    pub fn call(&self, method: &str, params: &Value) -> Result<Value> {
        let f: Option<Function> = self.methods.get(method)?;
        let Some(f) = f else {
            return Err(Error::Other(format!("unknown engine method '{method}'")));
        };
        let ser = SerializeOptions::new()
            .serialize_none_to_null(false)
            .serialize_unit_to_null(false);
        let lua_params = match params {
            Value::Null => LuaValue::Nil,
            other => self.lua.to_value_with(other, ser)?,
        };
        let ret: LuaValue = f.call(lua_params)?;
        let de = DeserializeOptions::new()
            .deny_unsupported_types(false)
            .deny_recursive_tables(false);
        let out: Value = match ret {
            LuaValue::Nil => Value::Null,
            v => self.lua.from_value_with(v, de)?,
        };
        Ok(out)
    }

    /// Takes the bridge's background work off PoB's frames, to be done by `idle_step`. True when there is any.
    pub fn hold_idle_work(&self) -> bool {
        matches!(self.call("idle_step", &serde_json::json!({ "hold": true })), Ok(Value::Bool(true)))
    }

    /// One step of the bridge's background work. True while more remains.
    pub fn idle_step(&self) -> bool {
        matches!(self.call("idle_step", &Value::Null), Ok(Value::Bool(true)))
    }

    /// Run a raw Lua chunk. Debug/REPL use only.
    pub fn eval(&self, code: &str) -> Result<Value> {
        let ret: LuaValue = self.lua.load(code).eval()?;
        let de = DeserializeOptions::new()
            .deny_unsupported_types(false)
            .deny_recursive_tables(false);
        Ok(match ret {
            LuaValue::Nil => Value::Null,
            v => self.lua.from_value_with(v, de)?,
        })
    }
}
