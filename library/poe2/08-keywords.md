# Keyword reference

Short definitions for mechanics that come up in gem and modifier text. Written
against 0.5.5 and updated for 1.0 from the 1.0.0 patch notes and the game's own
keyword text (poe2db's Keywords page). The bigger topics have their own files;
this is the lookup table for everything else.

From 1.0, most skill and support text says **target** where it used to say
enemy: those effects also work on player-made objects such as Ice Crystals or
Tempest Bell. Text that still says enemy works only on enemies.

## Debuffs you apply to enemies

**Blind** — 20% less accuracy *and* 20% less evasion on the target, 4 seconds.
Cuts both ways in the hit calculation: a blinded enemy hits you less and evades
you less.

**Exposure** — lowers a specific resistance by a set amount. **Stacks additively
with curses** and can push resistance below 0%. Multiple sources of the *same*
exposure do not stack — only the strongest applies — but different types stack
with each other (cold exposure and fire exposure together are fine). Exposure
that names no amount is **‑30%** from 1.0 (‑20% before), and lasts 4 seconds.
Stronger enemies are less affected: 15% less effect on magic, 30% on rare, 50% on
unique. The same reduction applies to slows and curses.

**Withered** — stacking debuff, **up to 10 stacks**, each giving **5% increased
damage over time taken** (50% at cap). From 1.0 it raises all damage over time;
before 1.0 it raised chaos damage taken. New stacks do not refresh existing
ones. The Withering Disintegration keystone makes your withered also raise chaos
hit damage taken.

**Critical weakness** — each stack adds **+1% to total critical hit chance**
against the target, so increased critical chance does not scale it. **Up to 10
stacks, 8 seconds** (1.0; before, it added base critical chance, up to 20
stacks, for 4 seconds).

**Decay** — a debuff from some chaos skills (Contagion, Essence Drain, Profane
Ritual). It does nothing by itself. Damage over time skills such as Soul
Extraction remove it to deal more damage until it runs out. A fully decayed
target allows at least 3 seconds of removal. New in 1.0.

**Daze** — **50% more stun buildup**, 8 seconds. Multiplicative with the inherent
melee and physical stun multipliers, so it is very strong on a melee physical
build.

**Maim** — a slow: 30% slower movement and 15% reduced evasion, 4 seconds by
default. It multiplies with other slows.

**Hinder** — a slow: 30% slower movement, nothing else, 4 seconds by default.

**Pin** — prevents movement, makes the target **unable to evade any hit**, and
grants immunity to knockback. Also applies a light stun. **Not a slow and not an
ailment** — no slow, ailment magnitude or ailment duration modifier affects it.
From 1.0 a pin can be **consumed more than once** before it ends: once on normal
and magic enemies, twice on rares, three times on uniques. Some effects raise
that number. The target becomes immune only after the last consume.

**Immobilise** — the umbrella state for being unable to move: heavily stunned,
pinned, frozen or electrocuted. Slows cannot immobilise. Immobilise itself adds
no effect.

**Primed** — a target is primed for stun, freeze, pin, electrocution or
immobilisation once its buildup reaches **40%** (normal), **50%** (magic),
**60%** (rare) or **70%** (unique). Crushing blows heavily stun a target primed
for stun.

**Knockback** — pushes the target away from whatever caused it. Distance is
scalable. **Unique bosses are immune.**

**Slow** — slows action animations. If a slow does not name a stat it applies to
**action speed**, covering movement, attack, cast and skill speed. Multiple slows
on the same stat stack **multiplicatively**, not additively, so they can never
fully stop a target. Monsters cannot be slowed below 25% of their base speed.

**Other debuffs, with their default numbers:**

- **Intimidate** — 10% increased damage taken and 10% reduced damage dealt, 4 s.
- **Debilitate** — 20% reduced movement speed and 10% reduced damage dealt, 1 s.
- **Crushed** — 15% less physical damage reduction, 4 s.
- **Brittle** — up to +6% critical hit chance against the target, based on the
  hit's cold damage, 4 s.
- **Drenched** — 50% more chance to shock and 25% more freeze buildup.
- **Covered in ash** — 100% increased flammability magnitude, 4 s.
- **Covered in oil** — slowed and exposed, with 200% more flammability magnitude.
  Ignited ground or a detonator ignites it and removes the oil.
- **Jolt** — each jolt raises lightning damage taken by 5%, for as long as the
  electrocution.
- **Surprised** — critical chance against the target is lucky, 4 s.
- **Haunted** — damaging ailments on it deal 10% more damage over time.
- **Armour break** — players break 3 times as much armour against normal
  monsters and twice as much against magic ones.
- **Hobble** — lowers evasion the way armour break lowers armour. At 0 evasion
  the target is fully hobbled for 12 seconds.

**Corrupted blood** — reworked in 1.0. It is a debuff that **doubles life lost
to damage** while it lasts: each point of life lost to damage removes one point
of corrupted blood and loses one more point of life. It can build up to **half
of maximum life** by default. Damage beyond the stored amount is not doubled.
Life recovery past full removes it harmlessly, and a hit that inflicts it cannot
also remove it. **Not bleeding** — no bleeding modifier affects it. Before 1.0
it was physical damage over time that stacked up to 10 times.

**Blood loss** — accumulates on the target's life bar from any physical damage
over time, most often bleeding. A target never has more blood loss than the life
it is missing.

## Offensive mechanics

**Impale** — stores **30% of the pre-mitigation physical damage** of a hit on the
target. Later **attack** hits extract it, adding the stored damage to that hit's
pre-mitigation damage. Any physical hit can inflict it; only an attack hit can
extract it. From 1.0:

- A target holds at most **20 impales** by default (60 before).
- A hit that can inflict impale **never extracts** impale.
- Extracting impale from a **poisoned** target causes an explosion. It deals
  physical damage equal to **20% of the stored damage** to the target and
  everything within 1.5 metres, and nothing can scale it. Each target hit gets a
  festering wound: poison has 2% more effect per wound, up to 20 wounds, for 8
  seconds.
- A **spectral** impale adds its damage as chaos and explodes for **60%** of the
  stored damage as chaos. An **electrified** impale adds lightning and explodes
  for **40%** as lightning.
- In the app, impale damage counts only after an **Impale Source** is picked on
  the Config tab.
- Each extracting hit takes one impale, the strongest first.
- The passive tree no longer helps to inflict impale; other sources do.

**Opening blow** — a hit on a target above a life threshold, checked before the
hit's damage: **65%** for normal enemies, **80%** magic, **90%** rare, **95%**
unique. New in 1.0. It replaces some "against enemies on full life" effects, such
as Marohi Erqi's heavy stun and Decimating Strike, so they still work after a
companion or minion has hit first.

**Aftershock** — a repeat hit in the same area for the same damage, following the
initial hit. Mostly on melee slam skills; some supports and notables extend it to
strike skills.

**Festering wounds** — each gives poison on the target 2% more effect, up to 20
wounds, 4 seconds each.

**Culling strike** — instantly kills a target at or below a life threshold:
**35%** for normal enemies, **20%** magic, **10%** rare, **5%** unique, checked
before the hit's damage. Hits only, and it **does not count as damage dealt** —
it contributes nothing to overkill. Monsters with runic ward cannot be culled.

**Overkill** — damage in a hit beyond what was needed to kill. A 7,000 hit on a
target needing 5,000 has 2,000 overkill.

**Combo** — a counter some melee skills build and others spend. From 1.0 it
always falls off after **6 seconds** without a hit; skills and supports no
longer set their own timer.

**Rage** — stacking buff, **1% more attack damage per stack**, default maximum 30
stacks for 30% more. You lose 1 rage every 0.2 seconds; gaining rage or taking
damage pauses the loss for 4 seconds. Only one hit every 0.5 seconds can grant
rage. Generation is mostly tied to melee, but the buff applies to **all** attack
damage including projectiles — so it fits any attack build that can sustain it.
Rage, darkness and valour exclude each other.

**Darkness** — a Shadow resource, 30 maximum by default. Ambush attacks spend all
of it for 2% more damage per point. It decays only after 30 seconds without
gaining any. An Ambush attack is one used from Stealth that breaks Stealth. Traps
count only when Detonate is used from Stealth.

**Shade** — a clone of you that cannot move, 3 at most by default. When a melee attack
Ambushes, each Shade in range Echoes it for 50% less damage.

**Stealth** — enemies do not notice you. Dealing or taking hit damage, or using
a skill, breaks it; traps and marks do not. Cooldowns do not recover while in
stealth, and you have no presence.

**Valour** — 1% more armour and evasion per point, 40 maximum by default. All of
it is lost after 20 seconds without gaining or spending any.

**Detonator** — a skill tag. Detonator skills set off ground surfaces created by
other skills. Explosive Grenade detonating Gas Grenade's poison clouds is the
canonical pair: it deals immediate damage but expires the cloud early.

**Elemental infusions** — fire, cold or lightning remnants dropped by certain
skills, collected by walking over them, stored as a counter on the character.
Each lasts 20 seconds or until a skill consumes it, and you can hold 3 of each
type. A skill that repeats consumes one infusion per repeat.

**Archon buffs** — each lasts 10 seconds. You cannot gain another while you have
one, or for 20 seconds after losing one. Elemental archons give 25% more spell
damage of their type; using a non-instant attack ends them at once.

## Ground surfaces

Areas that apply effects to entities standing in them — buffs to the creator's
side, debuffs to their enemies, occasionally both.

Environmental surfaces (chilled ground from a map modifier) have no creator and
count as **enemy** surfaces for interaction purposes.

**Poison cloud** — created by Gas Grenade, Gas Arrow, Decompose. From 1.0 a
cloud inflicts **one necrotic poison** that lasts while the target stays inside;
it no longer adds new poisons over time, and a target can hold only one cloud
poison at a time. Necrotic poison does not count toward the limit on poisons, so
it stacks with poisons from hits (see [03-ailments.md](03-ailments.md)).

**Ignited ground** — builds flammability, igniting at 50% magnitude. 4 seconds,
2 metre radius.

**Chilled and shocked ground** — 6 seconds by default.

**Consecrated ground** — allies inside regenerate 5% of maximum life per second,
and curses on them have 50% reduced effect.

**Jagged ground** — lasts **4 seconds** by default and **slows enemy movement by
40%** inside it (1.0).

**Hazards** — skills with the Hazard tag place an object that triggers when a
target comes near. From 1.0 a hazard triggers only while armed, and its duration
only runs down while armed.

## Defensive actions

**Dodge roll** — available to every character, no cost and no cooldown. **Not a
skill**, so skill speed does not affect it — but **action speed does**. Grants
avoidance at the start of the roll.

**Parry** — a skill from a buckler, a targe or a one-handed sword in the off
hand. It blocks the hit and retaliates. That attack **cannot be evaded** and has
**400% more stun buildup**. The target gets **parried** for 2 seconds: it takes
50% more attack damage and cannot evade attacks.

## Buffs, with their default numbers

- **Onslaught** — 20% increased skill speed and 10% increased movement speed, 4 s.
- **Arcane surge** — 15% increased cast speed and 20% more mana regeneration, 8 s.
- **Tailwind** — per stack, up to 10: 1% movement speed, 2% skill speed, 10%
  evasion. Lost when hit.
- **Jade** — 1% additional physical damage reduction per stack, up to 10.
- **Fortified** — +50% maximum block and +50% block chance, and double stun
  threshold. Blocked hits build heavy stun on you. Ends after 4 seconds or on a
  heavy stun.
- **Unholy might** — 30% of damage gained as extra chaos.
- **Magic barrier** — up to 5; each one deflects a hit.

## Minions and totems

- **Totems are not minions.** They use your damage and totem modifiers. Minions
  use only minion modifiers.
- **Reviving** — the first minion death sets an 8 second timer. Each further
  death adds half of the previous addition: 4 s, then 2.67 s, and so on.
  Companions revive after 15 seconds.
- **Companions** — one by default; the Trusted Kinship keystone allows two of
  different types.
- **Temporary minions** do not revive. Minions that expire count as dead but do
  not trigger "when a minion is killed" effects.

## Resource and state keywords

**Low / High / Full** — thresholds referenced by modifiers, describing the state
of a resource.

**Nightguard** — a pool from the Embrace the Night keystone (1.0). Base maximum
100, plus 10 per character level. Damage taken is reserved from nightguard
before life or energy shield, and the reservation lasts 5 seconds. The keystone
also sets spirit to 0.

**Overflow** — lets a resource exceed its normal maximum. Note that modifiers
scaling from a maximum resource **do not count overflowed amounts**.

**Immune** — the effect cannot be applied at all.

**Unaffected** — the effect applies but has no impact. Different from immune, and
occasionally the distinction matters for mechanics that check whether a debuff is
present.

**Expiration rate** — makes time pass faster or slower for specific buffs and
debuffs. Temporal Chains slowing an electrocute's effective duration is an
example.

**Incision** — each stack gives the target a 10% chance to start bleeding when
hit, up to 10 stacks. All stacks are removed when bleeding is inflicted.

**Gruelling madness** — the first stack slows movement by 15%. Each further stack
raises the potency of slows on the target by 10%, up to 10 stacks. One stack
falls off every 2 seconds without a new one.

## Sources

Mobalytics guides, read and condensed: blind, exposure, withered, daze, maim,
hinder, pin, immobilise, knockback, slow, corrupted-blood, blood-loss, impale,
aftershock, culling-strike, overkill, rage, detonator, elemental-infusions,
ground-surfaces, poison-cloud, dodge-roll-mechanic, parry, low-life-high-full,
overflow, immune, unaffected, expiration-rate, incision, gruelling-madness.

The 1.0.0 patch notes (pathofexile2.com/community/post/683): exposure, withered,
critical weakness, decay, pin, corrupted blood, impale, opening blow, combo,
poison cloud, jagged ground, hazards, nightguard and the "target" wording.

poe2db's Keywords page (poe2db.tw/us/Keywords), the game's own keyword text,
read 2026-12-12: primed thresholds, culling thresholds, slow floor, impale
explosion, rage timing, darkness, stealth, valour, infusions, archons, the debuff
and buff numbers, minion revival, parry sources, incision and gruelling madness.
The page has no version stamp and keeps some old text (it still says 3 charm
slots), so a keyword that contradicts the 1.0 patch notes loses.
