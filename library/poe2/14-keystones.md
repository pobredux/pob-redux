# Keystones

All 38 keystone passives on the PoE 2 1.0 tree, with their downsides stated.
Keystones are the build-defining choices on the tree, so "which keystone does
this build want" is usually a better opening question than "which notables are
good".

Written against 1.0 (`trees/poe2/1_0/tree.json` and `poe2db.tw/us/`): 38
keystones on the passive tree (including `Wildsurge Incantation`,
`Lord of the Wilds`, and the 1.0 additions `Embrace the Night`,
`Emergency Aid`, `Indomitable Will`, `Withering Disintegration`,
`Trarthan Ingenuity`, and `Arcane Archery`). There are also 8 timeless jewel
keystones not listed here.

## Damage and conversion

**Resolute Technique** — Accuracy rating is doubled. *Never deal critical hits.*
Solves the accuracy falloff problem outright; ends any critical scaling.

**Avatar of Fire** — 75% of damage converted to fire. *Deal no non-fire damage.*

**Blackflame Covenant** — Fire spells convert 100% of fire damage to chaos.
Chaos damage from fire spells contributes to flammability and ignite magnitude.
Ignite from fire spells deals chaos damage instead of fire.

**Elemental Equilibrium** — Rotates infusion remnants: lightning instead of fire,
cold instead of lightning, fire instead of cold.

**Pain Attunement** (reworked in 1.0) — Deal 20% more damage for 8 seconds when
an enemy hits you while you are on low life. *Hits against you have 50% more
critical damage bonus.* Low life is **35%**, not half — see
[13-game-constants.md](13-game-constants.md). Before 1.0 it gave 30% more
critical damage bonus on low life and 30% less on full life.

**Crimson Assault** — Bleeding you inflict is aggravated, 50% more bleeding
magnitude. *Base bleeding duration is 1 second* (down from 5).

**Primal Hunger** — 100% more maximum rage, regenerate 1 rage per second per 4
rage spent recently. *No rage effect* — rage stops granting attack damage and
becomes pure fuel.

**Wildsurge Incantation** — Storm and Plant spells deal 50% more damage and cost
50% less. *75% less duration.* Huge multiplier for Storm and Plant builds, but
duration scaling becomes critical to keep spells active.

**Withering Disintegration** (new in 1.0) — Withered you inflict also makes the
target take increased chaos hit damage. *You deal no damage over time*, so
ignite, bleeding, poison and every other damage over time are gone.

**Trarthan Ingenuity** (new in 1.0) — Grenade skills can be used with any main
hand martial weapon. *Each grenade consumes 10 mana flask charges.*

**Arcane Archery** (new in 1.0) — Equip a wand while wielding a bow. *50% less
bonuses gained from the equipped wand.*

## Resources

**Blood Magic** — You have no mana; skill mana costs become life costs.

**Chaos Inoculation** — Maximum life is 1. **Immune to chaos damage and
bleeding.** The bleeding immunity matters as much as the chaos immunity, because
bleed and poison both bypass energy shield.

**Eldritch Battery** — Convert 100% of maximum energy shield to maximum mana.
*Mana costs are doubled.*

**Mind Over Matter** — All damage is taken from mana before life. *50% less mana
recovery rate.*

**Zealot's Oath** — Excess life recovery from regeneration applies to energy
shield. *Energy shield does not recharge.*

**Eternal Youth** — Life recharges instead of energy shield. *50% less life
recovery from flasks.* Life recharge uses the same 12.5% per second after 4
seconds as energy shield.

**Scarred Faith** — 5% of physical damage prevented recouped as energy shield per
enemy power. *Energy shield does not recharge, cannot be recovered from
regeneration, and cannot be recovered to above your Armour.* Keep Armour at or
above maximum energy shield.

**Vaal Pact** — 50% more life leeched, and leech is not removed when unreserved
life is filled. *Leech life 67% less quickly. Cannot recover life other than from
leech* — which rules out flasks, regeneration and recoup.

**Oasis** — 30% more recovery from flasks. *Cannot use charms.* A direct trade
against the charm slots that [11-gear-and-charms.md](11-gear-and-charms.md) shows
are the most-uniqued in the game, and from 1.0 a character can have up to six of
them.

**Embrace the Night** (new in 1.0, near the Shadow and Monk start) — *You have no
spirit.* Gain a nightguard pool: base maximum 100, plus 10 per character level.
Damage taken is reserved from nightguard before life or energy shield, and the
reservation lasts 5 seconds. No spirit means no persistent buffs, heralds,
companions or other spirit reservations.

**Emergency Aid** (new in 1.0) — Your companions use your life flasks when they
reach low life. *The patch notes state no downside; read the keystone in the
tree.* Companions drawing on the same flask charges leaves fewer for you.

**Indomitable Will** (new in 1.0) — Modifiers that add a percentage of maximum
energy shield to your stun or ailment threshold add a percentage of maximum mana
instead. Only worth it on a build with more mana than energy shield.

## Defence

**Unwavering Stance** (reworked in 1.0) — Cannot be light stunned. Hits taken
while sprinting add 35% heavy stun buildup instead of heavily stunning you.
*Sprint bonus is halved.* Before 1.0 it also stopped dodge roll and sprint; it
no longer does.

**Iron Reflexes** — Converts all evasion rating to armour.

**Glancing Blows** — Chance to evade is unlucky; chance to deflect is lucky.
Trades the reliability of evasion for better deflection, which unlike evasion
works against unavoidable boss abilities.

**Bulwark** — Take 30% less damage from hits while dodge rolling. *Dodge roll
cannot avoid damage.* Turns dodge roll from avoidance into mitigation.

**Heartstopper** — Take 50% less damage over time if you started taking damage
over time in the past second. *Take 50% more if you did not.* Rewards constant
low-level damage over time exposure and punishes sudden spikes.

## Equipment and skills

**Giant's Blood** — You can wield two-handed axes, maces and swords in one hand.
*Triple attribute requirements of martial weapons. Inherent life granted by
strength is halved.*

Two downsides, not one, and both are severe. Tripled attribute requirements is a
large travel-node bill; halved strength-life turns +2 life per strength into +1.

**Hollow Palm Technique** — Attack as though using a quarterstaff while both hand
slots are empty. Unarmed attacks that would use an equipped quarterstaff's damage
instead get base damage from skill level, 1% more attack speed per 75 item
evasion on equipped armour, and +0.1% critical chance per 10 item energy shield
on equipped armour.

**Ancestral Bond** — Totem limit doubled, no charge requirement to place totems.
*Totems reserve 75 spirit each.* At 100 maximum spirit, one totem is nearly the
whole budget.

**Ritual Cadence** — Invocation skills trigger spells every 2 seconds instead,
and invoked spells consume 50% less energy. *Invocation skills cannot gain energy
while triggering.*

**Lord of the Wilds** — You can equip a non-Unique Sceptre while wielding a
Talisman. *50% less Spirit, and non-minion skills have 50% less reservation
efficiency.*

**Trusted Kinship** — Two companions of different types, 30% more reservation
efficiency of companion skills. *20% less reservation efficiency of
non-companion skills.*

## Curses, charges and minions

**Whispers of Doom** — Apply an additional curse. *Double curse activation
delay*, so 3 seconds instead of 1.5.

**Necromantic Talisman** — All bonuses from your equipped amulet apply to your
minions instead of you. Costs the spirit that the amulet usually provides — see
[11-gear-and-charms.md](11-gear-and-charms.md).

**Conduit** — If you would gain a charge, allies in your presence gain it
instead.

**Resonance** — Rotates charge types: power instead of frenzy, frenzy instead of
endurance, endurance instead of power.

Charges grant no inherent benefit in PoE 2, so charge keystones only pay off
alongside something that spends or keys off the charge type you end up with.

## Using keystones in advice

1. **Name the downside every time.** Every keystone has one, and several have
   two. A recommendation that mentions only the upside is not usable.
2. **Check the interaction with the build's existing plan.** Vaal Pact plus a
   life flask, Oasis plus unique charms, Ancestral Bond plus heralds — these are
   direct conflicts.
3. **Keystones are reachable early.** Published trees allocate them during the
   campaign, so "what keystone are we heading for" is a level 20 question, not a
   level 80 one.
4. **Respec costs gold**, so a keystone is a commitment but not a permanent one.

## Keystones that change what to recommend

Some keystones make whole groups of lines useless or change what they do.
`build_summary` returns both `keystoneRules` and `identity.constraints`
(`deadStats`, `valuedStats`, `slotConstraints`, `antiSynergies` and
`blindSpots`) when the build has them, including item-granted keystones and
unique/ascendancy exceptions:

- **Chaos Inoculation.** Life stays at 1, and the build is immune to chaos
  damage and bleeding. Chaos resistance and bleed avoidance do nothing. Most
  life lines do nothing, **except** when paired with `Ghostwrithe` (converts
  pre-CI life to ES), `Shavronne's Satchel` (life flasks heal ES),
  `Essentia Sanguis` (life leech becomes ES leech), or `Zealot's Oath` (excess
  life regen heals ES). Never pair with `Atziri's Disdain` (ES bypass) unless
  Mind Over Matter or Lich `Eternal Life` catches it.
- **Eldritch Battery.** Energy shield lines raise mana, so ES gear stays useful
  although energy shield reads 0. Without Mind Over Matter the build has no
  energy shield between hits and its life.
- **Mind Over Matter.** Mana is a defensive pool. Mana lines count as defence,
  and mana recovery keeps the character alive as well as paying costs.
- **Blood Magic.** There is no mana. Mana lines, mana regeneration and mana cost
  reduction do nothing, and life pays for skills.
- **Iron Reflexes.** Evasion lines become armour, so an evasion base is not an
  off-type item.
- **Zealot's Oath, Scarred Faith and Eternal Youth.** Energy shield does not
  recharge, so ES recharge lines do nothing. Scarred Faith also caps ES recovery
  at Armour. Eternal Youth moves recharge from energy shield to life.
- **Embrace the Night.** Spirit is 0, so spirit lines and anything that reserves
  spirit do nothing. Nightguard takes damage first.
- **Withering Disintegration.** No damage over time, so ignite, bleeding, poison
  and damage over time lines do nothing. Withered pays off through chaos hits.
- **Indomitable Will.** Energy shield threshold lines scale off mana instead.
- **Hollow Palm Technique.** Both weapon slots must stay empty; local Evasion
  and ES on armour scale attack speed and crit chance.
- **Giant's Blood, Arcane Archery, Lord of the Wilds, Oasis.** Change off-hand
  legality, weapon attribute requirements, or charm availability; see
  [18-archetypes.md](18-archetypes.md).

## What the app's numbers leave out

PoB parses most keystone lines, but not all. Where it skips one, the sheet is
wrong in a known direction. Say so when it matters:

- **Embrace the Night** — spirit 0 is applied. Nightguard is not, so maximum hit
  and EHP leave out the nightguard pool.
- **Indomitable Will** — not applied. Stun and ailment threshold still use
  energy shield.
- **Resonance** — the charge swap is not applied. Set charge counts in the
  configuration by hand.
- **Ritual Cadence** — the new invocation trigger rules are not applied.
- **Scarred Faith** — "cannot recover energy shield from regeneration" is not
  applied.

Withering Disintegration, Crimson Assault, Avatar of Fire, Chaos Inoculation and
the other conversion keystones are applied in full.

## Sources

poe2db Keystone page (33 keystone passives, 8 timeless jewel keystones), read
2026-09-03. Numeric details cross-checked against
[13-game-constants.md](13-game-constants.md). The six new and three reworked
keystones: the 1.0.0 patch notes (pathofexile2.com/community/post/683).

"What the app's numbers leave out": every keystone line in PoB's 1.0 tree
(`TreeData/1_0/tree.lua`) looked up in PoB's `Data/ModCache.lua` on 2026-12-12.
A line PoB stores with no modifiers and leftover text is not applied.
