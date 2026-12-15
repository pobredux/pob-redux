# Archetypes and build interactions

How Path of Exile 2 builds actually work beyond "high DPS, capped resistances, and life". Written against PoE 2 1.0 (Conquerors of Wraeclast) from our corpus (484 day-3 1.0 builds and 532 late-league 0.5 builds), the 1.0 tree data, `poe2db.tw/us/`, Maxroll, and Mobalytics.

Always read `build_summary.identity` and `build_summary.identity.constraints` before advising. A recommendation that raises sheet DPS while breaking a keystone, ascendancy, or unique interaction makes the build worse.

## Defensive shells

More than half of PoE 2 endgame characters do not rely on Life as their main hit pool:

| Defensive shell | Core idea | Main gear & tree stats | Recovery match |
|---|---|---|---|
| **Life + Armour** | Classic Warrior / Duelist / Mercenary shell. Armour mitigates physical hits and (via Smith of Kitava or passive nodes) elemental/chaos hits. | Maximum Life, local Armour, Block or Guard, capped resistances. | Life regeneration, Life leech, Life flasks, Recoup. |
| **Life / Hybrid + Evasion + Deflection** | Ranger / Huntress / Shadow / Monk shell. Evasion avoids attacks; Deflection (up to 95%, default 40% less hit and ailment damage) mitigates spells and unavoidable boss hits. | Evasion, Deflection rating, Life or ES, Movement Speed. | Life/ES leech, Ghost Dance, Life flasks, Charms. |
| **Energy Shield-main (non-CI)** | Keeps a real Life pool (~1,500-2,000) under a much larger Energy Shield pool (4,000-12,000+). | Local ES on armour/focus, % increased ES, faster start of ES recharge, Chaos Resistance (0%+ because chaos deals 2x to ES and poison bypasses ES). | ES recharge, Convalescence, Grim Feast / remnants, Zealot's Oath. |
| **Chaos Inoculation (CI)** | Sets Maximum Life to 1; grants **immunity to Chaos Damage and Bleeding**. | Pure ES bases and ES prefixes, Stun/Ailment threshold from ES. Chaos Resistance and bleed avoidance do nothing. | ES recharge, Convalescence, or unique/keystone overrides below. |
| **Eldritch Battery + Mind Over Matter** | Converts 100% of max ES to max Mana (doubles mana costs); 100% of damage is taken from Mana before Life (50% less mana recovery rate). | ES gear (converts into Mana even though ES reads 0), maximum Mana, Mana regeneration, Indomitable Will (moves ES stun/ailment threshold to Mana). | Mana regeneration, Mana Remnants, Mana flasks, Recoup. |
| **CI + Mind Over Matter** | Hits drain ES first, then Mana before 1 Life. | High ES plus high Mana buffer. | ES recharge plus Mana recovery. |
| **Runic Ward / Nightguard** | Specialized buffers. Runic Ward regenerates 5%/s and intercepts fatal damage at 1 Life (Infiltrator scales it off Body Armour defences). Nightguard (`Embrace the Night`) removes all Spirit and reserves damage taken for 5s. | Body Armour defences (Infiltrator) or level + Nightguard passives. Note: PoB does not add Nightguard to EHP yet. | Passive Ward regen / 5s Nightguard expiry. |

Hardcore characters trade roughly half their Softcore DPS for ~1.8x EHP and lean even harder into ES and CI (77% of Hardcore builds vs 57% Softcore in the corpus). Judge survivability by the **weakest of the five Maximum Hit Taken types**, not TotalEHP alone.

## Chaos Inoculation exceptions and traps

Do not apply a blanket "all life lines are dead on CI" rule without checking equipped uniques and keystones:

- **Ghostwrithe:** Converts % of Maximum Life to Maximum Energy Shield *before* CI sets Life to 1. Flat Life on gear and Strength still raise Energy Shield.
- **Shavronne's Satchel** (common on CI builds in 1.0): Life recovery from flasks also applies to Energy Shield. A Life Flask works as an ES flask.
- **Essentia Sanguis:** Converts Life Leech into Energy Shield Leech. Life leech sources heal ES.
- **Zealot's Oath:** Applies excess Life Regeneration to Energy Shield (and disables ES recharge).
- **Coward's Legacy:** Counts the character as on Low Life even at 1/1 Life, enabling Low Life modifiers on CI.
- **Trap — Atziri's Disdain + CI:** Causes % of damage taken to bypass Energy Shield. Against 1 Life, any hit kills instantly unless Mind Over Matter or Lich's `Eternal Life` catches it.

## Keystone interactions that change gear and skills

- **Hollow Palm Technique:** Requires **both weapon slots empty**. Never suggest equipping a weapon, shield, or focus. Local Evasion on armour grants Attack Speed (1% more per 75 item EV) and local ES grants base Crit Chance (+0.1% per 10 item ES), making armour defences primary DPS stats.
- **Giant's Blood:** Allows wielding a Two-Handed Axe, Mace, or Sword in one hand (with a shield or second 2H weapon), but **triples martial weapon attribute requirements** and halves Strength's inherent Life (+1 per Str instead of +2). "Reduced attribute requirements" on weapons is valuable here, not a dead affix.
- **Embrace the Night:** Sets Spirit to 0 in exchange for a Nightguard pool. All Spirit affixes and spirit-reserving gems (heralds, persistent buffs, minions, meta gems) do nothing.
- **Withering Disintegration:** Withered increases Chaos Hit damage taken, but **you deal no Damage over Time**. Poison, Bleed, Ignite, and DoT supports/passives do nothing.
- **Wildsurge Incantation:** Storm and Plant spells deal 50% more damage and cost 50% less, but have 75% less duration. Duration scaling becomes essential.
- **Arcane Archery:** Lets Bow builds equip a Wand in the off-hand (50% less bonuses from the wand) instead of only a Quiver.
- **Lord of the Wilds:** Lets Talisman builds equip a non-Unique Sceptre in the off-hand, at 50% less Spirit and 50% less non-minion reservation efficiency.
- **Oasis:** Sets Charm Limit to 0 for 30% more flask recovery. Do not flag empty charms or suggest unique charms.
- **Scarred Faith:** Prevents ES recharge, ES regeneration, and recovering ES above Armour. Keep Armour at or above ES.
- **Vaal Pact:** Cannot recover Life outside leech. Life regeneration, recoup, and life flasks do nothing.
- **Resolute Technique:** Doubles Accuracy and disables Critical Hits. All crit chance and crit damage bonus lines do nothing.

## Ascendancy notables that invert normal rules

- **Smith of Kitava — `Smith's Masterwork`:** Requires a **Normal (white) Body Armour**. Never replace it with a rare or unique chest; the ascendancy's forged lines (`Flowing Metal`, `Dedication to Kitava`, `Molten Symbol`, `Internal Layer`) live on that Normal chest.
- **Blood Mage — `Crimson Power`:** Adds 100% of equipped Body Armour local Energy Shield as flat Maximum Life. A Life-based Blood Mage wants a pure high-ES Body Armour.
- **Invoker — `Lead me through Grace...`:** Grants +1 Spirit per 8 local ES and per 20 local Evasion on Body Armour, and **prevents gaining Spirit from equipment**. Spirit affixes on Amulet/Sceptre/Chest do nothing; Body Armour local EV/ES is the Spirit pool.
- **Lich — `Eternal Life` + `Soulless Form`:** While you have ES, Life cannot change (blocking ES bypass); `Soulless Form` removes inherent mana regen and grants 6% of max Life as mana regen/s.
- **Amazon — `Critical Strike`:** Excess chance to Hit past 100% converts into Critical Hit Chance (25% of excess). Accuracy past 100% hit chance is a crit stat, not waste.
- **Infiltrator — `Target: Cadigan's Forge`:** Scales max Runic Ward from Body Armour Armour/Evasion (+1 per 5) and ES (+2 per 5).
- **Acolyte of Chayula — `Chayula's Gift`:** Doubles Chaos Resistance and adds +10% max Chaos Res (caps at 85% with half the usual gear suffixes).
- **Tactician — `Polish That Gear`:** Grants Deflection Rating equal to 20% of Armour and Ailment Threshold from Evasion.
- **Ritualist — `Wildwood Persistence`:** Elemental damage also contributes to Bleeding magnitude.

## Build-defining uniques and PoE 2 conversion rules

- **PoE 2 conversion does not double-scale:** Once damage converts from type A to type B (for example Physical to Fire, or Fire spells to Chaos via `Blackflame Covenant`), modifiers to type A no longer scale the converted portion. Scale only the final damage type and shared tags (Spell/Attack/Area/Projectile).
- **Plaguefinger:** Makes **all damage from hits** contribute to Poison magnitude (and disables elemental ailments). Elemental flat damage and supports like `Elemental Armament` scale Poison on a Plaguefinger build.
- **Doryani's Prototype:** Sets nearby enemies' Lightning Resistance equal to yours and applies Armour to Lightning hits. Negative Lightning Resistance is a primary DPS multiplier; adding Lightning Resistance hurts damage.
- **Rathpith Globe:** Scales non-channelling spell damage and crit chance per 100 Maximum Life. Maximum Life becomes a primary DPS stat.
- **Cadiro's Gambit / Beira's Anguish / Nascent Hope / Rite of Passage:** Unique charms and quivers carry build-defining riders (ignite scaling off max Life, ES recharge start on hit, animal spirit buffs) that sheet DPS alone does not reflect.

## Reading sheet DPS blind spots

A low PoB DPS number on a high-level build does not automatically mean the build is weak:

- **Minion and Companion builds** (Spirit Walker, Knight, Disciple of Varashta, Shaman, Infernalist): check `minionDPS` and companion/djinn groups, not player `CombinedDPS`.
- **Meta / Trigger setups** (`Cast on Critical`, `Cast on Elemental Ailment`, `Cast on Minion Death`, `Ritual Cadence`): damage depends on energy generation and trigger rate, which PoB only partially estimates.
- **Utility / Combo main slots:** Some builds scale off a secondary detonator, herald explosion, or curse/ailment combo (`Essence Drain` + `Contagion`, `Herald of Chayula`, `Parry` setups). Call `skill_info` before dismissing any group.
- **Missing quest Spirit on imports:** Imported builds sometimes lack campaign quest Spirit (30/60/100 from Acts 1/3/5), making `spiritUnreserved` appear negative even when the in-game character is valid.

## Sources

- PoB Redux corpus: `corpus/poe2/conquerors-of-wraeclast/day-3` (484 builds >= L65) and `corpus/poe2/forbidden-rites/2026-09-17` (532 builds >= L65).
- PoE 2 1.0 passive tree: `trees/poe2/1_0/tree.json` (38 keystones and ascendancy notables).
- External game databases and guides: `https://poe2db.tw/us/` (Keystones, Deflection, Runic Ward, Nightguard, Uniques), `https://maxroll.gg/poe2/getting-started/damage-scaling`, `https://maxroll.gg/poe2/getting-started/defence-guide`, `https://mobalytics.gg/poe-2/guides`.
