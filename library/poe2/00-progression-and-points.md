# Progression: levels, passive points, and permanent rewards

Why this file exists: asked for "a build for an up to level 21 Ranger", the assistant
never set the level and had no idea how many passive points such a character has.
None of this is in PoB's data — PoB knows the max is 123, not how many you have earned.

> **Updated for 1.0** (11 December 2026), which replaced the interludes with
> **Acts 5 and 6**. The passive point quests and their area levels are checked
> against the 1.0 game files. The other Act 5 and 6 rows come from one source,
> maxroll's 1.0 permanent stats guide (12 December 2026). When one of them
> decides an answer, say it has one source.

## Campaign structure

**1.0 (from 11 December 2026):** Acts 1–6, 24 new areas in Acts 5 and 6. The
interludes are removed and their content moved elsewhere in the game. Also new:
the **Duelist** and **Shadow** classes. Campaign experience was adjusted so
characters fall behind monster level less often.

**0.5.5:** Acts 1–4, then the Interludes.

From the 1.0 patch notes:

- These interlude quests are disabled: Recruit the Ezomytes, Recruit the
  Maraketh, Recruit the Vaal, Clearing the Way, Howling Winds and Siege of
  Oriath.
- The Seven Pillars bonus from Qimah is gone, including on old characters.
- Finding the Forge (Act 1) now starts from Renly after healing the Hooded One in
  Clearfell.

Two labelling traps when reading external sources:

- **"Act 10" is the Atlas, not a campaign act.** PoB tags 204 areas as act 10 and
  every one is a map — Precursor Tower, Lost Towers, Epitaph, Pit. poe2db's
  "Act10" quest rewards are endgame content for the same reason.
- **poe2db's quest reward table carries PoE 1 class columns** (Marauder, Duelist,
  Shadow, Templar) mixed with PoE 2 ones. Duelist and Shadow are playable from
  1.0; Marauder and Templar are not. Do not read class availability from it.

## Passive points

Two sources, and only the first is arithmetic:

| Source | Amount |
|---|---|
| Character levels | **1 per level after level 1** |
| Campaign quests | **24 across the whole campaign**: 4 in each of Acts 1–6 |

A character starts at level 1 with **zero** points. So:

```
points at level L  =  (L - 1)  +  quest points earned so far
```

**A level 21 character has 20 points from levels.** Quest points depend on progress,
not level, so the total is a range rather than a number. Level 21 usually sits in
Act 2, which means Act 1 is done (4 points) and Act 2 is partly done (0–4):

| Level 21, campaign progress | Passive points |
|---|---|
| Act 1 finished, Act 2 just started | 24 |
| Act 2 finished | 28 |

Quote the range and say what it assumes. Do not present one number as fact.

Each point quest gives a Book of Specialisation: right-click it for 2 passive
points, which are also weapon set points. The 12 books by area level, from the
1.0 game files: 10 and 12 (Act 1), 21 and 28 (Act 2), 34 and 44 (Act 3), 47 and
51 (Act 4), 56 and 59 (Act 5), 63 and 64 (Act 6). Players often run a few levels
above or below an area's level.

Optional single points after the campaign: Olroth's Boon from an Expedition
remnant (+1 passive point, maxroll; the game files list +1 passive and +1 weapon
set point for an Expedition logbook rune), a fish caught in Act 5 (+1 passive
point, game files), and Martyr of the First Edict (+1 passive point, maxroll and
Game8). The Martyr is the first level 100 character sacrificed at the Site of the
Chosen in a league; after that, every other character in that league can claim the
point there. The Config tab has a checkbox for each of the three.

## Quest rewards by act

Passive points are the headline, but the resistance, spirit and life rewards matter
as much for whether a build works at that stage — a character who has not yet done
Act 1 has no cold resistance from quests. Each act also adds an elemental
resistance penalty: 0% in Act 1, -10% more per act up to -50% in Act 6, and -60%
in the endgame (see [01-defences.md](01-defences.md)).

### Act 1 — 4 points
| Quest | Reward |
|---|---|
| Crowbell | +2 passive points |
| Una's Lute | +2 passive points |
| Beira of the Rotten Pack | +10% cold resistance |
| The King in the Mist | +30 spirit |
| Candlemass, the Living Rite | +20 maximum life |

### Act 2 — 4 points
| Quest | Reward |
|---|---|
| Kabala, Constrictor Queen | +2 passive points |
| Shambrin | +2 passive points |
| Sisters of Garukhan Shrine | +10% lightning resistance |
| Valley altar | choice: charm charges / charm slot |

### Act 3 — 4 points
| Quest | Reward |
|---|---|
| Mighty Silverfist | +2 passive points |
| Aggorat altar | +2 passive points |
| Blackjaw, the Remnant | +10% fire resistance |
| Ignagduk, the Bog Witch | +30 spirit |
| Venom Vial | choice: stun threshold / ailment threshold / mana regeneration |

### Act 4 — 4 points
| Quest | Reward |
|---|---|
| Omniphobia, Fear Manifest | +2 passive points |
| Trial of the Ancestors (kill Yama the White, speak to Hinekora) | +2 passive points |
| Silent Hall | +5% maximum mana |
| Three Trials | three separate choices: +5 attributes **or** +5 elemental resistance each |
| Abandoned Prison | choice: +30% mana **or** +30% life recovery from flasks |
| The Great White One | choice: armour/evasion or hybrid defences |

### Act 5 — 4 points
| Quest | Reward |
|---|---|
| The Grand Arena, Dear Veronica (Thrax, Cyclops of Thrarthus) | +2 passive points |
| Den of Pleasure (Armando, the Showman) | +2 passive points |
| The Blighted (Blighted Crypt, consume the Gemcrust Skull) | +40 spirit |
| Restoring the Supply (Cisterns) | +5% maximum life |

### Act 6 — 4 points
| Quest | Reward |
|---|---|
| Oriana's Dream (Oriana, the Fractured) | +2 passive points |
| Domain of the Beast (kill the Beast; maxroll says Doryani hands over the book at the Ziggurat Refuge) | +2 passive points |

### Ascendancy points

8 in total, 2 per trial completion.

| Points | Trial | Where |
|---|---|---|
| 1–2 | Trial of the Sekhemas | Act 2, with Balbala's Barya from Balbala, the Traitor (area level about 22) |
| 3–4 | Trial of Chaos | Act 3, Temple of Chaos in the Chimeral Wetlands, with the Inscribed Ultimatum from Xyclucian (area level about 40) |
| 5–8 | Sekhemas with a Djinn Barya, or Chaos with an Inscribed Ultimatum | Late campaign and maps. Sources disagree on the levels (60 to 75) |

There is no Act 4 trial in 1.0.

### Interludes — 8 points total (0.5 only)

Removed in 1.0. Use this table only for 0.5 characters.

| Interlude | Reward |
|---|---|
| 1 — Oswin, the Dread Warden | +2 passive points |
| 2 — Akthi and Anundr | +2 passive points |
| 2 — Molten One's Gift | +5% maximum life |
| 2 — Seven Pillars | choice: attributes / resistances / cooldown recovery / movement speed / experience |
| 3 — The Abominable Yeti | +2 passive points |
| 3 — Siege of Oriath | +2 passive points |
| 3 — Lythara, the Wayward Spear | +40 spirit |
| 3 — Elder Madox | a free unique item |

## Spirit

Spirit gates persistent buffs — heralds, auras, some minions. Quests give the
base amount, so a low-level character has very little:

| After | Spirit |
|---|---|
| Act 1 (The King in the Mist) | 30 |
| Act 3 (Ignagduk) | 60 |
| Act 5 (The Blighted) | 100 (one source; in 0.5 the last 40 came from Lythara in Interlude 3) |

Gear adds more: body armours, amulets and sceptres can roll spirit (see
[04-skills-and-gems.md](04-skills-and-gems.md)).

Recommending two heralds to a character with 30 spirit does not work. Check the
build's Spirit before suggesting anything that reserves it. The Embrace the Night
keystone (1.0) sets spirit to 0.

## Using this when advising

1. **Set the level.** If a level is asked for, call `set_level` — it changes every
   number PoB reports, and leaving it at 1 makes the whole answer wrong.
2. **State the point budget** and what campaign progress it assumes. For Acts 5
   and 6, say the quest rewards have one source.
3. **Check Spirit** before suggesting reserved buffs.
4. **Remember the resistance penalty grows each act**, to -60% in the endgame.
   Quest rewards are the first fix available, gear the second.

## Sources

- Maxroll, permanent stats from the campaign (1.0, read 2026-12-12):
  <https://maxroll.gg/poe2/getting-started/permanent-stats-from-campaign>
- Maxroll, Trials of Ascendancy (1.0, 11 December 2026), and poe2wiki's
  Ascension trials page for the trial locations.
- Resistance penalty by act: PoB's 1.0 config option and maxroll's 1.0 defence
  guide.
- Mobalytics campaign checklist (blocks plain fetching; read in a browser):
  <https://mobalytics.gg/poe-2/guides/0-5-campaign-checklist-stats-rewards-skillpoints-and-more>
- The 1.0.0 patch notes: <https://pathofexile2.com/community/post/683>
