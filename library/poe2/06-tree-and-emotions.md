# The passive tree, and instilled notables

Written against 0.5.5 and updated for 1.0 from the 1.0.0 patch notes. The 1.0
tree data was not out when this was written.

## Shape of the tree

- Over 1000 nodes, **6 starting locations**, one per attribute combination.
- **10 playable classes** from 1.0 (8 in 0.5). Classes share starts in pairs:
  Witch and Sorceress, Ranger and Huntress, Mercenary and **Duelist**, Monk and
  **Shadow**. Duelist and Shadow are new in 1.0. Warrior and Druid have a start
  each; the tree data reserves their pair slots for Marauder and Templar, which
  are not playable.
- A class with no ascendancy and a start it shares looks the same on the tree
  as its twin. When a planner file names no ascendancy, ask which class it is.
- **Nothing is gated by class.** A Witch can path into the strength section.
  Start position is the only class restriction, and pathing cost is the only
  penalty.

Rough layout:

| Section | Position | Themes |
|---|---|---|
| Intelligence | Top | Spell damage, summoning, elemental, energy shield |
| Dexterity | Bottom right | Ranged, evasion, speed |
| Strength | Bottom left | Melee, armour, defence |

Hybrid classes start between the pure sections.

## Node types

**Small passives** — minor bonuses. Attack speed, spell damage, attributes.

**Notables** — larger bonuses, thematically matching the small passives leading
to them. They are the right unit to reason about: pick the notable you want, then
work out the path. Reasoning node by node over 1000 small passives is the wrong
approach and produces incoherent builds.

**Travel / attribute nodes** — grant **+5 to an attribute of your choice** and
exist to reach distant parts of the tree. Three things matter here:

- They are how builds meet gem and equipment attribute requirements. **Levelling
  grants no attributes at all** (see [13-game-constants.md](13-game-constants.md)),
  so the tree and gear are the only sources.
- **They are not dead points.** Each attribute carries an inherent bonus: +2 life
  per strength, +6 accuracy per dexterity, +2 mana per intelligence. Twenty
  travel nodes into strength is +200 maximum life. This is why they make up 35%
  of published trees.
- **The attribute is chosen per node and can be respecced.** When someone asks to
  path somewhere "taking int nodes", these are the nodes they mean, and the
  choice must actually be set — allocating the node is not enough.

**Keystones** — build-defining, with a large upside and a real downside.
Examples:

- *Chaos Inoculation* — maximum life becomes 1, immune to chaos damage. Turns a
  character into a pure energy shield build, and incidentally solves poison and
  bleed, which otherwise bypass energy shield.
- *Giant's Blood* — wield two-handed axes, maces and swords in one hand.
  **Triples** the attribute requirements of martial weapons, and halves the
  inherent life granted by strength. Two downsides, both severe.
- *Necromantic Talisman* — all amulet bonuses apply to your minions instead of
  you.

Keystones are worth checking early. "What keystone does this build want, and
what is the path to it" is a better opening question than "which small passives
are good". All 39 are listed with their downsides in
[14-keystones.md](14-keystones.md).

## What 1.0 changes on the tree

- **Jewel sockets moved.** They are no longer on the attribute highways. There
  are **63** sockets, each behind a notable, so a socket costs a path into a
  cluster the build should want anyway.
- **Removed from the tree:** almost all increased critical chance, chance to
  bleed and poison (and incision), armour break, blind, daze and impale sources,
  and most maximum charge nodes (the +2 notables now give +1). These come from
  skills, supports and gear now — see [02-damage.md](02-damage.md) and
  [03-ailments.md](03-ailments.md).
- **Added:** 140 Duelist nodes (Duelist and Mercenary area), 166 Shadow nodes
  (Shadow and Monk area), 31 Huntress, 22 fissure (Warrior), 37 totem (Warrior
  and Druid), 23 physical spell and pin, 23 mana flask and 12 decay (Witch and
  Sorceress), 35 flask (Huntress and Ranger), 20 fragment skill, 8 ignite speed
  (Mercenary) and 5 recoup speed (Druid) nodes.
- **Slam aftershock** sources are all Surpassing and larger.
- **Flask nodes** are much stronger; see
  [05-sustain-and-utility.md](05-sustain-and-utility.md).
- **Radius jewels** cover a 30% smaller radius.

Existing characters got a free full refund at 1.0, so 0.5 trees do not carry
over as they were. Do not suggest a 0.5 tree path from memory.

## Points

See [00-progression-and-points.md](00-progression-and-points.md) for the budget.
Short version: **1 point per level after 1, plus 24 quest points**, 4 in each of
Acts 1–6.

Respeccing costs **gold**, paid to The Hooded One or Doryani in town. It is not
free, but it is not permanent either — advice that turns out wrong is
recoverable.

## Weapon set passive points

**24 weapon set passive points** by the end of the campaign: the 24 quest points
double as the weapon set budget. Each tree node is global or belongs to one
weapon set, and a set node only applies while that set is equipped.

Swapping weapons swaps which set of allocations is live, automatically. So a
character can carry, say, 24 points of cold scaling on set 1 and 24 points of
lightning scaling on set 2, and switch between two damage types without
respeccing.

How PoB counts them (`Modules/Build.lua`):

- A set node still spends a passive point, but parallel sets share the cost:
  only the largest set is charged. 10 nodes on set I and 10 on set II cost 10
  points, not 20.
- Each set can hold at most the weapon set budget, 24 plus any extra sources.
- Jewel sockets cannot be allocated to a weapon set.

Sources that change the pool: the Witchhunter notable Weapon Master turns 100
passive points into weapon set points, enough for two different trees. The
Duelist's Master at Arms notable Manifold Master adds a third weapon set and
turns 6 passive points into weapon set points. Some items and nodes give
extra weapon set points directly.

**Which set a skill uses.** By default a skill uses the weapon you hold. In the
skill's detail panel you can tick set I, set II or both. With one box ticked,
the character swaps to that set before using the skill. With both ticked, it
works from either set. A skill that needs a weapon the current set lacks swaps
to the other set if that set has it: Shield Charge with a two-handed mace in
hand swaps to the set with the shield.

This is easy to forget when totalling a build's investment.

## Ascendancies

- **Two or three ascendancies per class.** New in 1.0: the Duelist's Knight and
  Master at Arms, and the Shadow's Assassin and Infiltrator. The tree data is
  the final word on the list.
- Each has a small tree with **8 allocatable points**.
- Some ascendancy nodes are **choice nodes**: allocating one asks the player to
  pick one of several options. 1.0 shows them as a list, and characters from
  before 1.0 had to pick again.

The 1.0 ascendancies. Names match the 1.0 tree data; the one-line identities
come from maxroll's class overview, and the Duelist and Shadow lines rest on
pre-launch reveals.

| Class | Ascendancy | Built around |
|---|---|---|
| Warrior | Warbringer | Armour break, totems, warcries, block |
| Warrior | Titan | Self-cast slams, stronger small passives |
| Warrior | Smith of Kitava | Fire resistance and a custom body armour |
| Huntress | Amazon | Elemental attacks, leech, accuracy into crit |
| Huntress | Ritualist | A third ring, an extra charm slot, stolen monster modifiers |
| Huntress | Spirit Walker | Tamed beasts, a bear companion, owl feathers |
| Sorceress | Stormweaver | Infusions, shock and chill, elemental storms |
| Sorceress | Chronomancer | Time skills: Temporal Rift, Time Snap, Time Freeze |
| Sorceress | Disciple of Varashta | Three Djinn, staff plus focus |
| Mercenary | Witchhunter | Culling, Concentration, Sorcery Ward |
| Mercenary | Gemling Legionnaire | Bonuses from gems and support counts |
| Mercenary | Tactician | Pin, banners, totems, Supporting Fire |
| Monk | Invoker | Cold and lightning crits |
| Monk | Acolyte of Chayula | Chaos damage, Archon of Chayula, Flames of Chayula |
| Monk | Martial Artist | Hollow skills and combo |
| Druid | Oracle | Forced crits, visages, its own small tree |
| Druid | Shaman | Rage for spells, Adaptations, Apocalypse |
| Ranger | Deadeye | An extra projectile, Tailwind, marks |
| Ranger | Pathfinder | Flasks, poison, concoctions |
| Witch | Infernalist | Life reservation, Demon Form, hounds |
| Witch | Blood Mage | Life instead of mana, physical spells |
| Witch | Lich | Unholy Might, curses, energy shield |
| Witch | Abyssal Lich | A Lich changed at the Well of Souls; the tree lists it separately |
| Duelist | Master at Arms | Three weapon sets, a Warband skill |
| Duelist | Knight | Banners, Summon Squire, Honourbound and valour |
| Shadow | Assassin | Killstreak, Reaper's Touch, Prospero's Coins |
| Shadow | Infiltrator | Traps and hazards, shades, impale |

Choice nodes in 1.0, by ascendancy: Master at Arms (Traditions of Combat, Lessons
in War and others), Knight (Bannerlord, Lead the Crusade), Infiltrator (The Grand
Heist, Cadigan's Forge), Deadeye (Far Shot or Point Blank), Pathfinder (Brew
Concoction, Path Seeker), Gemling Legionnaire (Implanted Gems), Infernalist
(Infernal Covenant), Acolyte of Chayula (Threads of Chaos, Lucid Dreaming),
Assassin (Into the Shadows). Smith of Kitava's Smith's Masterwork offers 12 body
armour notables.
- The bonuses are usually the reason to pick one class over another, so a build
  recommendation that ignores the ascendancy is missing the point of the build.

## Instilled notables (amulet anoints)

The exception the user flagged: **an amulet can grant a notable passive the
character has not allocated.**

- **Liquid Emotions** drop from Delirium encounters in Waystones, and in
  Simulacrums.
- Three of one tier reforge into one of the next tier, at the **Reforging Bench**
  (unlocked by completing the Molten Vault in Act 3).
- Instilling happens at **The Withered Willow**, via the Decanter of Madness: one
  amulet plus three Liquid Emotions.
- **Most notables can be instilled**, but not all.
- To find the combination for a notable: open the tree, hover the notable, press
  **Alt**.
- **One instil per amulet.** Repeating the process overwrites the previous one,
  at any time.
- The instilled notable shows as allocated on the tree, in full colour.

The game calls it "instil"; players call it "anoint", carried over from PoE 1.

### How PoB handles this

PoB already models it. Instilled notables land in
`build.calcsTab.mainEnv.grantedPassives`, keyed by node id, and PoB's own
calculation code checks that table everywhere it counts node modifiers
(`CalcsTab.lua`, `PassiveTreeView.lua`, `TreeTab.lua`).

The bridge respects this: `node_info` returns `already_granted = true` for a
granted node, and path planning skips granted nodes when scoring, because
allocating a node you already have grants nothing.

**Practical consequence:** a notable can be active without a passive point spent
on it. Do not tell someone to path to a notable their amulet already grants, and
do not count it against their point budget.

## Pathing rules

- **Every allocated node must connect** to the character's start through other
  allocated nodes. There is no allocating an island.
- Each class starts at its own fixed node, which determines what is cheap and
  what is far.
- Ascendancy nodes are a separate connected sub-tree with its own start.
- Instilled notables are the **only** exception to needing a path — and they do
  not create connectivity for neighbouring nodes.

The bridge validates connectivity in `alloc_trace` rather than trusting the
caller, so a disconnected path is rejected instead of silently applied.

## Advising on the tree

1. **Work from notables and keystones**, not small passives.
2. **Respect the point budget** for the character's level.
3. **Set attribute node choices explicitly** when the request names an attribute
   — allocating the node leaves the choice unset.
4. **Check whether a notable is already granted** by the amulet before pathing
   to it.
5. Remember **weapon set points are a separate pool** of 24.
6. Mention respec cost when suggesting a large change — it is gold, not free.

## Sources

Mobalytics guides: passive-skill-tree, distilled-emotions, beginner-guide. PoB
behaviour verified against `CalcsTab.lua` and `crates/pob-engine/lua/bridge.lua`.
Class starts from the 0.5 tree data. 1.0 changes: the 1.0.0 patch notes
(pathofexile2.com/community/post/683).

For 1.0, read 2026-12-12: maxroll's class overview
(maxroll.gg/poe2/resources/poe-2-class-overview, updated 11 December 2026) for
ascendancy identities and choice nodes, with every name checked against the 1.0
tree data. maxroll's Weapon Swap Mechanics guide for weapon sets, with the point
counting checked in PoB's `Modules/Build.lua`.
