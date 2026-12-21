# Buildcraft

What the builds in our PoE 1 corpus do: their main skills, supports, keystones,
auras, uniques, defences, and headline numbers. Use it to check whether a build
looks like the ones that work, and call `corpus_meta` for per-skill,
per-ascendancy, and per-unique setups from the current patch.

Written against 3.30 (league Covens).

## What was counted

- **331 late-league ladder characters** (`covens/2026-11-25`) from poe.ninja:
  balanced per ascendancy across softcore (158), hardcore (84), and solo
  self-found (89), plus **day-1** (334) and **day-2** (331) time-machine
  snapshots.
- **138 loadouts from Covens guides** (105 endgame), loaded through the same
  PoB.

Because the ladder sample takes a balanced slice per ascendancy, it shows how
each skill and ascendancy is built rather than raw league popularity.

## League progression (Covens)

| Snapshot | Builds | Level | Tree pts | Main supports | Uniques | Non-CI Life | ES | EHP | CI share |
|---|---|---|---|---|---|---|---|---|---|
| day-1 | 334 | 93 | 116 | 4 | 3 | 4,145 | 502 | 38,723 | 3.9% |
| day-2 | 331 | 97 | 119 | 5 | 3 | 4,498 | 552 | 63,494 | 6.0% |
| 2026-11-25 | 331 | 100 | 123 | 5 | 5 | 4,624 | 861 | 111,966 | 16.0% |

Early league starters (`Static Strike`, `Earthshatter`, `Righteous Fire`,
`Poisonous Concoction of Bouncing`) stay overwhelmingly Life-based on day 1 and
run 4 supports and 3 uniques. By late league, CI quadruples to 16% (21.5% in
SC), 6-links become standard, and median EHP nearly triples.

## Typical endgame numbers by league mode (level 95–100)

Medians (25th–75th percentile) across the 322 level 95–100 ladder characters:

| League | Builds | Non-CI Life | CI ES | EHP | DPS | Phys Max Hit | Elemental capped |
|---|---|---|---|---|---|---|---|
| SC | 158 | 3,944 (2,728–5,156) | 9,330 | 83,160 | 6.03M (1.27M–30.96M) | 12,148 | 75.3% |
| HC | 80 | **5,454** (4,556–6,892) | **10,089** | **164,622** | 1.53M (0.50M–5.58M) | **22,716** | **95.0%** |
| SSF | 84 | 4,711 (3,973–5,453) | 8,014 | 99,445 | 4.80M (1.53M–9.71M) | 13,870 | 91.7% |

Hardcore characters carry ~1,500 more life, nearly double the EHP and Physical
Max Hit, and 95% elemental resistance capping at roughly a quarter of Softcore
median DPS. SSF sits between the two with 91.7% capped resistances and only 6%
CI (versus 21.5% in SC).

## Main skills and supports

In the 331 Covens ladder builds (65 main skills with 2+ builds):

- **Top main skills in the balanced sample:** `Ethereal Knives` (19, plus 7
  `of the Massacre`), `Earthshatter` (14), `Shield Charge` (11), `Dual Strike
  of Ambidexterity` (9), `Kinetic Blast` (9, plus 6 `of Clustering`),
  `Righteous Fire` (9), `Boneshatter of Complex Trauma` (8), `Doom Blast` (8),
  `Static Strike of Gathering Lightning` (8, plus 7 base `Static Strike`),
  `Animate Weapon of Ranged Arms` (7).
- **Support depth on the main link:** **238 of 331** (72%; **77%** of builds
  with a socketed main link) run **5 supports (a 6-link)**, 12 run 4, and 29
  run 3. Endgame guides also hit median 5 supports.
- **Top main-link supports:** `Increased Critical Damage` (25.7%), `Volatility`
  (16.9%), `Inspiration` (16.0%), `Greater Multistrike` (14.8%), `Elemental
  Damage with Attacks` (13.6%), `Trinity` (12.1%), `Fortify` (11.5%), `Melee
  Physical Damage` (11.5%), `Empower` (10.9%), `Invert the Rules` (10.9%),
  `Brutality` (10.6%).
- **Skill count and buttons:** Median **8 skill groups**, **6 active keypress
  skills** (7 in endgame guides), and **12 total supports**.

Call `list_valid_supports` for legal supports on a skill, and `corpus_meta` to
see what supports and companion skills real builds pair with a specific main
skill.

## Companion skills, auras, and automation

Most common non-main skills across the 331 Covens ladder builds:

| Share | Skill | Role |
|---|---|---|
| 52.9% | Frostblink | Instant movement |
| 40.2% | Shield Charge | Travel / Fortify |
| 39.9% | Automation | Auto-cast instant skills |
| 35.0% | Flesh and Stone | Defensive aura |
| 33.5% | Precision | Accuracy and crit |
| 29.6% | Tempest Shield | Spell block + shock immunity |
| 26.0% | Assassin's Mark | Boss crit / damage |
| 25.1% | Flame Dash | Movement |
| 24.8% | Blood Rage | Frenzy + attack speed / leech |
| 24.2% | Herald of Purity | Physical / minion buff |

Endgame builds typically reserve ~85–95% of mana across 3–5 reservation skills
(often with `Enlighten`) while leaving enough `manaUnreserved` (or using
`Lifetap`, `Eldritch Battery`, or `Blood Magic`) to cast the main skill.
`build_summary` reports `manaReserved`, `manaUnreserved`, and `lifeReserved`.

## Keystones

Most taken passive-tree keystones across the 331 Covens ladder builds:

| Share | Keystone | Effect in one clause |
|---|---|---|
| 19.0% | Unwavering Stance | Cannot evade attacks; cannot be stunned |
| 16.0% | Chaos Inoculation | Maximum life becomes 1; immune to chaos damage |
| 14.8% | Ghost Dance | Ghost Shrouds recover energy shield when hit |
| 14.2% | Pain Attunement | 30% more spell damage while on Low Life |
| 14.2% | Versatile Combatant | Spell block from overcapped attack block |
| 12.1% | Zealot's Oath | Life regeneration applies to energy shield |
| 11.8% | Divine Shield | Armour recovers energy shield from prevented physical hit |
| 10.3% | Mind Over Matter | 40% of damage taken from mana first |
| 9.7% | Roiling Tempest | Elemental / conversion keystone |
| 8.8% | Iron Will | Strength damage bonus applies to spell damage |

See [14-keystones.md](14-keystones.md) for every keystone and its downside.

## Common endgame uniques

Median equipped uniques rises from **3** on day 1 (and in endgame guides) to
**5** in late-league ladder characters. Top uniques in Covens:

- **Belt and flasks:** `Cinderswallow Urn` (16.0%), `Headhunter` (12.7%),
  `Mageblood` (12.4%), `Wine of the Prophet` (10.3%), `Atziri's Promise`
  (8.5%), `Rumi's Concoction` (8.5%), `Oriath's End` (8.2%).
- **Gear and jewellery:** `The Covetous Dark` (16.6%), `The Taming` (12.7%),
  `The Gull` (9.4%), `Ashes of the Stars` (8.8%), `Kalandra's Touch` (7.6%),
  `Blunderbore` (7.3%), `Lost Unity` (7.3%). (`Maloney's Mechanism` at 19.9%
  sits in the offhand weapon swap purely to level gems.)

Keep league-start and SSF plans free of `Mageblood`, `Headhunter`, and rare
chase uniques.

## Checklist

1. **Main skill in a 6-link** at endgame (77% of socketed ladder builds).
2. **Layered reservation skills** (3–5 auras/heralds/stances, ~90% mana
   reserved) with enough unreserved mana or `Lifetap`/`Eldritch Battery`.
3. **Elemental resistances at 75%+**, plus chaos resistance at 0%+ early and
   50–75% endgame unless CI.
4. **One matched defensive shell** (Life + Armour/Block, Life + Evasion +
   Suppression + Ghost Dance, or CI + ES + recovery).
5. **At least +30% movement speed** and automated utility (`Automation` /
   `Cast when Damage Taken` / enchanted flasks).

## Sources

- PoB Redux corpus: `corpus/poe1/covens/` (`day-1`, `day-2`, `2026-11-25`, and
  `guides`) and `library/poe1/corpus-meta.json`.
- PoB 3.30 data (`src-tauri/resources/pob1/Data/Gems.lua`) and
  `crates/pob-engine/lua/bridge.lua`.
