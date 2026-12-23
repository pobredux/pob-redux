# Building from scratch

A step-by-step workflow for helping a user design a new Path of Exile 2 build from an empty character or rough idea. Written against PoE 2 1.0 (Conquerors of Wraeclast).

Do not jump straight to equipping random uniques or allocating raw DPS nodes. A coherent build starts from one clear scaling loop and one matched defensive shell.

## Step 1: Pin stage, league mode, and playstyle

Ask or confirm three constraints upfront (if the user did not state them, pick sensible defaults and state them in one line):

1. **Target stage and level:** Campaign levelling (specify Act / level, e.g., Level 25 Act 2-3 or Level 50 Act 4-5) or Endgame (typically Level 80-90, ~103-113 passive points including 24 campaign quest points). Call `set_level` immediately so every tool filters to legal gems and bases.
2. **League mode:** Softcore, Hardcore, or SSF. Hardcore builds prioritize weakest max hit, capped resistances, and ES/CI or layered armour/block over maximum DPS; SSF and campaign builds never depend on rare uniques.
3. **Playstyle and button budget:** Active 1-2 button mapper, combo/warcry setup, totem/minion/companion build, or boss killer. Most PoE 2 builds settle at **4-5 active keypresses** plus persistent Spirit buffs/triggers.

## Step 2: Choose one main skill and scaling axis

A build is **one main damage skill** amplified by everything else, plus supporting utility (movement, curse/mark, exposure/armour break, persistent Spirit buffs).

1. Call `corpus_meta` with the requested `skill` or `ascendancy` (or no args for league baselines) to see what real 1.0 builds actually pair with it: ascendancies, main-link supports, companion buffs/curses, uniques, keystones, notables, and SC vs HC stat targets. Treat thin samples (`n < 5`) as hints rather than rules.
2. Call `list_gems` filtered to the build's level to verify real 1.0 gems, tags, weapon requirements, and gem tiers.
3. Pick **one primary scaling axis** (for example: Physical/Elemental Attack Crit, Elemental Spell + Infusions, Chaos DoT, Poison via `Plaguefinger`, Minions/Companions, Totems, or Mana/Life/Attribute stacking).
4. Remember PoE 2 1.0 changes:
   - The passive tree has very little generic increased Critical Hit Chance, Bleed, Poison, or Impale chance. Plan for crit chance on the **weapon and gloves** (or Blood Mage `Sunder the Flesh` / Amazon `Critical Strike`), and ailment chance from the **skill, supports, or ascendancy**.
   - **Damage conversion does not double-scale.** If the main skill converts Physical to Lightning, invest in Lightning/Elemental/Attack/Area scaling, not generic Physical damage.
5. For campaign builds, pick a strong **levelling skill** that works at tier 1-5 and name the level when the build swaps to the endgame skill.

## Step 3: Pick class and ascendancy

Match the class and ascendancy to both the scaling axis and the tree start region (moving across the whole tree wastes travel points):

- **Strength (Warrior):** Armour + Life/Block/Warcries/Slams/Totems (`Titan`, `Warbringer`, `Smith of Kitava`).
- **Strength / Dexterity (Duelist / Mercenary):** Armour/Evasion, Melee/Parry/Companions (`Master at Arms`, `Knight`), Crossbows/Grenades/Banners (`Gemling Legionnaire`, `Tactician`, `Witchhunter`).
- **Dexterity (Ranger / Huntress):** Evasion + Deflection, Bows/Spears/Projectiles/Companions/Flasks (`Deadeye`, `Pathfinder`, `Amazon`, `Ritualist`, `Spirit Walker`).
- **Dexterity / Intelligence (Monk / Shadow):** Evasion + Energy Shield, Quarterstaves/Unarmed/Daggers/Traps/Runic Ward (`Invoker`, `Acolyte of Chayula`, `Martial Artist`, `Assassin`, `Infiltrator`).
- **Intelligence (Witch / Sorceress):** Energy Shield / CI / Minions / Curses / Spells (`Infernalist`, `Blood Mage`, `Lich`, `Abyssal Lich`, `Stormweaver`, `Chronomancer`, `Disciple of Varashta`).
- **Strength / Intelligence (Druid):** Armour/ES, Shapeshifting, Plant/Storm Spells, Mana/Totem scaling (`Shaman`, `Oracle`).

Call `list_classes` to verify valid 1.0 classes and ascendancies. Call `new_build` with `name`, `class`, `ascendancy`, and `level` directly, also when another build is open: the app asks about unsaved changes itself, and Undo restores the old build. Allocate only the ascendancy points obtainable at the target level (2 at ~22, 4 at ~38-45, 6 at ~60, 8 in endgame).

## Step 4: Choose the defensive shell and target keystones

Pick the defensive shell **before** pathing the tree or picking gear. Read [18-archetypes.md](18-archetypes.md) and [14-keystones.md](14-keystones.md) for exact rules and downsides:

1. **Main pool:** Life, ES-main, Chaos Inoculation (endgame only, once ES gear exists), or Mind Over Matter (+ Eldritch Battery).
2. **Mitigation & avoidance:** Armour + Block/Guard, Evasion + Deflection, or pure ES + Stun/Ailment threshold from ES (or Mana via `Indomitable Will`).
3. **Recovery:** Match recovery to the pool without conflicts (ES recharge / Convalescence / `Shavronne's Satchel` / `Essentia Sanguis` for CI; Mana regen / remnants for MoM; Life leech / regen / flasks for Life).
4. **Target keystones:** Name every keystone's downside upfront and verify no anti-synergy with the ascendancy or gear plan.

## Step 5: Assemble the skill and support core

1. Socket the main skill first and fill it to the stage-appropriate support count (2 supports in Act 1-2, 3 in late campaign, 4-5 in endgame). Use `list_valid_supports` — never guess support names.
2. Balance **coverage/uptime supports** (Area, Duration, Speed, Chain/Fork/Pierce, Efficiency) alongside **more-damage** supports.
3. Spend available **Spirit** (30 after Act 1, 60 after Act 3, 100 after Act 5, plus gear/Body Armour for Invoker) on persistent buffs, heralds, or meta triggers rather than adding more manual attack buttons. Skip Spirit if using `Embrace the Night`.
4. Add 1 Curse or Mark (limit is 1 unless `Whispers of Doom` or `Incessant Cacophony`), 1 movement/utility setup, and any combo enabler the main skill relies on.

## Step 6: Plan gear (campaign rares vs. endgame uniques)

1. **Campaign / league-start (Levels 1-65):** Plan **zero mandatory uniques**. Use level-appropriate rare bases matching the defensive shell (`optimise_gear` or `list_bases` + `craft_rare`).
2. **Endgame (Level 65+):** First equip any **build-enabling unique** via `search_item_db` + `equip_from_item_db`, respecting slot constraints (`Smith's Masterwork` keeps Body Armour Normal; `Hollow Palm` keeps both hands empty). Fill remaining slots with rares by slot job:
   - Weapon / Focus / Quiver: primary damage base + skill levels + crit/attack speed.
   - Body Armour: largest defence base (or Spirit/Life source for Invoker / Blood Mage).
   - Boots: Movement Speed first, then main pool + resistances.
   - Amulet: Spirit (unless Invoker / Embrace the Night), skill levels, anoint.
   - Rings & Belt: fill resistances to 75% cap across all slots, then main pool, flat attack damage, or stacked attribute.
   - Charms: fill every available charm slot to answer Freeze, Bleed (unless CI), Stun, or Shock (skip if using `Oasis`).

## Step 7: Build the passive tree skeleton and verify

1. Plan within `pointsAvailableMin..pointsAvailableMax` (remember roughly one third of a real PoE 2 tree goes to "+5 to any Attribute" travel nodes that satisfy gear and gem requirements).
2. Path to core keystones and high-value notables first using `corpus_meta` priors plus `search_tree`, `node_info`, `path_plan`, and `set_attribute_choice` on travel nodes. Once the skill, weapon, and defensive shell are equipped, run `tree_suggest` with `stat: "Identity"` to score nearby additions and trim weak points. Reserve Weapon Set points for endgame dual-setup optimization.
3. Run `build_summary` and `sanity_check` and confirm:
   - `identity.constraints.antiSynergies` is empty.
   - `requirements.*.met` is true for Str, Dex, Int, and character level.
   - Elemental resistances reach 75% (at the stage's resistance penalty) and Chaos Resistance is 0%+ (unless CI).
   - Weakest `MaximumHitTaken` across all five damage types is safe for the stage, and Spirit/Mana costs are sustainable.
   - Set Config honestly (campaign act penalty/enemy for campaign stages; boss/endgame settings for endgame).

## Choosing a class

Use this when the user names a skill, a unique or an idea and leaves the class open.

1. **Shortlist from evidence.** Call `corpus_meta` with the `unique` or `skill`. Its `ascendancies` list shows what real builds pick. Popularity is a starting point: a small `n`, or a unique that fits any build (`Headhunter`), says little about the class.
2. **Add the mechanical fit.** Call `list_classes`, then `search_tree` with `ascendancy_name` and a keyword from the scaling hook or the downside. Look for a node that multiplies the hook, removes the downside, or supplies a missing defence or recovery. Include one candidate the ladder does not favour if its nodes fit.
3. **Compare two or three.** For each: what the ascendancy adds, what it fails to cover, how close the class start is to the needed passives and attributes, and its ladder share with `n`.
4. **Test when it is close.** Start with `new_build`, equip the unique, add the main skill, and set the config the unique needs. Allocate each candidate's key ascendancy nodes within the same point budget and read the main skill's damage, main pool and EHP. Switch with `select_class` (`reset_tree` true). Keep the winner in the build.
5. **Say what decided it.** Give the pick, the runner-up and when the runner-up is better. Say which part PoB does not calculate (`notCounted`), since the numbers cannot rank that.

## Building around a unique

When the user asks to create or optimize a build around a specific unique item, invert the normal order and start from the unique before choosing skills, ascendancy, or passives.

1. **Inspect the unique first (bypass the level-1 filter):** Call `search_item_db` with `query` and `max_level: 0` so a fresh level 1 character does not hide the item, and call `corpus_meta` with `unique` to see which ascendancies, main skills, partner uniques, and keystones real 1.0 builds pair with it. Read its `req` (level, Str, Dex, Int), `slot`, `baseName`, `implicits`, `mods`, `variants`, and `notCounted` (lines PoB does not calculate). Call `set_level` to the target stage (at least `req.level`, usually 80-90 for endgame uniques).
2. **Decompose the unique into four parts:**
   - **Scaling hook:** What stat or mechanic multiplies its payoff (for example: `Ghostwrithe` converts max Life to ES; `Plaguefinger` makes all hit damage contribute to Poison; `Howa` / attribute items scale flat damage per attribute; `Shavronne's Satchel` applies Life Flasks to ES).
   - **Payoff condition:** What state must stay active in play (Low Life, crits, ignites, chill/freeze, charges, block, recent triggers).
   - **Downside or slot cost:** What the unique disables, bypasses, or locks (for example: `Atziri's Disdain` bypasses ES and kills a CI build without MoM/Eternal Life; `Coward's Legacy` curses the player with Vulnerability; a 2H unique weapon removes offhand Focus/Shield/Quiver).
   - **Granted skill:** If the unique grants a skill, check whether that skill is the main skill or an auxiliary trigger before adding another active attack.
3. **Equip the unique and configure PoB upfront:** Call `equip_from_item_db` (passing exact `variants` if it has them). If the unique depends on a combat state (Low Life, charges, ailments, recent trigger), turn that realistic state on via `set_config` before scoring anything — otherwise PoB scores the unique's synergies at zero. Note any `notCounted` lines plainly so you do not let sheet DPS override the unique's real mechanic.
4. **Build the synergy web outward from the unique:**
   - **Main skill:** Call `list_gems` filtered to the weapon type, damage type, or tag the unique amplifies.
   - **Class and ascendancy:** If the user named none, follow [Choosing a class](#choosing-a-class). Pick the ascendancy that either doubles down on the scaling hook or cleanly solves the downside (for example: `Lich` Eternal Life solving ES bypass; `Amazon` / `Blood Mage` solving crit chance; `Invoker` / `Ritualist` matching armour/ring scaling).
   - **Passive tree and keystones:** Call `search_tree` using keywords from the unique's mechanic (e.g., `"Poison"`, `"Energy Shield"`, `"Block"`, `"Mana"`, `"Curse"`) and check [18-archetypes.md](18-archetypes.md) and [14-keystones.md](14-keystones.md) for synergistic or conflicting keystones.
   - **Partner uniques and rare fill:** Search `search_item_db` for partner uniques that solve the anchor unique's downside or feed its condition, then run `optimise_gear` (which leaves equipped uniques untouched), `optimise_skills`, `tree_suggest` with `stat: "Identity"`, and `suggest_unique_jewels`.
5. **Verify against constraints:** Run `build_summary` and `sanity_check`. Confirm `identity.constraints.antiSynergies` is empty, resistances and attributes are met, weakest `MaximumHitTaken` is safe, and every `notCounted` line from the anchor unique is explained to the user.

## Sources

- PoB Redux corpus: `corpus/poe2/conquerors-of-wraeclast/day-3` and `corpus/poe2/forbidden-rites/2026-09-17`.
- PoE 2 1.0 tree data (`trees/poe2/1_0/tree.json`) and `crates/pob-engine/lua/bridge.lua`.
- External guides: `https://poe2db.tw/us/`, `https://maxroll.gg/poe2/getting-started/damage-scaling`, `https://maxroll.gg/poe2/getting-started/defence-guide`, `https://mobalytics.gg/poe-2/guides`.
