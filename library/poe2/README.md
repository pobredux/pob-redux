# Library (Path of Exile 2)

Game knowledge that PoB does not carry, written down so the assistant can give
correct build advice instead of guessing. The `library` tool serves these files
when the open game is PoE2 and the files in [../poe1/](../poe1/README.md) when it
is PoE1.

PoB knows how to calculate a build. It does not know how many passive points a
level 21 character has, which skill gem drops at which level, or that 30 spirit
is not enough for two heralds. That is what these files are for.

> **Updated for 1.0** (full release, 11 December 2026) from the 1.0.0 patch notes:
> Acts 5 and 6 replace the interludes, two new classes (**Duelist** and
> **Shadow**), six new keystones, and changes to ailments, crit, charms, flasks
> and jewels.
>
> On 12 December 2026 the library was checked against maxroll's 1.0 guides
> (defence, damage scaling, spirit, weapon swap, classes, campaign rewards,
> crafting), the game's keyword text on poe2db and PoB's 1.0 data.
>
> **Still from 0.5:** gem tiers by act in file 04, and the build counts in files
> 09 to 12, which come from 0.5 builds. The Act 5 and 6 quest rewards in file 00
> have one source. Use these as rough guides for 1.0 and say so when they decide
> an answer.

## Files

| File | Covers |
|---|---|
| [00-progression-and-points.md](00-progression-and-points.md) | Levels, the passive point budget, quest rewards, spirit |
| [01-defences.md](01-defences.md) | Armour, evasion, energy shield, block, resistances, the damage calculation order |
| [02-damage.md](02-damage.md) | Damage types, conversion, crit, accuracy, penetration, skill speed |
| [03-ailments.md](03-ailments.md) | Ignite, shock, freeze, chill, bleed, poison, stun, electrocute and the rest |
| [04-skills-and-gems.md](04-skills-and-gems.md) | **Gem tier to character level**, support rules, meta gems, spirit costs |
| [05-sustain-and-utility.md](05-sustain-and-utility.md) | Leech, regeneration, recoup, flasks, charms, curses, marks |
| [06-tree-and-emotions.md](06-tree-and-emotions.md) | Passive tree structure, attribute nodes, distilled emotion anoints |
| [07-advising-builds.md](07-advising-builds.md) | How to turn the above into a build recommendation |
| [08-keywords.md](08-keywords.md) | Short definitions: blind, exposure, withered, impale, rage, pin, primed, valour, buffs, minions and the rest |
| [09-buildcraft.md](09-buildcraft.md) | **What 63 published builds actually do** — tree composition, support depth, skill swaps |
| [10-progression-curve.md](10-progression-curve.md) | Stage-by-stage targets: points, skills, supports, gear, uniques |
| [11-gear-and-charms.md](11-gear-and-charms.md) | What goes in each gear slot, and why charms carry the unique budget |
| [12-playstyle-and-buttons.md](12-playstyle-and-buttons.md) | Button count as a design goal, automation via triggers, why boots need movement speed |
| [13-game-constants.md](13-game-constants.md) | **Hard numbers from PoB's engine** — attribute bonuses, every cap, charges, thresholds |
| [14-keystones.md](14-keystones.md) | All 39 keystones with their downsides, and which ones the app's numbers leave out |
| [15-runes-and-augments.md](15-runes-and-augments.md) | Runes, soul cores, augment sockets |
| [16-evaluating-changes.md](16-evaluating-changes.md) | **Guard rails for judging a change**: requirements are a maximum, flat vs increased vs more, the sheet vs the build, dead stats, a checklist |
| [17-crafting.md](17-crafting.md) | Improving one item: currency orbs, essences, omens, desecration, routes without trading |

## Where this came from

70 Mobalytics guide pages and Maxroll's campaign reference, read and condensed
rather than copied. Each file lists its sources at the bottom. Mobalytics blocks
plain HTTP fetching, and since December 2026 a headless browser does not get
past its check either. maxroll and poe2db fetch fine (`agent-browser read <url>`
returns markdown).

Files 09 to 11 come from a different source: **63 published build guides, 324
saved stages**, in `Documents/My Games/Path of Exile 2/BuildPlanner`. Those files
were parsed and counted rather than read, so every number in them is measured.
They describe what experienced players actually ship, which is not always what
the mechanics guides imply.

One table in file 04 is not from any guide either. The **gem tier to character
level** mapping was derived by cross-referencing PoB's `Tier` field against the
`level_interval` values in those same build files. PoB carries no character level
requirement for gems, so without that table there is no way to tell whether a gem
is usable at a given level.

Files 13 to 15 come from two further sources: **poe2db** (`https://poe2db.tw/us/`,
which serves plain HTTP fine, unlike Mobalytics) and **PoB's own data tables**,
read out of the vendored engine.

## When sources disagree

They do, in several places. The rule: **PoB wins for anything the app
reports**, because the app's numbers come from PoB's calculation.

| Topic | Guides say | PoB says | Use |
|---|---|---|---|
| Accuracy per dexterity | 6 (Mobalytics, poe2db's keyword text) | **6** | 6 |
| Bleed magnitude | 15% per second (maxroll, from before 1.0) | **30% per second** (1.0 data) | 30% per second |
| Armour formula | 12 times the hit (maxroll) | **10 times the hit** | 10 |
| Exposure with no stated amount | 30% (1.0 patch notes, maxroll) | 20% in the "enemy exposed" config option | 30%; say the config option assumes 20% |
| Weapon requirement on Giant's Blood | doubled | **tripled attributes** | tripled |

[13-game-constants.md](13-game-constants.md) carries the engine values and is the
tie-breaker.

Values marked **1.0** come from the 1.0.0 patch notes, which are the game's own
numbers. If the app's numbers disagree with one of them, the app may still run
on PoB data from before 1.0: say that instead of picking one.

## Keeping it current

Add to these files as gaps show up in the assistant's answers. A wrong answer
that traces back to missing knowledge is a reason to write a new section here,
not to grow the system prompt.
