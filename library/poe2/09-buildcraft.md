# Buildcraft patterns

What real Path of Exile 2 1.0 builds actually do. Measured from our 1.0
Conquerors of Wraeclast corpus (553 day-3 ladder characters across 27
ascendancies, 475 of them level 65+, plus hour-6 through day-3 time-machine
snapshots), alongside structural tree ratios from 63 earlier published guides.

Call `corpus_meta` for per-skill, per-ascendancy, and per-unique setups from
the current patch instead of guessing from memory.

## Early-league progression (1.0 Conquerors of Wraeclast)

Medians across the 1.0 ladder time machine (about 550 characters per snapshot,
balanced across SC, HC, and SSF):

| Snapshot | Level | Tree pts | Main supports | Uniques | Non-CI Life | ES | EHP | CI share |
|---|---|---|---|---|---|---|---|---|
| hour-6 | 47 | 58 | 3 | 1 | 871 | 73 | 988 | 0% |
| hour-12 | 64 | 85 | 3 | 1 | 1,291 | 127 | 2,574 | 0.2% |
| hour-18 | 72 | 95 | 3 | 1 | 1,422 | 142 | 4,024 | 0.9% |
| day-1 | 79 | 101 | 4 | 1 | 1,485 | 188 | 5,302 | 3.3% |
| day-2 | 89 | 112 | 4 | 2 | 1,634 | 219 | 8,699 | 6.7% |
| day-3 | 93 | 115 | 4 | 2 | 1,681 | 419 | 13,675 | 11.0% |

Chaos Inoculation starts at 0% on hour-6 and ramps to 11% overall by day-3 (and
32% in Hardcore at level 90–94). Early builds stay Life or Hybrid until ES gear
exists.

## Typical endgame numbers by league mode (1.0 day-3)

Medians (25th–75th percentile) for full-gear characters:

| Group | Builds | Non-CI Life | ES | CI ES | EHP | DPS | Phys Max Hit | CI share |
|---|---|---|---|---|---|---|---|---|
| SC, level 90–94 | 51 | 1,760 (1,555–2,121) | 1,412 | 5,168 | 15,807 | 58,526 | 5,540 | 9.8% |
| SC, level 95–100 | 161 | 2,011 (1,542–2,502) | 545 | 6,278 | 17,991 | 53,745 | 4,758 | 15.5% |
| HC, level 80–89 | 37 | 1,578 (1,425–2,249) | 3,610 | 6,741 | 14,989 | 24,568 | 5,657 | 16.2% |
| HC, level 90–94 | 50 | 1,888 (1,478–2,295) | 6,066 | 7,660 | 24,101 | 38,573 | 7,771 | 32.0% |
| SSF, level 90–94 | 71 | 2,049 (1,736–2,358) | 1,376 | 8,826 | 17,498 | 38,816 | 4,798 | 4.2% |

Hardcore characters lean hard into Energy Shield and CI, carry ~1.5x the EHP
and ~1.4x the Physical Max Hit of Softcore at the same level, and trade about a
third of Softcore DPS for it. Note that poe.ninja exports for PoE 2 omit
campaign quest resistance and Spirit rewards, so imported ladder characters
often appear uncapped or short on Spirit in PoB.

## Supports carry builds, not skills

Across the 374 endgame 1.0 characters with a socketed main skill:

| Supports on main skill | Characters | Share |
|---|---|---|
| **5 supports** | **226** | **60.4%** |
| **4 supports** | **95** | **25.4%** |
| 3 supports | 47 | 12.6% |
| 1–2 supports | 6 | 1.6% |

86% of endgame builds run 4 or 5 supports on their main skill. The median
endgame build runs **9 skill groups**, **26 total supports**, and only **4
active skills** that need a keypress. Adding power means deepening supports or
adding persistent Spirit buffs and triggers, never piling on extra manual
attack skills.

## Top supports, buffs, keystones, and uniques (1.0 day-3)

Among the 475 level 65+ characters (call `corpus_meta` for per-skill and
per-ascendancy breakdowns):

- **Top main-skill supports:** `Rapid Attacks II` (26.5%), `Elemental Armament
  II` (23.2%), `Heft` (13.3%), `Considered Casting` (12.6%), `Magnified Area
  II` (11.8%), `Close Combat II` (10.7%), `Ice Bite II` (9.3%), `Concentrated
  Area` (8.6%). Speed, coverage, and flat/scaling enablers sit right alongside
  pure damage multipliers.
- **Top companion skills and Spirit buffs:** `Blasphemy` (23.2%), `Freezing
  Mark` (21.1%), `Wind Dancer` (20.0%), `Elemental Weakness` (19.4%), `Herald
  of Ash` (18.5%), `Frost Bomb` (17.7%), `Ghost Dance` (17.1%), `Herald of Ice`
  (16.8%), `Infernal Cry` (16.8%), `Temporal Chains` (16.8%), `Convalescence`
  (15.6%), `War Banner` (14.5%).
- **Top keystones:** `Chaos Inoculation` (12.6%), `Whispers of Doom` (9.1%),
  `Giant's Blood` (6.9%), `Mind Over Matter` (5.7%), `Trusted Kinship` (4.4%),
  `Unwavering Stance` (4.4%), `Iron Reflexes` (4.2%), `Eldritch Battery` (3.8%).
- **Top uniques:** Unique charms carry the early endgame unique budget —
  `Beira's Anguish` (15.4%), `Nascent Hope` (11.6%), `Sanguis Heroum` (11.2%),
  `The Fall of the Axe` (10.7%), `Arakaali's Gift` (8.2%), `Rite of Passage`
  (6.5%), alongside `Headhunter` (8.2%), `Greentusk` (5.9%), `The Hammer of
  Faith` (4.8%), `Mageblood` (4.4%), and `Cadiro's Gambit` (4.2%). Median
  endgame uniques is **3** (up from 1 on hour-6 through day-1).

## How a passive tree is spent (structural guide ratios)

From 63 published endgame guides (324 stages, measured on 0.5; the structural
split holds in 1.0, while 1.0 removed almost all generic crit chance and
ailment chance from the tree and moved jewel sockets behind notables):

| Node type | Share |
|---|---|
| Small passives | 41.7% |
| **Travel / attribute nodes** | **35.3%** |
| Notables | 19.0% |
| Jewel sockets | 4.0% |

Over a third of a real tree is "+5 to any Attribute" travel nodes that satisfy
gem and gear requirements while reaching core notables. Watch the node IDs:
`intelligence19`, `dexterity19`, and `strength5` are all switchable "+5 to any
Attribute" nodes; never infer the attribute from the node ID.

Other structural patterns from the staged guides:

- **Levelling skill swaps:** 32 of 54 multi-stage guides swap their main skill
  between campaign and endgame. Give a working levelling skill and name the
  swap level instead of down-scaling an endgame-only setup.
- **Weapon-set points:** Zero across the campaign, median 48 in endgame guides
  (24 per set). Raise weapon-set optimisation for endgame builds, never for
  early campaign ones.
- **Uniques in campaign:** Median 0 in campaign guides (1 by hour-6 ladder).
  Keep campaign plans rare-based.
- **Slow mitigation:** Experienced builds invest explicitly in slow mitigation
  because slows cause deaths that sheet EHP does not show.

## Checklist: does this build look like a real one?

1. **Main skill has 4–5 supports** at endgame (86% of 1.0 builds).
2. **About 9 skill groups, of which ~4 are manual buttons.** Add power through
   supports, Spirit buffs, and triggers.
3. **Roughly a third of tree points are travel nodes**, and attribute
   requirements are met.
4. **Defensive shell matches the league mode.** HC leans heavily into ES/CI and
   higher Physical Max Hit; early builds avoid premature CI.
5. **Crit and ailment sources match 1.0.** Crit chance comes from weapons,
   gloves, skills, or ascendancies; ailment chance comes from skills, supports,
   or ascendancies.
6. **Charms filled** (unless using `Oasis`) and **weapon-set points** used at
   endgame.
7. **Slow mitigation** present somewhere.

## Sources

- PoB Redux corpus: `corpus/poe2/conquerors-of-wraeclast/` (`hour-6` through
  `day-3`, 553 day-3 ladder builds, 475 level 65+) and
  `library/poe2/corpus-meta.json`.
- Staged guide structure: 63 published guides (324 `.build` files, 0.5) plus
  the 1.0.0 patch notes (`pathofexile2.com/community/post/683`).
