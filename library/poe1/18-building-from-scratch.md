# Building from scratch

A step-by-step workflow for helping a user design a new Path of Exile 1 build from an empty character or rough concept. Written against 3.30 (Covens).

Do not jump straight to high-budget uniques or a generic life/res template. Start from one scaling loop, one defensive shell, and the character's stage.

## Step 1: Pin stage, league mode, and playstyle

Confirm three constraints upfront (state sensible defaults if the user did not specify):

1. **Target stage and level:** Campaign (e.g., Act 3 Level 33, Act 5 Level 45, Act 10 Level 68) or Endgame (early maps Level 80, red maps Level 90-95, aspirational Level 100). Call `set_level` first so gem levels and base requirements match.
2. **Campaign resistance penalty:** PoB defaults to Act 10 (-60%). Set `resistancePenalty` in Config to match campaign stages so resistances are judged accurately.
3. **League mode and playstyle:** Softcore, Hardcore, or SSF; self-cast/attack, DoT, minion, totem, trap/mine, brand, trigger (CoC/CwC), or support/mercenary (`Luminary`). Hardcore and SSF plans must work on rares and accessible uniques and prioritize weakest maximum hit and ailment/bleed immunity.

## Step 2: Pick one main skill and scaling axis

1. Call `corpus_meta` with the requested `skill` or `ascendancy` (or no args for league baselines) to see what real 3.30 builds pair with it: ascendancies, 6-link supports, auras/utility skills, uniques, keystones, notables, and SC vs HC vs SSF stat targets. Treat thin samples (`n < 5`) as hints rather than rules.
2. Call `list_gems` to check current 3.30 gems (including Transfigured and Vaal variants), tags, level requirements, and weapon types. Never name gems from memory.
3. Commit to **one main damage skill** in a 4-link (campaign) or 6-link (endgame) plus utility (movement, guard skill, curse/mark, reservation auras/heralds, exposure/wither).
4. Match scaling to the skill's mechanics:
   - **Spell / Minion / DoT:** scales heavily with gem levels (+1/+2 weapons, amulet, Empower) and DoT multiplier / cast speed / minion stats.
   - **Attack:** scales primarily from weapon local DPS (flat + % phys or elemental + attack speed + crit) and accuracy (100% hit chance unless `Resolute Technique` or `Champion: Worthy Foe`).
   - **Special scaling:** Attribute stacking, Mana stacking (`Archmage` / `Hierophant`), ES stacking (`Ephemeral Edge`), or Life stacking (`Rathpith Globe` / `Righteous Fire`).

## Step 3: Choose class, ascendancy (and Bloodline)

Pick the class and ascendancy whose starting region and 8 ascendancy points directly solve either the build's main multiplier or its hardest defensive/mechanical problem:

- **Marauder:** Armour, Endurance Charges, Warcries, Fire/Max-Res (`Chieftain`, `Juggernaut`, `Berserker`).
- **Duelist:** Block, Fortification, Overleech, Bleed/Impale (`Champion`, `Gladiator`, `Slayer`).
- **Ranger:** Evasion, Projectiles, Flasks, Poison, Tinctures (`Deadeye`, `Pathfinder`, `Warden`).
- **Shadow:** Evasion/ES, Crit, Poison, Traps/Mines (`Trickster`, `Assassin`, `Saboteur`).
- **Witch:** ES/CI, Minions, Curses, Elemental Ailments (`Elementalist`, `Occultist`, `Necromancer`).
- **Templar:** Mana/Totems, Crit/Regen, Auras/Minions (`Hierophant`, `Inquisitor`, `Guardian`).
- **Scion:** Flexible tree pathing, Aura/Link supports, unique/mercenary archetypes (`Ascendant`, `Reliquarian`, `Luminary`).

Call `list_classes` to verify valid 3.30 classes, ascendancies, and bloodlines. Call `new_build` with `name`, `class`, `ascendancy`, optional `bloodline`, and `level` directly, also when another build is open: the app asks about unsaved changes itself, and Undo restores the old build. Allocate only the ascendancy points available for the target level (Normal Lab ~33, Cruel ~55, Merciless ~68, Uber ~75+).

## Step 4: Pick the defensive shell and target keystones

Read [17-archetypes.md](17-archetypes.md) and [14-keystones.md](14-keystones.md) before finalizing defences:

1. **Pool:** Life, CI + ES (switch only in endgame once ES gear is ready), Low Life, Hybrid, or Mind Over Matter.
2. **Layers:** Pair at least two real layers — for example Armour + max resistances + Endurance Charges, Evasion + 100% Spell Suppression + Ghost Dance, or CI + Armour + Block + `Aegis Aurora`.
3. **Recovery:** Match recovery to the pool (`Zealot's Oath` or `Ghost Reaver` for CI; leech/regen/life flask for Life; high mana regen for MoM) and confirm no keystone conflicts.
4. **Ailments and stuns:** Plan explicit answers for Freeze, Shock, Bleed/Corrupted Blood (even on CI in PoE 1!), and Stun via Pantheon, flasks, tree/masteries, or ascendancies.

## Step 5: Build the skill links and reservation budget

1. Put the main skill in a 6-link (Body Armour or Two-Handed Weapon, unless using `Kaom's Heart`) and call `list_valid_supports` with `sort_by_dps` to test real supports. Keep utility/clear supports (e.g., Melee Splash, GMP, Chain, Pierce, Inspiration) when gameplay needs them.
2. Plan **reservation skills** (median 4 in endgame, ~85-95% mana reserved, using `Enlighten` or reservation efficiency passives) while leaving enough `manaUnreserved` to pay for the main skill cleanly (or use `Lifetap` / `Eldritch Battery` / `Blood Magic`).
3. Add 1 movement skill, 1 guard skill (often automated via `Automation` or `Cast when Damage Taken`), 1 curse/mark, and any exposure/wither/warcry enabler. Keep manual buttons comfortable (median 6 in the corpus).

## Step 6: Plan gear, flasks, bandit, and pantheon

1. **Campaign / league-start:** Use rares only (`optimise_gear` or `craft_rare`); never assume `Mageblood`, `Headhunter`, or rare timeless jewels.
2. **Endgame:** Equip build-enabling uniques first via `search_item_db` + `equip_from_item_db`, respecting slot rules (`Escape Artist` mismatches Helmet ES and Body Evasion; `Oath of the Maji` / `Precursor's Release` keep empty sockets; `Kaom's Heart` moves the 6-link).
3. **Five flasks:** Include a Quicksilver Flask, utility flasks matching your defence/resist gaps (Granite, Jade, Quartz, Ruby/Topaz/Sapphire, Diamond/Silver), and a Life Flask with bleed immunity for non-CI non-Mageblood builds. Mention Instilling "Used when..." enchants for automation (skip empty slots only if using `The Traitor` or `Intensifying Suffusion`).
4. **Bandit and Pantheon:** Set both with `set_config` so PoB includes their bonuses.

## Step 7: Path the tree and verify

1. Stay inside `pointsAvailableMin..pointsAvailableMax` for the target level. Path to keystones, life/ES clusters, core damage clusters (using `corpus_meta` priors plus `search_tree`, `node_info`, and `path_plan`), and high-value **Masteries** (pass `effect` to `alloc_node`). Once the skill, weapon, and defensive shell are equipped, run `tree_suggest` with `stat: "Identity"` to score nearby additions and trim weak points.
2. Run `build_summary` and `sanity_check` and confirm:
   - `identity.constraints.antiSynergies` is empty.
   - `requirements.*.met` is true for Str, Dex, Int, and level.
   - Elemental resistances are 75%+ (or intentionally shifted/ignored per `keystoneRules`) and Chaos Resistance is 0%+ early / 40-75% endgame (unless CI).
   - Main skill cost fits inside unreserved mana/life/ES (`cost.main` is clear).
   - Weakest `MaximumHitTaken` across Physical, Fire, Cold, Lightning, and Chaos is solid for the target content.

## Choosing a class

Use this when the user names a skill, a unique or an idea and leaves the class open.

1. **Shortlist from evidence.** Call `corpus_meta` with the `unique` or `skill`. Its `ascendancies` list shows what real builds pick. Popularity is a starting point: a small `n`, or a unique that fits any build (`Mageblood`), says little about the class.
2. **Add the mechanical fit.** Call `list_classes`, then `search_tree` with `ascendancy_name` and a keyword from the scaling hook or the downside. Look for a node that multiplies the hook, removes the downside, or supplies a missing defence or recovery. Include one candidate the ladder does not favour if its nodes fit.
3. **Compare two or three.** For each: what the ascendancy adds, what it fails to cover, how close the class start is to the needed passives and attributes, and its ladder share with `n`. Consider the bloodline as well.
4. **Test when it is close.** Start with `new_build`, equip the unique, add the main skill, and set the config the unique needs. Allocate each candidate's key ascendancy nodes within the same point budget and read the main skill's damage, main pool and EHP. Switch with `select_class` (`reset_tree` true). Keep the winner in the build.
5. **Say what decided it.** Give the pick, the runner-up and when the runner-up is better. Say which part PoB does not calculate (`notCounted`), since the numbers cannot rank that.

## Building around a unique

When the user asks to create or optimize a build around a specific unique item, invert the normal order and start from the unique before choosing skills, ascendancy, or passives.

1. **Inspect the unique first (bypass the level-1 filter):** Call `search_item_db` with `query` and `max_level: 0` so a fresh level 1 character does not hide the item, and call `corpus_meta` with `unique` to see which ascendancies, main skills, partner uniques, and keystones real 3.30 builds pair with it. Read its `req` (level, Str, Dex, Int), `slot`, `baseName`, `implicits`, `mods`, `variants`, and `notCounted` (lines PoB does not calculate). Call `set_level` to the target stage (at least `req.level`, usually 90-95 for endgame uniques).
2. **Decompose the unique into four parts:**
   - **Scaling hook:** What stat or mechanic multiplies its payoff (for example: `Ephemeral Edge` scales flat Lightning attack damage off max ES; `Rathpith Globe` scales spell damage and crit off max Life; `Doryani's Prototype` sets nearby enemy Lightning Resistance to yours; `Whispers of Infinity` scales Chaos damage off Mana).
   - **Payoff condition:** What state must stay active in play (Low Life, charges, ailments, block, leech, recent triggers, empty sockets).
   - **Downside or slot cost:** What the unique disables, overrides, or locks (for example: `Doryani's Prototype` breaks Lightning Res scaling and requires Armour + negative Lightning Res + Lightning-taken-as-other-elements for DoTs; `Kaom's Heart` removes body-armour sockets and moves the 6-link to a 2H weapon; `Rathpith Globe` sacrifices 10% life per cast and demands strong life recovery).
   - **Granted skill:** If the unique grants a skill (such as `Death's Oath`, `Arakaali's Fang`, or `Whispering Ice`), check whether that granted skill is the main link before adding another active gem.
3. **Equip the unique and configure PoB upfront:** Call `equip_from_item_db` (passing exact `variants` if it has them). If the unique depends on a combat state (Low Life, charges, ailments, block, recent trigger), turn that realistic state on via `set_config` before scoring anything — otherwise PoB scores the unique's synergies at zero. Note any `notCounted` lines plainly so you do not let sheet DPS override the unique's real mechanic.
4. **Build the synergy web outward from the unique:**
   - **Main skill:** Call `list_gems` filtered to the weapon type, damage type, or tag the unique amplifies (check Transfigured variants too).
   - **Class, ascendancy, and bloodline:** If the user named none, follow [Choosing a class](#choosing-a-class). Pick the ascendancy that multiplies the scaling hook or cancels the downside (for example: `Trickster` for `Ephemeral Edge` ES + overleech; `Inquisitor` / `Hierophant` for mana/life/ES sustain; `Champion` / `Juggernaut` / `Chieftain` for armour/max-res mitigation).
   - **Passive tree, masteries, and keystones:** Call `search_tree` using keywords from the unique's mechanic and check [17-archetypes.md](17-archetypes.md) and [14-keystones.md](14-keystones.md) for synergistic or conflicting keystones (for example: `CI` + `Ephemeral Edge`, `Divine Flesh` / `Tempered by War` / `Mahuxotl's Machination` for resistance conversions).
   - **Partner uniques, rares, and jewels:** Search `search_item_db` for partner uniques that solve the downside or amplify the loop, then run `optimise_gear` (which leaves equipped uniques untouched), `optimise_skills`, `tree_suggest` with `stat: "Identity"`, `suggest_unique_jewels`, and `suggest_cluster_jewels`.
5. **Verify against constraints:** Run `build_summary` and `sanity_check`. Confirm `identity.constraints.antiSynergies` is empty, resistances (or intentional overrides) and attributes are met, main skill cost fits unreserved mana/life/ES, weakest `MaximumHitTaken` is safe, and every `notCounted` line from the anchor unique is explained to the user.

## Sources

- PoB Redux corpus: `corpus/poe1/covens/2026-11-25` and `corpus/poe1/allflame/2026-09-27`.
- PoB PoE 1 3.30 data (`src-tauri/resources/pob1/`) and `crates/pob-engine/lua/bridge.lua`.
- poedb: `https://poedb.tw/us/`.
