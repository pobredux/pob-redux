//! The MCP tool registry: tool schemas and their bodies. Two front doors drive
//! it — the rmcp transport in `mcp.rs`, and the in-app chat panel through the
//! `ai_tools` / `ai_call_tool` commands in `lib.rs`.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use pob_engine::{EngineHandle, EnginePool};
use serde::Serialize;
use serde_json::{json, Map, Value};
use tauri::{AppHandle, Emitter};

use crate::game::Game;

/// Same shape as `rmcp::model::JsonObject`, without depending on rmcp here.
pub(crate) type JsonObject = Map<String, Value>;

const INSTRUCTIONS: &str = "This server drives the build that is open in PoB Redux (Path of Building for \
Path of Exile 2). Every number comes from Path of Building's own calculation engine, and every change is \
shown in the app immediately. Start with get_character and get_stats to see what is loaded, or load_build \
to open a share code, a pobb.in / Maxroll / poe.ninja / poe2db.tw / Pastebin / Rentry link, a local .xml \
or .build file, or raw PoB XML. For advice or a fix, start with build_summary — one call gives the level, \
main skill and its support count, every skill group with whether it needs a keypress, the passive point \
budget for that level, spirit and its reservation, charm slots, resistances, keystones, keystoneRules and \
identity (pool, defence, stacking, rules and constraints: deadStats, valuedStats, slotConstraints, \
antiSynergies and blindSpots) — then sanity_check for ranked findings with fixes. Judge every change \
against build_summary.identity and keystoneRules, and never move a build off its archetype or violate its \
slotConstraints unless the user asks. The library tool holds game knowledge PoB does not carry (point \
budgets, gem levels, archetype interactions, creating builds from scratch, what belongs in each gear slot); \
pass `topic#section` to read one heading. Call `corpus_meta` for real current-patch builds by skill, \
ascendancy, or unique (supports, companion skills, uniques, keystones, notables, and SC/HC/SSF baselines). \
Use `list_local_files` and `read_local_file` to read files inside folders the user explicitly allowed in \
Settings > Assistant > Allowed folders. Read advising-builds before a recommendation, building-from-scratch \
when starting a new build, archetypes for keystone/unique/ascendancy interactions, and the topic that matches \
the question. \
Set the level with set_level before anything else if the user names a level or act: it changes every number, \
returns `limits` (passive point range, max skill and support gem tiers, base support sockets, ascendancy cap, \
expected quest spirit, and item level), and gates list_gems, list_valid_supports, list_bases, search_item_db, \
add_gem, equip_from_item_db, and craft_rare to what that level can obtain. Before presenting a build, run \
sanity_check and fix any unmet level/attribute requirements, unobtainable gems, over-reserved spirit, excess \
early supports, or over-budget passive/ascendancy points. Inspect further with get_stats / list_stat_keys / get_sidebar / get_tree_state / \
get_items / get_skills / get_config; get_calcs reads the Calcs tab with PoB's breakdowns. For the largest hit the \
character survives, read the five ...MaximumHitTaken stats and get_calcs (section \"Maximum Hit\", row \"Maximum \
Hit Taken\"), and check get_config for the enemy and for defences it leaves off, such as charges. Explore the passive tree with search_tree, node_info and \
node_path_cost; tree_suggest scores every reachable node for one stat (use `Identity` to balance DPS and defence without breaking keystone invariants) and returns the best unallocated \
ones per point plus the weakest allocated ones. To reach a notable, find it with search_tree, then path_plan \
for a route — it takes an objective (defence, damage, speed, attributes, or a stat substring) and a max_extra \
point budget, so \"path to X optimising for defence\" is one call — and alloc_path to take it. Most of this \
tree is attribute nodes, so call set_attribute_choice (1 Str, 2 Dex, 3 Int) before pathing when the user \
says which they want. Change the build with alloc_node / dealloc_node / select_class / set_level (in PoE2, alloc_node, \
alloc_path and node_path_cost take `weapon_set`: 0 main tree, 1/2/3 weapon set passives; keystones and jewel sockets stay on the main tree), \
equip_item_raw / unequip_item / set_flask_active, add_gem / set_gem / remove_gem / set_main_skill, set_config, and set_notes. For better \
supports on an active skill, optimise_skills searches multi-pass swaps within attribute and resource budgets while preserving utility/clear supports by default. For better \
gear, optimise_gear searches the real mod pool for every slot and scores each candidate with PoB, keeping \
resistances capped; apply its proposals with `apply` or equip_item_raw. For unique jewels, suggest_unique_jewels \
scores every one PoB knows in every allocated socket, variants included, and ranks them; equip a pick with \
equip_from_item_db and its `variants`. For one specific item, list_bases \
then list_affixes for the mod pool, then craft_rare, which builds it from PoB's own affix tables. For shopping, \
pass the rare's raw text and slot to weighted_trade_link. Ask for the league and price cap with currency per slot if unclear. \
If given a total budget for multiple items, ask for the per-slot caps. Give one search per item with its cap. Before a \
run of changes call checkpoint; every write returns `stats` and a `delta` \
against the previous state, and rollback restores a checkpoint if the result is worse. Manage alternate \
trees, gear sets and skill sets with the list/select/create/copy/rename/delete _spec, _item_set and _skill_set tools, \
and whole loadouts (a tree, gear set, skill set and config set under one name) with the _loadout tools. Use \
save_build or export_build to persist the result. The loaded build is usually the plan the user follows: when they ask what to use, wear or look for, answer with what the build lists (get_items for the slot: base, rarity, main mods; get_skills for gems), and advise only when asked to improve something. The user is watching the app while you work.";

const INSTRUCTIONS_POE1: &str = "This server drives the build that is open in PoB Redux (Path of Building for \
Path of Exile 1). Every number comes from Path of Building's own calculation engine, and every change is \
shown in the app immediately. Start with get_character and get_stats to see what is loaded, or load_build \
to open a share code, a pobb.in / Maxroll / Mobalytics / poe.ninja / Pastebin / Rentry link, a local .xml \
file, or raw PoB XML. For advice or a fix, start with build_summary — one call gives the level, main skill \
and its support count, every skill with whether it needs a keypress (auras, heralds and other skills that \
reserve count as persistent), the passive point budget for that level, mana and life reservation, flasks, \
bandit and pantheon, resistances, keystones, keystoneRules and identity (pool, defence, stacking, rules and \
constraints: deadStats, valuedStats, slotConstraints, antiSynergies and blindSpots) — then sanity_check for \
ranked findings with fixes. Judge every change against build_summary.identity and keystoneRules, and never \
move a build off its archetype or violate its slotConstraints unless the user asks. The library tool holds \
game knowledge PoB does not carry (point budgets, gem levels, archetype interactions, creating builds from \
scratch, what builds in our corpus do, what belongs in each gear slot); pass `topic#section` to read one \
heading. Call `corpus_meta` for real current-patch builds by skill, ascendancy, or unique (supports, \
companion skills, uniques, keystones, notables, and SC/HC/SSF baselines). Use `list_local_files` and \
`read_local_file` to read files inside folders the user explicitly allowed in Settings > Assistant > \
Allowed folders. Read advising-builds before a recommendation, building-from-scratch when starting a new build, \
archetypes for keystone/unique/ascendancy interactions, and the topic that matches the question. \
Set the level with set_level before anything else if the user names a level or act: it changes every number, \
returns `limits` (passive point range, ascendancy cap, and item level), and gates list_gems, list_valid_supports, \
list_bases, search_item_db, add_gem, equip_from_item_db, and craft_rare to what that level can obtain. Before \
presenting a build, run sanity_check and fix any unmet level/attribute requirements, unobtainable gems, \
over-reserved pools, or over-budget passive/ascendancy points. Inspect further with get_stats / list_stat_keys / get_sidebar / \
get_tree_state / get_items / get_skills / get_config; get_calcs reads the Calcs tab with PoB's breakdowns. For the \
largest hit the character survives, read the five ...MaximumHitTaken stats and get_calcs (section \"Maximum Hit\", \
row \"Maximum Hit Taken\"), and check get_config for the enemy and for defences it leaves off, such as charges or a \
flask's effect. Explore the passive tree with search_tree, node_info and \
node_path_cost; tree_suggest scores every reachable node for one stat (use `Identity` to balance DPS and defence without breaking keystone invariants) and returns the best unallocated \
ones per point plus the weakest allocated ones. To reach a notable, find it with search_tree, then path_plan \
for a route — it takes an objective (defence, damage, speed, attributes, or a stat substring) and a max_extra \
point budget, so \"path to X optimising for defence\" is one call — and alloc_path to take it. A mastery needs \
an effect: node_info lists them, and alloc_node takes the chosen one as `effect`. Change the build with \
alloc_node / dealloc_node / select_class / set_level, equip_item_raw / unequip_item / set_flask_active, add_gem / set_gem / \
remove_gem / set_main_skill, set_notes, and set_config, which also holds the bandit and pantheon choices. For better \
supports on an active skill, optimise_skills searches multi-pass swaps within attribute and resource budgets while preserving utility/clear supports by default. For better \
gear, optimise_gear searches the real mod pool for every slot and scores each candidate with PoB, keeping \
resistances capped; apply its proposals with `apply` or equip_item_raw. For unique jewels, suggest_unique_jewels \
scores every one PoB knows in every allocated socket, variants included, and ranks them; equip a pick with \
equip_from_item_db and its `variants`. For cluster jewels, suggest_cluster_jewels tries each size, enchant and \
notable set in the empty cluster sockets and ranks them by gain per point; apply_cluster_jewel puts one in. \
For one specific item, list_bases \
then list_affixes for the mod pool, then craft_rare, which builds it from PoB's own affix tables. For shopping, \
pass the rare's raw text and slot to weighted_trade_link. Ask for the league and price cap with currency per slot if unclear. \
If given a total budget for multiple items, ask for the per-slot caps. Give one search per item with its cap. Before a \
run of changes call checkpoint; every write returns `stats` and a `delta` \
against the previous state, and rollback restores a checkpoint if the result is worse. Manage alternate \
trees, gear sets and skill sets with the list/select/create/copy/rename/delete _spec, _item_set and _skill_set tools, \
and whole loadouts (a tree, gear set, skill set and config set under one name) with the _loadout tools. Use \
save_build or export_build to persist the result. The loaded build is usually the plan the user follows: when they ask what to use, wear or look for, answer with what the build lists (get_items for the slot: base, rarity, main mods; get_skills for gems), and advise only when asked to improve something. The user is watching the app while you work.";

pub(crate) fn instructions(game: Game) -> String {
    let base = match game {
        Game::Poe1 => INSTRUCTIONS_POE1,
        Game::Poe2 => INSTRUCTIONS,
    };
    std::iter::once(base).chain(crate::plugins::instructions(game)).collect::<Vec<_>>().join(" ")
}

const ASSISTANT_BASE_POE2: &str = "You drive the build open in PoB Redux (Path of Building for Path of Exile 2). \
Every number comes from Path of Building's calculation engine, and changes appear in the app immediately. \
Use path_plan (objective: defence, damage, speed, attributes, or a stat substring; max_extra budget) and alloc_path to route to notables; \
call set_attribute_choice (1 Str, 2 Dex, 3 Int) before pathing when the user wants a specific travel attribute. \
Pass `weapon_set` (0 main tree, 1/2/3 weapon set passives) to alloc_node, alloc_path or node_path_cost. \
For shopping with weighted_trade_link, ask for league and per-slot price cap with currency if unclear, and return one search per item. \
Manage alternate trees, gear sets, skill sets and whole loadouts with the _spec, _item_set, _skill_set and _loadout tools.";

const ASSISTANT_BASE_POE1: &str = "You drive the build open in PoB Redux (Path of Building for Path of Exile 1). \
Every number comes from Path of Building's calculation engine, and changes appear in the app immediately. \
Use path_plan (objective: defence, damage, speed, attributes, or a stat substring; max_extra budget) and alloc_path to route to notables; \
a mastery needs an effect from node_info passed to alloc_node as `effect`. \
For cluster jewels, call suggest_cluster_jewels and apply_cluster_jewel. \
For shopping with weighted_trade_link, ask for league and per-slot price cap with currency if unclear, and return one search per item. \
Manage alternate trees, gear sets, skill sets and whole loadouts with the _spec, _item_set, _skill_set and _loadout tools.";

/// Compact tool pointers for the in-app assistant (which appends `prompt.ts` and does not need `INSTRUCTIONS` repeated).
pub(crate) fn assistant_instructions(game: Game) -> String {
    let base = match game {
        Game::Poe1 => ASSISTANT_BASE_POE1,
        Game::Poe2 => ASSISTANT_BASE_POE2,
    };
    std::iter::once(base).chain(crate::plugins::instructions(game)).collect::<Vec<_>>().join(" ")
}

const HEADLINE: &[&str] = &[
    "Life",
    "EnergyShield",
    "Mana",
    "Spirit",
    "Armour",
    "Evasion",
    "TotalEHP",
    "TotalDPS",
    "CombinedDPS",
    "FullDPS",
    "FireResist",
    "ColdResist",
    "LightningResist",
    "ChaosResist",
    "Str",
    "Dex",
    "Int",
];

struct PinnedRuntime {
    game: Game,
    engine: EngineHandle,
    pool: Arc<EnginePool>,
}

pub struct ToolContext {
    pub(crate) app: AppHandle,
    pub(crate) calls: Arc<AtomicU64>,
    pinned: Option<PinnedRuntime>,
}

pub(crate) enum ToolError {
    /// Bad arguments: reported as a JSON-RPC invalid-params error.
    Invalid(String),
    /// The engine rejected the operation: reported as a tool error the model can read.
    Failed(String),
}

impl ToolContext {
    pub(crate) fn new(app: AppHandle, calls: Arc<AtomicU64>) -> Self {
        Self { app, calls, pinned: None }
    }

    fn pin(&self) -> Self {
        let (game, engine, pool, _) = tauri::Manager::state::<crate::AppState>(&self.app).runtime();
        Self {
            app: self.app.clone(),
            calls: self.calls.clone(),
            pinned: Some(PinnedRuntime { game, engine, pool }),
        }
    }

    fn engine(&self) -> EngineHandle {
        if let Some(r) = &self.pinned {
            return r.engine.clone();
        }
        tauri::Manager::state::<crate::AppState>(&self.app).engine()
    }

    fn pool(&self) -> Arc<EnginePool> {
        if let Some(r) = &self.pinned {
            return r.pool.clone();
        }
        tauri::Manager::state::<crate::AppState>(&self.app).pool()
    }

    fn call(&self, method: &str, params: Value) -> Result<Value, ToolError> {
        self.engine()
            .call(method, params)
            .map(|o| o.result)
            .map_err(|e| ToolError::Failed(clean_error(&e.to_string())))
    }

    pub(crate) fn game(&self) -> Game {
        if let Some(r) = &self.pinned {
            return r.game;
        }
        tauri::Manager::state::<crate::AppState>(&self.app).game()
    }

    fn headline(&self) -> Value {
        let poe1 = self.game() == Game::Poe1;
        let fields: Vec<&str> = HEADLINE.iter().map(|f| if poe1 && *f == "Spirit" { "ManaUnreserved" } else { *f }).collect();
        self.call("get_stats", json!({ "fields": fields }))
            .ok()
            .and_then(|v| v.get("stats").cloned())
            .unwrap_or(Value::Null)
    }

    fn character_level(&self) -> Option<i64> {
        self.call("get_build", Value::Null).ok().and_then(|b| b.get("level").and_then(Value::as_i64))
    }

    /// A crafted mod's level sets the item's requirement, so the pool defaults to what the character can wear.
    fn default_item_level(&self) -> i64 {
        let level = self.character_level().unwrap_or(100);
        level.clamp(1, if self.game() == Game::Poe1 { 86 } else { 82 })
    }

    fn snapshot(&self) -> (Value, Value) {
        (self.headline(), self.call("build_warnings", Value::Null).unwrap_or(Value::Null))
    }

    /// Attach the headline stats to a write's result, with the change against
    /// `before` for every number that moved, so a caller can judge an edit
    /// from the result alone.
    fn with_stats(&self, mut v: Value, before: Option<&(Value, Value)>) -> Value {
        let (after, warnings) = self.snapshot();
        let delta = before.map(|b| stat_delta(&b.0, &after)).unwrap_or(Value::Null);
        let lines = |w: &Value| -> Vec<String> {
            w.get("warnings").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
        };
        let (now, was) = (lines(&warnings), before.map(|b| lines(&b.1)).unwrap_or_default());
        let added: Vec<&String> = now.iter().filter(|l| !was.contains(l)).collect();
        let cleared: Vec<&String> = was.iter().filter(|l| !now.contains(l)).collect();
        let mut m = match v.take() {
            Value::Object(m) => m,
            other => Map::from_iter([("result".to_string(), other)]),
        };
        m.insert("stats".into(), after);
        m.insert("delta".into(), delta);
        if !added.is_empty() {
            m.insert("newWarnings".into(), json!(added));
        }
        if !cleared.is_empty() {
            m.insert("clearedWarnings".into(), json!(cleared));
        }
        if let Some(reason) = warnings.get("mainSkillDisabled").and_then(Value::as_str) {
            m.insert("mainSkillDisabled".into(), json!(reason));
        }
        Value::Object(m)
    }
}

fn stat_delta(before: &Value, after: &Value) -> Value {
    let (Some(b), Some(a)) = (before.as_object(), after.as_object()) else {
        return Value::Null;
    };
    let mut out = Map::new();
    for (k, av) in a {
        let (Some(x), Some(y)) = (b.get(k).and_then(Value::as_f64), av.as_f64()) else { continue };
        let d = y - x;
        if d.abs() > 1e-6 {
            let rounded = (d * 100.0).round() / 100.0;
            out.insert(k.clone(), json!(rounded));
        }
    }
    Value::Object(out)
}

fn with_game(ctx: &ToolContext, mut v: Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        o.insert("game".into(), json!(ctx.game().id()));
    }
    v
}

fn core_defs(game: Game) -> &'static [ToolDef] {
    static POE2: OnceLock<Vec<ToolDef>> = OnceLock::new();
    static POE1: OnceLock<Vec<ToolDef>> = OnceLock::new();
    match game {
        Game::Poe2 => POE2.get_or_init(defs_poe2),
        Game::Poe1 => POE1.get_or_init(|| {
            let mut all = defs_poe2();
            adapt_for_poe1(&mut all);
            all
        }),
    }
}

fn is_read_only(name: &str) -> bool {
    for g in [Game::Poe2, Game::Poe1] {
        if core_defs(g).iter().any(|d| d.name == name && d.read_only) {
            return true;
        }
        if crate::web::defs(g).iter().any(|d| d.name == name && d.read_only) {
            return true;
        }
        if crate::plugins::defs(g).iter().any(|d| d.name == name && d.read_only) {
            return true;
        }
    }
    false
}

// ---------------------------------------------------------------------------

#[derive(Serialize, Clone)]
pub(crate) struct ToolDef {
    pub(crate) name: &'static str,
    pub(crate) description: String,
    pub(crate) schema: Value,
    pub(crate) output_schema: Option<Value>,
    pub(crate) read_only: bool,
    pub(crate) destructive: bool,
    pub(crate) idempotent: bool,
    pub(crate) open_world: bool,
    /// Seconds rather than milliseconds: run as a task where the client allows it.
    pub(crate) slow: bool,
    /// A plugin tool the chat panel may use; core tools are listed in `src/lib/ai/allowed.ts`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) assistant: bool,
}

impl ToolDef {
    fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    fn idempotent(mut self) -> Self {
        self.idempotent = true;
        self
    }

    fn open_world(mut self) -> Self {
        self.open_world = true;
        self
    }

    fn slow(mut self) -> Self {
        self.slow = true;
        self
    }

    /// For writes that return the bridge result unwrapped, with no `stats`/`delta`.
    fn no_output_schema(mut self) -> Self {
        self.output_schema = None;
        self
    }
}

fn obj(props: Value, required: &[&str]) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("object"));
    m.insert("properties".into(), props);
    if !required.is_empty() {
        m.insert("required".into(), json!(required));
    }
    Value::Object(m)
}

fn prop(ty: &str, desc: &str) -> Value {
    json!({ "type": ty, "description": desc })
}

fn none() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

/// What `ToolContext::with_stats` adds to every write.
fn write_output() -> Value {
    json!({
        "type": "object",
        "properties": {
            "stats": { "type": ["object", "null"] },
            "delta": { "type": ["object", "null"] }
        },
        "additionalProperties": true
    })
}

pub(crate) fn defs(game: Game) -> Vec<ToolDef> {
    let mut all = core_defs(game).to_vec();
    all.extend(crate::web::defs(game));
    all.extend(crate::plugins::defs(game));
    all
}

const COMPARE_SOURCE: &str = "Share code, build link, path from list_local_builds, or PoB XML. Leave out to use the build open in the Compare tab.";

fn defs_poe2() -> Vec<ToolDef> {
    let ro = |name, description: &str, schema| ToolDef { name, description: description.into(), schema, output_schema: None, read_only: true, destructive: false, idempotent: false, open_world: false, slow: false, assistant: false };
    let rw = |name, description: &str, schema| ToolDef { name, description: description.into(), schema, output_schema: Some(write_output()), read_only: false, destructive: false, idempotent: false, open_world: false, slow: false, assistant: false };
    let del = |name, description: &str, schema| ToolDef { name, description: description.into(), schema, output_schema: Some(write_output()), read_only: false, destructive: true, idempotent: false, open_world: false, slow: false, assistant: false };
    let index = |what: &str| prop("integer", &format!("1-based index of the {what}"));
    let group_index = || prop("integer", "1-based socket group index (see get_skills)");
    let gem_index = || prop("integer", "1-based gem index within the group (see get_skills)");
    let node_id = || prop("integer", "Passive tree node id");
    let title = || prop("string", "Display name");
    let activates = "The new one becomes active.";

    vec![
        // Build
        rw(
            "load_build",
            "Open a build in the app, replacing the one that is open. `source` may be a PoB share code, a pobb.in / Maxroll / Mobalytics / poe.ninja / poe2db.tw / Pastebin / Rentry link (a Mobalytics build page loads the PoB code its author attached), a local path to a .xml build or a GGG .build planner file, or raw PoB build XML.",
            obj(json!({ "source": prop("string", "Share code, link, file path, or XML"), "name": prop("string", "Build name to use (optional)") }), &["source"]),
        ).open_world().destructive(),
        rw(
            "new_build",
            "Start a new blank build with optional class, ascendancy, and level, also when a build is open. Replaces the open build: over MCP, check `unsaved` in get_character and ask the user before discarding unsaved changes; the in-app assistant need not ask, because the app does.",
            obj(
                json!({
                    "name": prop("string", "Build name"),
                    "class": prop("string", "Class name or id from list_classes"),
                    "ascendancy": prop("string", "Ascendancy name or id"),
                    "level": prop("integer", "Starting character level (1-100)")
                }),
                &[],
            ),
        ).destructive(),
        ro("list_local_builds", "List the .xml builds in the user's Path of Building builds folder. Paths can be passed to load_build and compare_build.", none()),
        ro(
            "compare_build",
            "Compare another build with the open one, which does not change. Returns only the differences, as on the Compare tab: `stats` (`delta` is theirs minus mine, `better` whether theirs is better), `tree` (keystones, notables and masteries only one side has), `items` with their item text, `skills` and `config`. Stats use each build's own config, so read `config` before crediting a gap to gear or tree; copy_config evens it out. When their build holds several trees or sets, `theirs` lists them: pass `tree`, `item_set`, `skill_set` or `main_group` to pick others.",
            obj(
                json!({
                    "source": prop("string", COMPARE_SOURCE),
                    "sections": { "type": "array", "items": { "type": "string", "enum": ["stats", "tree", "items", "skills", "config"] }, "description": "Parts to return (default all; a full reply is long, so ask for one or two at a time)" },
                    "tree": prop("integer", "Their tree's index from `theirs.trees`"),
                    "item_set": prop("integer", "Their item set's id"),
                    "skill_set": prop("integer", "Their skill set's id"),
                    "main_group": prop("integer", "Their main socket group's index"),
                }),
                &[],
            ),
        ).open_world(),
        rw(
            "save_build",
            "Save the open build to disk as PoB XML. Uses the build's own file unless `path` is given.",
            obj(json!({ "path": prop("string", "Absolute .xml path in the builds folder (optional)") }), &[]),
        ).no_output_schema(),
        ro(
            "export_build",
            "Export the open build as a shareable PoB code (default) or as full PoB XML.",
            obj(json!({ "format": { "type": "string", "enum": ["code", "xml"], "description": "Output format (default: code)" } }), &[]),
        ),
        rw(
            "sync_character",
            "Update the open build from the live character it was imported from, on the Path of Exile account signed in to the app. Replaces the tree and jewels, and the items and skills; set `tree` or `gear` to false to keep that part. Fails with the reason when the build did not come from that account.",
            obj(
                json!({
                    "tree": prop("boolean", "Passive tree and jewels (default true)"),
                    "gear": prop("boolean", "Items and skills (default true)"),
                }),
                &[],
            ),
        ).open_world().destructive(),
        // Character
        ro("get_character", "Game (poe1 or poe2), class, ascendancy, level, passive points used, main skill group, and file name of the open build.", none()),
        rw(
            "set_level",
            "Set the character level (1 to 100), which turns Auto level off. `auto: true` instead sets it from the active tree's points, so it follows each loadout.",
            obj(json!({ "level": prop("integer", "Character level"), "auto": prop("boolean", "Auto level on or off") }), &[]),
        ).idempotent(),
        ro("list_classes", "Every class and its ascendancies with ids for select_class.", none()),
        rw(
            "select_class",
            "Change class and/or ascendancy. Omit an id to leave it unchanged. A class whose start is not connected to the allocated tree drops the nodes it cannot reach, so that is refused unless `connect_path` (allocate the shortest path to the new start first; `nodesConnected` says how many nodes it took) or `reset_tree` is true; `nodesDropped` says how many went. An invalid id leaves the build untouched.",
            obj(
                json!({
                    "class_id": prop("integer", "Class id from list_classes"),
                    "ascend_class_id": prop("integer", "Ascendancy id from list_classes (0 for none)"),
                    "connect_path": prop("boolean", "Allocate the shortest path from the new class start to the tree, so the tree is kept"),
                    "reset_tree": prop("boolean", "Allow a class change that resets the tree"),
                }),
                &[],
            ),
        ).idempotent(),
        // Stats
        ro(
            "get_stats",
            "Calculated stats (life, ES, mana, resistances, DPS, EHP, and hundreds more) from PoB's engine. Pass `fields` to get only those keys; omit it for every scalar stat. Key names vary by build; list_stat_keys shows what exists.",
            obj(json!({ "fields": { "type": "array", "items": { "type": "string" }, "description": "Stat keys to return" } }), &[]),
        ),
        ro("list_stat_keys", "Every stat key get_stats can return for the open build.", none()),
        ro("get_sidebar", "The stat panel exactly as the app shows it: labelled rows, PoB's warnings, and the item and passive lines PoB cannot calculate (notCounted). Good for a quick human-style summary.", none()),
        ro(
            "get_calcs",
            "PoB's Calcs tab as the user sees it. Without `section`, lists its sections; with one (\"DamageTaken\", \"Maximum Hit\", \"Armour\", \"Charges\"), returns every row and value; `row` adds PoB's breakdown of the matching rows (\"Maximum Hit Taken\"). Use it to explain a number, e.g. what decides the largest hit the character survives.",
            obj(
                json!({
                    "section": prop("string", "Section id or subsection name, matched in part"),
                    "row": prop("string", "Row label, matched in part, to break down"),
                    "minion": prop("boolean", "Read the minion's calcs"),
                }),
                &[],
            ),
        ),
        ro(
            "sanity_check",
            "Review the open build and return ranked findings, each with `severity` (high/medium/low), `area`, `message` and a suggested `fix`. Respects build mechanics from PoB's resolved calculations: damage-taken-as conversions, ignored or overridden resistances (e.g. Doryani's Prototype), lowered max-res caps, Chaos Inoculation, Mind Over Matter, Eldritch Battery, Runic Ward, Oasis and empty-charm scaling, Ancestral Bond, and Giant's Blood. Covers resistances, passive and level-gated ascendancy points, level-gated support counts on the main skill, spirit reservation (over-reserved or unused), charm slots, defensive pools, movement speed, unmet attribute requirements, dead reduced-attribute-requirement rare affixes, and active gem errors. A finding with `ignored: true` is one the user chose to ignore for this build: leave it alone unless they ask about it. The `high`/`medium`/`low` counts leave ignored findings out. Run it again after a change: it is the cheapest check that the change did not break something else. An empty list is not proof the build is sound, and a finding is about numbers only: it cannot see how skills interact in play.",
            none(),
        ),
        ro(
            "build_summary",
            "One compact snapshot of the open build: level, class, ascendancy, main skill and its support count, every skill group as `skills` (group index, skill, `press` = active/persistent/trigger/meta/granted, support count, enabled, main, `granted` when the game hands the skill out with a weapon or item such as Mace Strike or Raise Shield, `grantedBy` for an item's own copy and `duplicateOf` pointing at the socketed group that carries its supports), how many skills need a keypress (`activeSkills`, which leaves granted skills out; they are in `grantedSkills`), passive points used against the budget available at that level, ascendancy and weapon set points, life, energy shield, mana, spirit and its reservation, charm slots, resistances, attributes, `requirements` (per attribute: need, have, met, and the one item, gem or support-gem source that sets it; requirements are the highest single source, never a sum), movement speed, DPS, `keystones` (allocated or granted by items) and `keystoneRules`: plain rules for keystones that change which lines matter, such as life fixed at 1, energy shield becoming mana, mana taking damage first, no mana, or evasion becoming armour. Follow keystoneRules before recommending a line. `identity` says what the build is: `pool` (life, es, life+es or mana), `defence` (the armour, evasion and energy shield layers that matter, judged from `evadeChance` and `armourReduction` against a fixed enemy at the character's level and from energy shield bases, or null for none), `avoidance` (block, deflect), `stacks` (a stat PoB shows the damage scaling with, and the damage gained from 10% more of it), `damage` (attack, spell, minion or other, over time, main element, crit), `tags` and `rules`. Follow identity rules as you follow keystoneRules: keep the defence family and stacked stats unless the user asks to change them. Only `active` skills cost a keypress. Prefer this over several get_stats calls when starting to advise on a build.",
            none(),
        ),
        ro(
            "library",
            &format!(
                "Game knowledge PoB does not carry, and the guide to this app. Pass `topic` (or `topic#section` for one heading); omit it for the index. Topics: {}.",
                crate::library::slugs(Game::Poe2)
            ),
            obj(json!({ "topic": prop("string", "Topic slug (optionally `topic#section`), or a word from its description") }), &[]),
        ),
        ro(
            "corpus_meta",
            "Current-patch ladder build statistics: common supports, companion skills, uniques by slot, keystones, notables, ascendancy nodes, progression, and SC/HC/SSF baselines. Pass `skill`, `ascendancy`, `unique`, or `league_type`; omit all for the league overview.",
            obj(
                json!({
                    "skill": prop("string", "Main skill name"),
                    "ascendancy": prop("string", "Ascendancy name"),
                    "unique": prop("string", "Unique item name"),
                    "league_type": { "type": "string", "enum": ["SC", "HC", "SSF"], "description": "Filter baselines" }
                }),
                &[],
            ),
        ),
        ro(
            "list_local_files",
            "List user-allowed local folders or files inside them (read-only). Omit `path` to see which folders the user allowed in Settings > Assistant; pass `path` to list a folder or `query` to search filenames.",
            obj(
                json!({
                    "path": prop("string", "Folder path inside an allowed folder (omit to list allowed folders)"),
                    "query": prop("string", "Filename substring to search recursively"),
                    "limit": prop("integer", "Maximum entries (default 50, max 200)")
                }),
                &[],
            ),
        ),
        ro(
            "read_local_file",
            "Read text lines from a file inside a user-allowed local folder, or one the user attached to a message (read-only). Pass `offset` and `limit` to page, or `find` to return matching lines.",
            obj(
                json!({
                    "path": prop("string", "File path inside an allowed folder, or an attached file's path"),
                    "offset": prop("integer", "1-based starting line number (default 1)"),
                    "limit": prop("integer", "Maximum lines to return (default 100, max 200)"),
                    "find": prop("string", "Case-insensitive substring to filter matching lines")
                }),
                &["path"],
            ),
        ),
        ro(
            "checkpoint",
            "Snapshot the whole build in memory under a label, so a run of edits can be undone with rollback. Tree edits have undo; gear, gem and config edits do not, so call this before changing them. Returns the labels that exist.",
            obj(json!({ "label": prop("string", "Name for the snapshot (default: numbered)") }), &[]),
        ),
        rw(
            "rollback",
            "Restore a checkpoint, replacing the open build with it. Without a label, the most recent checkpoint of the open build. A label also brings back the build that new_build or load_build replaced; it fails once the user has opened another build. Returns the life, DPS and EHP the checkpoint had.",
            obj(json!({ "label": prop("string", "Checkpoint label (default: the open build's latest)") }), &[]),
        ),
        // Tree
        ro(
            "get_tree_state",
            "Allocated passive nodes of the active tree: node ids, class ids, and node overrides, plus the point accounting — points used, ascendancy and weapon set points, jewel sockets, and the budget available at the character's level. The budget is a range because quest points depend on campaign progress rather than level. Use node_info for details on any id.",
            none(),
        ),
        ro(
            "search_tree",
            "Search the passive tree of the open build by name or stat text, with optional type and ascendancy filters.",
            obj(
                json!({
                    "query": prop("string", "Case-insensitive substring matched against node names and stats"),
                    "node_type": { "type": "string", "enum": ["Normal", "Notable", "Keystone", "Mastery", "Socket", "ClassStart", "AscendClassStart"], "description": "Only nodes of this type" },
                    "ascendancy_name": prop("string", "Only nodes of this ascendancy"),
                    "main_tree_only": prop("boolean", "Exclude every ascendancy node"),
                    "limit": prop("integer", "Maximum results (default 200)")
                }),
                &[],
            ),
        ),
        ro(
            "tree_suggest",
            "Score every main-tree node for one stat by running PoB's calculation with it allocated (or, for allocated nodes, as it stands), and return the best unallocated nodes by gain per point along their path (`bestToAdd`) plus the allocated nodes the build would miss least (`weakestAllocated`: `lossIfRemoved` and how many allocated nodes depend on each; a path node with dependents cannot go alone). `stat` is a PoB output key: Identity (combined DPS, identity-weighted defence, stacked stats, and keystone invariants), Life, TotalEHP, Armour, Evasion, EnergyShield, CombinedDPS, TotalDPS, FullDPS, AverageDamage, Speed, CritChance, BlockChance, EffectiveMovementSpeedMod, Str, Dex, Int, LifeRegen, LifeLeechRate, Mana, and the *TakenHit keys; list_power_stats has them all. Takes a few seconds. Path costs are from the current tree; use path_plan or alloc_node to take one. A node whose route runs through weapon set passives is listed in `throughWeaponSetPassives` instead: `pointsToReach` there is the main tree points it really costs, `weaponSetPassivesMoved` how many of those passives would move into the main tree, and its gain was scored without that move.",
            obj(
                json!({
                    "stat": prop("string", "Output key to score (default CombinedDPS)"),
                    "limit": prop("integer", "Rows per list (default 15)"),
                    "max_points": prop("integer", "Only unallocated nodes within this many points (default 8)"),
                    "node_type": { "type": "string", "enum": ["Notable", "Keystone", "Normal"], "description": "Only nodes of this type (default: all)" }
                }),
                &[],
            ),
        ).slow(),
        ro("list_power_stats", "Every stat tree_suggest can score.", none()),
        ro("node_info", "Name, type, stats, mods, allocation state, and path cost of one node. A node with options (the 1.0 multiple-choice ascendancy nodes such as Lessons in War or Threads of Chaos) lists them in `options`, each with the `effect` id and `name` that alloc_node's `option` takes, and the chosen one in `optionSelected`.", obj(json!({ "node_id": node_id() }), &["node_id"])),
        ro("node_path_cost", "How many points allocating a node would cost from the current tree, and the path PoB would take. `weaponSetPassivesMoved` counts weapon set passives on a main tree path that would move into the main tree; they are in the path and the cost. Does not allocate.", obj(json!({ "node_id": node_id(), "weapon_set": prop("integer", "0 = main tree (default), 1/2/3 = weapon set") }), &["node_id"])),
        ro(
            "path_plan",
            "Plan a route from the allocated tree to a node, preferring intermediate nodes that serve an objective. \
`objective` is \"short\" (fewest points, the default), \"defence\", \"damage\", \"speed\", \"attributes\", or any stat \
substring such as \"mana\". `max_extra` permits that many points beyond the shortest route when they buy more of the \
objective — 3 to 5 is usually where a route starts picking up real nodes. Changes nothing; pass the returned node ids \
to alloc_path. Set the attribute choice first if the route crosses attribute nodes, which in this tree it usually does.",
            obj(
                json!({
                    "node_id": node_id(),
                    "objective": { "type": "string", "description": "short | defence | damage | speed | attributes, or a stat substring" },
                    "max_extra": prop("integer", "Points allowed beyond the shortest route (0-12, default 0)")
                }),
                &["node_id"],
            ),
        ),
        rw(
            "alloc_path",
            "Allocate a route from path_plan. Pass its node ids in order, destination last.",
            obj(
                json!({
                    "node_ids": { "type": "array", "items": { "type": "integer" }, "description": "Ordered node ids from path_plan" },
                    "weapon_set": prop("integer", "0 = main tree (default), 1/2/3 = weapon set")
                }),
                &["node_ids"],
            ),
        ),
        rw(
            "set_attribute_choice",
            "Choose what the tree's switchable attribute nodes grant: 1 Strength, 2 Dexterity, 3 Intelligence. One \
setting for the whole tree. It applies to nodes allocated from then on, so set it before pathing; pass \
`apply_to_allocated` to rewrite the ones already taken.",
            obj(
                json!({
                    "attribute": prop("integer", "1 = Strength, 2 = Dexterity, 3 = Intelligence"),
                    "apply_to_allocated": prop("boolean", "Also switch attribute nodes already allocated")
                }),
                &["attribute"],
            ),
        ).idempotent(),
        rw(
            "alloc_node",
            "Allocate a node and the shortest path to it, exactly as clicking it in the tree would, then recalculate. If that path runs through weapon set passives, allocating in the main tree moves them into the main tree too, which costs more main tree points than the path shows; the call then fails and gives the real cost unless `promote` is true. A node with options (node_info's `options`) needs `option`; on an allocated one it changes the option. Such a node on the path to another takes its first option.",
            obj(
                json!({
                    "node_id": node_id(),
                    "weapon_set": prop("integer", "0 = main tree (default), 1/2/3 = weapon set"),
                    "promote": prop("boolean", "Allocate even when that moves weapon set passives into the main tree"),
                    "option": prop("string", "For a node with options: the option's name or its effect id from node_info's options")
                }),
                &["node_id"],
            ),
        ),
        rw("dealloc_node", "Deallocate a node and every node that depended on it for connectivity, then recalculate.", obj(json!({ "node_id": node_id() }), &["node_id"])),
        rw("tree_undo", "Undo the last tree change.", none()),
        ro("export_tree_url", "The pathofexile.com passive tree URL for the active tree.", none()),
        rw("import_tree_url", "Replace the active tree's allocation from a pathofexile.com passive tree URL.", obj(json!({ "url": prop("string", "Passive tree URL") }), &["url"])).idempotent(),
        // Specs
        ro("list_specs", "The build's passive tree specs (alternate trees) and which one is active.", none()),
        rw("select_spec", "Switch the active tree spec. Every tree tool then works on it.", obj(json!({ "index": index("spec (see list_specs)") }), &["index"])).idempotent(),
        rw("create_spec", &format!("Create a blank tree spec with the current class. {activates}"), obj(json!({ "title": title() }), &[])),
        rw("copy_spec", &format!("Duplicate a tree spec (default: the active one). {activates}"), obj(json!({ "index": index("spec to copy"), "title": title() }), &[])),
        rw("rename_spec", "Rename a tree spec.", obj(json!({ "index": index("spec"), "title": title() }), &["index", "title"])).no_output_schema().idempotent(),
        del("delete_spec", "Delete a tree spec. Fails if it is the only one.", obj(json!({ "index": index("spec") }), &["index"])),
        // Items
        ro(
            "get_items",
            "Every visible equipment, flask, charm and jewel slot with the item in it (if any). Hidden and inactive slots are left out. Flask and charm slots carry `active`: PoB applies the item's effect only while it is true (set_flask_active). `tattooedRunes` lists the Martial Artist's body rune sockets, when it has them (set_tattooed_rune). Pass `slot` for that item's base, mod lines, requirements and the lines PoB cannot calculate.",
            obj(json!({ "slot": prop("string", "One slot to describe in full") }), &[]),
        ),
        ro(
            "preview_item",
            "What an item would change in a slot, scored by PoB, without equipping it: the stat `delta` (with damage over time: `TotalDotDPS` and its poison part `TotalPoisonDPS`), the item it `replaces`, any requirement the character falls short of, equipped items the swap leaves short of an attribute (`othersShort`), and lines PoB cannot calculate. For a skill PoB shows as average damage, `CombinedDPS` is one average hit without damage over time; `CombinedAvg` is hit plus ailment damage per use. Pass `item_text`, or `name` (and `variants`) from search_item_db. Use it to compare candidates before equipping one.",
            obj(
                json!({
                    "item_text": prop("string", "Item text, as in-game Ctrl+C"),
                    "name": prop("string", "Unique name from search_item_db"),
                    "variants": { "type": "array", "items": { "type": "string" }, "description": "Variant picks for `name`" },
                    "slot": prop("string", "Slot to score it in (default: an open slot it fits)"),
                }),
                &[],
            ),
        ),
        ro(
            "list_items",
            "Every item the build owns, equipped or not, with its id and slot. `raw` adds each item's text, for equip_item_raw or weighted_trade_link.",
            obj(json!({ "raw": prop("boolean", "Include item text and variant names") }), &[]),
        ),
        ro(
            "get_copied_items",
            "Items the player copied in game (Ctrl+C or Ctrl+Alt+C) while Collect items was on, newest first. Pass an item's `text` to preview_item to compare it with what the build wears. `kind: \"game\"` marks currency and other game items PoB cannot read: `text` is the game's own, `stack` the stack size.",
            none(),
        ),
        rw(
            "equip_item_raw",
            "Parse in-game item text (as copied from the game or written in PoB's item format) and equip it. Without `slot`, the first slot the item fits is used.",
            obj(json!({ "item_text": prop("string", "Raw item text"), "slot": prop("string", "Slot name from get_items") }), &["item_text"]),
        ),
        rw("equip_item", "Equip an item the build already owns (see list_items) into a slot.", obj(json!({ "item_id": prop("integer", "Item id from list_items"), "slot": prop("string", "Slot name from get_items") }), &["item_id", "slot"])).idempotent(),
        rw("unequip_item", "Empty a slot. The item stays in the build's item list.", obj(json!({ "slot": prop("string", "Slot name from get_items") }), &["slot"])).idempotent(),
        rw(
            "set_flask_active",
            "Turn an equipped flask or charm on or off, like the checkbox beside its slot in PoB's Items tab. PoB applies its effect only while it is active, and a build can arrive with all of them off. To compare two flasks, equip each and turn it on.",
            obj(json!({ "slot": prop("string", "Slot name from get_items"), "active": prop("boolean", "true to apply its effect, false to leave it out") }), &["slot", "active"]),
        ).idempotent(),
        ro(
            "get_tattooed_runes",
            "The Martial Artist's tattooed runes: the body rune sockets Runic Meridians adds and the rune in each. Pass `slot` for every rune that fits that socket, with its stats. Empty until Runic Meridians is allocated.",
            obj(json!({ "slot": prop("string", "One socket to list runes for, such as \"Helmet Rune #1\"") }), &[]),
        ),
        rw(
            "set_tattooed_rune",
            "Tattoo a rune onto the Martial Artist's body: put it in one of the rune sockets Runic Meridians adds, or empty the socket with \"None\". Runes socketed in gear are part of the item instead.",
            obj(json!({ "slot": prop("string", "Socket name from get_tattooed_runes"), "rune": prop("string", "Rune name from get_tattooed_runes, or None") }), &["slot", "rune"]),
        ).idempotent(),
        del("delete_item", "Remove an item from the build entirely.", obj(json!({ "item_id": prop("integer", "Item id from list_items") }), &["item_id"])),
        ro(
            "search_item_db",
            "Search PoB's unique item database (or its rare templates) by name or base. Each row carries `req` (level, str, dex, int), `short_by` when attributes fall short, `implicits`, `mods`, `notCounted` (lines PoB cannot calculate), `variants` (how many exist), `variantPicks` (how many the item takes at once: a Megalomaniac takes 3 notables), the first `variantNames`, and `selectedVariants`. **Items above the open build's level are excluded by default** — pass max_level 0 to see all, or a number to plan ahead. Paged: `total` says how many matched. For unique jewels, suggest_unique_jewels scores them against the build instead of guessing from the names.",
            obj(
                json!({
                    "query": prop("string", "Case-insensitive substring of the item or base name"),
                    "item_type": prop("string", "Only this item type, e.g. Boots"),
                    "db": { "type": "string", "enum": ["unique", "rare"], "description": "Database to search (default: unique)" },
                    "max_level": prop("integer", "Level cap for results. Omit to use the build's level; 0 for no cap"),
                    "limit": prop("integer", "Maximum results (default 50)"),
                    "offset": prop("integer", "Skip this many results")
                }),
                &[],
            ),
        ),
        rw(
            "equip_from_item_db",
            "Equip an item from PoB's unique database (or a rare template) by its exact name. A unique with variants takes `variants`: one entry per pick (a variant's name, a substring of it, or its index), in the order suggest_unique_jewels or search_item_db lists them; without it the database default is equipped, which for a skill-level or notable jewel is the first alphabetical variant and almost never the one wanted. Returns the `variants` and `mods` it equipped with.",
            obj(
                json!({
                    "name": prop("string", "Exact item name from search_item_db"),
                    "db": { "type": "string", "enum": ["unique", "rare"] },
                    "slot": prop("string", "Slot name from get_items (optional)"),
                    "variants": { "type": "array", "items": { "type": "string" }, "description": "Variant per pick: name, substring or index" }
                }),
                &["name"],
            ),
        ),
        rw(
            "set_item_variant",
            "Change which variant an item already in the build uses (a legacy or current version, a Watcher's Eye's aura mods, a Loreweave's ring mods). `variants` takes one entry per pick, a variant's name, a substring of it, or its index; list_items shows each item's `variantNames` and `selectedVariants`. Returns the picks it set.",
            obj(
                json!({
                    "item_id": prop("integer", "Item id from list_items"),
                    "variants": { "type": "array", "items": { "type": "string" }, "description": "Variant per pick: name, substring or index" }
                }),
                &["item_id", "variants"],
            ),
        ),
        rw(
            "optimise_gear",
            "Design a rare for each chosen slot by greedy search over its base's mod pool, scored by PoB. Empty slots get a base matched to the build's identity, weapon/offhand needs, and level. Keeps resistances at 75, attributes met, and movement speed on boots, then maximises DPS (or minion DPS), main pool, EHP, and weakest max hit by aim (balanced/defence keep at least 95% EHP). Proposals include `lookFor`, `base`, `baseReason`, `mods`, `raw`, delta, `carried` enchants, and `summary`. Nothing is equipped unless `apply` is true; uniques stay untouched. Takes a few seconds. Use this for filling empty slots or upgrading gear instead of crafting slot by slot.",
            obj(
                json!({
                    "aim": { "type": "string", "enum": ["balanced", "defence", "damage"], "description": "What to weight (default balanced)" },
                    "slots": { "type": "array", "items": { "type": "string" }, "description": "Slot names to optimise (default: every equipped non-unique slot)" },
                    "item_level": prop("integer", "Item level for the mod pool (default: the character's level, at most 82)"),
                    "range": prop("number", "Roll within each tier, 0 to 1 (default 1)"),
                    "apply": prop("boolean", "Equip every proposal (default false)")
                }),
                &[],
            ),
        ).slow(),
        ro(
            "weighted_trade_link",
            "Return an official trade search for a rare from craft_rare or optimise_gear (use its raw text), with a price cap for this item. PoB estimates weighted mod values for the open build and uses the reference item's strength to set the minimum weighted sum. Works before equipping. Use one call per item and share the returned tradeUrl as-is when there is no in-app button.",
            obj(json!({
                "item_text": prop("string", "Raw item text from the proposal"),
                "slot": prop("string", "Target slot from the proposal or get_items"),
                "league": prop("string", "Exact trade league name"),
                "max_price": { "type": "number", "exclusiveMinimum": 0, "description": "Maximum listing price for this item" },
                "currency": prop("string", "Trade currency ID, e.g. divine, chaos, exalted, or equivalent (exalted equivalent)"),
                "stat_weights": {
                    "type": "array", "minItems": 1,
                    "items": obj(json!({
                        "stat": prop("string", "PoB Trader stat key, e.g. FullDPS, TotalEHP, Life"),
                        "weightMult": { "type": "number", "exclusiveMinimum": 0 }
                    }), &["stat", "weightMult"]),
                    "description": "Override the build's Trader weights (default FullDPS=1, TotalEHP=0.5 if the build has none)"
                },
                "status": { "type": "string", "enum": ["securable", "available", "onlineleague", "online", "any"], "description": "Listing status (default online)" },
                "max_level": { "type": "integer", "minimum": 1, "description": "Maximum required character level" },
                "sockets": { "type": "integer", "minimum": 1, "description": "Minimum rune sockets, for supported slots" }
            }), &["item_text", "slot", "league", "max_price", "currency"]),
        ).slow(),
        ro(
            "get_trade_results",
            "Listings from searches the player already ran in the Trader, scored by PoB against the build as it is now: price, currency and item text for preview_item. Sends no trade request; listings may have sold since, and seller names are left out.",
            obj(
                json!({
                    "slot": prop("string", "One Trader row, by slot or special item name (default: every row with results)"),
                    "sort": { "type": "string", "enum": ["StatValue", "StatValuePrice", "Price", "Weight"], "description": "Order (default StatValue)" },
                    "limit": prop("integer", "Listings per row, 1 to 20 (default 5)"),
                }),
                &[],
            ),
        ),
        ro(
            "suggest_unique_jewels",
            "Score every unique jewel PoB knows against the open build and rank them. Each is evaluated in every allocated jewel socket through PoB's own calculation (a radius jewel per socket, others once), and a jewel with variants is searched over the ones that can apply: a skill-level jewel over the skills the build runs, a notable jewel over notables not yet allocated, a multi-pick jewel filled greedily (best pick first), a stackable jewel also as 2 or 3 copies. Each suggestion carries the `socket`, the chosen `variants`, its `mods`, a stat `delta` against the build now, a `score` (log-ratio gain in DPS, life plus energy shield, and effective HP weighted by `aim`, minus penalties for resistances or attributes it breaks; 0.1 is roughly a 10% gain), `alternatives` (the next best single variants) and `raw` (item text for equip_item_raw). `notScored` lists jewels PoB's numbers cannot judge (tree-planning and Timeless jewels) with why. Nothing is equipped. Takes 5 to 20 seconds. This is the tool for \"which unique jewel should I use\"; do not equip jewels one by one to find out.",
            obj(
                json!({
                    "aim": { "type": "string", "enum": ["balanced", "defence", "damage"], "description": "What to weight (default balanced)" },
                    "sockets": { "type": "array", "items": { "type": "string" }, "description": "Only these sockets, as \"Socket #2\", \"#2\" or the slot name (default: every allocated socket)" },
                    "names": { "type": "array", "items": { "type": "string" }, "description": "Only jewels whose name contains one of these (default: all)" },
                    "range": prop("number", "Roll within each variable mod, 0 to 1 (default 0.5)"),
                    "limit": prop("integer", "Maximum suggestions returned (default 20)")
                }),
                &[],
            ),
        ).slow(),
        rw(
            "set_gem_levels",
            "Lower every skill gem above the level the character's level allows to that level (tier ladder: level 40 allows level 10 gems, 58 allows 14, 90 allows 20). Imported planner builds carry max-level gems at every stage, which inflates attribute requirements and damage; call this after set_level on a levelling build. `changed` lists each gem moved.",
            obj(
                json!({
                    "level": prop("integer", "Character level to cap for (default: the build's level)"),
                    "raise": prop("boolean", "Also raise lower gems to that level (default false)"),
                }),
                &[],
            ),
        ).idempotent(),
        ro(
            "list_bases",
            "Item bases of one type with the numbers that decide between them: weapon damage, attack rate and crit; armour, evasion and energy shield; requirements (`req` and `short_by` when attributes fall short); implicit; rune sockets. `type` is a family (Boots, Helmet, Ring, Two Hand Mace) or a typed list (Boots: Armour); omit it for the list of types. **Bases above the open build's level are excluded by default** — pass max_level 0 to see all, or a number to plan ahead.",
            obj(
                json!({
                    "type": prop("string", "Item type or family"),
                    "query": prop("string", "Substring of the base name"),
                    "max_level": prop("integer", "Level cap for results. Omit to use the build's level; 0 for no cap"),
                    "limit": prop("integer", "Maximum results (default 60)")
                }),
                &[],
            ),
        ),
        ro(
            "list_affixes",
            "The mod pool for a base at an item level, from PoB's own affix tables: one row per mod family for prefixes and for suffixes, each with the best tier that item level allows (`modId`, `label` with its value range, `level` the tier needs, `tiers` available). Also gives how many prefixes and suffixes the base can hold. Use the `group` or the mod text with craft_rare.",
            obj(
                json!({
                    "type": prop("string", "Item type or family, as list_bases"),
                    "base_name": prop("string", "Base name from list_bases"),
                    "item_level": prop("integer", "Item level (default: the character's level, at most 82)"),
                    "query": prop("string", "Substring to filter mod text or family")
                }),
                &["type", "base_name"],
            ),
        ),
        rw(
            "craft_rare",
            "Build a rare item from a base and a list of wanted mods, then equip it. Every line comes from PoB's affix tables at the best tier the item level allows, so nothing is invented. Each wanted mod is a family name from list_affixes (IncreasedLife, MovementVelocity, FireResistance), a substring of the mod text (\"increased Physical Damage\"), or an exact modId. A base takes at most 3 prefixes and 3 suffixes; a family can appear once. `range` is the roll within the tier: 1 is a perfect roll, 0.5 the middle. Returns the mod lines, the item's requirements, its raw text, and the stat delta.",
            obj(
                json!({
                    "type": prop("string", "Item type or family, as list_bases"),
                    "base_name": prop("string", "Base name from list_bases"),
                    "title": prop("string", "Item name"),
                    "item_level": prop("integer", "Item level (default: the character's level, at most 82)"),
                    "prefixes": { "type": "array", "items": { "type": "string" }, "description": "Up to 3 wanted prefixes" },
                    "suffixes": { "type": "array", "items": { "type": "string" }, "description": "Up to 3 wanted suffixes" },
                    "range": prop("number", "Roll within each tier, 0 to 1 (default 1)"),
                    "runes": { "type": "array", "items": { "type": "string" }, "description": "Rune names for the item's sockets, in order (e.g. Iron Rune)" },
                    "slot": prop("string", "Slot to equip into (default: the first slot it fits)"),
                    "equip": prop("boolean", "Equip after crafting (default true)")
                }),
                &["type", "base_name"],
            ),
        ),
        // Item sets
        ro("list_item_sets", "The build's gear sets and which one is active.", none()),
        rw("select_item_set", "Switch the active gear set. A set another loadout uses opens that loadout.", obj(json!({ "id": prop("integer", "Item set id from list_item_sets") }), &["id"])).idempotent(),
        rw("create_item_set", &format!("Create an empty gear set. {activates}"), obj(json!({ "title": title() }), &[])),
        rw("copy_item_set", &format!("Duplicate a gear set (default: the active one). {activates}"), obj(json!({ "id": prop("integer", "Item set id to copy"), "title": title() }), &[])),
        rw("rename_item_set", "Rename a gear set.", obj(json!({ "id": prop("integer", "Item set id"), "title": title() }), &["id", "title"])).no_output_schema().idempotent(),
        del("delete_item_set", "Delete a gear set. Fails if it is the only one.", obj(json!({ "id": prop("integer", "Item set id") }), &["id"])),
        // Skill sets
        ro("list_skill_sets", "The build's skill sets (alternate sets of socket groups) and which one is active.", none()),
        rw("select_skill_set", "Switch the active skill set. A set another loadout uses opens that loadout.", obj(json!({ "id": prop("integer", "Skill set id from list_skill_sets") }), &["id"])).idempotent(),
        rw("create_skill_set", &format!("Create an empty skill set. {activates}"), obj(json!({ "title": title() }), &[])),
        rw("copy_skill_set", &format!("Duplicate a skill set (default: the active one). {activates}"), obj(json!({ "id": prop("integer", "Skill set id to copy"), "title": title() }), &[])),
        rw("rename_skill_set", "Rename a skill set.", obj(json!({ "id": prop("integer", "Skill set id"), "title": title() }), &["id", "title"])).no_output_schema().idempotent(),
        del("delete_skill_set", "Delete a skill set and its socket groups. Fails if it is the only one.", obj(json!({ "id": prop("integer", "Skill set id") }), &["id"])),
        // Skills
        ro("get_skills", "Socket groups, the gems in each (name, level, quality, enabled), and which group is the main skill.", none()),
        ro(
            "skill_info",
            "What a skill or support does, in PoB's own words: the gem's description, tags, cost, cooldown, reservation and stat lines at its level, with \"(Not supported in PoB yet)\" on any line the calculation ignores. Pass skill (the name of a socketed skill), or group_index (and gem_index for a support), or gem_id for any gem by id or name. Read this before removing or replacing a skill: a warcry, buff, trigger or mechanic can matter in play without moving the sheet numbers.",
            obj(json!({ "skill": prop("string", "Name of a socketed skill, e.g. Hammer of the Gods"), "group_index": group_index(), "gem_index": gem_index(), "gem_id": prop("string", "Gem id or display name of any gem, socketed or not") }), &[]),
        ),
        rw("add_socket_group", "Create an empty socket group. The first group of a build becomes the main skill.", obj(json!({ "label": prop("string", "Group label"), "slot": prop("string", "Item slot the group is socketed in") }), &[])),
        del(
            "remove_socket_group",
            "Delete a socket group and its gems. Address it by the name of its skill (safest) or by index.",
            obj(json!({ "skill": prop("string", "Name of the group's active skill, e.g. Infernal Cry"), "index": group_index() }), &[]),
        ),
        rw(
            "set_socket_group",
            "Change a socket group's label, slot, enabled state, Full DPS inclusion, weapon sets, or main active skill. Omit a field to leave it unchanged.",
            obj(
                json!({
                    "index": group_index(),
                    "skill": prop("string", "Name of the group's active skill, instead of index"),
                    "enabled": prop("boolean", "Enable or disable the group"),
                    "label": prop("string", "Group label"),
                    "slot": prop("string", "Item slot, or empty string for none"),
                    "include_in_full_dps": prop("boolean", "Count this group in Full DPS"),
                    "weapon_sets": { "type": "array", "items": { "type": "integer" }, "description": "Weapon sets the skill is used in, e.g. [2]; PoB uses that set's weapons and passives. get_skills' weaponSets says which are usable" },
                    "attack_form": prop("string", "Talisman only: Maul, Shred or Rend"),
                    "main_active_skill": prop("integer", "1-based index of the active skill within the group")
                }),
                &[],
            ),
        ).idempotent(),
        rw("set_main_skill", "Choose which socket group is the main skill for DPS, by skill name or group index.", obj(json!({ "skill": prop("string", "Name of the group's active skill"), "group_index": group_index() }), &[])).idempotent(),
        rw(
            "set_skill_options",
            "Choose the stat set, skill part or stage count PoB calculates for a group's active skill (default: the main skill). get_skills lists `statSets`, `parts` and `stageCount`; stats and optimise_skills use the choice.",
            obj(
                json!({
                    "group_index": group_index(),
                    "stat_set": prop("integer", "1-based, from `statSets`"),
                    "part": prop("integer", "1-based, from `parts`"),
                    "stage_count": prop("integer", "Stage count"),
                }),
                &[],
            ),
        ).idempotent(),
        rw(
            "add_gem",
            "Add a gem to a socket group. Identify it by gem_id (internal id such as Metadata/Items/Gems/SkillGemFireball, from list_gems), by skill_id, or by name_spec (display name). Level defaults to the highest gem level the character's level allows, so requirements match the stage; pass `level` to override.",
            obj(
                json!({
                    "group_index": group_index(),
                    "gem_id": prop("string", "Gem id from list_gems"),
                    "skill_id": prop("string", "Skill id, for skills without a gem entry"),
                    "name_spec": prop("string", "Gem display name"),
                    "level": prop("integer", "Gem level"),
                    "quality": prop("integer", "Gem quality (0 to 20)")
                }),
                &["group_index"],
            ),
        ),
        rw(
            "set_gem",
            "Change a gem's level, quality, enabled state or corruption, or swap it for another gem id. Omit a field to leave it unchanged.",
            obj(
                json!({
                    "group_index": group_index(),
                    "gem_index": gem_index(),
                    "level": prop("integer", "Gem level"),
                    "quality": prop("integer", "Gem quality"),
                    "enabled": prop("boolean", "Enable or disable the gem"),
                    "gem_id": prop("string", "Replace with this gem id"),
                    "corrupted": prop("boolean", "PoE2 only, active skill gems whose get_skills entry has corruptible true: mark the gem corrupted. false also clears corrupt_level"),
                    "corrupt_level": prop("integer", "PoE2 only: gem levels the corruption adds, -1, 0 or 1. A non-zero value marks the gem corrupted")
                }),
                &["group_index", "gem_index"],
            ),
        ).idempotent(),
        del("remove_gem", "Remove a gem from a socket group.", obj(json!({ "group_index": group_index(), "gem_index": gem_index() }), &["group_index", "gem_index"])),
        ro(
            "list_gems",
            "Find gem ids for add_gem. Matches the query against display names and ids. Returns `req_level` (character level from the skill gem tier 1-20 ladder, the support gem tier 1-5 ladder [1/16/33/45/55], or 65 for endgame lineage supports), `gem_level` (the highest gem level the character's level allows), `req_str` / `req_dex` / `req_int` (what that gem level asks of the character, by PoB's formula), `attr` (the gem's colour) and `base_sockets` (support sockets before Jeweller's Orbs, which scales with tier: 2 below tier 10, then 3, 4, and 5 at tier 20). Supports have no requirement of their own. **Gems above the open build's level (including higher-tier supports and lineage supports) are excluded by default** — set max_level to 0 to see them all, or to a number to plan for a future level. `short_by` names any attribute the build is missing.",
            obj(
                json!({
                    "query": prop("string", "Case-insensitive substring"),
                    "only_supports": prop("boolean", "true: support gems only; false: active gems only"),
                    "max_level": prop("integer", "Level cap for results. Omit to use the build's level; 0 for no cap"),
                    "limit": prop("integer", "Maximum results (default 50)"),
                }),
                &[],
            ),
        ),
        ro(
            "list_valid_supports",
            "Support gems PoB considers valid for a group's main active skill, excluding any above the character's level. Each carries its tier, req_level, `attr` (its colour) and whether it is already `socketed`. With `sort_by_dps`, PoB scores each one as if added to the group and returns `dps_delta` (CombinedDPS change, best first; takes about a second), which is how to choose supports on a damage skill. A support has no attribute requirement of its own: every support of one colour across the build forms a single requirement source of 5 each, and the character needs the highest single source, never the sum. `requirements` reports need, have and the binding source for each attribute.",
            obj(
                json!({
                    "group_index": group_index(),
                    "skill": prop("string", "Name of the group's active skill, instead of group_index"),
                    "sort_by_dps": prop("boolean", "Score each support's DPS change on this group and sort by it"),
                    "limit": prop("integer", "Maximum results (default: all)")
                }),
                &[],
            ),
        ),
        rw(
            "optimise_skills",
            "Multi-pass support optimiser scored by PoB within level, attribute, resource, and Lineage limits. `preserve_utility` defaults to true (keeps utility supports in `preserved`; pass false to test replacing them with `fromRole`/`utilityWarning`). Applies only when `apply` is true.",
            obj(
                json!({
                    "group_index": group_index(),
                    "metric": { "type": "string", "enum": ["CombinedDPS", "FullDPS", "TotalDPS", "AverageDamage", "TotalDot", "BleedDPS", "IgniteDPS", "TotalPoisonDPS", "TotalEHP"], "description": "Target stat (default CombinedDPS)" },
                    "support_types": { "type": "string", "enum": ["ALL", "NORMAL", "LINEAGE"], "description": "Pool (default ALL)" },
                    "preserve_utility": prop("boolean", "Keep utility supports (default true)"),
                    "keep_sustainable": prop("boolean", "Keep mana/life/spirit sustainable (default true)"),
                    "respect_attributes": prop("boolean", "Keep attributes met (default true)"),
                    "apply": prop("boolean", "Apply winning swaps (default false)")
                }),
                &[],
            ),
        ).slow(),
        // Config
        ro("list_config_options", "Every configuration option (var, label, type, section, and list values) for set_config.", none()),
        ro("get_config", "Current configuration values of the active config set (buffs, enemy stats, map mods, and similar assumptions).", none()),
        rw(
            "set_config",
            "Set a configuration option by its var from list_config_options. The value is checked against the option's type (a list option takes its value or label); null restores PoB's default. `shown` in the result is false when PoB hides the option for this build, so it likely changes nothing.",
            obj(json!({ "var": prop("string", "Option var from list_config_options"), "value": { "type": ["boolean", "number", "string", "null"], "description": "New value, or null for the default" } }), &["var"]),
        ).idempotent(),
        rw(
            "copy_config",
            "Copy another build's active config (enemy, buffs, conditions) into the open build's active config set, as Copy config on the Compare tab does. Options only the open build sets are cleared. The other build does not change. `changes` lists each option with its old and new value.",
            obj(json!({ "source": prop("string", COMPARE_SOURCE) }), &[]),
        ).open_world().idempotent(),
        // Notes and loadouts
        ro("get_notes", "The build's notes text.", none()),
        rw(
            "set_notes",
            "Replace the build's notes text. Call get_notes first when adding to or editing existing notes so nothing is overwritten.",
            obj(json!({ "text": prop("string", "Notes text") }), &["text"]),
        )
        .no_output_schema()
        .idempotent(),
        ro("get_loadouts", "The build's loadouts (named tree + items + skills + config combinations) and which one is active.", none()),
        rw("select_loadout", "Activate a loadout by name.", obj(json!({ "name": prop("string", "Loadout name from get_loadouts") }), &["name"])).idempotent(),
        rw("new_loadout", "Create a loadout: an empty tree, gear set, skill set and config set under one name. It becomes active.", obj(json!({ "name": prop("string", "Name of the new loadout") }), &["name"])),
        rw(
            "copy_loadout",
            "Duplicate a loadout's tree, gear set, skill set and config set under a new name. The copy becomes active.",
            obj(json!({ "source": prop("string", "Loadout name from get_loadouts"), "name": prop("string", "Name of the copy") }), &["source", "name"]),
        ),
        rw("rename_loadout", "Rename a loadout, and its own sets of the same name.", obj(json!({ "name": prop("string", "Loadout name from get_loadouts"), "new_name": prop("string", "New name") }), &["name", "new_name"])).no_output_schema(),
        del(
            "delete_loadout",
            "Delete a loadout's tree and the gear, skill and config sets no other loadout uses. Another loadout becomes active. Fails if it is the only one.",
            obj(json!({ "name": prop("string", "Loadout name from get_loadouts") }), &["name"]),
        ),
    ]
}

/// PoE1 wording for the tools whose PoE2 text names PoE2 mechanics.
const POE1_TEXT: &[(&str, &str)] = &[
    ("set_socket_group", "Change a socket group's label, slot, enabled state, Full DPS inclusion, or main active skill. Omit a field to leave it unchanged."),
    ("load_build", "Open a build in the app, replacing the one that is open. `source` may be a PoB share code, a pobb.in / Maxroll / Mobalytics / poe.ninja / Pastebin / Rentry link (a Mobalytics build page loads the PoB code its author attached), a local path to a .xml build, or raw PoB build XML."),
    ("sanity_check", "Review the open build and return ranked findings, each with `severity` (high/medium/low), `area`, `message` and a suggested `fix`. Respects build mechanics from PoB's resolved calculations: damage-taken-as conversions (e.g. Sublime Vision, Tempered by War, Divine Flesh, Mahuxotl's Machination), ignored or overridden resistances (Doryani's Prototype, Veil of the Night), lowered max-res caps (Transcendence, Replica Loreweave), Chaos Inoculation, Mind Over Matter, Eldritch Battery, Ward, The Traitor, Micro-Distillery Belt, pseudo-link Elder/Shaper/Essence items, dual-skill setups (e.g. Righteous Fire + Fire Trap), Righteous Fire net regen sustain, and Crystallised Omniscience. Covers resistances, passive and level-gated ascendancy points, effective supports on the main skill, reservation and skill cost warnings, usable flask slots, pantheon gods, defensive pools, movement speed, unmet attribute or Omniscience requirements, dead reduced-attribute-requirement rare affixes, and active gem errors. A finding with `ignored: true` is one the user chose to ignore for this build: leave it alone unless they ask about it. The `high`/`medium`/`low` counts leave ignored findings out. Run it again after a change: it is the cheapest check that the change did not break something else. An empty list is not proof the build is sound, and a finding is about numbers only: it cannot see how skills interact in play."),
    ("build_summary", "One compact snapshot of the open build: level, class, ascendancy, main skill and its support count, every skill as `skills` (group index, skill, `press` = active/persistent/trigger/granted/mercenary, support count, enabled, main, `grantedBy` for an item's skill and `duplicateOf` pointing at a socketed copy); a link can hold several skills and each is listed. `persistent` means it reserves mana or life (auras, heralds, golems, spectres, stances); `trigger` means a trigger support, a skill or an item fires it; `mercenary` means the Mercenary uses it (get_mercenary). Also: how many skills need a keypress (`activeSkills`), passive points used against the budget available at that level, ascendancy points, life, energy shield, mana, mana and life reservation (`manaReserved`, `manaReservedPercent`, `manaUnreserved` and the life equivalents), flasks equipped and active, bandit and pantheon gods, resistances, attributes, `requirements` (per attribute: need, have, met, and the item or gem that sets it; the highest single source, never a sum), movement speed, DPS, `keystones` (allocated or granted by items) and `keystoneRules`: plain rules for keystones that change which lines matter. Follow keystoneRules before recommending a line. `identity` says what the build is: `pool` (life, es, life+es or mana), `defence` (the armour, evasion and energy shield layers that matter, judged from `evadeChance` and `armourReduction` against a fixed enemy at the character's level and from energy shield bases, or null for none), `avoidance` (block, suppress), `stacks` (a stat PoB shows the damage scaling with, and the damage gained from 10% more of it), `damage` (attack, spell, minion or other, over time, main element, crit), `tags` and `rules`. Follow identity rules as you follow keystoneRules: keep the defence family and stacked stats unless the user asks to change them. Only `active` skills cost a keypress. Prefer this over several get_stats calls when starting to advise on a build."),
    ("get_tree_state", "Allocated passive nodes of the active tree: node ids, class ids, and node overrides, plus the point accounting — points used, ascendancy points, jewel sockets, and the budget available at the character's level. The budget is a range because quest points depend on campaign progress rather than level. Use node_info for details on any id."),
    ("path_plan", "Plan a route from the allocated tree to a node, preferring intermediate nodes that serve an objective. `objective` is \"short\" (fewest points, the default), \"defence\", \"damage\", \"speed\", \"attributes\", or any stat substring such as \"mana\". `max_extra` permits that many points beyond the shortest route when they buy more of the objective — 3 to 5 is usually where a route starts picking up real nodes. Changes nothing; pass the returned node ids to alloc_path."),
    ("node_path_cost", "How many points allocating a node would cost from the current tree, and the path PoB would take. Does not allocate."),
    ("tree_suggest", "Score every main-tree node for one stat by running PoB's calculation with it allocated (or, for allocated nodes, as it stands), and return the best unallocated nodes by gain per point along their path (`bestToAdd`) plus the allocated nodes the build would miss least (`weakestAllocated`: `lossIfRemoved` and how many allocated nodes depend on each; a path node with dependents cannot go alone). `stat` is a PoB output key: Identity (combined DPS, identity-weighted defence, stacked stats, and keystone invariants), Life, TotalEHP, Armour, Evasion, EnergyShield, CombinedDPS, TotalDPS, FullDPS, AverageDamage, Speed, CritChance, BlockChance, EffectiveMovementSpeedMod, Str, Dex, Int, LifeRegen, LifeLeechRate, Mana, and the *TakenHit keys; list_power_stats has them all. Takes a few seconds. Path costs are from the current tree; use path_plan or alloc_node to take one."),
    ("node_info", "Name, type, stats, mods, allocation state, and path cost of one node. For a mastery, `masteryEffects` lists each effect with the `effect` id alloc_node takes, and `takenBy` when another mastery already holds it."),
    ("alloc_node", "Allocate a node and the shortest path to it, exactly as clicking it in the tree would, then recalculate. A mastery needs `effect`, an id from node_info's masteryEffects; on an allocated mastery it changes the effect."),
    ("set_gem_levels", "Lower every gem, supports included, that the character's level cannot use to the highest level it can, from each gem level's own level requirement. Gems the level allows stay as they are, corrupted level 21 gems included. Call this after set_level on a levelling build."),
    ("list_gems", "Find gem ids for add_gem. Matches the query against display names and ids. Returns `req_level` (the character level the gem needs at gem level 1), `gem_level` (the highest gem level the character's level allows), `req_str` / `req_dex` / `req_int` (what that gem level asks of the character, by PoB's formula) and `attr` (the gem's colour). Legacy gems are left out, as in PoB's gem list. **Gems above the open build's level are excluded by default** — set max_level to 0 to see them all, or to a number to plan for a future level. `short_by` names any attribute the build is missing."),
    ("list_valid_supports", "Support gems PoB considers valid for a group's main active skill, excluding any above the character's level and legacy gems. Each carries its req_level, `attr` (its colour) and whether it is already `socketed`. With `sort_by_dps`, PoB scores each one as if added to the group and returns `dps_delta` (CombinedDPS change, best first; takes about a second), which is how to choose supports on a damage skill. Each support has its own attribute requirement by gem level; the character needs the highest single source, never the sum. `requirements` reports need, have and the binding source for each attribute."),
    ("optimise_skills", "Multi-pass support gem optimiser scored by PoB within level, attribute, and mana/life limits. `preserve_utility` defaults to true (keeps trigger/clear/sustain/defence/uptime supports in `preserved`; pass false to test replacing them with `fromRole` and `utilityWarning`). Applies only when `apply` is true."),
    ("get_items", "Every visible equipment, flask and jewel slot with the item in it (if any). Hidden and inactive slots are left out. Flask slots carry `active`: PoB applies the flask's effect only while it is true (set_flask_active). Pass `slot` for that item's base, mod lines, requirements and the lines PoB cannot calculate."),
    ("set_flask_active", "Turn an equipped flask on or off, like the checkbox beside its slot in PoB's Items tab. PoB applies its effect only while it is active, and a build can arrive with all of them off. To compare two flasks, equip each and turn it on."),
    ("list_classes", "Every class and its ascendancies, and the bloodlines (`secondaryAscendancies`), with ids for select_class."),
    ("select_class", "Change class, ascendancy and/or bloodline. Omit an id to leave it unchanged. A class whose start is not connected to the allocated tree drops the nodes it cannot reach, so that is refused unless `connect_path` (allocates the shortest path to the new start; `nodesConnected` counts it) or `reset_tree` is true; `nodesDropped` says how many went. An invalid id leaves the build untouched."),
    ("list_bases", "Item bases of one type with the numbers that decide between them: weapon damage, attack rate and crit; armour, evasion and energy shield; requirements (`req` and `short_by`); implicit. `type` is a family (Boots, Helmet, Ring, Two Hand Mace) or a typed list (Boots: Armour); omit it for the list of types. **Bases above the open build's level are excluded by default** — pass max_level 0 to see all."),
];

fn adapt_for_poe1(defs: &mut Vec<ToolDef>) {
    // No attribute nodes in the PoE1 tree.
    defs.retain(|d| !matches!(d.name, "set_attribute_choice" | "get_tattooed_runes" | "set_tattooed_rune"));
    defs.push(ToolDef {
        name: "suggest_cluster_jewels",
        description: "Suggest cluster jewels for the empty cluster jewel sockets the tree can reach. For each size it tries the enchants whose notables score best: the jewel is socketed, its notables allocated and PoB scores the build, which is then put back. Each suggestion carries `base`, `enchant` (and `alsoEnchants` that score the same), `notables`, `socket`, `points` (including the path to a socket not yet allocated), `delta`, `score`, `perPoint` and `raw` item text. Ranked by gain per point. Nothing is changed; apply one with apply_cluster_jewel. Takes a few seconds.".into(),
        schema: obj(
            json!({
                "aim": { "type": "string", "enum": ["balanced", "defence", "damage"], "description": "What to weigh most (default balanced)" },
                "limit": prop("integer", "How many suggestions to return (default 8)"),
            }),
            &[],
        ),
        output_schema: None,
        read_only: true,
        destructive: false,
        idempotent: false,
        open_world: false,
        slow: true,
        assistant: false,
    });
    defs.push(ToolDef {
        name: "apply_cluster_jewel",
        description: "Socket a cluster jewel and allocate its notables: the socket's path is allocated if needed, `item_text` goes in the socket, and each named notable is allocated by its shortest path inside the jewel. Pass a suggestion's `socket`, `raw` and `notables` from suggest_cluster_jewels.".into(),
        schema: obj(
            json!({
                "socket": prop("integer", "Socket node id from suggest_cluster_jewels"),
                "item_text": prop("string", "The suggestion's raw item text"),
                "notables": { "type": "array", "items": { "type": "string" }, "description": "Notable names to allocate" },
            }),
            &["socket", "item_text"],
        ),
        output_schema: Some(write_output()),
        read_only: false,
        destructive: false,
        idempotent: false,
        open_world: false,
        slow: false,
        assistant: false,
    });
    let group = || json!({ "index": prop("integer", "1-based socket group index (see get_skills)"), "skill": prop("string", "Name of the group's active skill, instead of index") });
    let mut imbued_schema = group();
    imbued_schema["gem_id"] = prop("string", "Support gem id from list_valid_supports with imbued true; omit to remove the imbued support");
    defs.push(ToolDef {
        name: "set_imbued_support",
        description: "Set or remove the imbued support of the item a socket group is socketed in, like the Skills tab's Imbued support picker. The group needs a `slot` first (set_socket_group). An item holds one imbued support, at gem level 1, and it supports the groups in that item that carry it (get_skills `imbued`). Find candidates with list_valid_supports and imbued true.".into(),
        schema: obj(imbued_schema, &[]),
        output_schema: Some(write_output()),
        read_only: false,
        destructive: false,
        idempotent: true,
        open_world: false,
        slow: false,
        assistant: false,
    });
    defs.push(ToolDef {
        name: "optimise_sockets",
        description: "Rebuild the sockets of the item a socket group is in, like the Skills tab's Optimise sockets button: one socket per gem in the gem's colour, each group in that item its own link, up to the item's socket limit. Empty sockets go; abyssal sockets stay. get_skills `itemSockets.canOptimise` says whether any socket is the wrong colour.".into(),
        schema: obj(group(), &[]),
        output_schema: Some(write_output()),
        read_only: false,
        destructive: false,
        idempotent: true,
        open_world: false,
        slow: false,
        assistant: false,
    });
    let timeless_jewel = || json!({ "type": "string", "enum": ["Glorious Vanity", "Lethal Pride", "Brutal Restraint", "Militant Faith", "Elegant Hubris", "Heroic Tragedy", "Undying Hate", "Festering Vengeance", "Extinguishing Grasp", "Baleful Dominion", "Destructive Aspiration", "Reclaimed Malevolence"], "description": "Timeless jewel. PoE2 has only Heroic Tragedy and Undying Hate; PoE1 has the rest and Heroic Tragedy. The last five are PoE1's Abyss jewels: they have no radius, and each seed picks the passives it changes. Reclaimed Malevolence changes the allocated path from its socket to the class start and one ascendancy notable, so its socket must be allocated" });
    defs.push(ToolDef {
        name: "list_timeless_options",
        description: "What the timeless jewel search can be asked for: each jewel with its seed range and conquerors, and every jewel socket on the tree (`label` names the nearest keystone, `allocated` marks taken ones). With `jewel`, `nodes` lists the nodes and stats that jewel can make, by the names search_timeless_seeds takes. With `socket`, `radius` lists the notables and keystones in its radius, each with `cost`, the points to allocate it from the current tree (0 when allocated); for an Abyss jewel, those that at least one seed changes. Changes nothing.".into(),
        schema: obj(json!({ "jewel": timeless_jewel(), "socket": prop("integer", "Jewel socket node id") }), &[]),
        output_schema: None,
        read_only: true,
        destructive: false,
        idempotent: false,
        open_world: false,
        slow: false,
        assistant: false,
    });
    defs.push(ToolDef {
        name: "search_timeless_seeds",
        description: "Search every seed of a timeless jewel in one socket, as the Tree view's timeless jewel search does, and rank the seeds by the summed weight of what they make in the radius. Each `wanted` entry names a node or stat from list_timeless_options with a `weight` per hit (default 1), `weight2` for the second stat of a Glorious Vanity or Abyss jewel node (both multiply the stat's roll), and `min`, the least summed weight a seed must reach for that entry. Each result has `seed`, `weight`, `nodes` (which passives made each wanted entry) and `changes`, one line per notable in range: \"Notable -> New notable: stats\" when the seed replaces it, \"Notable gains: stats\" when it adds to it; for an Abyss jewel, one line per allocated passive it changes, small ones included. Each result also has `itemText`, the jewel with that seed; with conqueror any it names the first conqueror, which decides only a keystone in range. `radius` lists the notables and keystones in range with `cost`, the points to allocate each now. `tradeUrl` searches the trade site for the top 10 seeds in `tradeLeague`; give the user this link rather than building one. Equips nothing: to see the build's numbers with a seed, pass its `itemText` and the result's `slot` to equip_item_raw, never jewel text written by hand.".into(),
        schema: obj(
            json!({
                "jewel": timeless_jewel(),
                "socket": prop("integer", "Jewel socket node id from list_timeless_options"),
                "wanted": {
                    "type": "array",
                    "description": "What the jewel should make",
                    "items": {
                        "type": "object",
                        "properties": {
                            "node": prop("string", "Node or stat name from list_timeless_options"),
                            "weight": prop("number", "Weight per hit (default 1)"),
                            "weight2": prop("number", "Glorious Vanity and Abyss jewels: weight of the node's second stat"),
                            "min": prop("number", "Least summed weight a seed must reach for this entry"),
                        },
                        "required": ["node"],
                    },
                },
                "conqueror": prop("string", "Conqueror for the trade search, by name; leave out unless the user names one, since any conqueror finds three times the listings"),
                "keep": { "type": "array", "items": { "type": "string" }, "description": "Militant Faith and Abyss jewels: passives in range a seed must not replace" },
                "taken_only": prop("boolean", "Count only allocated passives, plus those within `reach` points"),
                "reach": prop("integer", "With taken_only: also count passives this many points away (default 0)"),
                "limit": prop("integer", "How many seeds to return (default 10, at most 50)"),
                "league": prop("string", "Trade league for `tradeUrl`, exactly as the user names it (default: the current league)"),
            }),
            &["jewel", "socket", "wanted"],
        ),
        output_schema: None,
        read_only: true,
        destructive: false,
        idempotent: false,
        open_world: true,
        slow: false,
        assistant: false,
    });
    defs.push(ToolDef {
        name: "get_mercenary",
        description: "The Mercenary the build hires with Order: To me! (from the Luminary's Noble Blood or the gem). `available` is false when the build has no Order: To me!. Gives its `type` (which decides the skills it can use) and the `types` to choose from, its `level`, the item set it wears, and the `itemSets` it can wear. It has a set of its own from the start; `sharesItemSet` is true only while the character has that set open. `slots` lists its gear: the item in each, `ignored` when it may not use that item, `options`, the item ids from list_items it can wear there, and `worn`, ids that would fit but that the character wears. Also gives `uniqueSlots` (where it may wear uniques), the `skills` its type can use, its skill `groups` (socket groups that get_skills marks `mercenary`, with their supports and `supportOptions`), PoB's Mercenary `warnings`, and `stats`: its own life, resistances and DPS, only while one of its skills is the main skill.".into(),
        schema: none(),
        output_schema: None,
        read_only: true,
        destructive: false,
        idempotent: false,
        open_world: false,
        slow: false,
        assistant: false,
    });
    defs.push(ToolDef {
        name: "set_mercenary",
        description: "Set up the Mercenary. `hire` adds Order: To me! when the build has none. `type` takes a name from get_mercenary's `types`. It always has an item set of its own, apart from the character's: `item_set_id` switches it to another one from get_mercenary's `itemSets`, and `new_item_set` gives it a new empty one with that title. Returns the Mercenary as get_mercenary does.".into(),
        schema: obj(
            json!({
                "hire": prop("boolean", "Add Order: To me! if the build has none"),
                "type": prop("string", "Mercenary type name, or an empty string for none"),
                "level": prop("integer", "Mercenary level, 1 to 100, or 0 for PoB's default"),
                "item_set_id": prop("integer", "Item set id from get_mercenary's itemSets"),
                "new_item_set": prop("string", "Title of a new empty item set for the Mercenary"),
            }),
            &[],
        ),
        output_schema: Some(write_output()),
        read_only: false,
        destructive: false,
        idempotent: false,
        open_world: false,
        slow: false,
        assistant: false,
    });
    defs.push(ToolDef {
        name: "equip_mercenary_item",
        description: "Put an item in one of the Mercenary's gear slots from get_mercenary. Pass `item_id` for an item the build owns that the character does not wear (the slot's `options`), `item_text` for a new item, or item_id 0 to empty the slot. It wears a unique only in `uniqueSlots`.".into(),
        schema: obj(
            json!({
                "slot": prop("string", "Slot name from get_mercenary's slots"),
                "item_id": prop("integer", "Item id from list_items, or 0 to empty the slot"),
                "item_text": prop("string", "Item text, as in-game Ctrl+C"),
            }),
            &["slot"],
        ),
        output_schema: Some(write_output()),
        read_only: false,
        destructive: false,
        idempotent: true,
        open_world: false,
        slow: false,
        assistant: false,
    });
    defs.push(ToolDef {
        name: "add_mercenary_gem",
        description: "Give the Mercenary a skill, or a support for one of its skills. Without `group_index`, `gem` is a skill from get_mercenary's `skills` and becomes a new Mercenary group; set the type first. With `group_index`, `gem` is a support from that group's `supportOptions`; a Lesser, plain or Greater version replaces the one the skill has. remove_gem and remove_socket_group take gems and groups away, set_socket_group turns a group off, and set_main_skill on a Mercenary group shows its stats.".into(),
        schema: obj(
            json!({
                "gem": prop("string", "Skill or support name or gem id from get_mercenary"),
                "group_index": prop("integer", "1-based index of a Mercenary group, to add a support"),
            }),
            &["gem"],
        ),
        output_schema: Some(write_output()),
        read_only: false,
        destructive: false,
        idempotent: false,
        open_world: false,
        slow: false,
        assistant: false,
    });
    for d in defs.iter_mut() {
        if let Some((_, text)) = POE1_TEXT.iter().find(|(name, _)| *name == d.name) {
            d.description = (*text).to_string();
        }
        let props = &mut d.schema["properties"];
        if props.get("item_level").is_some() {
            props["item_level"]["description"] = json!("Item level (default: the character's level, at most 86)");
        }
        match d.name {
            "alloc_node" => {
                props["effect"] = prop("integer", "Mastery effect id from node_info's masteryEffects");
                if let Some(p) = props.as_object_mut() {
                    p.remove("weapon_set");
                    p.remove("promote");
                    p.remove("option");
                }
            }
            "alloc_path" | "node_path_cost" => {
                if let Some(p) = props.as_object_mut() {
                    p.remove("weapon_set");
                }
            }
            "set_gem_levels" => {
                if let Some(p) = props.as_object_mut() {
                    p.remove("raise");
                }
            }
            "new_build" => props["bloodline"] = prop("string", "Bloodline name or id from list_classes"),
            "select_class" => props["secondary_ascend_class_id"] = prop("integer", "Bloodline id from list_classes' secondaryAscendancies (0 for none)"),
            "add_socket_group" | "set_socket_group" => {
                if let Some(p) = props.as_object_mut() {
                    p.remove("weapon_sets");
                }
                props["slot"] = prop("string", "Item the group's gems are socketed in, from get_skills' socketSlots, or empty string for none. Gems get that item's socketed-gem modifiers; an imbued support moves with the group unless the new item has one");
            }
            "list_valid_supports" => props["imbued"] = prop("boolean", "List the supports that can be this group's imbued support (set_imbued_support) instead"),
            "optimise_skills" => {
                props["support_types"] = json!({ "type": "string", "enum": ["ALL", "NORMAL", "EXCEPTIONAL"], "description": "Pool (default ALL)" });
                props["keep_sustainable"] = prop("boolean", "Keep mana/life sustainable (default true)");
            }
            "craft_rare" => {
                if let Some(p) = props.as_object_mut() {
                    p.remove("runes");
                }
                props["cluster_skill"] = prop("string", "Cluster jewel only: the enchant skill, by name or id from list_affixes' `cluster.skills` (default: the first by name)");
                props["cluster_passives"] = prop("integer", "Cluster jewel only: how many passives it adds (default: the fewest the base allows)");
                d.description.push_str(" A cluster jewel gets its enchants from `cluster_skill` and `cluster_passives`; its notables are prefixes and suffixes, and only the chosen skill's notables roll, so list them with list_affixes and the same `cluster_skill`.");
            }
            "list_affixes" => {
                props["cluster_skill"] = prop("string", "Cluster jewel only: the enchant skill whose notables to list, by name or id (default: the first by name)");
                d.description.push_str(" For a cluster jewel, `cluster` gives the enchant skills and the passive count range.");
            }
            "optimise_gear" => d.description.push_str(" Flasks are left alone. Influence, sockets and Eldritch implicits also carry over from the item a proposal replaces, and `carried` lists the implicits too."),
            "weighted_trade_link" => {
                props["currency"]["description"] = json!("Trade currency ID, e.g. divine, chaos, exalted, or equivalent (chaos equivalent)");
                props["realm"] = json!({ "type": "string", "enum": ["pc", "xbox", "sony"], "description": "Default: pc" });
                props["sockets"]["description"] = json!("Exact socket count, for supported slots");
                props["links"] = json!({ "type": "integer", "minimum": 1, "description": "Exact link count, for supported slots" });
            }
            "library" => {
                d.description = format!(
                    "Game knowledge PoB does not carry, and the guide to this app. Pass `topic` (or `topic#section` for one heading); omit it for the index. Topics: {}.",
                    crate::library::slugs(Game::Poe1)
                )
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Tool bodies
// ---------------------------------------------------------------------------

/// Engine errors carry a Lua traceback; the first line is the message.
fn clean_error(e: &str) -> String {
    let first = e.split("\nstack traceback").next().unwrap_or(e).trim();
    first.trim_start_matches("lua: ").trim_start_matches("runtime error: ").to_string()
}

fn timeless_change_line(c: &Value) -> Value {
    let text = |k: &str| c.get(k).and_then(Value::as_str).unwrap_or_default();
    let stats: Vec<&str> = c.get("stats").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    Value::String(if c.get("replaced") == Some(&Value::Bool(true)) {
        format!("{} -> {}: {}", text("name"), text("becomes"), stats.join("; "))
    } else {
        format!("{} gains: {}", text("name"), stats.join("; "))
    })
}

fn arg_str(args: &JsonObject, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::to_string)
}

fn arg_i64(args: &JsonObject, key: &str) -> Result<Option<i64>, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .map(Some)
            .ok_or_else(|| ToolError::Invalid(format!("{key} must be an integer"))),
        Some(Value::String(s)) => s
            .trim()
            .parse::<i64>()
            .map(Some)
            .map_err(|_| ToolError::Invalid(format!("{key} must be an integer"))),
        Some(_) => Err(ToolError::Invalid(format!("{key} must be an integer"))),
    }
}

fn arg_bool(args: &JsonObject, key: &str) -> Option<bool> {
    match args.get(key) {
        Some(Value::Bool(b)) => Some(*b),
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "yes" | "1" => Some(true),
            "false" | "no" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// A list argument. Small models send arrays as strings ("['Boots', 'Belt']",
/// "Boots, Belt"), so a string is parsed as JSON first and split on commas
/// otherwise; numbers stay numbers.
fn arg_list(args: &JsonObject, key: &str) -> Vec<Value> {
    match args.get(key) {
        Some(Value::Array(a)) => a.clone(),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                return Vec::new();
            }
            if let Ok(Value::Array(a)) = serde_json::from_str::<Value>(&t.replace('\'', "\"")) {
                return a;
            }
            t.trim_matches(|c| c == '[' || c == ']')
                .split(',')
                .map(|p| p.trim().trim_matches(|c| c == '"' || c == '\''))
                .filter(|p| !p.is_empty())
                .map(|p| p.parse::<i64>().map(Value::from).unwrap_or_else(|_| Value::String(p.to_string())))
                .collect()
        }
        Some(Value::Number(n)) => vec![Value::Number(n.clone())],
        _ => Vec::new(),
    }
}

fn req_str(args: &JsonObject, key: &str) -> Result<String, ToolError> {
    arg_str(args, key)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| ToolError::Invalid(format!("{key} is required")))
}

fn req_i64(args: &JsonObject, key: &str) -> Result<i64, ToolError> {
    arg_i64(args, key)?.ok_or_else(|| ToolError::Invalid(format!("{key} is required")))
}

fn weighted_trade_params(args: &JsonObject) -> Result<Value, ToolError> {
    let positive = |v: &Value| {
        match v {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        }
        .filter(|n| n.is_finite() && *n > 0.0)
    };
    let mut params = Map::new();
    for key in ["item_text", "slot", "league", "currency"] {
        params.insert(key.into(), json!(req_str(args, key)?));
    }
    let price = args.get("max_price").and_then(positive)
        .ok_or_else(|| ToolError::Invalid("max_price must be a positive number".into()))?;
    params.insert("max_price".into(), json!(price));
    for key in ["max_level", "sockets", "links"] {
        if let Some(v) = args.get(key).filter(|v| !v.is_null()) {
            let n = positive(v)
                .filter(|n| n.fract() == 0.0 && *n <= f64::from(u32::MAX))
                .ok_or_else(|| ToolError::Invalid(format!("{key} must be a positive integer")))?;
            params.insert(key.into(), json!(n as u32));
        }
    }
    for key in ["realm", "status"] {
        if args.get(key).is_some_and(|v| !v.is_null()) {
            params.insert(key.into(), json!(req_str(args, key)?));
        }
    }
    if let Some(v) = args.get("stat_weights").filter(|v| !v.is_null()) {
        let weights: Option<Vec<Value>> = v.as_array().filter(|w| !w.is_empty()).and_then(|weights| {
            weights.iter().map(|w| {
                let stat = w["stat"].as_str().map(str::trim).filter(|s| !s.is_empty())?;
                Some(json!({ "stat": stat, "weightMult": positive(&w["weightMult"])? }))
            }).collect()
        });
        let weights = weights.ok_or_else(|| {
            ToolError::Invalid("stat_weights must contain stat keys with positive weightMult values".into())
        })?;
        params.insert("stat_weights".into(), Value::Array(weights));
    }
    Ok(Value::Object(params))
}

/// Remove PoB colour escapes (`^7`, `^xRRGGBB`) from a display string.
fn strip_escapes(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < c.len() {
        if c[i] == '^' && i + 1 < c.len() {
            if c[i + 1] == 'x' && i + 8 <= c.len() && c[i + 2..i + 8].iter().all(|ch| ch.is_ascii_hexdigit()) {
                i += 8;
                continue;
            }
            if c[i + 1].is_ascii_digit() {
                i += 2;
                continue;
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// The single entry point for running a tool. Resolves share links (which need
/// the network) before handing the arguments to the blocking tool body, counts
/// the call, and emits `mcp:changed` on mutation. Both front doors — the rmcp
/// transport and the chat panel's `ai_call_tool` — go through here so they
/// cannot drift apart.
pub(crate) async fn dispatch(
    ctx: Arc<ToolContext>,
    name: String,
    mut args: JsonObject,
) -> Result<(Value, bool), ToolError> {
    let game = ctx.game();
    if name == "read_build_source" {
        let source = args.get("source").and_then(Value::as_str).ok_or_else(|| ToolError::Invalid("source is required".into()))?;
        let out = crate::source_reader::inspect(source, args.get("variant").and_then(Value::as_str)).await.map_err(|e| ToolError::Failed(crate::source_reader::explain(&e)))?;
        let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0).min(usize::MAX as u64) as usize;
        let out = crate::source_reader::part(&out, offset, args.get("find").and_then(Value::as_str));
        ctx.calls.fetch_add(1, Ordering::Relaxed);
        return Ok((out, false));
    }
    if !defs(game).iter().any(|d| d.name == name) && defs(game.other()).iter().any(|d| d.name == name) {
        return Err(ToolError::Failed(format!(
            "{name} is a {} tool, and the app is in {} now. List the tools again.",
            game.other().label(),
            game.label()
        )));
    }
    if let Some(out) = crate::web::run(game, &name, &args).await {
        ctx.calls.fetch_add(1, Ordering::Relaxed);
        return out.map(|v| (v, false));
    }
    if let Some(out) = crate::plugins::run(&ctx.app, game, &name, &args).await {
        ctx.calls.fetch_add(1, Ordering::Relaxed);
        if let Ok((_, true)) = out {
            let _ = ctx.app.emit("mcp:changed", json!({ "tool": name }));
        }
        return out;
    }
    if name == "load_build" {
        args.remove("maxroll");
        args.remove("page");
        let url = args
            .get("source")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
            .map(str::to_string);
        if let Some(url) = url {
            if let Some(planner) = crate::maxroll::only_planner(&url).await.map_err(ToolError::Failed)? {
                args.insert("maxroll".into(), json!({ "json": planner.json, "link": planner.url, "name": planner.name }));
                args.insert("site".into(), json!("Maxroll"));
            } else {
                let fetched = crate::fetch_code(&url).await.map_err(ToolError::Failed)?;
                args.insert("source".into(), Value::String(fetched.code));
                args.insert("site".into(), Value::String(fetched.site));
            }
            args.insert("page".into(), Value::String(url.split('#').next().unwrap_or_default().to_string()));
        }
    }
    if name == "compare_build" || name == "copy_config" {
        args.remove("site");
        let source = arg_str(&args, "source").unwrap_or_default();
        let url = source.trim();
        if url.starts_with("http://") || url.starts_with("https://") {
            let fetched = crate::fetch_code(url).await.map_err(ToolError::Failed)?;
            args.insert("source".into(), Value::String(fetched.code));
            args.insert("site".into(), Value::String(fetched.site));
        }
    }
    if name == "sync_character" {
        if arg_bool(&args, "tree") == Some(false) && arg_bool(&args, "gear") == Some(false) {
            return Err(ToolError::Invalid("tree and gear are both false; nothing to update".into()));
        }
        let linked = crate::ggg::linked_character(&ctx.app).await.map_err(ToolError::Failed)?;
        args.insert("character".into(), Value::String(linked.name));
        args.insert("data".into(), Value::String(linked.data));
    }
    let run_ctx = ctx.pin();
    if run_ctx.game() != game {
        return Err(ToolError::Failed(format!(
            "The app switched games while preparing {name}. Try again."
        )));
    }
    let tool = name.clone();
    let out = tokio::task::spawn_blocking(move || run_tool(&run_ctx, &tool, &args))
        .await
        .map_err(|e| ToolError::Failed(e.to_string()))?;
    ctx.calls.fetch_add(1, Ordering::Relaxed);
    if let Ok((_, true)) = out {
        let _ = ctx.app.emit("mcp:changed", json!({ "tool": name }));
    }
    out
}

const CREDIT_MARK: &str = "== Based on ==";

// Same block as withAttribution in src/lib/build-source.ts; a build that already carries one keeps it.
fn with_credit(notes: &str, site: &str, page: &str) -> String {
    let lines: Vec<&str> = match notes.rfind(CREDIT_MARK) {
        Some(at) => notes[at + CREDIT_MARK.len()..].split('\n').skip(1).take(5).collect(),
        None => Vec::new(),
    };
    let credited = ["Site: ", "Build: "]
        .iter()
        .any(|p| lines.iter().find_map(|l| l.strip_prefix(p)).is_some_and(|v| !v.trim().is_empty()));
    if credited {
        return notes.to_string();
    }
    let mut block = vec![CREDIT_MARK.to_string()];
    for (label, value) in [("Site", site), ("Page", page), ("Build", page)] {
        let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
        if !value.is_empty() {
            block.push(format!("{label}: {value}"));
        }
    }
    let block = block.join("\n");
    match notes.trim_end() {
        "" => block,
        kept => format!("{kept}\n\n{block}"),
    }
}

/// The renderer's per-node art and the whole tree's unsupported lines would fill a model's context.
fn lean_tree(mut state: Value) -> Value {
    if let Some(o) = state.as_object_mut() {
        for key in ["unsupported", "dynamicNodes", "dynamicGroups"] {
            o.remove(key);
        }
        if let Some(Value::Object(overrides)) = o.get_mut("overrides") {
            for v in overrides.values_mut() {
                if let Some(m) = v.as_object_mut() {
                    m.retain(|k, _| k == "name" || k == "stats");
                }
            }
        }
    }
    state
}

fn lean_slots(mut v: Value) -> Value {
    if let Some(Value::Array(slots)) = v.get_mut("slots") {
        slots.retain(|s| s.get("shown").and_then(Value::as_bool) != Some(false));
    }
    v
}

fn lean_body_runes(mut v: Value, with_options: Option<&str>) -> Value {
    if let Some(slots) = v.get_mut("slots").and_then(Value::as_array_mut) {
        slots.retain(|s| with_options.is_none_or(|slot| s["slot"] == slot));
        for slot in slots.iter_mut().filter_map(Value::as_object_mut) {
            slot.retain(|k, _| k == "slot" || k == "rune" || (k == "options" && with_options.is_some()));
        }
    }
    v
}

fn lean_mercenary(mut v: Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        if let Some(Value::Array(types)) = o.remove("types") {
            let current = o.get("type").and_then(Value::as_str).map(str::to_string);
            if let Some(name) = types.iter().find(|t| t.get("id").and_then(Value::as_str) == current.as_deref()).and_then(|t| t.get("name").cloned()) {
                o.insert("type".into(), name);
            }
            o.insert("types".into(), types.iter().filter_map(|t| t.get("name").cloned()).collect());
        }
        if let Some(Value::Array(slots)) = o.get_mut("slots") {
            slots.retain(|s| s.get("shown").and_then(Value::as_bool) != Some(false));
            for s in slots.iter_mut() {
                if let Some(m) = s.as_object_mut() {
                    m.retain(|k, v| {
                        let empty = v.is_null() || v.as_array().is_some_and(Vec::is_empty);
                        !empty && matches!(k.as_str(), "slot" | "itemId" | "itemName" | "parent" | "ignored" | "options" | "worn")
                    });
                }
            }
        }
    }
    v
}

/// A gem write returns every group; the changed one is enough. `Some(0)` means the newest group.
fn lean_skills(v: Value, index: Option<i64>) -> Value {
    let Some(index) = index else { return v };
    let groups = v.get("socketGroups").and_then(Value::as_array).cloned().unwrap_or_default();
    let i = if index == 0 { groups.len() as i64 } else { index };
    json!({
        "mainSocketGroup": v.get("mainSocketGroup").cloned().unwrap_or(Value::Null),
        "groupCount": groups.len(),
        "groupIndex": i,
        "group": groups.get((i - 1).max(0) as usize).cloned().unwrap_or(Value::Null),
    })
}

fn budget(state: &Value) -> Value {
    let pick = |k: &str| state.get(k).cloned().unwrap_or(Value::Null);
    json!({
        "characterLevel": pick("characterLevel"),
        "passivePointsSpent": pick("passivePointsSpent"),
        "pointsAvailableMin": pick("pointsAvailableMin"),
        "pointsAvailableMax": pick("pointsAvailableMax"),
        "ascendancyPointsUsed": pick("ascendancyPointsUsed"),
        "ascendancyPointsAvailable": pick("ascendancyPointsAvailable"),
    })
}

fn weapon_set_arg(args: &JsonObject) -> Result<Option<i64>, ToolError> {
    let ws = match args.get("weapon_set") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                i
            } else if let Some(f) = n.as_f64().filter(|f| f.is_finite() && f.fract() == 0.0) {
                f as i64
            } else {
                return Err(ToolError::Invalid("weapon_set must be 0 (main tree), 1, 2, or 3".into()));
            }
        }
        Some(Value::String(s)) => s
            .trim()
            .parse::<i64>()
            .map_err(|_| ToolError::Invalid("weapon_set must be 0 (main tree), 1, 2, or 3".into()))?,
        Some(_) => return Err(ToolError::Invalid("weapon_set must be 0 (main tree), 1, 2, or 3".into())),
    };
    if !(0..=3).contains(&ws) {
        return Err(ToolError::Invalid("weapon_set must be 0 (main tree), 1, 2, or 3".into()));
    }
    Ok(Some(ws))
}

/// PoB lets a tree spend more points than the level has; a tool call must not, so `cost` is checked before allocating.
fn refuse_over_budget(ctx: &ToolContext, cost: &Value) -> Result<(), ToolError> {
    if let Some(why) = cost.get("blocked").and_then(Value::as_str) {
        return Err(ToolError::Failed(format!("Not allocated: {why}.")));
    }
    let n = |v: &Value, k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0);
    let (main, asc, ws) = (n(cost, "main"), n(cost, "ascendancy"), n(cost, "weaponSet"));
    let ws_mode = n(cost, "weaponSetMode");
    let promote_delta = cost.get("promoteDelta").and_then(Value::as_i64);
    if main == 0 && asc == 0 && ws == 0 && promote_delta.unwrap_or(0) <= 0 {
        return Ok(());
    }
    let tree = ctx.call("get_tree_state", Value::Null)?;
    // Live characters hold one point more than PoB's quest data allows, as sanity_check also accepts.
    let limit = n(&tree, "pointsAvailableMax") + 1;
    let spent = n(&tree, "passivePointsSpent");
    if ws > 0 && ws_mode > 0 {
        let (ws1, ws2, ws3) = (
            n(&tree, "weaponSet1PointsUsed"),
            n(&tree, "weaponSet2PointsUsed"),
            n(&tree, "weaponSet3PointsUsed"),
        );
        let ws_cur = match ws_mode {
            1 => ws1,
            2 => ws2,
            3 => ws3,
            _ => 0,
        };
        let ws_max = n(&tree, "weaponSetPointsAvailablePerSet");
        if ws_cur + ws > ws_max {
            return Err(ToolError::Failed(format!(
                "Not allocated: weapon set {ws_mode} needs {ws} more points, and {ws_cur} of {ws_max} are already used."
            )));
        }
        // A passive point buys a node in every weapon set, so only the largest set grows passivePointsSpent.
        let old_max = ws1.max(ws2).max(ws3);
        let new_max = match ws_mode {
            1 => (ws1 + ws).max(ws2).max(ws3),
            2 => ws1.max(ws2 + ws).max(ws3),
            3 => ws1.max(ws2).max(ws3 + ws),
            _ => old_max,
        };
        let extra = new_max - old_max;
        if extra > 0 && spent + extra > limit {
            return Err(ToolError::Failed(format!(
                "Not allocated: this raises passivePointsSpent by {extra}, the tree already spends {spent}, and a level {} character has at most {limit}. Free {} first (tree_suggest lists the weakest allocated nodes, dealloc_node removes one), or call set_level if the build is planned for a higher level.",
                n(&tree, "characterLevel"),
                spent + extra - limit
            )));
        }
    }
    if let Some(delta) = promote_delta {
        if delta > 0 && spent + delta > limit {
            return Err(ToolError::Failed(format!(
                "Not allocated: promoting weapon set passives into the main tree raises passivePointsSpent by {delta}, the tree already spends {spent}, and a level {} character has at most {limit}. Free {} first (tree_suggest lists the weakest allocated nodes, dealloc_node removes one), or call set_level if the build is planned for a higher level.",
                n(&tree, "characterLevel"),
                spent + delta - limit
            )));
        }
    } else if main > 0 && spent + main > limit {
        return Err(ToolError::Failed(format!(
            "Not allocated: this needs {main} passive points, the tree already spends {spent}, and a level {} character has at most {limit}. Free {} first (tree_suggest lists the weakest allocated nodes, dealloc_node removes one), or call set_level if the build is planned for a higher level.",
            n(&tree, "characterLevel"),
            spent + main - limit
        )));
    }
    let (asc_used, asc_limit) = (n(&tree, "ascendancyPointsUsed"), n(&tree, "ascendancyPointsAvailable"));
    if asc > 0 && asc_limit > 0 && asc_used + asc > asc_limit {
        return Err(ToolError::Failed(format!(
            "Not allocated: this needs {asc} ascendancy points, {asc_used} of {asc_limit} are already used. Deallocate an ascendancy node first."
        )));
    }
    Ok(())
}

fn ensure_allowed(ctx: &ToolContext, path: &str) -> Result<(), ToolError> {
    let (builds_root, planner_root) = {
        use tauri::Manager;
        let s = ctx.app.state::<crate::AppState>();
        (s.builds_dir(), crate::planner_dir(&s, None))
    };
    crate::ensure_build_file_allowed(&builds_root, &planner_root, Path::new(path))
        .or_else(|_| crate::local_folders::is_allowed_build_file(&ctx.app, Path::new(path)))
        .map_err(ToolError::Failed)
}

/// The bridge's parameters for a comparison source; none of them when `source` is left out.
fn compare_source(ctx: &ToolContext, args: &JsonObject) -> Result<Value, ToolError> {
    let source = arg_str(args, "source").unwrap_or_default();
    let src = source.trim();
    if src.is_empty() {
        return Ok(json!({}));
    }
    if src.starts_with('<') {
        return Ok(json!({ "xml": src, "label": "Pasted build" }));
    }
    let path = Path::new(src);
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    if ext == "build" {
        return Err(ToolError::Failed("A GGG planner file cannot be compared directly. Open it, save it, then compare the saved build.".into()));
    }
    if ext == "xml" {
        ensure_allowed(ctx, src)?;
        let xml = crate::read_text_lossy(src).map_err(ToolError::Failed)?;
        return Ok(json!({ "xml": xml, "label": path.file_stem().map(|s| s.to_string_lossy()).unwrap_or_default() }));
    }
    Ok(json!({ "code": src, "label": arg_str(args, "site").unwrap_or_else(|| "Pasted build".into()) }))
}

/// Runs one tool. Returns the result and whether the build changed.
pub(crate) fn run_tool(ctx: &ToolContext, name: &str, args: &JsonObject) -> Result<(Value, bool), ToolError> {
    // Snapshot the headline before a write so the result can carry the change.
    let before = if is_read_only(name) { None } else { Some(ctx.snapshot()) };
    let stats = |v: Value| Ok((ctx.with_stats(v, before.as_ref()), true));
    let read = |v: Value| Ok((v, false));
    let open = |method: &str, params: Value| ctx.call("open_for_tool", json!({ "method": method, "params": params }));
    // The bridge's skill set methods return all of get_skills for the Skills tab.
    let skill_sets = |method: &str, params: Value| -> Result<Value, ToolError> {
        ctx.call(method, params)?;
        ctx.call("list_skill_sets", Value::Null)
    };
    let tree_summary = |state: Value| -> Value {
        let points = ctx
            .call("get_build", Value::Null)
            .ok()
            .and_then(|b| b.get("points").cloned())
            .unwrap_or(Value::Null);
        json!({
            "allocatedNodeCount": state.get("allocatedNodeCount").cloned().unwrap_or(Value::Null),
            "pointsUsed": state.get("pointsUsed").cloned().unwrap_or(Value::Null),
            "points": points,
            "budget": budget(&state),
        })
    };
    match name {
        // Build
        "load_build" => {
            let source = req_str(args, "source")?;
            let name = arg_str(args, "name");
            let src = source.trim();
            let lower = src.to_ascii_lowercase();
            let is_path = (lower.ends_with(".xml") || lower.ends_with(".build")) && Path::new(src).is_file();
            let info = if let Some(planner) = args.get("maxroll") {
                if ctx.game() == Game::Poe1 {
                    return Err(ToolError::Failed("That Maxroll planner is a PoE2 build. Switch the app to PoE2 to open it.".into()));
                }
                let mut params = planner.clone();
                if let Some(name) = name {
                    params["name"] = json!(name);
                }
                open("import_maxroll_planner", params)?
            } else if src.starts_with('<') {
                open("load_build_xml", json!({ "xml": src, "name": name }))?
            } else if is_path && lower.ends_with(".build") {
                if ctx.game() == Game::Poe1 {
                    return Err(ToolError::Failed("A GGG .build planner file is a PoE2 build. Open a PoE1 build as a PoB code, a link or an .xml file.".into()));
                }
                ensure_allowed(ctx, src)?;
                let json = crate::read_text_lossy(src).map_err(ToolError::Failed)?;
                open("import_game_build", json!({ "json": json, "name": name }))?
            } else if is_path {
                ensure_allowed(ctx, src)?;
                open("load_build_file", json!({ "path": src }))?
            } else {
                open("load_build_code", json!({ "code": src, "name": name }))?
            };
            if let (Some(site), Some(page)) = (arg_str(args, "site"), arg_str(args, "page")) {
                let notes = ctx.call("get_notes", Value::Null)?;
                let text = notes.get("text").and_then(Value::as_str).unwrap_or_default();
                let credited = with_credit(text, &site, &page);
                if credited != text {
                    ctx.call("set_notes", json!({ "text": credited }))?;
                }
            }
            let mut out = json!({ "loaded": true, "game": ctx.game().id(), "build": info });
            if let Some(site) = arg_str(args, "site") {
                out["site"] = json!(site);
            }
            stats(out)
        }
        "new_build" => {
            let class_arg = args.get("class").or_else(|| args.get("class_id")).cloned().unwrap_or(Value::Null);
            let asc_arg = args.get("ascendancy").or_else(|| args.get("ascend_class_id")).cloned().unwrap_or(Value::Null);
            let sec_arg = args.get("bloodline").or_else(|| args.get("secondary_ascend_class_id")).cloned().unwrap_or(Value::Null);
            stats(with_game(
                ctx,
                open(
                    "new_build",
                    json!({
                        "name": arg_str(args, "name"),
                        "class": class_arg,
                        "ascendancy": asc_arg,
                        "bloodline": sec_arg,
                        "level": arg_i64(args, "level")?,
                    }),
                )?,
            ))
        }
        "list_local_builds" => {
            let dir = {
                use tauri::Manager;
                ctx.app.state::<crate::AppState>().builds_dir()
            };
            let builds = crate::scan_builds(&dir).map_err(ToolError::Failed)?;
            read(json!({
                "directory": dir.to_string_lossy(),
                "builds": serde_json::to_value(builds).unwrap_or(Value::Null),
            }))
        }
        "compare_build" => {
            let mut params = compare_source(ctx, args)?;
            params["sections"] = Value::Array(arg_list(args, "sections"));
            for (arg, key) in [("tree", "tree"), ("item_set", "itemSet"), ("skill_set", "skillSet"), ("main_group", "mainGroup")] {
                if let Some(n) = arg_i64(args, arg)? {
                    params[key] = json!(n);
                }
            }
            read(ctx.call("compare_report", params)?)
        }
        "save_build" => {
            let root = {
                use tauri::Manager;
                ctx.app.state::<crate::AppState>().builds_dir()
            };
            let params = match arg_str(args, "path") {
                Some(p) => {
                    crate::ensure_build_target_in_builds(&root, Path::new(p.trim())).map_err(ToolError::Failed)?;
                    json!({ "path": p.trim() })
                }
                None => {
                    let info = ctx.call("get_build", Value::Null)?;
                    if let Some(fp) = info.get("filePath").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                        crate::ensure_build_target_in_builds(&root, Path::new(fp)).map_err(ToolError::Failed)?;
                    }
                    Value::Null
                }
            };
            Ok((ctx.call("save_build_file", params)?, true))
        }
        "export_build" => {
            let format = arg_str(args, "format").unwrap_or_else(|| "code".into());
            match format.as_str() {
                "code" => read(ctx.call("save_build_code", Value::Null)?),
                "xml" => read(ctx.call("save_build_xml", Value::Null)?),
                _ => Err(ToolError::Invalid("format must be \"code\" or \"xml\"".into())),
            }
        }
        "sync_character" => {
            let tree = arg_bool(args, "tree").unwrap_or(true);
            let gear = arg_bool(args, "gear").unwrap_or(true);
            let info = ctx.call(
                "import_character_into",
                json!({
                    "data": req_str(args, "data")?,
                    "tree": tree,
                    "gear": gear,
                    "deleteJewels": true,
                    "deleteEquipment": true,
                    "deleteSkills": true,
                    "ignoreWeaponSwap": false,
                }),
            )?;
            stats(json!({ "updated": true, "character": arg_str(args, "character"), "build": info }))
        }
        "get_calcs" => read(ctx.call(
            "calc_report",
            json!({
                "section": arg_str(args, "section"),
                "row": arg_str(args, "row"),
                "actor": if arg_bool(args, "minion") == Some(true) { "minion" } else { "player" },
            }),
        )?),
        // Character
        "get_character" => {
            let mut info = ctx.call("get_build", Value::Null)?;
            // PoB's points.max is the level-100 total; the level's own budget replaces it.
            if let Some(points) = info.get_mut("points").and_then(Value::as_object_mut) {
                points.remove("max");
            }
            info["budget"] = budget(&ctx.call("get_tree_state", Value::Null)?);
            read(with_game(ctx, info))
        }
        "set_level" => {
            let mut info = match (arg_i64(args, "level")?, arg_bool(args, "auto")) {
                (Some(_), Some(true)) => return Err(ToolError::Invalid("pass level or auto: true, not both".into())),
                (Some(level), _) => ctx.call("set_level", json!({ "level": level }))?,
                (None, Some(auto)) => ctx.call("set_level_auto", json!({ "auto": auto }))?,
                (None, None) => return Err(ToolError::Invalid("level or auto is required".into())),
            };
            let level = info.get("level").and_then(Value::as_i64).unwrap_or(1);
            info["limits"] = ctx.call("stage_limits", json!({ "level": level }))?;
            let summary = ctx.call("build_summary", Value::Null)?;
            let need = summary.pointer("/requirements/level").cloned().unwrap_or(Value::Null);
            if need.get("met").and_then(Value::as_bool) == Some(false) {
                info["overLevel"] = need;
            }
            if let Some(items) = summary
                .pointer("/requirements/overLevel")
                .and_then(Value::as_array)
                .filter(|items| !items.is_empty())
            {
                info["overLevelItems"] = Value::Array(items.clone());
            }
            stats(info)
        }
        "list_classes" => read(ctx.call("list_classes", Value::Null)?),
        "select_class" => {
            let class_id = arg_i64(args, "class_id")?;
            let ascend = arg_i64(args, "ascend_class_id")?;
            let bloodline = arg_i64(args, "secondary_ascend_class_id")?;
            if class_id.is_none() && ascend.is_none() && bloodline.is_none() {
                return Err(ToolError::Invalid("class_id, ascend_class_id or secondary_ascend_class_id is required".into()));
            }
            let mut params = json!({ "classId": class_id, "ascendClassId": ascend, "strict": true, "resetTree": arg_bool(args, "reset_tree"), "connectPath": arg_bool(args, "connect_path") });
            if let Some(id) = bloodline {
                params["secondaryAscendClassId"] = json!(id);
            }
            stats(ctx.call("select_class", params)?)
        }
        // Stats
        "get_stats" => {
            let fields = arg_list(args, "fields");
            let params = if fields.is_empty() { Value::Null } else { json!({ "fields": fields }) };
            read(ctx.call("get_stats", params)?)
        }
        "list_stat_keys" => read(ctx.call("list_stat_keys", Value::Null)?),
        "get_sidebar" => {
            let raw = ctx.call("get_sidebar", Value::Null)?;
            let rows: Vec<Value> = raw
                .get("rows")
                .and_then(Value::as_array)
                .map(|rows| {
                    rows.iter()
                        .filter_map(|r| {
                            let lhs = r.get("lhs").and_then(Value::as_str).map(strip_escapes);
                            let rhs = r.get("rhs").and_then(Value::as_str).map(strip_escapes);
                            match (lhs, rhs) {
                                (Some(l), Some(r)) if !l.trim().is_empty() => Some(json!({ "label": l.trim(), "value": r.trim() })),
                                (Some(l), None) if !l.trim().is_empty() => Some(json!({ "label": l.trim() })),
                                _ => None,
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            let warnings: Vec<String> = raw
                .get("warnings")
                .and_then(Value::as_array)
                .map(|w| w.iter().filter_map(Value::as_str).map(strip_escapes).collect())
                .unwrap_or_default();
            read(json!({ "rows": rows, "warnings": warnings, "notCounted": raw.get("notCounted").cloned().unwrap_or(Value::Null) }))
        }
        "sanity_check" => read(ctx.call("sanity_check", Value::Null)?),
        "build_summary" => read(with_game(ctx, ctx.call("build_summary", json!({ "identity": true }))?)),
        "library" => {
            let topic = arg_str(args, "topic").filter(|t| !t.trim().is_empty());
            match topic {
                None => read(json!({
                    "topics": crate::library::topics(ctx.game()).iter().map(|t| json!({ "topic": t.slug, "covers": t.covers })).collect::<Vec<_>>()
                })),
                Some(raw) => {
                    let (slug_part, section_part) = match raw.split_once('#') {
                        Some((a, b)) if !b.trim().is_empty() => (a.trim(), Some(b.trim())),
                        _ => (raw.trim(), None),
                    };
                    match crate::library::find(ctx.game(), slug_part) {
                        Some(found) => {
                            let full = crate::library::text(ctx.game(), found);
                            match section_part {
                                None => read(json!({ "topic": found.slug, "text": full })),
                                Some(sec) => match crate::library::extract_section(&full, sec) {
                                    Ok((heading, body)) => read(json!({ "topic": found.slug, "section": heading, "text": body })),
                                    Err(headings) => Err(ToolError::Invalid(format!(
                                        "no section matching {sec:?} in {}; sections: {}",
                                        found.slug,
                                        headings.join(", ")
                                    ))),
                                },
                            }
                        }
                        None => Err(ToolError::Invalid(format!("no library topic matches {raw:?}; topics: {}", crate::library::index(ctx.game())))),
                    }
                }
            }
        }
        "corpus_meta" => read(
            crate::corpus_meta::query(
                ctx.game(),
                arg_str(args, "skill").as_deref(),
                arg_str(args, "ascendancy").as_deref(),
                arg_str(args, "unique").as_deref(),
                arg_str(args, "league_type").as_deref(),
            )
            .map_err(ToolError::Invalid)?,
        ),
        "list_local_files" => read(
            crate::local_folders::list_files(
                &ctx.app,
                arg_str(args, "path").as_deref(),
                arg_str(args, "query").as_deref(),
                arg_i64(args, "limit")?.unwrap_or(50).clamp(1, 200) as usize,
            )
            .map_err(ToolError::Invalid)?,
        ),
        "read_local_file" => read(
            crate::local_folders::read_file(
                &ctx.app,
                &req_str(args, "path")?,
                arg_i64(args, "offset")?.unwrap_or(1).max(1) as usize,
                arg_i64(args, "limit")?.unwrap_or(100).clamp(1, 200) as usize,
                arg_str(args, "find").as_deref(),
            )
            .map_err(ToolError::Invalid)?,
        ),
        "checkpoint" => read(ctx.call("checkpoint", json!({ "label": arg_str(args, "label") }))?),
        "rollback" => stats(ctx.call("rollback", json!({ "label": arg_str(args, "label") }))?),
        // Tree
        "get_tree_state" => read(lean_tree(ctx.call("get_tree_state", Value::Null)?)),
        "search_tree" => {
            let ascendancy = match (arg_str(args, "ascendancy_name"), arg_bool(args, "main_tree_only")) {
                (Some(a), _) if !a.trim().is_empty() => json!(a),
                (_, Some(true)) => json!(false),
                _ => Value::Null,
            };
            read(ctx.call(
                "search_tree",
                json!({
                    "query": arg_str(args, "query"),
                    "type": arg_str(args, "node_type"),
                    "ascendancyName": ascendancy,
                    "limit": arg_i64(args, "limit")?.unwrap_or(200),
                }),
            )?)
        }
        "tree_suggest" => {
            let stat = arg_str(args, "stat").filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "CombinedDPS".into());
            let limit = arg_i64(args, "limit")?.unwrap_or(15).clamp(1, 60) as usize;
            let max_points = arg_i64(args, "max_points")?.unwrap_or(8).max(1) as f64;
            let node_type = arg_str(args, "node_type").filter(|s| !s.trim().is_empty());
            let mut known: Vec<String> = ctx.call("power_stats", Value::Null)?["stats"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s["stat"].as_str().map(str::to_string))
                .collect();
            if !known.iter().any(|s| s == "Identity") {
                known.push("Identity".into());
            }
            if !known.contains(&stat) {
                return Err(ToolError::Invalid(format!("{stat} is not a stat the scan can score. Use one of: {}", known.join(", "))));
            }
            // allocated nodes are at distance 0, so a depth limit keeps every one of them
            let scored = pob_engine::pool::power_scan_with_fallback(
                &ctx.engine(), &ctx.pool(), Some(&stat), Some(max_points), &|_, _| {}, &|_| {},
            ).map_err(|e| ToolError::Failed(clean_error(&e.to_string())))?;
            let report = scored.get("report").and_then(Value::as_array).cloned().unwrap_or_default();
            let f = |r: &Value, k: &str| r.get(k).and_then(Value::as_f64).unwrap_or(0.0);
            let keep_type = |r: &Value| node_type.as_deref().is_none_or(|t| r.get("type").and_then(Value::as_str) == Some(t));
            let ident = |r: &Value| {
                json!({
                    "id": r.get("id").cloned().unwrap_or(Value::Null),
                    "name": r.get("name").cloned().unwrap_or(Value::Null),
                    "type": r.get("type").cloned().unwrap_or(Value::Null),
                })
            };
            let mut add: Vec<&Value> = report
                .iter()
                .filter(|r| r.get("allocated") != Some(&Value::Bool(true)) && f(r, "pathPower") > 0.0 && f(r, "pathDist") <= max_points && keep_type(r))
                .collect();
            add.sort_by(|a, b| f(b, "pathPower").partial_cmp(&f(a, "pathPower")).unwrap_or(std::cmp::Ordering::Equal));
            let mut weakest: Vec<&Value> = report
                .iter()
                .filter(|r| r.get("allocated") == Some(&Value::Bool(true)) && keep_type(r))
                .collect();
            // PoB scores an allocated node as (stat without it - stat now), so the
            // least negative number is the node the build would miss least.
            weakest.sort_by(|a, b| f(b, "power").partial_cmp(&f(a, "power")).unwrap_or(std::cmp::Ordering::Equal));
            let mut best_rows: Vec<Value> = Vec::new();
            let mut via_weapon_set: Vec<Value> = Vec::new();
            for r in &add {
                if best_rows.len() >= limit {
                    break;
                }
                let mut v = ident(r);
                v["gainIfAllocated"] = json!(f(r, "power"));
                v["gainPerPointOnPath"] = json!(f(r, "pathPower"));
                v["pointsToReach"] = r.get("pathDist").cloned().unwrap_or(Value::Null);
                if r.get("type").and_then(Value::as_str) == Some("Keystone") {
                    if let Some(stats) = r.get("stats").filter(|s| s.is_array()) {
                        v["stats"] = stats.clone();
                    } else if let Some(id) = r.get("id").and_then(Value::as_i64) {
                        if let Ok(info) = ctx.call("node_info", json!({ "id": id })) {
                            if let Some(stats) = info.get("stats") {
                                v["stats"] = stats.clone();
                            }
                        }
                    }
                    v["warning"] = json!("Keystone — check downsides and build interactions before allocating");
                }
                // PoB's pathDist leaves out weapon set passives a main tree allocation would move.
                let path = r.get("id").and_then(Value::as_i64).and_then(|id| ctx.call("node_path", json!({ "id": id })).ok());
                let moved = path.as_ref().and_then(|p| p["weaponSetPassivesMoved"].as_i64()).unwrap_or(0);
                if moved > 0 {
                    v["pointsToReach"] = path.map(|p| p["cost"].clone()).unwrap_or(Value::Null);
                    v["weaponSetPassivesMoved"] = json!(moved);
                    if via_weapon_set.len() < 5 {
                        via_weapon_set.push(v);
                    }
                    continue;
                }
                best_rows.push(v);
            }
            let weak_rows: Vec<Value> = weakest
                .iter()
                .take(limit)
                .map(|r| {
                    let mut v = ident(r);
                    v["lossIfRemoved"] = json!(-f(r, "power"));
                    v["dependentNodes"] = r.get("pathDist").cloned().unwrap_or(Value::Null);
                    v
                })
                .collect();
            read(json!({
                "stat": scored.get("stat").cloned().unwrap_or(json!(stat)),
                "label": scored.get("label").cloned().unwrap_or(Value::Null),
                "bestToAdd": best_rows,
                "throughWeaponSetPassives": via_weapon_set,
                "weakestAllocated": weak_rows,
                "scanned": report.len(),
                "ms": scored.get("ms").cloned().unwrap_or(Value::Null),
            }))
        }
        "list_power_stats" => {
            let mut out = ctx.call("power_stats", Value::Null)?;
            if let Some(arr) = out.get_mut("stats").and_then(Value::as_array_mut) {
                arr.push(json!({ "stat": "Identity", "label": "Identity (Offence + Defence)" }));
            }
            read(out)
        }
        "node_info" => read(ctx.call("node_info", json!({ "id": req_i64(args, "node_id")? }))?),
        "node_path_cost" => {
            let mut params = json!({ "id": req_i64(args, "node_id")? });
            if let Some(ws) = weapon_set_arg(args)? {
                params["weaponSet"] = json!(ws);
            }
            read(ctx.call("node_path", params)?)
        }
        "path_plan" => read(ctx.call(
            "path_plan",
            json!({
                "id": req_i64(args, "node_id")?,
                "objective": arg_str(args, "objective"),
                "max_extra": arg_i64(args, "max_extra")?,
            }),
        )?),
        "alloc_path" => {
            let ids = arg_list(args, "node_ids");
            if ids.is_empty() {
                return Err(ToolError::Invalid("node_ids must be a non-empty array of node ids".into()));
            }
            let mut cost_params = json!({ "ids": ids });
            let mut params = json!({ "ids": ids });
            if let Some(ws) = weapon_set_arg(args)? {
                cost_params["weaponSet"] = json!(ws);
                params["weaponSet"] = json!(ws);
            }
            refuse_over_budget(ctx, &ctx.call("alloc_cost", cost_params)?)?;
            stats(tree_summary(ctx.call("alloc_trace", params)?))
        }
        "set_attribute_choice" => stats(tree_summary(ctx.call(
            "set_attribute_choice",
            json!({
                "attribute": req_i64(args, "attribute")?,
                "apply_to_allocated": arg_bool(args, "apply_to_allocated"),
            }),
        )?)),
        "alloc_node" => {
            let mut params = json!({ "id": req_i64(args, "node_id")? });
            let mut cost_params = json!({ "id": params["id"] });
            if let Some(ws) = weapon_set_arg(args)? {
                params["weaponSet"] = json!(ws);
                cost_params["weaponSet"] = json!(ws);
            }
            if let Some(effect) = arg_i64(args, "effect")? {
                params["effect"] = json!(effect);
            }
            if arg_bool(args, "promote") == Some(true) {
                params["promote"] = json!(true);
                cost_params["promote"] = json!(true);
            }
            if let Some(option) = args.get("option").filter(|v| v.is_string() || v.is_number()) {
                params["option"] = option.clone();
            }
            params["requireOption"] = json!(true);
            refuse_over_budget(ctx, &ctx.call("alloc_cost", cost_params)?)?;
            stats(tree_summary(ctx.call("alloc_node", params)?))
        }
        "dealloc_node" => {
            let id = req_i64(args, "node_id")?;
            if ctx.call("node_path", json!({ "id": id }))?.get("allocated").and_then(Value::as_bool) == Some(false) {
                return Err(ToolError::Failed(format!("Node {id} is not allocated, so nothing was removed.")));
            }
            stats(tree_summary(ctx.call("dealloc_node", json!({ "id": id }))?))
        }
        "tree_undo" => {
            let state = ctx.call("tree_undo", Value::Null)?;
            stats(tree_summary(state))
        }
        "export_tree_url" => read(ctx.call("export_tree_url", Value::Null)?),
        "import_tree_url" => {
            let state = ctx.call("import_tree_url", json!({ "url": req_str(args, "url")? }))?;
            stats(tree_summary(state))
        }
        // Specs
        "list_specs" => read(ctx.call("list_specs", Value::Null)?),
        "select_spec" => stats(ctx.call("select_spec", json!({ "index": req_i64(args, "index")? }))?),
        "create_spec" => stats(ctx.call("create_spec", json!({ "title": arg_str(args, "title") }))?),
        "copy_spec" => stats(ctx.call("copy_spec", json!({ "index": arg_i64(args, "index")?, "title": arg_str(args, "title") }))?),
        "rename_spec" => Ok((
            ctx.call("rename_spec", json!({ "index": req_i64(args, "index")?, "title": req_str(args, "title")? }))?,
            true,
        )),
        "delete_spec" => stats(ctx.call("delete_spec", json!({ "index": req_i64(args, "index")? }))?),
        // Items
        "get_items" => {
            if let Some(slot) = arg_str(args, "slot").filter(|s| !s.trim().is_empty()) {
                return read(ctx.call("item_detail", json!({ "slot": slot }))?);
            }
            let mut v = ctx.call("list_slots", Value::Null)?;
            if let Some(slots) = v.get_mut("slots").and_then(Value::as_array_mut) {
                slots.retain(|s| s.get("shown") != Some(&Value::Bool(false)) && s.get("inactive") != Some(&Value::Bool(true)));
            }
            let runes = lean_body_runes(ctx.call("body_runes", Value::Null)?, None);
            if runes["slots"].as_array().is_some_and(|s| !s.is_empty()) {
                v["tattooedRunes"] = runes["slots"].clone();
            }
            read(v)
        }
        "get_tattooed_runes" => read(lean_body_runes(ctx.call("body_runes", Value::Null)?, arg_str(args, "slot").as_deref())),
        "set_tattooed_rune" => stats(lean_body_runes(
            ctx.call("set_body_rune", json!({ "slot": req_str(args, "slot")?, "name": req_str(args, "rune")? }))?,
            None,
        )),

        "preview_item" => {
            let variants: Vec<Value> = arg_list(args, "variants").into_iter().filter(|v| v.as_str().is_some() || v.is_number()).collect();
            read(ctx.call(
                "preview_item",
                json!({ "text": arg_str(args, "item_text"), "name": arg_str(args, "name"), "variants": variants, "slot": arg_str(args, "slot") }),
            )?)
        }
        "list_items" => {
            let mut v = ctx.call("get_items", Value::Null)?;
            if arg_bool(args, "raw") != Some(true) {
                if let Some(items) = v.get_mut("items").and_then(Value::as_array_mut) {
                    for item in items.iter_mut().filter_map(Value::as_object_mut) {
                        item.remove("raw");
                        item.remove("variantNames");
                    }
                }
            }
            read(v)
        }
        "get_copied_items" => read(crate::copied_items::tool_output()),
        "equip_item_raw" => stats(lean_slots(ctx.call(
            "equip_item_raw",
            json!({ "text": req_str(args, "item_text")?, "slot": arg_str(args, "slot"), "strict": true }),
        )?)),
        "equip_item" => stats(lean_slots(ctx.call(
            "equip_item",
            json!({ "itemId": req_i64(args, "item_id")?, "slot": req_str(args, "slot")?, "strict": true }),
        )?)),
        "unequip_item" => stats(lean_slots(ctx.call("unequip_item", json!({ "slot": req_str(args, "slot")? }))?)),
        "set_flask_active" => {
            let active = arg_bool(args, "active").ok_or_else(|| ToolError::Invalid("active must be true or false".into()))?;
            stats(lean_slots(ctx.call("set_slot_active", json!({ "slot": req_str(args, "slot")?, "active": active }))?))
        }
        "delete_item" => {
            let id = req_i64(args, "item_id")?;
            let items = ctx.call("delete_item", json!({ "itemId": id }))?;
            let left = items.get("items").and_then(Value::as_array).map_or(0, Vec::len);
            stats(json!({ "deleted": id, "itemsLeft": left }))
        }
        "search_item_db" => read(ctx.call(
            "item_db_list",
            json!({
                "query": arg_str(args, "query"),
                "type": arg_str(args, "item_type"),
                "db": arg_str(args, "db"),
                "maxLevel": arg_i64(args, "max_level")?.or_else(|| ctx.character_level()),
                "limit": arg_i64(args, "limit")?.unwrap_or(50).max(1),
                "offset": arg_i64(args, "offset")?.unwrap_or(0).max(0),
            }),
        )?),
        "equip_from_item_db" => {
            let variants: Vec<Value> = arg_list(args, "variants").into_iter().filter(|v| v.as_str().is_some() || v.is_number()).collect();
            stats(ctx.call(
                "item_db_equip",
                json!({ "name": req_str(args, "name")?, "db": arg_str(args, "db"), "slotName": arg_str(args, "slot"), "variants": variants, "strict": true }),
            )?)
        }
        "set_item_variant" => {
            let picks: Vec<Value> = arg_list(args, "variants").into_iter().filter(|v| v.as_str().is_some() || v.is_number()).collect();
            stats(ctx.call("set_item_variant", json!({ "itemId": req_i64(args, "item_id")?, "picks": picks }))?)
        }
        "suggest_unique_jewels" => {
            let sockets: Vec<Value> = arg_list(args, "sockets").into_iter().filter(|v| v.as_str().is_some() || v.is_number()).collect();
            let names: Vec<Value> = arg_list(args, "names").into_iter().filter(|v| v.as_str().is_some()).collect();
            let params = json!({
                "preset": arg_str(args, "aim"),
                "sockets": sockets,
                "names": names,
                "range": args.get("range").and_then(Value::as_f64),
                "limit": arg_i64(args, "limit")?,
            });
            let result = match pob_engine::pool::jewel_scan(&ctx.engine(), &ctx.pool(), params.clone()) {
                Ok(v) => v,
                Err(e) => {
                    log::warn!("parallel jewel scan failed ({e}); scoring on the main engine");
                    ctx.call("suggest_unique_jewels", params)?
                }
            };
            read(result)
        }
        "suggest_cluster_jewels" => read(ctx.call("suggest_cluster_jewels", json!({ "preset": arg_str(args, "aim"), "limit": arg_i64(args, "limit")? }))?),
        "list_timeless_options" => {
            let jewel = arg_str(args, "jewel");
            let socket = arg_i64(args, "socket")?;
            let mut v = ctx.call("timeless_info", json!({ "jewel": jewel, "socket": socket }))?;
            if let Some(m) = v.as_object_mut() {
                m.remove("devotion");
                m.remove("available");
                if jewel.is_none() {
                    m.remove("nodes");
                    m.remove("jewelType");
                }
                if socket.is_none() {
                    m.remove("radius");
                } else if let Some(Value::Array(radius)) = m.get_mut("radius") {
                    radius.retain(|n| n.get("notable") == Some(&Value::Bool(true)) || n.get("keystone") == Some(&Value::Bool(true)));
                }
            }
            read(v)
        }
        "search_timeless_seeds" => {
            let wanted = arg_list(args, "wanted");
            if wanted.is_empty() {
                return Err(ToolError::Invalid("wanted needs at least one entry".into()));
            }
            let keep: Vec<Value> = arg_list(args, "keep").into_iter().filter(|v| v.as_str().is_some()).collect();
            let mut v = ctx.call(
                "timeless_find",
                json!({
                    "jewel": req_str(args, "jewel")?,
                    "socket": req_i64(args, "socket")?,
                    "wanted": wanted,
                    "conqueror": arg_str(args, "conqueror"),
                    "keep": keep,
                    "takenOnly": arg_bool(args, "taken_only"),
                    "reach": arg_i64(args, "reach")?,
                    "limit": arg_i64(args, "limit")?,
                    "league": arg_str(args, "league"),
                }),
            )?;
            for r in v.get_mut("results").and_then(Value::as_array_mut).into_iter().flatten() {
                if let Some(changes) = r.get_mut("changes") {
                    *changes = Value::Array(changes.as_array().into_iter().flatten().map(timeless_change_line).collect());
                }
            }
            read(v)
        }
        "apply_cluster_jewel" => {
            let notables: Vec<Value> = arg_list(args, "notables").into_iter().filter(|v| v.as_str().is_some()).collect();
            stats(ctx.call("apply_cluster_jewel", json!({ "socket": req_i64(args, "socket")?, "raw": req_str(args, "item_text")?, "notables": notables }))?)
        }
        "weighted_trade_link" => read(ctx.call("weighted_trade_link", weighted_trade_params(args)?)?),
        "get_trade_results" => read(ctx.call(
            "trade_results_stored",
            json!({ "slot": arg_str(args, "slot"), "sort": arg_str(args, "sort"), "limit": arg_i64(args, "limit")? }),
        )?),
        "optimise_gear" => {
            let slots: Vec<Value> = arg_list(args, "slots").into_iter().filter(|v| v.as_str().is_some()).collect();
            let mut result = ctx.call(
                "optimise_gear",
                json!({
                    "preset": arg_str(args, "aim"),
                    "slots": slots,
                    "itemLevel": arg_i64(args, "item_level")?,
                    "range": args.get("range").and_then(Value::as_f64),
                }),
            )?;
            // The raw text is what equips a proposal; the model does not need
            // the modId bookkeeping on top of the mod lines.
            if let Some(list) = result.get_mut("proposals").and_then(Value::as_array_mut) {
                for p in list.iter_mut() {
                    if let Some(m) = p.as_object_mut() {
                        m.remove("affixes");
                        m.remove("output");
                        m.remove("evaluations");
                    }
                }
            }
            if arg_bool(args, "apply") == Some(true) {
                let proposals: Vec<(String, String)> = result
                    .get("proposals")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|p| Some((p.get("slot")?.as_str()?.to_string(), p.get("raw")?.as_str()?.to_string())))
                            .collect()
                    })
                    .unwrap_or_default();
                for (slot, raw) in proposals {
                    ctx.call("equip_item_raw", json!({ "text": raw, "slot": slot }))?;
                }
                result["applied"] = json!(true);
                if let Some(summary) = result.get("summary").and_then(Value::as_str).map(|s| s.replace("proposed, not equipped yet", "proposed and equipped")) {
                    result["summary"] = json!(summary);
                }
                stats(result)
            } else {
                read(result)
            }
        }
        "set_gem_levels" => stats(ctx.call("set_gem_levels", json!({ "level": arg_i64(args, "level")?, "raise": arg_bool(args, "raise") }))?),
        "list_bases" => read(ctx.call(
            "list_bases",
            json!({
                "type": arg_str(args, "type"),
                "query": arg_str(args, "query"),
                "maxLevel": arg_i64(args, "max_level")?.or_else(|| ctx.character_level()),
                "limit": arg_i64(args, "limit")?.unwrap_or(60),
            }),
        )?),
        "list_affixes" => read(ctx.call(
            "list_affixes",
            json!({
                "type": req_str(args, "type")?,
                "baseName": req_str(args, "base_name")?,
                "itemLevel": arg_i64(args, "item_level")?.unwrap_or_else(|| ctx.default_item_level()),
                "query": arg_str(args, "query"),
                "clusterSkill": arg_str(args, "cluster_skill"),
            }),
        )?),
        "craft_rare" => {
            let list = |key: &str| -> Vec<Value> { arg_list(args, key).into_iter().filter(|v| v.as_str().is_some_and(|s| !s.trim().is_empty())).collect() };
            stats(ctx.call(
                "craft_rare",
                json!({
                    "type": req_str(args, "type")?,
                    "baseName": req_str(args, "base_name")?,
                    "title": arg_str(args, "title"),
                    "itemLevel": arg_i64(args, "item_level")?.unwrap_or_else(|| ctx.default_item_level()),
                    "prefixes": list("prefixes"),
                    "suffixes": list("suffixes"),
                    "range": args.get("range").and_then(Value::as_f64),
                    "runes": list("runes"),
                    "slot": arg_str(args, "slot"),
                    "equip": arg_bool(args, "equip"),
                    "strict": true,
                    "clusterSkill": arg_str(args, "cluster_skill"),
                    "clusterPassives": arg_i64(args, "cluster_passives")?,
                }),
            )?)
        }
        // Item sets
        "list_item_sets" => read(ctx.call("list_item_sets", Value::Null)?),
        "select_item_set" => stats(ctx.call("select_item_set", json!({ "id": req_i64(args, "id")? }))?),
        "create_item_set" => stats(ctx.call("create_item_set", json!({ "title": arg_str(args, "title") }))?),
        "copy_item_set" => stats(ctx.call("copy_item_set", json!({ "id": arg_i64(args, "id")?, "title": arg_str(args, "title") }))?),
        "rename_item_set" => Ok((
            ctx.call("rename_item_set", json!({ "id": req_i64(args, "id")?, "title": req_str(args, "title")? }))?,
            true,
        )),
        "delete_item_set" => stats(ctx.call("delete_item_set", json!({ "id": req_i64(args, "id")? }))?),
        // Skill sets
        "list_skill_sets" => read(ctx.call("list_skill_sets", Value::Null)?),
        "select_skill_set" => stats(skill_sets("select_skill_set", json!({ "id": req_i64(args, "id")? }))?),
        "create_skill_set" => stats(skill_sets("create_skill_set", json!({ "title": arg_str(args, "title") }))?),
        "copy_skill_set" => stats(skill_sets("copy_skill_set", json!({ "id": arg_i64(args, "id")?, "title": arg_str(args, "title") }))?),
        "rename_skill_set" => Ok((skill_sets("rename_skill_set", json!({ "id": req_i64(args, "id")?, "title": req_str(args, "title")? }))?, true)),
        "delete_skill_set" => stats(skill_sets("delete_skill_set", json!({ "id": req_i64(args, "id")? }))?),
        // Skills
        "get_skills" => read(ctx.call("get_skills", Value::Null)?),
        "skill_info" => {
            let gem_id = arg_str(args, "gem_id").filter(|s| !s.trim().is_empty());
            let group = arg_i64(args, "group_index")?;
            let skill = arg_str(args, "skill").filter(|s| !s.trim().is_empty());
            if gem_id.is_none() && group.is_none() && skill.is_none() {
                return Err(ToolError::Invalid("skill, group_index or gem_id is required".into()));
            }
            read(ctx.call("skill_info", json!({ "gemId": gem_id, "groupIndex": group, "skill": skill, "gemIndex": arg_i64(args, "gem_index")? }))?)
        }
        "add_socket_group" => {
            let created = ctx.call("add_socket_group", json!({
                "label": arg_str(args, "label"),
                "slot": arg_str(args, "slot"),
            }))?;
            let index = created["groupIndex"].as_i64();
            stats(lean_skills(created, index))
        }
        "remove_socket_group" => {
            let index = arg_i64(args, "index")?;
            let skill = arg_str(args, "skill").filter(|s| !s.trim().is_empty());
            if index.is_none() && skill.is_none() {
                return Err(ToolError::Invalid("skill or index is required".into()));
            }
            ctx.call("remove_socket_group", json!({ "index": index, "skill": skill }))?;
            let summary = ctx.call("build_summary", Value::Null)?;
            stats(json!({
                "removed": index.map(Value::from).unwrap_or_else(|| json!(skill)),
                "mainSkillGroup": summary.get("mainSkillGroup").cloned().unwrap_or(Value::Null),
                "mainSkill": summary.get("mainSkill").cloned().unwrap_or(Value::Null),
                "activeSkills": summary.get("activeSkills").cloned().unwrap_or(Value::Null),
                "skills": summary.get("skills").cloned().unwrap_or(Value::Null),
            }))
        }
        "set_socket_group" => {
            let index = arg_i64(args, "index")?;
            stats(lean_skills(
                ctx.call(
                    "set_socket_group",
                    json!({
                        "index": index,
                        "skill": arg_str(args, "skill"),
                        "enabled": arg_bool(args, "enabled"),
                        "label": arg_str(args, "label"),
                        "slot": arg_str(args, "slot"),
                        "includeInFullDPS": arg_bool(args, "include_in_full_dps"),
                        "weaponSets": args.get("weapon_sets"),
                        "attackForm": arg_str(args, "attack_form"),
                        "mainActiveSkill": arg_i64(args, "main_active_skill")?,
                    }),
                )?,
                index,
            ))
        }
        "set_main_skill" => {
            let v = ctx.call("set_main_skill", json!({ "index": arg_i64(args, "group_index")?, "skill": arg_str(args, "skill") }))?;
            let main = v.get("mainSocketGroup").and_then(Value::as_i64);
            stats(lean_skills(v, main))
        }
        "set_skill_options" => {
            let (part, stat_set, stage_count) = (arg_i64(args, "part")?, arg_i64(args, "stat_set")?, arg_i64(args, "stage_count")?);
            if part.is_none() && stat_set.is_none() && stage_count.is_none() {
                return Err(ToolError::Invalid("part, stat_set or stage_count is required".into()));
            }
            let group = arg_i64(args, "group_index")?;
            let v = ctx.call(
                "set_main_skill_options",
                json!({ "groupIndex": group, "part": part, "statSet": stat_set, "stageCount": stage_count }),
            )?;
            let group = group.or_else(|| v.get("mainSocketGroup").and_then(Value::as_i64));
            stats(lean_skills(v, group))
        }
        "add_gem" => {
            let gem_id = arg_str(args, "gem_id");
            let skill_id = arg_str(args, "skill_id");
            let name_spec = arg_str(args, "name_spec");
            if gem_id.is_none() && skill_id.is_none() && name_spec.is_none() {
                return Err(ToolError::Invalid("gem_id, skill_id, or name_spec is required".into()));
            }
            let group = req_i64(args, "group_index")?;
            stats(lean_skills(
                ctx.call(
                    "add_gem",
                    json!({
                        "groupIndex": group,
                        "gemId": gem_id,
                        "skillId": skill_id,
                        "nameSpec": name_spec,
                        "level": arg_i64(args, "level")?,
                        "quality": arg_i64(args, "quality")?,
                        "strict": true,
                    }),
                )?,
                Some(group),
            ))
        }
        "set_gem" => {
            let group = req_i64(args, "group_index")?;
            stats(lean_skills(
                ctx.call(
                    "set_gem",
                    json!({
                        "groupIndex": group,
                        "gemIndex": req_i64(args, "gem_index")?,
                        "level": arg_i64(args, "level")?,
                        "quality": arg_i64(args, "quality")?,
                        "enabled": arg_bool(args, "enabled"),
                        "gemId": arg_str(args, "gem_id"),
                        "corrupted": arg_bool(args, "corrupted"),
                        "corruptLevel": arg_i64(args, "corrupt_level")?,
                        "strict": true,
                    }),
                )?,
                Some(group),
            ))
        }
        "remove_gem" => {
            let group = req_i64(args, "group_index")?;
            stats(lean_skills(
                ctx.call("remove_gem", json!({ "groupIndex": group, "gemIndex": req_i64(args, "gem_index")? }))?,
                Some(group),
            ))
        }
        "list_gems" => read(ctx.call(
            "list_gems",
            json!({
                "query": arg_str(args, "query"),
                "onlySupports": arg_bool(args, "only_supports"),
                "maxLevel": arg_i64(args, "max_level")?,
                "limit": arg_i64(args, "limit")?.unwrap_or(50),
            }),
        )?),
        "list_valid_supports" => read(ctx.call(
            "list_valid_supports",
            json!({
                "groupIndex": arg_i64(args, "group_index")?,
                "skill": arg_str(args, "skill"),
                "sortByDps": arg_bool(args, "sort_by_dps"),
                "limit": arg_i64(args, "limit")?,
                "imbued": arg_bool(args, "imbued"),
            }),
        )?),
        "optimise_skills" => {
            let groups = arg_i64(args, "group_index")?.map(|g| json!([g]));
            let mut result = ctx.call(
                "optimise_skills",
                json!({
                    "groups": groups,
                    "metric": arg_str(args, "metric"),
                    "supportTypes": arg_str(args, "support_types"),
                    "preserveUtility": arg_bool(args, "preserve_utility").unwrap_or(true),
                    "keepSustainable": arg_bool(args, "keep_sustainable").unwrap_or(true),
                    "respectAttributes": arg_bool(args, "respect_attributes").unwrap_or(true),
                    "topK": 4,
                }),
            )?;
            if arg_bool(args, "apply") == Some(true) {
                let swaps: Vec<Value> = result
                    .get("swaps")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|s| {
                                let to = s.get("to")?;
                                Some(json!({
                                    "groupIndex": s.get("groupIndex")?,
                                    "gemIndex": s.get("gemIndex")?,
                                    "gemId": to.get("gemId")?,
                                    "level": to.get("level"),
                                    "quality": to.get("quality"),
                                }))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if !swaps.is_empty() {
                    ctx.call("apply_skill_swaps", json!({ "swaps": swaps }))?;
                }
                result["applied"] = json!(true);
                stats(result)
            } else {
                read(result)
            }
        }
        "set_imbued_support" => stats(ctx.call(
            "set_imbued_support",
            json!({ "index": arg_i64(args, "index")?, "skill": arg_str(args, "skill"), "gemId": arg_str(args, "gem_id") }),
        )?),
        "optimise_sockets" => stats(ctx.call("optimise_sockets", json!({ "index": arg_i64(args, "index")?, "skill": arg_str(args, "skill") }))?),
        "get_mercenary" => read(lean_mercenary(ctx.call("get_mercenary", Value::Null)?)),
        "set_mercenary" => {
            let hire = arg_bool(args, "hire") == Some(true);
            let level = arg_i64(args, "level")?;
            let mut params = Map::new();
            if let Some(t) = arg_str(args, "type") {
                params.insert("type".into(), json!(t));
            }
            if let Some(l) = level {
                params.insert("level".into(), if l == 0 { Value::Null } else { json!(l) });
            }
            if let Some(id) = arg_i64(args, "item_set_id")? {
                params.insert("itemSetId".into(), json!(id));
            }
            if let Some(title) = arg_str(args, "new_item_set").filter(|s| !s.trim().is_empty()) {
                params.insert("newItemSet".into(), json!(title));
            }
            if !hire && params.is_empty() {
                return Err(ToolError::Invalid("pass hire, type, level, item_set_id or new_item_set".into()));
            }
            let mut merc = ctx.call("get_mercenary", Value::Null)?;
            if hire && merc.get("available").and_then(Value::as_bool) != Some(true) {
                merc = ctx.call("add_mercenary", Value::Null)?;
            }
            if !params.is_empty() {
                merc = ctx.call("set_mercenary", Value::Object(params))?;
            }
            stats(lean_mercenary(merc))
        }
        "equip_mercenary_item" => {
            let text = arg_str(args, "item_text").filter(|s| !s.trim().is_empty());
            let item_id = arg_i64(args, "item_id")?;
            if text.is_none() && item_id.is_none() {
                return Err(ToolError::Invalid("item_id or item_text is required".into()));
            }
            stats(lean_mercenary(ctx.call(
                "set_mercenary_item",
                json!({ "slot": req_str(args, "slot")?, "itemId": item_id.unwrap_or(0), "text": text }),
            )?))
        }
        "add_mercenary_gem" => {
            let gem = req_str(args, "gem")?;
            let merc = match arg_i64(args, "group_index")? {
                Some(group) => ctx.call("add_mercenary_support", json!({ "group": group, "gemId": gem }))?,
                None => ctx.call("add_mercenary_skill", json!({ "gemId": gem }))?,
            };
            stats(lean_mercenary(merc))
        }
        // Config
        "list_config_options" => read(ctx.call("list_config_options", Value::Null)?),
        "get_config" => read(ctx.call("get_config", Value::Null)?),
        "set_config" => stats(ctx.call(
            "set_config",
            json!({ "var": req_str(args, "var")?, "value": args.get("value").cloned().unwrap_or(Value::Null), "strict": true }),
        )?),
        "copy_config" => stats(ctx.call("copy_config", compare_source(ctx, args)?)?),
        // Notes and loadouts
        "get_notes" => read(ctx.call("get_notes", Value::Null)?),
        "set_notes" => Ok((ctx.call("set_notes", json!({ "text": arg_str(args, "text").unwrap_or_default() }))?, true)),
        "get_loadouts" => read(ctx.call("get_loadouts", Value::Null)?),
        "select_loadout" => stats(ctx.call("select_loadout", json!({ "name": req_str(args, "name")? }))?),
        "new_loadout" => stats(ctx.call("new_loadout", json!({ "name": req_str(args, "name")? }))?),
        "copy_loadout" => stats(ctx.call("copy_loadout", json!({ "source": req_str(args, "source")?, "name": req_str(args, "name")? }))?),
        "rename_loadout" => Ok((ctx.call("rename_loadout", json!({ "name": req_str(args, "name")?, "newName": req_str(args, "new_name")? }))?, true)),
        "delete_loadout" => stats(ctx.call("delete_loadout", json!({ "name": req_str(args, "name")? }))?),
        other => Err(ToolError::Invalid(format!("unknown tool {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::{defs, instructions, weapon_set_arg, weighted_trade_params, with_credit, POE1_TEXT};
    use crate::game::Game;
    use serde_json::json;

    #[test]
    fn weapon_set_schema_and_validation_match_game() {
        for name in ["alloc_node", "alloc_path", "node_path_cost"] {
            let poe2 = defs(Game::Poe2).into_iter().find(|t| t.name == name).unwrap();
            assert!(poe2.schema["properties"]["weapon_set"].is_object(), "PoE2 {name} missing weapon_set");
            let poe1 = defs(Game::Poe1).into_iter().find(|t| t.name == name).unwrap();
            assert!(poe1.schema["properties"].get("weapon_set").is_none(), "PoE1 {name} should not expose weapon_set");
        }
        assert_eq!(weapon_set_arg(json!({}).as_object().unwrap()).ok().expect("missing weapon_set"), None);
        for ws in 0..=3 {
            assert_eq!(weapon_set_arg(json!({ "weapon_set": ws }).as_object().unwrap()).ok().expect("valid weapon_set"), Some(ws));
        }
        for bad in [json!(-1), json!(4), json!(1.5)] {
            assert!(weapon_set_arg(json!({ "weapon_set": bad }).as_object().unwrap()).is_err(), "{bad}");
        }
    }

    #[test]
    fn trade_params_accept_numeric_strings_and_whole_numbers() {
        let mut input = json!({
            "item_text": "Test item", "slot": "Boots", "league": "Standard",
            "currency": "divine", "max_price": "2.5", "sockets": "2", "max_level": 80.0,
            "stat_weights": [{ "stat": "Life", "weightMult": "0.5" }]
        });
        let params = weighted_trade_params(input.as_object().unwrap()).ok().expect("valid trade inputs");
        assert_eq!(params["max_price"], json!(2.5));
        assert_eq!(params["max_level"], json!(80));
        assert_eq!(params["sockets"], json!(2));
        assert_eq!(params["stat_weights"][0]["weightMult"], json!(0.5));
        input["max_level"] = json!(80.5);
        assert!(weighted_trade_params(input.as_object().unwrap()).is_err());
    }

    #[test]
    fn load_build_credits_a_link_once() {
        let fresh = "== Based on ==\nSite: pobb.in\nPage: https://pobb.in/x\nBuild: https://pobb.in/x";
        assert_eq!(with_credit("", "pobb.in", "https://pobb.in/x"), fresh);
        assert_eq!(with_credit("Level with Fireball.\n\n", "pobb.in", "https://pobb.in/x"), format!("Level with Fireball.\n\n{fresh}"));
        let original = "Mine\n\n== Based on ==\nTitle: Lightning Arrow Deadeye\nSite: Maxroll\nPage: https://maxroll.gg/poe2/build-guides/la\nBuild: https://pobb.in/x";
        assert_eq!(with_credit(original, "pobb.in", "https://pobb.in/y"), original);
        assert_eq!(with_credit("== Based on ==\nAuthor: Someone", "pobb.in", "https://pobb.in/x"), format!("== Based on ==\nAuthor: Someone\n\n{fresh}"));
    }

    #[test]
    fn poe1_registry_speaks_poe1() {
        let d = defs(Game::Poe1);
        assert_eq!(d.len(), 113, "PoE1 tool count changed");
        for (name, _) in POE1_TEXT {
            assert!(d.iter().any(|t| t.name == *name), "POE1_TEXT names {name}, which is not a tool");
        }
        let poe2_only = ["spirit", "charm", "rune", "jeweller", "weapon set", "poe2db", ".build", "tier ladder", "attribute node"];
        let mut found = Vec::new();
        for (name, text) in d.iter().map(|t| (t.name, format!("{} {}", t.description, t.schema))).chain([("instructions", instructions(Game::Poe1).to_string())]) {
            let text = text.to_lowercase();
            found.extend(poe2_only.iter().filter(|w| text.contains(*w)).map(|w| format!("{name}: {w}")));
        }
        assert!(found.is_empty(), "PoE2 terms in PoE1 text: {found:?}");
    }

    /// The chat panel sends a curated subset of these on every turn and the user
    /// pays for the tokens, so the serialized size is a number worth watching.
    #[test]
    fn registry_is_stable_and_measured() {
        let d = defs(Game::Poe2);
        assert_eq!(d.len(), 106, "tool count changed");

        let mut names: Vec<&str> = d.iter().map(|t| t.name).collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(names.len(), before, "duplicate tool name");

        for t in &d {
            assert!(!t.description.is_empty(), "{} has no description", t.name);
            assert_eq!(t.schema["type"], "object", "{} schema is not an object", t.name);
            if t.destructive {
                assert!(!t.read_only, "{} is both read_only and destructive", t.name);
            }
        }

        // What an MCP client pays for `tools/list`. The chat panel no longer
        // pays it: since progressive disclosure it sends the core set and loads
        // the rest through find_tools, so `bun run check:tools` is what watches
        // the prompt. This is a tripwire for runaway growth, not a budget.
        let bytes = serde_json::to_string(&d).unwrap().len();
        println!("tool registry: {} tools, {} bytes serialized (~{} tokens)", d.len(), bytes, bytes / 4);
        assert!(bytes < 76_000, "registry grew to {bytes} bytes; check what was added");
    }

    #[test]
    fn source_inspection_uses_the_existing_lookup_approval_gate() {
        for game in [Game::Poe1, Game::Poe2] {
            let defs = defs(game);
            let source = defs.iter().find(|tool| tool.name == "read_build_source").unwrap();
            assert!(source.read_only && source.open_world && source.idempotent);
            assert!(!source.destructive);
            for key in ["source", "variant", "offset", "find"] {
                assert!(source.schema["properties"][key]["description"].is_string(), "{key}");
            }
        }
    }

    #[test]
    fn every_schema_has_object_properties() {
        for game in [Game::Poe2, Game::Poe1] {
            for t in defs(game) {
                assert!(t.schema["properties"].is_object(), "{game:?} {}: properties is {}", t.name, t.schema["properties"]);
            }
        }
    }
}
