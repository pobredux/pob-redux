# Archetypes and build interactions

How Path of Exile 1 builds actually work beyond "high DPS, capped resistances, and life". Written against 3.30 (Covens) and 3.29 (Allflame) from our PoE 1 corpus (336 Covens builds and 452 Allflame builds), PoB's 3.30 tree data, and `poedb.tw/us/`.

Always read `build_summary.identity` and `build_summary.identity.constraints` before advising. Nearly half of endgame PoE 1 ladder characters use Chaos Inoculation, Low Life, Hybrid, Mind Over Matter, or unique/ascendancy rule inversions that break naive life-and-res advice.

## Defensive shells

| Defensive shell | Core idea | Main gear & tree stats | Recovery match |
|---|---|---|---|
| **Life + Armour (+ Block/Endurance)** | Classic Marauder / Duelist / Templar shell. High physical max hit, often paired with max elemental resistances (80-90%) and physical-taken-as-elemental. | Life, Armour, Endurance Charges, Block or Fortification, 40-75% Chaos Resistance. | Life leech, Life regeneration, Life Flask, Recoup. |
| **Life + Evasion + 100% Spell Suppression** | Ranger / Shadow shell. Evasion avoids attacks; **100% Spell Suppression** halves all spell damage (treated as mandatory on Hardcore evasion builds). | Life, Evasion, Spell Suppression (cap at 100%), Ghost Dance (when hybrid ES), 40-75% Chaos Res. | Leech, Life on Hit, Life Flask, Ghost Shrouds. |
| **Chaos Inoculation (CI) + ES** | Sets Maximum Life to 1; **immune to Chaos Damage (NOT bleeding)**. Often paired with Armour + `Aegis Aurora` (30/56 CI builds in 3.30 use Armour!) or Evasion + `Ghost Dance`. | Pure ES (or Armour/ES, EV/ES) bases, flat + % ES, Intelligence, Stun/Ailment/Bleed immunity. Flat Life and Chaos Resistance do nothing. | `Zealot's Oath` (life regen -> ES), `Ghost Reaver` (ES leech), `Aegis Aurora` (ES on block), `Trickster: Soul Drinker`, or ES recharge (`Wicked Ward`). |
| **Low Life (Shavronne's / Ivory Tower / Petrified Blood)** | Reserves 50%+ of Life for extra auras and `Pain Attunement` (30% more spell damage). | ES pool (`Shavronne's Wrappings` or `The Ivory Tower` to stop Chaos bypassing ES) or `Petrified Blood` + recoup/leech. | ES recovery (`Zealot's Oath`, leech, recharge) or overleech. |
| **Mind Over Matter (+ Eldritch Battery or Archmage)** | 40% of damage taken from Mana before Life (50%+ with Hierophant / gear). | Unreserved Mana (or ES protecting Mana under EB), Mana regeneration, Mana recovery rate. | High Mana regeneration, Mana recoup, Arcane Cloak / Agnostic. |
| **Damage Shifting (Divine Flesh / Tempered by War / Cloak of Flame / Fourth Vow)** | Converts incoming physical or elemental hits into a single heavily mitigated type (Fire or Chaos). | Capped/overcapped target resistance (85-90% Fire or Chaos), Armour applies to Chaos (`Fourth Vow` / `Juggernaut: Unbreakable`). | High regen, recoup, or leech. |

Hardcore characters raise physical maximum hit in every ascendancy (median ~1.9x Softcore), cap Spell Suppression on evasion builds, and cap Chaos Resistance (73% at 40%+ vs 55% Softcore). Always inspect the weakest of the five `MaximumHitTaken` stats beside `TotalEHP`.

## Keystone interactions that change gear and skills

- **Chaos Inoculation + Zealot's Oath / Ghost Reaver / Shavronne's Revelation:**
  - PoE 1 CI does **not** grant bleed immunity; keep a bleed answer (flask, jewel, pantheon, or mastery).
  - With **Zealot's Oath** (taken by more than half of CI builds in the corpus), Life Regeneration is **not** dead — it is the build's ES recovery.
  - With **Ghost Reaver**, ES leech cap doubles, but **ES cannot recharge** (recharge rate and faster start mods are dead).
  - With **Shavronne's Revelation**, left vs. right ring slot changes whether Mana regen or ES recharge/regen is disabled.
- **Unwavering Stance** (#1 keystone in 3.30 Covens): Grants stun immunity, but **Cannot Evade enemy attacks**. Evasion mods and Jade flasks do nothing unless paired with **Iron Reflexes**.
- **Ghost Dance & Divine Shield:** Cap ES recovery at Evasion Rating (`Ghost Dance`) or Armour (`Divine Shield`). If maximum ES exceeds Evasion/Armour, recovery stalls.
- **Versatile Combatant:** Lowers attack and spell block caps by 10% (to 65% base), and grants +2% spell block per 1% overcapped attack block. Attack block past 65% is valuable.
- **Precise Technique:** 40% more Attack Damage if **Accuracy > Maximum Life**, Never Crit. Crit chance/multi are dead. On CI (Life = 1), always active. On Life builds, adding Life above Accuracy turns off the 40% more multiplier.
- **Elemental Overload:** 40% more Elemental Damage after a recent crit, but **crits deal no extra damage**. Critical Strike Multiplier is 100% dead.
- **Roiling Tempest / Bitter Frost / Voracious Flame / Avatar of Fire:** Restrict damage strictly to Lightning, Cold, or Fire. Flat added damage and supports of other elements do nothing.
- **Eldritch Battery:** In PoE 1, ES protects **Mana** instead of Life (it does NOT convert ES into Mana). Without Mind Over Matter, ES adds zero hit pool against damage — it only pays skill costs.
- **The Agnostic / Divine Flesh:** Removes or bypasses all Energy Shield. All ES lines are dead.
- **Supreme Ostentation** (Elegant Hubris timeless jewel): Ignores attribute requirements and removes inherent attribute bonuses. Attributes past zero do nothing unless explicitly scaled by another mod.
- **The Traitor** (Brutal Restraint): Generates flask charges per empty flask slot. Empty flask slots are intentional.

## Ascendancy and Bloodline rule-changers

- **Trickster — `Escape Artist`:** +4 Evasion per 1 ES on Helmet; +1 ES per 8 Evasion on Body Armour. Intentionally use a **pure ES Helmet** and **pure Evasion Body Armour**, not matched hybrid bases.
- **Trickster — `Polymath`:** 2% more damage and 1% Life/ES/Mana on kill per different Mastery type allocated. Taking diverse masteries is a primary multiplier.
- **Chieftain — `Tasalio, Cleansing Water` + `Valako, Storm's Embrace`:** Fire Resistance applies to Cold and Lightning Resistance at 50% value, and Maximum Fire Resistance applies to Maximum Cold and Lightning Resistance. Stack Fire Resistance and +max Fire Res to cap all three elements at 90%.
- **Juggernaut — `Undeniable` & `Unbreakable`:** Strength gives double Accuracy and Accuracy gives Attack Speed; Body Armour Armour is doubled and 15% applies to Chaos hits.
- **Warden — `Oath of the Maji` & `Intensifying Suffusion`:** Leaving specific armour slots with zero socketed gems grants huge bonuses; leaving flask slots empty boosts Tincture effect.
- **Aul Bloodline — `Precursor's Release`:** Empty-socket armour slots grant stun, ailment, action-speed, and crit immunity. Do not socket utility gems into those slots.
- **Delirious Bloodline — `That didn't happen!`:** Non-Cluster, non-Passage, non-Mycelium jewels in the passive tree have **no effect**. Regular and unique tree jewels are dead.
- **Inquisitor — `Instruments of Justice`:** Base Spell Crit Chance equals Main Hand Weapon Crit Chance (local weapon crit scales spells).
- **Elementalist — `Shaper of Flames`:** All damage can Ignite, and ignited enemies convert 40% of physical damage dealt to Fire.
- **Luminary:** Damage comes from a permanently hired Mercenary (`get_mercenary` / `set_mercenary`), so the player's own DPS sheet looks tiny even at level 100.

## Build-defining uniques and PoB blind spots

- **Ephemeral Edge** (16 CI builds in 3.30): Adds Lightning attack damage equal to a percentage of maximum Energy Shield. ES is both the primary defence and the primary weapon damage stat.
- **Whispers of Infinity** (11+ CI builds in 3.30): Skills cost Energy Shield instead of Mana/Life and gain flat Chaos attack damage per 100 max Mana.
- **Aegis Aurora** (22 builds in 3.30): Recovers ES equal to 2% of Armour on Block; pairs with CI + Armour + Block.
- **Doryani's Prototype:** Sets nearby enemies' Lightning Resistance equal to yours and applies Armour to Lightning hits. Negative Lightning Resistance (-200%) multiplies damage; raising Lightning Resistance hurts DPS.
- **Rathpith Globe:** Sacrifices Life to grant spell damage and crit chance per 100 max Life.
- **Vixen's Entrapment + Doedre's Scorn (Impending Doom):** Relies on curse limit, cast speed, and cooldown recovery breakpoints to overwrite and detonate Doom Blast. Never swap the gloves or drop curses based on single-gem DPS.
- **Arakaali's Fang / Chains of Command / Death's Oath:** Main damage comes from item-granted skills (`Raise Spiders`, animated weapons, `Death Aura`). The player's socketed attack (`Cyclone`, `Shield Charge`) is only a trigger or movement skill.
- **Kaom's Heart:** Has no sockets on Body Armour; the main 6-link moves to a two-handed weapon or pseudo-linked helmet/gloves.
- **Mageblood / Kalandra's Touch:** Mageblood makes leftmost 2-4 magic utility flasks permanent (so those builds often drop a Life Flask and solve resistances/armour/crit through flasks); Kalandra's Touch mirrors the opposite ring.

## Sources

- PoB Redux corpus: `corpus/poe1/covens/2026-11-25` (336 builds) and `corpus/poe1/allflame/2026-09-27` (452 builds).
- PoB PoE 1 3.30 tree data: `src-tauri/resources/pob1/TreeData/3_30/tree.json`.
- poedb: `https://poedb.tw/us/Keystone`, `https://poedb.tw/us/Whispers_of_Infinity`, `https://poedb.tw/us/Ephemeral_Edge`, `https://poedb.tw/us/Aegis_Aurora`, `https://poedb.tw/us/Doryanis_Prototype`, `https://poedb.tw/us/Shavronnes_Revelation`.
