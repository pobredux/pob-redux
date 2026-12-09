# Add missing Russian translations for UI (messages/ru.json)

## Summary

This PR adds **194 missing Russian translations** to `messages/ru.json` (application UI layer).

## Context

pob-redux v0.8.20 introduced a full i18n pipeline via Paraglide JS (`messages/locale.json`, `messages/pob/locale.json`). Russian (`ru`) is already a supported locale in `project.inlang/settings.json`, but many keys were missing translations.

This translation was generated using:
- Official pob-redux Russian glossary (`messages/pob/ru.json`, 1736 terms) for terminology consistency
- Manual review of game terminology from PoEDB (poedb.tw/ru) and PoE2DB (poe2db.tw/ru)
- Placeholder preservation (`{value}`, `{level}`, `{count}`, `{skill}`, `{gem}`, `{provider}`, etc.)

## Files changed

- `messages/ru.json` — +194 keys (UI: calcs_*, chat_*, engine_*, opt_*, trader_*)

## Missing keys translated (194)

### calcs_* — Build state (базовая панель)
`calcs_avg_combined_impact`, `calcs_fuses`, `calcs_max_combined_impact`, `calcs_to`, `calcs_total_dot`

### chat_* — Chat assistant
`chat_builtin_tools`, `chat_copy_failed`, `chat_err_model`, `chat_err_refused`, `chat_err_unreachable`, `chat_tool_read`, `chat_tool_write`, `chat_use_tool`, `chat_warm_loaded`, `chat_warm_loaded_in`, `chat_warm_loading`, `chat_warm_priming`, `chat_warm_ready`

### engine_ascendancy_* — Ascendancy (Возвышение)
`engine_ascendancy_chosen`, `engine_ascendancy_over`, `engine_ascendancy_points`, `engine_ascendancy_unobtainable`

### engine_attr_* — Attributes (Атрибуты)
`engine_attr_dex`, `engine_attr_dexterity`, `engine_attr_int`, `engine_attr_intelligence`, `engine_attr_omni`, `engine_attr_omniscience`, `engine_attr_short`, `engine_attr_str`, `engine_attr_strength`

### engine_chaos_* — Chaos resistance (Сопротивление хаосу)
`engine_chaos_dot`, `engine_chaos_ele`, `engine_chaos_low`

### engine_charms_* — Charms (Обереги)
`engine_charms_empty`, `engine_charms_over`

### engine_cold/fire/lightning — Elements (Стихии)
`engine_cold`, `engine_fire`, `engine_lightning`

### engine_compare/engine_cost/engine_d_* — Build comparison & disabled skills
`engine_compare_this_build`, `engine_cost_over`, `engine_d_main_hand`, `engine_d_no_weapon`, `engine_d_off_hand`, `engine_d_phasing`, `engine_d_reserve_mana`, `engine_d_saviour`, `engine_d_shield`, `engine_d_staff`, `engine_d_tawhoa`, `engine_d_two_triggers`, `engine_d_type_disabled`, `engine_d_weapon_types`

### engine_dead_support/engine_dot_only_resist — Dead support & DoT
`engine_dead_support`, `engine_dot_only_resist`

### engine_listed_* — Trader listings
`engine_listed_any`, `engine_listed_instant`, `engine_listed_instant_person`, `engine_listed_person`

### engine_main_disabled/engine_move/engine_no_* — Main skill disable & movement
`engine_main_disabled`, `engine_move`, `engine_move_quicksilver`, `engine_no_ascendancy`, `engine_no_pantheon`

### engine_node_* — Passive tree nodes
`engine_node_keystone`, `engine_node_mastery`, `engine_node_normal`, `engine_node_notable`

### engine_opt_* — Optimization
`engine_opt_done`, `engine_opt_gear_step`, `engine_opt_group`, `engine_opt_starting`

### engine_party_* — Party
`engine_party_cluster_passive`, `engine_party_passive`

### engine_pob_pool_* — PoB resource pools
`engine_pob_pool_es`, `engine_pob_pool_es_mana`, `engine_pob_pool_life`, `engine_pob_pool_mana`, `engine_pob_pool_rage`, `engine_pob_pool_unreserved_life`, `engine_pob_pool_unreserved_mana`, `engine_pob_pool_ward`

### engine_points_* & engine_pool_* — Points & Pools
`engine_points_over`, `engine_points_unspent`, `engine_pool_ci`, `engine_pool_eb`, `engine_pool_es`, `engine_pool_life`, `engine_pool_low`, `engine_pool_mana`

### engine_reduced_attr/engine_res_* — Reduced attributes & Resistances
`engine_reduced_attr`, `engine_res_capped`, `engine_res_dot`, `engine_res_plain`

### engine_rf_ci/engine_rf_net — Righteous Fire
`engine_rf_ci`, `engine_rf_net`

### engine_skip_* — Skip reasons
`engine_skip_base_missing`, `engine_skip_group_disabled`, `engine_skip_no_active`, `engine_skip_no_affixes`, `engine_skip_no_base`, `engine_skip_no_improvement`, `engine_skip_no_shield`, `engine_skip_no_shield_need`, `engine_skip_no_slot`, `engine_skip_no_supports`, `engine_skip_no_weapon`, `engine_skip_not_gear`, `engine_skip_not_optimised`, `engine_skip_two_handed`, `engine_skip_unique`

### engine_source_* — Entry sources
`engine_source_ascendancy_node`, `engine_source_bloodline_node`, `engine_source_crafted`, `engine_source_item`, `engine_source_node`, `engine_source_veiled`

### engine_spirit_* — Spirit
`engine_spirit_free`, `engine_spirit_over`

### engine_supports_* — Supports
`engine_supports_at_level`, `engine_supports_poe1`, `engine_supports_poe2`

### engine_this_support/engine_timeless_* — This support & Timeless
`engine_this_support`, `engine_timeless_any`, `engine_timeless_devotion`, `engine_timeless_total`, `engine_timeless_total_stats`, `engine_timeless_unknown`

### engine_trade_* — Trade
`engine_trade_auth`, `engine_trade_failed_response`, `engine_trade_invalid_url`, `engine_trade_items_failed`, `engine_trade_json`, `engine_trade_leagues`, `engine_trade_no_results`, `engine_trade_not_wanted`, `engine_trade_reauth`, `engine_trade_response_code`, `engine_trade_unknown`

### engine_tree_* — Passive tree
`engine_tree_block_connected`, `engine_tree_block_remove`, `engine_tree_block_set`, `engine_tree_keystones`, `engine_tree_no_path`, `engine_tree_sockets`

### engine_w_* — Warnings
`engine_w_anoint`, `engine_w_asc`, `engine_w_asc2`, `engine_w_aspect`, `engine_w_attr_req`, `engine_w_attr_support`, `engine_w_augment_limit`, `engine_w_cost`, `engine_w_cost_pct`, `engine_w_dps_cap`, `engine_w_eternal_life`, `engine_w_gem_groups`, `engine_w_gems_group`, `engine_w_gems_slot`, `engine_w_jewel_limit`, `engine_w_life_low`, `engine_w_lineage`, `engine_w_lineage_at`, `engine_w_mana_negative`, `engine_w_minion_stat`, `engine_w_points`, `engine_w_precise`, `engine_w_spirit_negative`, `engine_w_vixen_gloves`, `engine_w_vixen_speed`, `engine_w_weapon_set_free`, `engine_w_weapon_set_over`

### opt_defence_* — Defense options
`opt_defence_armour_es`, `opt_defence_armour_evasion`, `opt_defence_evasion_es`

### trader_* — Trader
`trader_jewel_abyss`, `trader_jewel_any`, `trader_jewel_base`, `trader_jewel_radius`, `trader_mode_copy`, `trader_mode_keep`, `trader_mode_keep_presence`, `trader_mode_keep_regular`, `trader_mode_remove`, `trader_status_any`, `trader_status_available`, `trader_status_online`, `trader_status_onlineleague`, `trader_status_securable`

## Translation quality

Translations were generated using:
- Official pob-redux Russian glossary (`messages/pob/ru.json`, 1736 terms) for terminology consistency
- Manual review of game terminology from PoEDB (poedb.tw/ru) and PoE2DB (poe2db.tw/ru)
- Placeholder preservation (`{value}`, `{level}`, `{count}`, `{skill}`, `{gem}`, `{provider}`, etc.)

Key terminology used:
- Life → Здоровье, Mana → Мана, Energy Shield → Энергетический щит
- Strength → Сила, Dexterity → Ловкость, Intelligence → Интеллект
- Fire → Огонь, Cold → Холод, Lightning → Молния, Chaos → Хаос, Physical → Физический
- Resistance → Сопротивление, Fire Resistance → Сопротивление огню, etc.
- Critical Strike → Критический удар, Critical Strike Chance → Шанс критического удара
- Attack Speed → Скорость атаки, Cast Speed → Скорость колдовства, Movement Speed → Скорость перемещения
- Support Gem → Камень поддержки
- Waystone → Самоцвет
- Ascendancy → Возвышение

## Verification

- All 194 keys preserve placeholder syntax (`{value}`, `{level}`, `{count}`, etc.)
- No empty translations
- All strings are fully in Russian (no mixed language)

## Checklist

- [x] All placeholders preserved
- [x] All strings fully translated to Russian
- [x] One feature per PR (Russian UI translations)
- [ ] Review by Russian-speaking PoE player (recommended)

## Related

This translation app (separate repository) was used to generate and verify the translations: it imports `messages/pob/ru.json` as a glossary, applies term-based translation, and validates output against the source `.ts` translation files.
