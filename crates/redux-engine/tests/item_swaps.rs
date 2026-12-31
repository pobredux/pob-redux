use std::path::Path;
use std::sync::OnceLock;

use redux_calc::{CalcOutput, ItemChange, SwapBase};
use redux_core::{Game, NodeKind};
use redux_engine::ReduxEngine;

fn engine(game: Game) -> Option<&'static ReduxEngine> {
    static ENGINES: [OnceLock<Option<ReduxEngine>>; 2] = [OnceLock::new(), OnceLock::new()];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (at, tree, pob) = match game {
        Game::Poe1 => (0, "src-tauri/resources/pob1/TreeData/3_30/tree.json", "src-tauri/resources/pob1"),
        Game::Poe2 => (1, "trees/poe2/1_0/tree.json", "src-tauri/resources/pob"),
    };
    let bases = root.join(pob).join("Data/Bases");
    let boot = || bases.is_dir().then(|| ReduxEngine::boot_from_tree_and_bases(game, &root.join(tree), Some(&bases)).unwrap());
    ENGINES[at].get_or_init(boot).as_ref()
}

#[derive(Default)]
struct Setup<'a> {
    items: &'a [(&'a str, &'a str)],
    skills: &'a str,
    config: &'a str,
    nodes: Vec<u32>,
    main_group: u32,
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('\'', "&apos;")
}

fn xml(game: Game, setup: &Setup) -> String {
    let (root, class, class_id, version, target) = match game {
        Game::Poe1 => ("PathOfBuilding", "Scion", 0, "3_30", "3_0"),
        Game::Poe2 => ("PathOfBuilding2", "Warrior", 6, "1_0", "0_1"),
    };
    let (mut items, mut slots, mut sockets) = (String::new(), String::new(), String::new());
    for (at, (slot, raw)) in setup.items.iter().enumerate() {
        let id = at + 1;
        items += &format!("<Item id=\"{id}\">{}</Item>", escaped(raw));
        match slot.strip_prefix("Jewel ") {
            Some(node) => sockets += &format!("<Socket nodeId=\"{node}\" itemId=\"{id}\"/>"),
            None => slots += &format!("<Slot name=\"{slot}\" itemId=\"{id}\" active=\"true\"/>"),
        }
    }
    let nodes = setup.nodes.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
    format!(
        "<{root}><Build level=\"90\" className=\"{class}\" ascendClassName=\"None\" targetVersion=\"{target}\" mainSocketGroup=\"{}\"/>\
         <Skills activeSkillSet=\"1\"><SkillSet id=\"1\">{}</SkillSet></Skills>\
         <Items activeItemSet=\"1\">{items}<ItemSet id=\"1\" useSecondWeaponSet=\"false\">{slots}</ItemSet></Items>\
         <Tree activeSpec=\"1\"><Spec treeVersion=\"{version}\" classId=\"{class_id}\" ascendClassId=\"0\" clusterHashFormatVersion=\"2\" nodes=\"{nodes}\"><Sockets>{sockets}</Sockets></Spec></Tree>\
         <Config activeConfigSet=\"1\"><ConfigSet id=\"1\">{}</ConfigSet></Config></{root}>",
        setup.main_group.max(1),
        setup.skills,
        setup.config,
    )
}

fn group(source: &str, gems: &[(&str, &str)]) -> String {
    let gems: String = gems
        .iter()
        .map(|(id, name)| format!("<Gem skillId=\"{id}\" nameSpec=\"{name}\" level=\"20\" quality=\"0\" enabled=\"true\" count=\"1\" enableGlobal1=\"true\" enableGlobal2=\"true\"/>"))
        .collect();
    let source = if source.is_empty() { String::new() } else { format!("source=\"{source}\" slot=\"Amulet\"") };
    format!("<Skill enabled=\"true\" mainActiveSkill=\"1\" {source}>{gems}</Skill>")
}

struct Answer {
    before: CalcOutput,
    after: Result<CalcOutput, String>,
}

impl Answer {
    fn after(&self) -> &CalcOutput {
        self.after.as_ref().unwrap()
    }
}

fn swap(game: Game, setup: &Setup, slot: &str, item: Option<&str>) -> Option<Answer> {
    changed(game, setup, ItemChange::Replace { slot, item, edits: false })
}

fn changed(game: Game, setup: &Setup, change: ItemChange) -> Option<Answer> {
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let engine = engine(game)?;
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|held| held.into_inner());
    let before = engine.load_xml(&xml(game, setup)).unwrap();
    let after = engine.outputs_with(&[change], false).unwrap().remove(0);
    Some(Answer { before, after: after.map(|(_, out)| out).map_err(|e| e.to_string()) })
}

fn item(name: &str, base: &str, lines: &str) -> String {
    format!("Rarity: UNIQUE\n{name}\n{base}\nImplicits: 0\n{lines}")
}

fn checked(name: &str) -> String {
    format!("<Input name=\"{name}\" boolean=\"true\"/>")
}

const PURITY: (&str, &str) = ("PurityOfElements", "Purity of Elements");
const FIREBALL: (&str, &str) = ("Fireball", "Fireball");
const CLEAVE: (&str, &str) = ("Cleave", "Cleave");
const RUBY_FLASK: &str = "Rarity: NORMAL\nRuby Flask\nImplicits: 0";
const AXE: &str = "Rarity: NORMAL\nReaver Axe\nImplicits: 0";
const SHIELD: &str = "Rarity: NORMAL\nPinnacle Tower Shield\nArmour: 1000\nImplicits: 0";

#[test]
fn an_aura_leaves_with_the_item_that_grants_it() {
    let amulet = item("Pure Charm", "Onyx Amulet", "Grants Level 20 Purity of Elements Skill");
    let skills = group("", &[FIREBALL]) + &group("Item:1:Pure Charm, Onyx Amulet", &[PURITY]);
    let setup = Setup { items: &[("Amulet", &amulet)], skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe1, &setup, "Amulet", None) else { return };
    assert!(answer.before.fire_resist > answer.after().fire_resist + 10.0);
}

#[test]
fn an_edited_item_keeps_the_supports_of_its_skill() {
    let amulet = item("Pure Charm", "Onyx Amulet", "Grants Level 20 Purity of Elements Skill");
    let skills = group("", &[FIREBALL]) + &group("Item:1:Pure Charm, Onyx Amulet", &[PURITY, ("SupportGenerosity", "Generosity")]);
    let setup = Setup { items: &[("Amulet", &amulet)], skills: &skills, ..Default::default() };
    let Some(edited) = changed(Game::Poe1, &setup, ItemChange::Replace { slot: "Amulet", item: Some(&amulet), edits: true }) else { return };
    assert_eq!(edited.before.fire_resist, edited.after().fire_resist);
    let copy = swap(Game::Poe1, &setup, "Amulet", Some(&amulet)).unwrap();
    assert_ne!(copy.before.fire_resist, copy.after().fire_resist);
}

/// The skills PoB would add for a new item with this line.
fn granted(game: Game, line: &str) -> Option<Vec<String>> {
    let engine = engine(game)?;
    let build = redux_core::parse_build_xml(&xml(game, &Setup::default())).unwrap();
    let base = SwapBase::new(&build, Some(engine.tree()), Some(engine.bases()), engine.skills());
    let raw = item("New Band", "Two-Stone Ring", line);
    let change = ItemChange::Replace { slot: "Ring 1", item: Some(&raw), edits: false };
    let changed = base.with(change, Some(engine.tree()), Some(engine.bases()), engine.skills()).unwrap();
    let groups = &changed.active_skill_set_ref().unwrap().groups;
    Some(groups.iter().filter(|group| group.source.is_some()).map(|group| format!("{} {}", group.gems[0].skill_id, group.gems[0].level)).collect())
}

#[test]
fn a_new_poe1_item_grants_the_skills_its_lines_name() {
    for (line, skill) in [
        ("Trigger Level 25 Summon Phantasm Skill when you Consume a corpse", "TriggeredSummonGhostOnKill 25"),
        ("Socketed Gems are Supported by Level 30 Impending Doom", "DoomBlast 30"),
        ("20% chance to Curse Enemies with Vulnerability on Hit", "Vulnerability 1"),
    ] {
        let Some(granted) = granted(Game::Poe1, line) else { return };
        assert_eq!(granted, [skill], "{line}");
    }
    let sequence = "Trigger Level 20 Bone Offering, Flesh Offering, Spirit Offering every 5 seconds in sequence";
    assert!(granted(Game::Poe1, sequence).unwrap().is_empty());
}

#[test]
fn the_next_skill_takes_the_place_of_a_main_skill_that_leaves() {
    let amulet = item("Fire Charm", "Onyx Amulet", "Grants Level 20 Fireball Skill");
    let others = [("Arc", "Arc"), ("IceNova", "Ice Nova")].map(|gem| group("", &[gem]));
    let skills = group("Item:1:Fire Charm, Onyx Amulet", &[FIREBALL]) + &others.concat();
    let setup = Setup { items: &[("Amulet", &amulet)], skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe1, &setup, "Amulet", None) else { return };
    let arc = Setup { skills: &others[0], ..Default::default() };
    let arc = swap(Game::Poe1, &arc, "Amulet", None).unwrap().before;
    assert_ne!(answer.before.hit_dps, arc.hit_dps);
    assert_eq!(answer.after().hit_dps, arc.hit_dps);
}

#[test]
fn a_new_ring_brings_its_curse() {
    let skills = group("", &[FIREBALL]);
    let setup = Setup { skills: &skills, ..Default::default() };
    let ring = item("Hex Band", "Two-Stone Ring", "Curse Enemies with Flammability on Hit");
    let Some(answer) = swap(Game::Poe1, &setup, "Ring 1", Some(&ring)) else { return };
    assert!(answer.after().hit_dps > answer.before.hit_dps * 1.05);
}

#[test]
fn a_disabled_aura_gives_nothing() {
    let skills = group("", &[FIREBALL]) + &group("", &[PURITY]);
    let setup = Setup { skills: &skills, ..Default::default() };
    let ring = item("Lone Band", "Two-Stone Ring", "Aura Skills other than Determination are Disabled");
    let Some(answer) = swap(Game::Poe1, &setup, "Ring 1", Some(&ring)) else { return };
    assert!(answer.before.fire_resist > answer.after().fire_resist + 10.0);
}

#[test]
fn a_keystone_from_an_item_disables_no_aura() {
    let skills = group("", &[FIREBALL]) + &group("", &[PURITY]);
    let setup = Setup { skills: &skills, ..Default::default() };
    let ring = item("Lone Band", "Two-Stone Ring", "Lone Messenger");
    let Some(answer) = swap(Game::Poe1, &setup, "Ring 1", Some(&ring)) else { return };
    assert_eq!(answer.before.fire_resist, answer.after().fire_resist);
}

#[test]
fn a_magic_flask_also_counts_as_used_recently() {
    let ring = item("Ember Band", "Two-Stone Ring", "Gain 50% of Physical Damage as Extra Fire Damage if you've used a Ruby Flask Recently");
    let (skills, config) = (group("", &[CLEAVE]), checked("conditionUsedRubyFlaskRecently"));
    let items = [("Weapon 1", AXE), ("Ring 1", ring.as_str())];
    let setup = Setup { items: &items, skills: &skills, config: &config, ..Default::default() };
    let flask = "Rarity: MAGIC\nChemist's Ruby Flask of Craft\nImplicits: 0";
    let Some(answer) = swap(Game::Poe1, &setup, "Flask 1", Some(flask)) else { return };
    assert!(answer.after().hit_dps > answer.before.hit_dps * 1.2);
}

#[test]
fn a_flask_that_is_gone_was_not_used_recently() {
    let ring = item("Ember Band", "Two-Stone Ring", "Gain 50% of Physical Damage as Extra Fire Damage if you've used a Ruby Flask Recently");
    let (skills, config) = (group("", &[CLEAVE]), checked("conditionUsedRubyFlaskRecently"));
    let items = [("Weapon 1", AXE), ("Ring 1", ring.as_str()), ("Flask 1", RUBY_FLASK)];
    let setup = Setup { items: &items, skills: &skills, config: &config, ..Default::default() };
    let Some(answer) = swap(Game::Poe1, &setup, "Flask 1", None) else { return };
    assert!(answer.before.hit_dps > answer.after().hit_dps * 1.2);
}

#[test]
fn the_same_unique_flask_twice_counts_once() {
    let flask = |name: &str, more: u32| item(name, "Ruby Flask", &format!("+{more} to Strength during Effect"));
    let (weak, strong, other) = (flask("Twin Draught", 100), flask("Twin Draught", 150), flask("Other Draught", 150));
    let foil = strong.replace("UNIQUE", "RELIC");
    let config = checked("conditionUsingFlask");
    let skills = group("", &[FIREBALL]);
    let setup = Setup { items: &[("Flask 1", &weak), ("Flask 2", RUBY_FLASK)], skills: &skills, config: &config, ..Default::default() };
    let gained = |flask: &str| swap(Game::Poe1, &setup, "Flask 2", Some(flask)).map(|answer| answer.after().str_stat - answer.before.str_stat);
    let Some(twice) = gained(&strong) else { return };
    assert_eq!([twice, gained(&foil).unwrap(), gained(&other).unwrap()], [50.0, 50.0, 150.0]);
}

#[test]
fn only_a_blade_can_stand_in_for_an_energy_blade() {
    let skills = group("", &[FIREBALL]) + &group("", &[("EnergyBlade", "Energy Blade")]);
    let setup = Setup { skills: &skills, ..Default::default() };
    let Some(axe) = swap(Game::Poe1, &setup, "Weapon 1", Some(AXE)) else { return };
    assert!(axe.after.is_err());
    let sword = "Rarity: NORMAL\nJewelled Foil\nImplicits: 0";
    assert!(swap(Game::Poe1, &setup, "Weapon 1", Some(sword)).unwrap().after.is_ok());
}

#[test]
fn a_two_handed_weapon_empties_the_other_hand() {
    let skills = group("", &[FIREBALL]);
    let setup = Setup { items: &[("Weapon 1", AXE), ("Weapon 2", SHIELD)], skills: &skills, ..Default::default() };
    let bow = "Rarity: NORMAL\nThicket Bow\nImplicits: 0";
    let Some(answer) = swap(Game::Poe1, &setup, "Weapon 1", Some(bow)) else { return };
    assert!(answer.before.armour > 0.0);
    assert_eq!(answer.after().armour, 0.0);
    let other_set = swap(Game::Poe1, &setup, "Weapon 1 Swap", Some(bow)).unwrap();
    assert_eq!(other_set.after().armour, other_set.before.armour);
}

#[test]
fn a_quiver_leaves_with_the_bow() {
    let bow = "Rarity: NORMAL\nThicket Bow\nImplicits: 0";
    let quiver = item("Long Quiver", "Broadhead Arrow Quiver", "+500 to maximum Life");
    let skills = group("", &[FIREBALL]);
    let setup = Setup { items: &[("Weapon 1", bow), ("Weapon 2", &quiver)], skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe1, &setup, "Weapon 1", None) else { return };
    assert_eq!(answer.before.life - answer.after().life, 500.0);
}

#[test]
fn a_totem_skill_without_its_weapon_summons_no_totems() {
    let ring = item("Totem Band", "Two-Stone Ring", "+500 Armour per Summoned Totem");
    let skills = group("", &[("ShrapnelBallista", "Shrapnel Ballista")]);
    let bow = "Rarity: NORMAL\nThicket Bow\nImplicits: 0";
    let items = [("Weapon 1", bow), ("Ring 1", ring.as_str())];
    let setup = Setup { items: &items, skills: &skills, ..Default::default() };
    let wand = "Rarity: NORMAL\nImbued Wand\nImplicits: 0";
    let Some(answer) = swap(Game::Poe1, &setup, "Weapon 1", Some(wand)) else { return };
    assert!(answer.before.armour >= 500.0);
    assert_eq!(answer.after().armour, 0.0);

    let ring = item("Totem Band", "Iron Ring", "10% increased Armour and Evasion Rating per Summoned Totem in your Presence\n+1000 to Armour");
    let skills = group("", &[("SiegeBallistaPlayer", "Siege Ballista")]);
    let items = [("Weapon 1", "Rarity: NORMAL\nMakeshift Crossbow\nImplicits: 0"), ("Ring 1", ring.as_str())];
    let setup = Setup { items: &items, skills: &skills, ..Default::default() };
    let answer = swap(Game::Poe2, &setup, "Weapon 1", Some("Rarity: NORMAL\nLeaden Greathammer\nImplicits: 0")).unwrap();
    assert!(answer.before.armour >= 1100.0);
    assert_eq!(answer.after().armour, 1000.0);
}

#[test]
fn mana_gained_as_armour_counts_the_energy_shield_that_discipline_turned_into_mana() {
    let ring = item("Still Band", "Iron Ring", "Eldritch Battery");
    let skills = group("", &[("FireballPlayer", "Fireball")]) + &group("", &[("DisciplinePlayer", "Discipline")]);
    let setup = Setup { items: &[("Ring 1", &ring)], skills: &skills, ..Default::default() };
    let belt = item("Wave Cord", "Rawhide Belt", "Gain 40% of Maximum Mana as Armour");
    let Some(answer) = swap(Game::Poe2, &setup, "Belt", Some(&belt)) else { return };
    let (armour, mana) = (answer.after().armour - answer.before.armour, answer.after().mana);
    assert!((armour - 0.4 * mana).abs() <= 1.0, "{armour} armour from {mana} mana");
    assert_eq!(answer.after().energy_shield, 0.0);
}

#[test]
fn nightblade_needs_a_claw_or_dagger_to_grant_elusive() {
    let skills = group("", &[("DoubleStrike", "Double Strike"), ("SupportNightblade", "Nightblade")]);
    let config = checked("buffElusive");
    let claw = "Rarity: NORMAL\nGemini Claw\nImplicits: 0";
    let setup = Setup { items: &[("Weapon 1", claw)], skills: &skills, config: &config, ..Default::default() };
    let Some(answer) = swap(Game::Poe1, &setup, "Weapon 1", Some(AXE)) else { return };
    assert!(answer.before.movement_speed_mod > 1.0);
    assert_eq!(answer.after().movement_speed_mod, 1.0);
}

#[test]
fn two_timeless_jewels_far_apart_both_conquer() {
    let Some(engine) = engine(Game::Poe1) else { return };
    let tree = engine.tree();
    let sockets: Vec<u32> = tree.nodes().iter().filter(|n| n.kind == NodeKind::Socket && n.expansion_jewel.is_none()).map(|n| n.id).collect();
    let life_around = |socket: u32| -> Vec<u32> {
        let near = |id: u32| tree.node_distance(id, socket).is_some_and(|apart| apart <= 1800.0);
        let small = tree.nodes().iter().filter(|n| n.kind == NodeKind::Normal && n.ascendancy.is_none() && near(n.id));
        small.filter(|n| n.stats.iter().any(|line| line.ends_with("increased maximum Life"))).map(|n| n.id).collect()
    };
    let apart = |a: u32, b: u32| tree.node_distance(a, b).unwrap_or_default();
    let pairs = sockets.iter().flat_map(|&a| sockets.iter().map(move |&b| (a, b)));
    let (first, second) = pairs.filter(|&(a, b)| a < b && !life_around(b).is_empty() && apart(a, b) > 3600.0).min().unwrap();
    let life = life_around(second);
    let jewel = "Rarity: UNIQUE\nElegant Hubris\nTimeless Jewel\nLimited to: 1 Historic\nRadius: Large\nImplicits: 0\n\
                 Commissioned 100000 coins to commemorate Cadiro\nPassives in radius are Conquered by the Eternal Empire\nHistoric";
    let skills = group("", &[FIREBALL]);
    let worn = format!("Jewel {first}");
    let nodes = |more: &[u32]| [first, second].into_iter().chain(more.iter().copied()).collect::<Vec<_>>();
    let slot = format!("Jewel {second}");
    let both = [(worn.as_str(), jewel), (slot.as_str(), jewel)];
    let with_life = Setup { items: &both, skills: &skills, nodes: nodes(&life), ..Default::default() };
    let without = Setup { items: &both, skills: &skills, nodes: nodes(&[]), ..Default::default() };
    let [with_life, without] = [with_life, without].map(|setup| swap(Game::Poe1, &setup, "Boots", None).unwrap().before.life);
    assert_eq!(with_life, without);
}

#[test]
fn a_timeless_jewel_that_overlaps_another_is_left_to_pob() {
    let Some(engine) = engine(Game::Poe1) else { return };
    let tree = engine.tree();
    let sockets: Vec<u32> = tree.nodes().iter().filter(|n| n.kind == NodeKind::Socket && n.expansion_jewel.is_none()).map(|n| n.id).collect();
    let pairs = sockets.iter().flat_map(|&a| sockets.iter().map(move |&b| (a, b)));
    let (first, second) = pairs.filter(|&(a, b)| a < b && tree.node_distance(a, b).is_some_and(|apart| apart < 3000.0)).min().unwrap();
    let jewel = "Rarity: UNIQUE\nElegant Hubris\nTimeless Jewel\nRadius: Large\nImplicits: 0\n\
                 Commissioned 100000 coins to commemorate Cadiro\nPassives in radius are Conquered by the Eternal Empire\nHistoric";
    let (worn, slot, skills) = (format!("Jewel {first}"), format!("Jewel {second}"), group("", &[FIREBALL]));
    let setup = Setup { items: &[(&worn, jewel)], skills: &skills, nodes: vec![first, second], ..Default::default() };
    assert!(swap(Game::Poe1, &setup, &slot, Some(jewel)).unwrap().after.is_err());
}

#[test]
fn a_new_ring_brings_its_poe2_skill() {
    let skills = group("", &[("FireballPlayer", "Fireball")]);
    let setup = Setup { skills: &skills, ..Default::default() };
    let ring = item("Clear Band", "Iron Ring", "+500 to Intelligence\nGrants Skill: Level 20 Purity of Fire");
    let Some(answer) = swap(Game::Poe2, &setup, "Ring 1", Some(&ring)) else { return };
    assert!(answer.after().fire_resist > answer.before.fire_resist);
}

#[test]
fn the_first_slot_decides_which_tincture_is_in_use() {
    let tincture = |lines: &str| format!("Rarity: MAGIC\nPrismatic Tincture\nImplicits: 1\n{lines}");
    let weak = tincture("1% increased Elemental Damage with Melee Weapons");
    let strong = tincture("500% increased Elemental Damage with Melee Weapons");
    let ring = item("Ember Band", "Two-Stone Ring", "Adds 100 to 100 Fire Damage to Attacks");
    let skills = group("", &[CLEAVE]);
    for first in 1..5 {
        let (low, high) = (format!("Flask {first}"), format!("Flask {}", first + 1));
        let damage = |worn: &[(&str, &str)]| {
            let items: Vec<_> = [("Weapon 1", AXE), ("Ring 1", ring.as_str())].into_iter().chain(worn.iter().copied()).collect();
            let setup = Setup { items: &items, skills: &skills, ..Default::default() };
            swap(Game::Poe1, &setup, "Boots", None).map(|answer| answer.before.hit_dps)
        };
        let Some(alone) = damage(&[(&low, &weak)]) else { return };
        assert_eq!(damage(&[(&low, &weak), (&high, &strong)]), Some(alone), "{low}");
        assert!(damage(&[(&high, &strong)]) > Some(alone));
    }
}

#[test]
fn a_poe2_skill_line_without_a_level_grants_level_one() {
    let aura = group("Item:1:Clear Band, Iron Ring", &[("PurityOfFirePlayer", "Purity of Fire")]).replace("Amulet", "Ring 1");
    let skills = group("", &[("FireballPlayer", "Fireball")]) + &aura.replace("level=\"20\"", "level=\"1\"");
    let ring = item("Clear Band", "Iron Ring", "+500 to Intelligence\nGrants Skill: Level 20 Purity of Fire\nGrants Skill: Purity of Fire");
    let setup = Setup { items: &[("Ring 1", &ring)], skills: &skills, ..Default::default() };
    let Some(same) = swap(Game::Poe2, &setup, "Ring 1", Some(&ring)) else { return };
    assert_eq!(same.before.fire_resist, same.after().fire_resist);
    let bare = Setup { skills: &group("", &[("FireballPlayer", "Fireball")]), ..Default::default() };
    assert_eq!(swap(Game::Poe2, &bare, "Ring 1", Some(&ring)).unwrap().after().fire_resist, same.before.fire_resist);
    let strong = item("Clear Band", "Iron Ring", "+500 to Intelligence\nGrants Skill: Level 20 Purity of Fire");
    assert!(swap(Game::Poe2, &bare, "Ring 1", Some(&strong)).unwrap().after().fire_resist > same.before.fire_resist);
}

#[test]
fn a_triggered_poe2_skill_without_its_weapon_is_left_to_pob() {
    let staff = "Rarity: NORMAL\nWrapped Quarterstaff\nImplicits: 0";
    let outcome = |skill: (&str, &str)| {
        let skills = group("", &[skill]);
        let setup = Setup { items: &[("Weapon 1", staff)], skills: &skills, ..Default::default() };
        swap(Game::Poe2, &setup, "Weapon 1", None).map(|answer| answer.after.is_ok())
    };
    let Some(fireball) = outcome(("FireballPlayer", "Fireball")) else { return };
    assert!(fireball);
    assert_eq!(outcome(("ElementalExpressionTriggeredPlayer", "Elemental Expression")), Some(false));
}

#[test]
fn a_weapon_skill_that_needs_a_shield_also_needs_its_weapon() {
    let skills = group("", &[("Eviscerate", "Eviscerate")]);
    let setup = Setup { items: &[("Weapon 1", AXE), ("Weapon 2", SHIELD)], skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe1, &setup, "Weapon 1", None) else { return };
    assert!(answer.before.combined_dps > 0.0);
    assert_eq!(answer.after().combined_dps, 0.0);
}

#[test]
fn spells_that_crit_like_the_main_hand_do_not_crit_without_one() {
    let ring = item("Sharp Band", "Two-Stone Ring", "Base Spell Critical Strike Chance of Spells is equal to that of Main Hand Weapon");
    let skills = group("", &[FIREBALL]);
    let setup = Setup { items: &[("Weapon 1", AXE), ("Ring 1", &ring)], skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe1, &setup, "Weapon 1", None) else { return };
    assert!(answer.before.crit_chance > 0.0);
    assert_eq!(answer.after().crit_chance, 0.0);
}

fn socketed(slot: &str, level: u32, gems: &[(&str, &str)]) -> String {
    group("", gems).replace("mainActiveSkill=\"1\" ", &format!("mainActiveSkill=\"1\" slot=\"{slot}\" ")).replace("level=\"20\"", &format!("level=\"{level}\""))
}

#[test]
fn low_mana_comes_from_what_is_reserved() {
    let ring = item("Quick Band", "Iron Ring", "100% increased Attack Speed while not on Low Mana");
    let speeds = |skills: &str| {
        let setup = Setup { items: &[("Weapon 1", AXE), ("Ring 1", &ring)], skills, ..Default::default() };
        swap(Game::Poe1, &setup, "Ring 1", None).map(|answer| (answer.before.speed, answer.after().speed))
    };
    let Some((with_ring, without)) = speeds(&group("", &[CLEAVE])) else { return };
    assert!(with_ring > without * 1.5);
    let (with_ring, without) = speeds(&(group("", &[CLEAVE]) + &group("", &[PURITY]))).unwrap();
    assert_eq!(with_ring, without);
}

#[test]
fn only_the_named_damage_type_bypasses_energy_shield() {
    let shield = item("Blue Band", "Iron Ring", "+2000 to maximum Energy Shield");
    let leak = item("Leaky Band", "Iron Ring", "Physical Damage taken bypasses Energy Shield");
    let skills = group("", &[FIREBALL]);
    let setup = Setup { items: &[("Ring 1", &shield), ("Ring 2", &leak)], skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe1, &setup, "Ring 2", None) else { return };
    assert_eq!(answer.before.fire_max_hit, answer.after().fire_max_hit);
    assert!(answer.before.physical_max_hit < answer.after().physical_max_hit);
}

#[test]
fn a_cost_multiplier_for_socketed_skills_counts_for_mana_cost() {
    let helmet = item("Dear Crown", "Iron Hat", "Socketed Skill Gems get a 80% Cost & Reservation Multiplier");
    let skills = socketed("Helmet", 20, &[FIREBALL]);
    let setup = Setup { items: &[("Helmet", &helmet)], skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe1, &setup, "Helmet", None) else { return };
    assert!(answer.before.mana_cost < answer.after().mana_cost);
}

#[test]
fn an_item_skill_rises_to_the_level_the_attributes_allow() {
    let amulet = item("Clear Charm", "Crimson Amulet", "Grants Skill: Level 20 Purity of Fire");
    let own = group("Item:1:Clear Charm, Crimson Amulet", &[("PurityOfFirePlayer", "Purity of Fire")]);
    let skills = group("", &[("FireballPlayer", "Fireball")]) + &own.replace("level=\"20\"", "level=\"1\"");
    let setup = Setup { items: &[("Amulet", &amulet)], skills: &skills, ..Default::default() };
    let ring = item("Wise Band", "Iron Ring", "+500 to Strength\n+500 to Intelligence");
    let Some(answer) = swap(Game::Poe2, &setup, "Ring 1", Some(&ring)) else { return };
    assert!(answer.after().fire_resist > answer.before.fire_resist);
}

const UNDYING_HATE: &str = "Rarity: UNIQUE\nUndying Hate\nTimeless Jewel\nRadius: Very Large\nImplicits: 0\n\
     Glorifying the defilement of 6226 souls in tribute to Amanamu\nPassives in radius are Conquered by the Abyssals\nHistoric";

/// The passives from the class start to `targets`.
fn joined(targets: &[u32]) -> Vec<u32> {
    joined_in(Game::Poe2, 6, targets)
}

fn joined_in(game: Game, class: u32, targets: &[u32]) -> Vec<u32> {
    let tree = engine(game).unwrap().tree();
    let start = tree.class_start(class).unwrap();
    let mut taken = [start].into_iter().collect();
    for &target in targets {
        let path = tree.shortest_path(&taken, tree.idx(target).unwrap()).unwrap();
        taken.extend(path);
    }
    taken.into_iter().map(|index| tree.node(index).id).collect()
}

fn poe2_keystone(name: &str) -> Option<u32> {
    let mut nodes = engine(Game::Poe2)?.tree().nodes().iter();
    nodes.find(|n| n.kind == NodeKind::Keystone && n.name == name).map(|n| n.id)
}

#[test]
fn a_timeless_jewel_takes_the_keystone_that_made_room_for_a_wand() {
    let Some(archery) = poe2_keystone("Arcane Archery") else { return };
    let tree = engine(Game::Poe2).unwrap().tree();
    let near = |n: &&redux_core::Node| n.kind == NodeKind::Socket && tree.node_distance(n.id, archery).is_some_and(|apart| apart < 1200.0);
    let socket = tree.nodes().iter().find(near).unwrap().id;
    let (slot, nodes) = (format!("Jewel {socket}"), joined(&[archery, socket]));
    let bow = "Rarity: NORMAL\nCrude Bow\nImplicits: 0";
    let wand = item("Calm Branch", "Withered Wand", "+1000 to maximum Life");
    let skills = group("", &[("FireballPlayer", "Fireball")]);
    let after = |items: &[(&str, &str)]| {
        let setup = Setup { items, skills: &skills, nodes: nodes.clone(), ..Default::default() };
        swap(Game::Poe2, &setup, &slot, Some(UNDYING_HATE)).unwrap()
    };
    let off_hand = after(&[("Weapon 1", bow), ("Weapon 2", &wand)]);
    assert!(off_hand.before.life > off_hand.after().life + 400.0);
    // Without the keystone the wand also gives its whole bonus.
    let main_hand = after(&[("Weapon 1", &wand)]);
    assert!(main_hand.after().life > main_hand.before.life + 400.0);
}

#[test]
fn an_item_that_lets_a_large_weapon_fit_one_hand_keeps_the_off_hand() {
    let Some(engine) = engine(Game::Poe2) else { return };
    let tree = engine.tree();
    let start = [tree.class_start(6).unwrap()].into_iter().collect();
    let sockets = tree.nodes().iter().filter(|n| n.kind == NodeKind::Socket);
    let socket = sockets.filter_map(|n| Some((tree.shortest_path(&start, tree.idx(n.id)?)?.len(), n.id))).min().unwrap().1;
    let slot = format!("Jewel {socket}");
    let hammer = "Rarity: NORMAL\nLeaden Greathammer\nImplicits: 0";
    let shield = item("Calm Wall", "Splintered Tower Shield", "+1000 to maximum Life");
    let crown = item("Broad Crown", "Rusted Greathelm", "You can wield Two-Handed Axes, Maces and Swords in one hand");
    let jewel = item("Broad Heart", "Diamond", "Giant's Blood");
    let life_lost = |giver: &[(&str, &str)]| {
        let items: Vec<_> = [("Weapon 1", hammer), ("Weapon 2", &*shield)].iter().chain(giver).copied().collect();
        let setup = Setup { items: &items, skills: &group("", &[("FireballPlayer", "Fireball")]), nodes: joined(&[socket]), ..Default::default() };
        let answer = swap(Game::Poe2, &setup, "Weapon 1", Some(hammer)).unwrap();
        answer.before.life - answer.after().life
    };
    assert!(life_lost(&[]) > 900.0);
    assert_eq!(life_lost(&[("Helmet", &crown)]), 0.0);
    assert_eq!(life_lost(&[(&slot, &jewel)]), 0.0);
}

#[test]
fn abyssal_wasting_on_hit_needs_a_main_skill_that_hits() {
    let ring = item("Deep Grip", "Iron Ring", "+3000 to Evasion Rating\nInflict Abyssal Wasting on Hit\nTargets affected by Abyssal Wasting you inflict are Blinded");
    let plain = item("Plain Grip", "Iron Ring", "+3000 to Evasion Rating");
    let gained = |skill: (&str, &str)| {
        let setup = Setup { items: &[("Ring 1", &plain)], skills: &group("", &[skill]), ..Default::default() };
        let answer = swap(Game::Poe2, &setup, "Ring 1", Some(&ring))?;
        Some(answer.after().evade_chance - answer.before.evade_chance)
    };
    let Some(fireball) = gained(("FireballPlayer", "Fireball")) else { return };
    assert!(fireball > 1.0);
    assert_eq!(gained(("SummonSpectrePlayer", "Spectre")), Some(0.0));
}

#[test]
fn a_second_from_nothing_keeps_the_passives_of_the_first() {
    let (Some(conduit), Some(inoculation)) = (poe2_keystone("Conduit"), poe2_keystone("Chaos Inoculation")) else { return };
    let tree = engine(Game::Poe2).unwrap().tree();
    let jewel = |name: &str| {
        format!("Rarity: UNIQUE\nFrom Nothing\nDiamond\nLimited to: 1\nRadius: Small\nImplicits: 0\nPassives in Radius of {name} can be Allocated\nwithout being connected to your tree")
    };
    let start = [tree.class_start_by_name("Warrior").unwrap()].into_iter().collect();
    let away = |n: &redux_core::Node| tree.shortest_path(&start, tree.idx(n.id)?).map(|path| (path.len(), n.id));
    let mut sockets: Vec<(usize, u32)> = tree.nodes().iter().filter(|n| n.kind == NodeKind::Socket).filter_map(away).collect();
    sockets.sort_unstable();
    let (first, second) = (sockets[0].1.min(sockets[1].1), sockets[0].1.max(sockets[1].1));
    let gives_attributes = |n: &&redux_core::Node| {
        let close = |to: u32| tree.node_distance(n.id, to).is_some_and(|apart| apart <= 840.0);
        close(conduit) && !close(inoculation) && n.stats.iter().any(|line| line.ends_with("to Intelligence"))
    };
    let Some(free) = tree.nodes().iter().find(gives_attributes) else { panic!("no such passive {:?} {:?}", tree.node_distance(16466, conduit), tree.node_distance(16466, inoculation)) };
    let nodes = joined(&[first, second]).into_iter().chain([free.id]).collect();
    let (worn, slot) = (format!("Jewel {second}"), format!("Jewel {first}"));
    let (own, new) = (jewel("Conduit"), jewel("Chaos Inoculation"));
    let skills = group("", &[("FireballPlayer", "Fireball")]);
    let setup = Setup { items: &[(&worn, &own)], skills: &skills, nodes, ..Default::default() };
    let answer = swap(Game::Poe2, &setup, &slot, Some(&new)).unwrap();
    assert_eq!(answer.before.int_stat, answer.after().int_stat);
    let alone = swap(Game::Poe2, &setup, &worn, None).unwrap();
    assert!(alone.after().int_stat < alone.before.int_stat);
}

#[test]
fn a_character_that_cannot_block_attacks_blocks_no_projectiles() {
    let ring = item("Watchful Band", "Iron Ring", "+40% chance to Block Projectile Attack Damage");
    let amulet = item("Open Charm", "Onyx Amulet", "Cannot Block Attack Damage");
    let skills = group("", &[FIREBALL]);
    let ehp = |items: &[(&str, &str)]| {
        let setup = Setup { items, skills: &skills, ..Default::default() };
        swap(Game::Poe1, &setup, "Ring 1", Some(&ring)).map(|answer| (answer.before.total_ehp, answer.after().total_ehp))
    };
    let Some((before, after)) = ehp(&[]) else { return };
    assert!(after > before);
    let (before, after) = ehp(&[("Amulet", &amulet)]).unwrap();
    assert_eq!(after, before);
}

#[test]
fn life_that_needs_no_life_on_other_items_goes_when_a_swap_adds_some() {
    let body = item("Hungry Plate", "Majestic Plate", "Recover 1% of Life on Kill\n+1000 to maximum Life if there are no Life Modifiers on other Equipped Items");
    let skills = group("", &[FIREBALL]);
    let setup = Setup { items: &[("Body Armour", &body)], skills: &skills, ..Default::default() };
    let gained = |line: &str| {
        let ring = item("Plain Band", "Iron Ring", line);
        swap(Game::Poe1, &setup, "Ring 1", Some(&ring)).map(|answer| answer.after().life - answer.before.life)
    };
    let Some(other) = gained("+10 to maximum Mana") else { return };
    assert_eq!(other, 0.0);
    assert_eq!(gained("+100 to maximum Life"), Some(-900.0));
}

#[test]
fn an_empty_main_hand_strikes_beside_the_weapon_in_the_off_hand() {
    let claw = item("Quick Fang", "Imperial Claw", "Adds 100 to 100 Physical Damage");
    let skills = group("", &[("Cyclone", "Cyclone")]);
    let without_main = |off: &[(&str, &str)]| {
        let mut items = vec![("Weapon 1", claw.as_str())];
        items.extend(off);
        let setup = Setup { items: &items, skills: &skills, ..Default::default() };
        swap(Game::Poe1, &setup, "Weapon 1", None).map(|answer| answer.after().average_hit)
    };
    let Some(unarmed) = without_main(&[]) else { return };
    let both = without_main(&[("Weapon 2", &claw)]).unwrap();
    assert!(unarmed > 0.0 && both > unarmed * 5.0, "{unarmed} {both}");
}

#[test]
fn a_keystone_from_the_tree_and_from_an_item_counts_once() {
    const VERSATILE_COMBATANT: u32 = 50679;
    let shield = item("Sure Wall", "Pinnacle Tower Shield", "+200% Chance to Block Attack Damage");
    let ring = item("Broad Band", "Iron Ring", "Versatile Combatant");
    let skills = group("", &[FIREBALL]);
    let block = |nodes: Vec<u32>| {
        let setup = Setup { items: &[("Weapon 2", &shield)], skills: &skills, nodes, ..Default::default() };
        swap(Game::Poe1, &setup, "Ring 1", Some(&ring)).map(|answer| (answer.before.block_chance, answer.after().block_chance))
    };
    let Some((without, from_item)) = block(vec![]) else { return };
    assert_eq!(from_item, without - 10.0);
    assert_eq!(block(vec![VERSATILE_COMBATANT]), Some((from_item, from_item)));
}

#[test]
fn a_line_for_the_off_hand_does_nothing_in_the_main_hand() {
    let dagger = item("Warding Fang", "Imperial Claw", "+38% Chance to Block Spell Damage while in Off Hand");
    let skills = group("", &[FIREBALL]);
    let setup = Setup { items: &[("Weapon 1", AXE)], skills: &skills, ..Default::default() };
    let block = |slot: &str| swap(Game::Poe1, &setup, slot, Some(&dagger)).map(|answer| answer.after().spell_block_chance);
    let Some(off_hand) = block("Weapon 2") else { return };
    assert_eq!((off_hand, block("Weapon 1")), (38.0, Some(0.0)));
}

#[test]
fn a_tincture_without_mana_to_burn_gives_no_rage() {
    let tincture = "Rarity: MAGIC\nPrismatic Tincture\nImplicits: 0\nGain 5 Rage on Melee Weapon Hit";
    let ring = item("Heavy Band", "Iron Ring", "1000% increased Mana Reservation Efficiency of Skills");
    let skills = group("", &[CLEAVE]) + &group("", &[PURITY]) + &group("", &[("Determination", "Determination")]);
    let config = "<Input name=\"multiplierRage\" number=\"30\"/>";
    let setup = Setup { items: &[("Weapon 1", AXE), ("Flask 1", tincture), ("Ring 1", &ring)], skills: &skills, config, ..Default::default() };
    let Some(answer) = swap(Game::Poe1, &setup, "Ring 1", None) else { return };
    assert!(answer.before.hit_dps > answer.after().hit_dps, "{} {}", answer.before.hit_dps, answer.after().hit_dps);
}

#[test]
fn a_totem_skill_without_its_weapon_guards_no_life() {
    let ring = item("Totem Band", "Iron Ring", "50% of Damage from Hits is taken from your nearest Totem's Life before you");
    let skills = group("", &[("ShrapnelBallista", "Shrapnel Ballista")]);
    let bow = "Rarity: NORMAL\nThicket Bow\nImplicits: 0";
    let config = checked("conditionHaveTotem");
    let setup = Setup { items: &[("Weapon 1", bow), ("Ring 1", &ring)], skills: &skills, config: &config, ..Default::default() };
    let wand = "Rarity: NORMAL\nImbued Wand\nImplicits: 0";
    let Some(answer) = swap(Game::Poe1, &setup, "Weapon 1", Some(wand)) else { return };
    assert!(answer.before.fire_max_hit > answer.after().fire_max_hit);
}

#[test]
fn a_minion_skill_that_strikes_needs_its_weapon() {
    let skills = group("", &[("DominatingBlow", "Dominating Blow")]);
    let setup = Setup { items: &[("Weapon 1", AXE)], skills: &skills, ..Default::default() };
    let wand = "Rarity: NORMAL\nImbued Wand\nImplicits: 0";
    let Some(answer) = swap(Game::Poe1, &setup, "Weapon 1", Some(wand)) else { return };
    assert!(answer.before.hit_dps > 0.0);
    assert_eq!(answer.after().hit_dps, 0.0);
}

#[test]
fn a_skill_cast_on_death_shows_one_hit() {
    let helmet = item("Last Crown", "Iron Hat", "Socketed Gems are Supported by Level 20 Cast on Death");
    let skills = socketed("Helmet", 20, &[FIREBALL]);
    let setup = Setup { skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe1, &setup, "Helmet", Some(&helmet)) else { return };
    let after = answer.after();
    assert!(after.speed < 0.001 && after.hit_dps < 1.0);
    assert!(after.combined_dps >= after.average_hit && after.average_hit > 0.0);
}

#[test]
fn damage_added_to_auras_reaches_enemies_that_share_them() {
    let shared = item("Open Band", "Iron Ring", "Auras from your Skills which affect Allies also affect Enemies");
    let ring = item("Loud Band", "Iron Ring", "Auras from your Skills grant 50% increased Damage to you and Allies");
    let skills = group("", &[FIREBALL]) + &group("", &[("Clarity", "Clarity")]);
    let hit = |items: &[(&str, &str)]| {
        let setup = Setup { items, skills: &skills, ..Default::default() };
        swap(Game::Poe1, &setup, "Ring 1", Some(&ring)).map(|answer| (answer.before.fire_max_hit, answer.after().fire_max_hit))
    };
    let Some((before, after)) = hit(&[]) else { return };
    assert_eq!(before, after);
    let (before, after) = hit(&[("Ring 2", &shared)]).unwrap();
    assert!(after < before);
}

#[test]
fn a_mastery_leads_to_no_other_passive() {
    let [socket, divine_fury, mastery, divine_judgement] = [26196, 44347, 44298, 13164];
    let jewel = "Rarity: UNIQUE\nThread of Hope\nCrimson Jewel\nRadius: Variable\nImplicits: 0\nOnly affects Passives in Large Ring\n\
                 Passive Skills in Radius can be Allocated without being connected to your tree";
    if engine(Game::Poe1).is_none() {
        return;
    }
    let mut nodes = joined_in(Game::Poe1, 0, &[socket, divine_judgement]);
    assert!(!nodes.contains(&divine_fury));
    nodes.push(mastery);
    let damage = |nodes: Vec<u32>| {
        let slot = format!("Jewel {socket}");
        let setup = Setup { items: &[("Weapon 1", AXE), (&slot, jewel)], skills: &group("", &[CLEAVE]), nodes, ..Default::default() };
        let answer = swap(Game::Poe1, &setup, &slot, None).unwrap();
        (answer.before.hit_dps, answer.after().hit_dps)
    };
    let (without, unchanged) = damage(nodes.clone());
    assert_eq!(without, unchanged);
    nodes.push(divine_fury);
    let (with, after) = damage(nodes);
    assert!(with > without);
    assert_eq!(after, without);
}

#[test]
fn a_punch_follows_the_attack_of_a_weapon_that_leaves() {
    let sword = item("Broad Edge", "Shortsword", "Adds 10 to 10 Physical Damage");
    let skills = group("", &[("Melee1HSwordPlayer", "Sword Slash")]) + &group("", &[("FireballPlayer", "Fireball")]);
    let setup = Setup { items: &[("Weapon 1", &sword)], skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe2, &setup, "Weapon 1", None) else { return };
    let fireball = Setup { skills: &group("", &[("FireballPlayer", "Fireball")]), ..Default::default() };
    let fireball = swap(Game::Poe2, &fireball, "Boots", None).unwrap().before;
    assert!(answer.before.hit_dps > 0.0);
    assert_eq!(answer.after().hit_dps, fireball.hit_dps);
    let alone = Setup { items: &[("Weapon 1", &sword)], skills: &group("", &[("Melee1HSwordPlayer", "Sword Slash")]), ..Default::default() };
    assert!(swap(Game::Poe2, &alone, "Weapon 1", None).unwrap().after().hit_dps > 0.0);
}

#[test]
fn a_trap_tool_keeps_the_attack_its_own_line_grants() {
    let trap = "Rarity: NORMAL\nJaw Trap\nImplicits: 1\nGrants Skill: Shrapnel Trap";
    let skills = group("", &[("ShrapnelTrapThrowPlayer", "Shrapnel Trap")]);
    let setup = Setup { items: &[("Weapon 1", trap)], skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe2, &setup, "Boots", None) else { return };
    assert!(answer.before.hit_dps > 0.0);
    assert_eq!(answer.after().hit_dps, answer.before.hit_dps);
}

#[test]
fn a_shield_alone_in_the_third_weapon_set_keeps_its_skill() {
    let shield = |armour: u32| item("Sure Wall", "Splintered Tower Shield", &format!("+{armour} to Armour"));
    let (second, third) = (shield(100), shield(5000));
    let block = |slot: &str| group("", &[("ShieldBlockPlayer", "Raise Shield")]).replace("mainActiveSkill=\"1\" ", &format!("mainActiveSkill=\"1\" source=\"Default Attack\" slot=\"{slot}\" "));
    let skills = block("Weapon 2 Swap").replace("source=", "set1=\"false\" set3=\"false\" source=")
        + &block("Weapon 2 Set 3").replace("source=", "set1=\"false\" set2=\"false\" set3=\"true\" source=");
    let setup = Setup { items: &[("Weapon 2 Swap", &second), ("Weapon 2 Set 3", &third)], skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe2, &setup, "Weapon 2 Swap", None) else { return };
    assert!(answer.before.armour < 5000.0);
    assert!(answer.after().armour >= 5000.0);
}

#[test]
fn onslaught_that_needs_mana_ends_on_low_mana() {
    let ring = item("Quick Band", "Iron Ring", "You have Onslaught while not on Low Mana");
    let speeds = |skills: &str| {
        let setup = Setup { items: &[("Weapon 1", AXE), ("Ring 1", &ring)], skills, ..Default::default() };
        swap(Game::Poe1, &setup, "Ring 1", None).map(|answer| (answer.before.speed, answer.after().speed))
    };
    let Some((with_ring, without)) = speeds(&group("", &[CLEAVE])) else { return };
    assert!(with_ring > without * 1.1);
    let (with_ring, without) = speeds(&(group("", &[CLEAVE]) + &group("", &[PURITY]))).unwrap();
    assert_eq!(with_ring, without);
}

#[test]
fn an_extra_curse_on_the_player_leaves_room_for_no_other_on_the_enemy() {
    let ring = item("Doomed Band", "Iron Ring", "An additional Curse can be applied to you");
    let skills = group("", &[FIREBALL]) + &group("", &[("Flammability", "Flammability")]) + &group("", &[("ElementalWeakness", "Elemental Weakness")]);
    let setup = Setup { skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe1, &setup, "Ring 1", Some(&ring)) else { return };
    assert_eq!(answer.after().hit_dps, answer.before.hit_dps);
}

#[test]
fn sockets_without_a_gem_count_by_their_colour() {
    let amulet = item("Hollow Charm", "Onyx Amulet", "+40 to maximum Life for each Empty Red Socket on any Equipped Item");
    let body = "Rarity: UNIQUE\nOpen Coat\nSimple Robe\nSockets: R-R-R-G\nImplicits: 0\n+1 to Armour";
    let gained = |skills: &str| {
        let setup = Setup { items: &[("Body Armour", body)], skills, ..Default::default() };
        swap(Game::Poe1, &setup, "Amulet", Some(&amulet)).map(|answer| answer.after().life - answer.before.life)
    };
    let Some(all) = gained(&group("", &[FIREBALL])) else { return };
    assert_eq!(all, 120.0);
    assert_eq!(gained(&socketed("Body Armour", 20, &[FIREBALL])), Some(80.0));
}

#[test]
fn a_curse_on_hit_from_an_item_takes_no_supports() {
    let gloves = item("Hexing Grip", "Iron Gauntlets", "Curse Enemies with Flammability on Hit");
    let hit = |supports: &[(&str, &str)]| {
        let curse = group("", &[("Flammability", "Flammability")]).replace("mainActiveSkill=\"1\" ", "mainActiveSkill=\"1\" source=\"Item:1:Hexing Grip, Iron Gauntlets\" slot=\"Gloves\" ");
        let skills = group("", &[FIREBALL]) + &curse + &socketed("Gloves", 20, supports);
        let setup = Setup { items: &[("Gloves", &gloves)], skills: &skills, ..Default::default() };
        swap(Game::Poe1, &setup, "Boots", None).map(|answer| (answer.before.hit_dps, answer.before.mana_unreserved))
    };
    let Some(plain) = hit(&[]) else { return };
    assert_eq!(hit(&[("SupportBlasphemy", "Blasphemy")]), Some(plain));
}

#[test]
fn a_target_immune_to_elemental_ailments_gets_no_shock() {
    let shared = item("Open Band", "Iron Ring", "Auras from your Skills which affect Allies also affect Enemies");
    let config = checked("conditionEnemyShocked") + "<Input name=\"conditionShockEffect\" number=\"40\"/>";
    let hit = |config: &str| {
        let skills = group("", &[FIREBALL]) + &group("", &[PURITY]);
        let setup = Setup { skills: &skills, config, ..Default::default() };
        swap(Game::Poe1, &setup, "Ring 1", Some(&shared)).map(|answer| (answer.before.hit_dps, answer.after().hit_dps))
    };
    let (Some((calm, calm_immune)), Some((shocked, immune))) = (hit(""), hit(&config)) else { return };
    assert!(shocked > calm * 1.2);
    assert_eq!(immune, calm_immune);
}

#[test]
fn an_imbued_support_takes_no_socket() {
    let body = "Rarity: UNIQUE\nRed Coat\nSimple Robe\nSockets: R-G\nImplicits: 0\nGems Socketed in Red Sockets have +2 to Level";
    let plain = "Rarity: UNIQUE\nRed Coat\nSimple Robe\nSockets: R-G\nImplicits: 0\n+1 to Armour";
    let skills = socketed("Body Armour", 10, &[FIREBALL]).replace("<Skill ", "<Skill imbuedSupport=\"Faster Casting\" ");
    let setup = Setup { items: &[("Body Armour", plain)], skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe1, &setup, "Body Armour", Some(body)) else { return };
    assert!(answer.after().average_hit > answer.before.average_hit * 1.1);
}

#[test]
fn a_ring_without_its_slot_grants_no_skill() {
    let ring = item("Third Band", "Iron Ring", "Grants Level 20 Purity of Fire Skill");
    let Some(tree) = engine(Game::Poe1).map(|engine| engine.tree()) else { return };
    let opens = tree.nodes().iter().find(|n| n.stats.iter().any(|line| line == "+1 Ring Slot")).unwrap().id;
    let gained = |nodes: Vec<u32>| {
        let setup = Setup { skills: &group("", &[FIREBALL]), nodes, ..Default::default() };
        let answer = swap(Game::Poe1, &setup, "Ring 3", Some(&ring)).unwrap();
        answer.after().fire_resist - answer.before.fire_resist
    };
    assert_eq!(gained(Vec::new()), 0.0);
    assert!(gained(vec![opens]) > 10.0);
}

#[test]
fn a_shared_increase_to_resistances_reaches_each_element_once() {
    let ring = item("Broad Band", "Iron Ring", "50% increased Elemental and Chaos Resistances");
    let cold = item("Cold Band", "Iron Ring", "+100% to Cold Resistance");
    let amulet = item("Coal Charm", "Onyx Amulet", "Modifiers to Fire Resistance also apply to Cold and Lightning Resistances at 50% of their Value");
    let skills = group("", &[FIREBALL]);
    let resist = |items: &[(&str, &str)]| {
        let setup = Setup { items, skills: &skills, ..Default::default() };
        swap(Game::Poe1, &setup, "Ring 1", Some(&ring)).map(|answer| answer.after().cold_resist + answer.after().cold_resist_overcap)
    };
    let Some(plain) = resist(&[("Ring 2", &cold)]) else { return };
    assert_eq!(resist(&[("Ring 2", &cold), ("Amulet", &amulet)]), Some(plain));
}

#[test]
fn a_support_from_an_item_and_from_a_link_works_once() {
    let helmet = |level: u32| item("Hot Crown", "Iron Hat", &format!("Socketed Gems are Supported by Level {level} Controlled Destruction"));
    let linked = |supports: &[(&str, &str)], level: u32| {
        let gems: Vec<_> = [FIREBALL].iter().chain(supports).copied().collect();
        let skills = socketed("Helmet", 20, &gems);
        let setup = Setup { skills: &skills, ..Default::default() };
        swap(Game::Poe1, &setup, "Helmet", Some(&helmet(level))).map(|answer| (answer.before.average_hit, answer.after().average_hit))
    };
    let support = ("SupportControlledDestruction", "Controlled Destruction");
    let Some((own, with_lower)) = linked(&[support], 1) else { return };
    assert_eq!(own, with_lower);
    let (_, alone) = linked(&[], 30).unwrap();
    assert_eq!(linked(&[support], 30).unwrap().1, alone);
}

#[test]
fn a_multiplier_on_boots_gains_its_rounded_share() {
    let boots = item("Large Step", "Iron Greaves", "15% more maximum Life");
    let ring = item("Lame Band", "Iron Ring", "50% reduced bonuses gained from Equipped Boots");
    let skills = group("", &[FIREBALL]);
    let life = |items: &[(&str, &str)]| {
        let setup = Setup { items, skills: &skills, ..Default::default() };
        swap(Game::Poe1, &setup, "Ring 1", Some(&ring)).map(|answer| answer.after().life)
    };
    let Some(plain) = life(&[]) else { return };
    assert_eq!(life(&[("Boots", &boots)]), Some((plain * 1.08).round()));
}

#[test]
fn a_resistance_that_needs_a_shield_grants_block_only_with_one() {
    let Some(tree) = engine(Game::Poe1).map(|engine| engine.tree()) else { return };
    let sockets = || tree.nodes().iter().filter(|n| n.kind == NodeKind::Socket);
    let beside = |id: u32| sockets().find(|socket| tree.node_distance(id, socket.id).is_some_and(|apart| apart <= 1750.0));
    let resists = |n: &&redux_core::Node| n.stats.iter().any(|line| line.ends_with("Elemental Resistances while holding a Shield"));
    let (resistance, socket) = tree.nodes().iter().filter(resists).find_map(|n| Some((n.id, beside(n.id)?.id))).unwrap();
    let jewel = "Rarity: UNIQUE\nThe Red Nightmare\nCrimson Jewel\nLimited to: 1\nRadius: Large\nImplicits: 0\n\
                 Passives granting Fire Resistance or all Elemental Resistances in Radius\nalso grant Chance to Block Attack Damage at 50% of its value";
    let nodes: Vec<u32> = joined_in(Game::Poe1, 0, &[socket]).into_iter().chain([resistance]).collect();
    let slot = format!("Jewel {socket}");
    let block = |items: &[(&str, &str)]| {
        let setup = Setup { items, skills: &group("", &[CLEAVE]), nodes: nodes.clone(), ..Default::default() };
        let answer = swap(Game::Poe1, &setup, "Weapon 2", None).unwrap();
        (answer.before.block_chance, answer.after().block_chance)
    };
    let ((shield, bare), (with_shield, with_bare)) = (block(&[("Weapon 1", AXE), ("Weapon 2", SHIELD)]), block(&[("Weapon 1", AXE), ("Weapon 2", SHIELD), (&slot, jewel)]));
    assert!(with_shield > shield);
    assert_eq!(with_bare, bare);
}

#[test]
fn a_skill_leaves_with_the_passive_that_grants_it() {
    let [socket, divine_fury, divine_judgement] = [26196, 44347, 13164];
    let jewel = "Rarity: UNIQUE\nThread of Hope\nCrimson Jewel\nRadius: Variable\nImplicits: 0\nOnly affects Passives in Large Ring\n\
                 Passive Skills in Radius can be Allocated without being connected to your tree";
    if engine(Game::Poe1).is_none() {
        return;
    }
    let mut nodes = joined_in(Game::Poe1, 0, &[socket, divine_judgement]);
    nodes.push(divine_fury);
    let slot = format!("Jewel {socket}");
    let resists = |source: u32| {
        let skills = group("", &[FIREBALL]) + &group(&format!("Tree:{source}"), &[PURITY]);
        let setup = Setup { items: &[(&slot, jewel)], skills: &skills, nodes: nodes.clone(), ..Default::default() };
        let answer = swap(Game::Poe1, &setup, &slot, None).unwrap();
        answer.before.fire_resist - answer.after().fire_resist
    };
    assert_eq!(resists(divine_judgement), 0.0);
    assert!(resists(divine_fury) > 10.0);
}

#[test]
fn half_a_percent_of_critical_damage_rounds_as_in_pob() {
    let ring = item("Keen Band", "Iron Ring", "41% increased Critical Damage Bonus");
    let config = "<Input name=\"customMods\" string=\"50% more Critical Damage Bonus\"/>";
    let setup = Setup { skills: &group("", &[("FireballPlayer", "Fireball")]), config, ..Default::default() };
    let Some(answer) = swap(Game::Poe2, &setup, "Ring 1", Some(&ring)) else { return };
    assert_eq!((answer.before.crit_multiplier, answer.after().crit_multiplier), (2.5, 3.11));
}

#[test]
fn abyssal_wasting_can_stop_critical_hits() {
    let ring = |line: &str| item("Deep Grip", "Iron Ring", &format!("Inflict Abyssal Wasting on Hit\n{line}"));
    let skills = group("", &[("FireballPlayer", "Fireball")]);
    let plain = ring("+1 to Armour");
    let setup = Setup { items: &[("Ring 1", &plain)], skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe2, &setup, "Ring 1", Some(&ring("Abyssal Wasting you inflict also prevents targets from dealing Critical Hits"))) else { return };
    assert!(answer.after().total_ehp > answer.before.total_ehp * 1.001);
}

#[test]
fn the_off_hand_sets_the_share_that_culling_takes() {
    let claw = |chance: u32| item("Quick Fang", "Imperial Claw", &format!("Adds 100 to 100 Physical Damage\n{chance}% increased Critical Strike Chance\nCritical Strikes have Culling Strike"));
    let (dull, keen) = (claw(1), claw(900));
    let skills = group("", &[("DoubleStrike", "Double Strike")]);
    let cull = |main: &str, off: &str| {
        let setup = Setup { items: &[("Weapon 1", main)], skills: &skills, ..Default::default() };
        swap(Game::Poe1, &setup, "Weapon 2", Some(off)).map(|answer| answer.after().hit_source.own_cull_multiplier)
    };
    let (Some(keen_last), Some(dull_last)) = (cull(&dull, &keen), cull(&keen, &dull)) else { return };
    assert!(keen_last > dull_last);
}

#[test]
fn a_share_of_reserved_mana_is_rounded_down_before_it_grows() {
    let amulet = item("Faithful Charm", "Onyx Amulet", "Grants maximum Energy Shield equal to 10% of your Reserved Mana to you and Allies within 6 metres");
    let ring = item("Large Band", "Iron Ring", "1000% increased maximum Energy Shield");
    let skills = group("", &[FIREBALL]) + &group("", &[("Clarity", "Clarity")]);
    let setup = Setup { items: &[("Amulet", &amulet)], skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe1, &setup, "Ring 1", Some(&ring)) else { return };
    let reserved = answer.after().mana - answer.after().mana_unreserved;
    assert!(reserved % 10.0 != 0.0 && reserved > 100.0, "{reserved}");
    let from_intelligence = (answer.after().int_stat / 10.0).floor() / 100.0;
    assert_eq!(answer.after().energy_shield, ((reserved / 10.0).floor() * (11.0 + from_intelligence)).round());
}

#[test]
fn energy_shield_equal_to_a_share_of_life_is_rounded_up() {
    let body = item("Living Vest", "Silken Vest", "Your Maximum Energy Shield is Equal to 35% of Your Maximum Life");
    let setup = Setup { skills: &group("", &[FIREBALL]), ..Default::default() };
    let mut parts = Vec::new();
    for life in 0..10 {
        let ring = item("Plain Band", "Iron Ring", &format!("+{life} to maximum Life"));
        let setup = Setup { items: &[("Ring 1", &ring)], ..Setup { skills: setup.skills, ..Default::default() } };
        let Some(answer) = swap(Game::Poe1, &setup, "Body Armour", Some(&body)) else { return };
        let share = answer.after().life * 35.0 / 100.0;
        parts.push(share.fract());
        assert_eq!(answer.after().energy_shield, share.ceil());
    }
    assert!(parts.iter().any(|part| (0.01..0.5).contains(part)));
}

#[test]
fn a_jewel_that_needs_a_lost_start_frees_no_passives() {
    let Some(tree) = engine(Game::Poe2).map(|engine| engine.tree()) else { return };
    let shadow = tree.class_start_by_name("Shadow").unwrap();
    let (own, other) = (joined(&[]), [shadow].into_iter().collect());
    let near = |start: &rustc_hash::FxHashSet<redux_core::NodeIdx>| {
        let mut found: Vec<(usize, u32)> = tree.nodes().iter().filter(|n| n.kind == NodeKind::Socket).filter_map(|n| Some((tree.shortest_path(start, tree.idx(n.id)?)?.len(), n.id))).collect();
        found.sort_unstable();
        found[0].1
    };
    let home = near(&[tree.idx(own[0]).unwrap()].into_iter().collect());
    let away = near(&other);
    assert_ne!(home, away);
    let conduit = poe2_keystone("Conduit").unwrap();
    let free = tree.nodes().iter().find(|n| tree.node_distance(n.id, conduit).is_some_and(|apart| apart <= 840.0) && n.stats.iter().any(|line| line.ends_with("to Intelligence"))).unwrap().id;
    let start = item("Split Mind", "Diamond", "Can Allocate Passive Skills from the Shadow's starting point");
    let zone = "Rarity: UNIQUE\nFrom Nothing\nDiamond\nLimited to: 1\nRadius: Small\nImplicits: 0\nPassives in Radius of Conduit can be Allocated\nwithout being connected to your tree";
    let mut nodes = joined(&[home]);
    nodes.extend(tree.shortest_path(&other, tree.idx(away).unwrap()).unwrap().into_iter().map(|index| tree.node(index).id));
    nodes.push(free);
    let (home, away) = (format!("Jewel {home}"), format!("Jewel {away}"));
    let setup = Setup { items: &[(&home, &start), (&away, zone)], skills: &group("", &[("FireballPlayer", "Fireball")]), nodes, ..Default::default() };
    let answer = swap(Game::Poe2, &setup, &home, None).unwrap();
    let bare = Setup { skills: setup.skills, nodes: joined(&[home[6..].parse().unwrap()]), ..Default::default() };
    assert_eq!(answer.after().int_stat, swap(Game::Poe2, &bare, "Boots", None).unwrap().before.int_stat);
    assert!(answer.before.int_stat > answer.after().int_stat);
}

#[test]
fn a_channelled_skill_without_its_weapon_adds_nothing_to_the_spell_it_triggers() {
    let skills = group("", &[("Cyclone", "Cyclone"), FIREBALL, ("SupportCastWhileChannelling", "Cast while Channelling")]).replace("mainActiveSkill=\"1\"", "mainActiveSkill=\"2\"");
    let setup = Setup { items: &[("Weapon 1", AXE)], skills: &skills, ..Default::default() };
    let bow = "Rarity: NORMAL\nThicket Bow\nImplicits: 0";
    let Some(answer) = swap(Game::Poe1, &setup, "Weapon 1", Some(bow)) else { return };
    let alone = Setup { skills: &group("", &[FIREBALL]), ..Default::default() };
    let alone = swap(Game::Poe1, &alone, "Weapon 1", Some(bow)).unwrap();
    assert_eq!(answer.after().average_hit, alone.after().average_hit);
    assert!(answer.before.average_hit < alone.after().average_hit);
}

#[test]
fn a_herald_whose_reservation_is_fixed_ignores_efficiency() {
    let body = item("Calm Coat", "Simple Robe", "Mana Reservation of Herald Skills is always 45%\nHerald Skills have 1% more Buff Effect for every 1% of Maximum Mana they Reserve");
    let ring = item("Light Band", "Iron Ring", "50% increased Mana Reservation Efficiency of Skills");
    let skills = group("", &[CLEAVE]) + &group("", &[("HeraldOfAsh", "Herald of Ash")]);
    let setup = Setup { items: &[("Weapon 1", AXE), ("Body Armour", &body)], skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe1, &setup, "Ring 1", Some(&ring)) else { return };
    assert_eq!(answer.after().hit_dps, answer.before.hit_dps);
}

#[test]
fn chill_that_raises_damage_taken_raises_damage_over_time() {
    let ring = item("Frost Band", "Iron Ring", "Enemies Chilled by your Hits have Damage taken increased by Chill Effect");
    let flame = item("Flame Charm", "Onyx Amulet", "100% chance to Ignite");
    let config = checked("conditionEnemyChilled") + "<Input name=\"conditionEnemyChilledEffect\" number=\"20\"/>";
    let setup = Setup { items: &[("Amulet", &flame)], skills: &group("", &[FIREBALL]), config: &config, ..Default::default() };
    let Some(answer) = swap(Game::Poe1, &setup, "Ring 1", Some(&ring)) else { return };
    assert!((answer.after().ignite_dps / answer.before.ignite_dps - 1.2).abs() < 1e-9);
}

#[test]
fn a_limb_works_only_on_the_tree_that_has_its_slot() {
    let arm = item("Strong Arm", "Greater Scholar's Arm", "+100 to maximum Life");
    let setup = Setup { items: &[("Arm", &arm)], ..Default::default() };
    let worn = |version: &str| redux_core::parse_build_xml(&xml(Game::Poe1, &setup).replace("3_30", version)).unwrap().equipped_items().len();
    assert_eq!((worn("3_30"), worn("3_28")), (1, 0));
}

#[test]
fn a_quiver_bonus_adds_nothing_to_a_share_of_the_flask() {
    let line = "Bow Attacks consume 12% of your maximum Life Flask Charges if possible to deal added Physical damage equal to 12% of Flask's Life Recovery amount";
    let quiver = item("Lethal Draw", "Sacral Quiver", line);
    let ring = item("Quiver Band", "Iron Ring", "60% increased bonuses gained from Equipped Quiver");
    let flask = "Rarity: NORMAL\nGargantuan Life Flask\nImplicits: 0";
    let bow = "Rarity: NORMAL\nCrude Bow\nImplicits: 0";
    let skills = group("", &[("LightningArrowPlayer", "Lightning Arrow")]);
    let hits = |items: &[(&str, &str)]| {
        let setup = Setup { items, skills: &skills, ..Default::default() };
        swap(Game::Poe2, &setup, "Weapon 2", Some(&quiver)).map(|answer| (answer.before.average_hit, answer.after().average_hit))
    };
    let Some((bare, plain)) = hits(&[("Weapon 1", bow), ("Flask 1", flask)]) else { return };
    assert!(plain > bare);
    assert_eq!(hits(&[("Weapon 1", bow), ("Flask 1", flask), ("Ring 1", &ring)]), Some((bare, plain)));
}

#[test]
fn an_attribute_jewel_counts_what_another_jewel_adds_to_the_passives() {
    let Some(tree) = engine(Game::Poe1).map(|engine| engine.tree()) else { return };
    let sockets: Vec<u32> = tree.nodes().iter().filter(|n| n.kind == NodeKind::Socket).map(|n| n.id).collect();
    let near = |id: u32| sockets.iter().copied().filter(move |&socket| tree.node_distance(socket, id).is_some_and(|apart| apart <= 1750.0));
    let gives_strength = |n: &&redux_core::Node| n.stats.as_slice() == ["+10 to Strength"] && near(n.id).count() > 1;
    let node = tree.nodes().iter().find(gives_strength).expect("a passive between two sockets").id;
    let [first, second] = [0, 1].map(|at| near(node).nth(at).unwrap());
    let counting = "Rarity: UNIQUE\nIdle Might\nViridian Jewel\nRadius: Large\nImplicits: 0\n+1 to Strength per 1 Strength on Unallocated Passives in Radius";
    let raised = "Rarity: UNIQUE\nMeek Might\nCrimson Jewel\nRadius: Large\nImplicits: 0\n100% increased Effect of non-Keystone Passive Skills in Radius";
    let mut nodes = joined_in(Game::Poe1, 0, &[first]);
    nodes.push(second);
    let (first, second) = (format!("Jewel {first}"), format!("Jewel {second}"));
    let gained = |items: &[(&str, &str)]| {
        let setup = Setup { items, skills: &group("", &[FIREBALL]), nodes: nodes.clone(), ..Default::default() };
        let answer = swap(Game::Poe1, &setup, &second, Some(raised)).unwrap();
        answer.after().str_stat - answer.before.str_stat
    };
    assert!(gained(&[(&first, counting)]) >= gained(&[]) + 10.0);
}

#[test]
fn kinetic_fusillade_waits_for_both_hands() {
    let wand = |speed: u32, added: u32| item("Quick Twig", "Driftwood Wand", &format!("{speed}% increased Attack Speed\nAdds {added} to {added} Physical Damage"));
    let lasting = item("Long Band", "Iron Ring", "100% increased Skill Effect Duration");
    let skills = group("", &[("KineticFusillade", "Kinetic Fusillade")]);
    let dps = |main: &str, off: &str| {
        let setup = Setup { items: &[("Weapon 1", main), ("Ring 1", &lasting)], skills: &skills, ..Default::default() };
        swap(Game::Poe1, &setup, "Weapon 2", Some(off)).map(|answer| answer.after().hit_dps)
    };
    let (Some(slow), Some(fast)) = (dps(&wand(0, 100), &wand(50, 1)), dps(&wand(0, 1), &wand(50, 100))) else { return };
    assert!((slow / fast - 1.0).abs() < 1e-9, "{slow} {fast}");
}

fn turned_on(setup: &Setup, item: &str) -> Option<Answer> {
    changed(Game::Poe1, setup, ItemChange::Toggle { slot: None, item })
}

#[test]
fn a_tincture_that_is_not_worn_comes_before_the_worn_one() {
    let tincture = |crit: u32| format!("Rarity: NORMAL\nRosethorn Tincture\nImplicits: 1\n{crit}% increased Critical Strike Chance with Melee Weapons");
    let sword = item("Quick Edge", "Rusted Sword", "");
    let skills = group("", &[("HeavyStrike", "Heavy Strike")]);
    let setup = Setup { items: &[("Weapon 1", &sword), ("Flask 1", &tincture(200))], skills: &skills, ..Default::default() };
    let Some(weaker) = turned_on(&setup, &tincture(100)) else { return };
    assert!(weaker.after().crit_chance < weaker.before.crit_chance);
}

#[test]
fn only_a_worn_flask_has_charges_to_use() {
    let ring = item("Quick Band", "Iron Ring", "If Bismuth Flask Charges are consumed, Penetrate 30% Elemental Resistances");
    let bismuth = "Rarity: NORMAL\nBismuth Flask\nImplicits: 0";
    let skills = group("", &[FIREBALL]);
    let setup = Setup { items: &[("Ring 1", &ring)], skills: &skills, ..Default::default() };
    let Some(answer) = turned_on(&setup, bismuth) else { return };
    assert_eq!(answer.after().average_hit, answer.before.average_hit);
    let worn = swap(Game::Poe1, &Setup { items: &[("Ring 1", &ring), ("Flask 1", bismuth)], ..setup }, "Ring 1", None).unwrap();
    assert!(worn.before.average_hit > worn.after().average_hit);
}

#[test]
fn enemies_take_more_from_the_same_flask_twice() {
    let urn = |taken: u32| format!("Rarity: UNIQUE\nCinderswallow Urn\nSilver Flask\nImplicits: 0\nEnemies Ignited by you during Effect take {taken}% increased Damage");
    let skills = group("", &[FIREBALL]);
    let config = checked("conditionEnemyIgnited");
    let setup = |items| Setup { items, skills: &skills, config: &config, ..Default::default() };
    let Some(alone) = turned_on(&setup(&[]), &urn(10)) else { return };
    let worn = urn(8);
    let both = turned_on(&setup(&[("Flask 1", &worn)]), &urn(10)).unwrap();
    let gain = |answer: &Answer| answer.after().average_hit - answer.before.average_hit;
    assert!((gain(&both) / gain(&alone) - 1.0).abs() < 0.01, "{} {}", gain(&both), gain(&alone));
}

#[test]
fn a_cluster_jewel_counts_nothing_once_its_own_socket_is_gone() {
    const LARGE: u32 = 32763;
    const INSIDE: u32 = 6910;
    let cluster = |size: &str, lines: &str| format!("Rarity: RARE\nQuick Ornament\n{size} Cluster Jewel\nImplicits: 0\n{lines}");
    let large = cluster("Large", "Adds 3 Jewel Socket Passive Skills\nAdds 3 Small Passive Skills which grant nothing");
    let medium = cluster("Medium", "Adds 4 Passive Skills\n1 Added Passive Skill is a Jewel Socket\nAdded Small Passive Skills also grant: +10 to Strength");
    if engine(Game::Poe1).is_none() {
        return;
    }
    let mut nodes = joined_in(Game::Poe1, 0, &[LARGE]);
    nodes.extend([INSIDE, 11150]);
    nodes.extend(65808..65820);
    nodes.extend(65824..65836);
    let deeper = "Rarity: RARE\nQuick Iris\nCobalt Jewel\nImplicits: 0";
    let strength = |inside: &str| {
        let (outer, inner) = (format!("Jewel {LARGE}"), format!("Jewel {INSIDE}"));
        let worn = [(outer.as_str(), large.as_str()), (inner.as_str(), inside), ("Jewel 11150", deeper)];
        let setup = Setup { items: &worn, skills: &group("", &[FIREBALL]), nodes: nodes.clone(), ..Default::default() };
        swap(Game::Poe1, &setup, &outer, Some(&medium)).unwrap().after().str_stat
    };
    assert_eq!(strength(&medium), strength("Rarity: RARE\nQuick Eye\nCobalt Jewel\nImplicits: 0"));
}

#[test]
fn a_jewel_moves_into_the_socket_of_a_smaller_cluster() {
    let cluster = |size: &str, lines: &str| format!("Rarity: RARE\nQuick Ornament\n{size} Cluster Jewel\nImplicits: 0\n{lines}");
    let large = cluster("Large", "Adds 3 Jewel Socket Passive Skills\nAdds 3 Small Passive Skills which grant nothing");
    let medium = cluster("Medium", "Adds 4 Passive Skills\n1 Added Passive Skill is a Jewel Socket");
    if engine(Game::Poe1).is_none() {
        return;
    }
    let mut nodes = joined_in(Game::Poe1, 0, &[32763]);
    nodes.extend([6910, 11150]);
    nodes.extend(65808..65820);
    nodes.extend(65824..65836);
    let strength = |line: &str| {
        let inside = format!("Rarity: RARE\nQuick Eye\nCobalt Jewel\nImplicits: 0\n{line}");
        let worn = [("Jewel 32763", large.as_str()), ("Jewel 6910", inside.as_str())];
        let setup = Setup { items: &worn, skills: &group("", &[FIREBALL]), nodes: nodes.clone(), ..Default::default() };
        swap(Game::Poe1, &setup, "Jewel 32763", Some(&medium)).unwrap().after().str_stat
    };
    assert_eq!(strength("+30 to Strength") - strength(""), 30.0);
}

#[test]
fn two_flasks_with_the_same_curse_curse_once() {
    let brew = "Rarity: UNIQUE\nTest Brew\nStibnite Flask\nImplicits: 0\nGrants Level 21 Vulnerability Curse Aura during Effect";
    let skills = group("", &[CLEAVE]);
    let gain = |items: &[(&str, &str)]| turned_on(&Setup { items, skills: &skills, ..Default::default() }, brew).map(|answer| answer.after().hit_dps / answer.before.hit_dps);
    let Some(first) = gain(&[("Weapon 1", AXE)]) else { return };
    assert!(first > 1.0);
    assert_eq!(gain(&[("Weapon 1", AXE), ("Flask 1", brew)]), Some(1.0));
}

#[test]
fn damage_over_time_of_a_skill_stops_at_the_cap() {
    let ring = item("Long Band", "Iron Ring", "90000000% increased Damage over Time");
    let skills = group("", &[("EssenceDrain", "Essence Drain")]);
    let setup = Setup { items: &[], skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe1, &setup, "Ring 1", Some(&ring)) else { return };
    assert!(answer.before.skill_dot_dps > 0.0);
    assert_eq!(answer.after().skill_dot_dps, 35_791_394.0);
}

#[test]
fn a_curse_that_an_item_casts_on_hit_costs_no_mana() {
    let amulet = item("Quick Charm", "Coral Amulet", "Curse Enemies with Level 1 Punishment on Hit");
    let cost = |source: &str| {
        let skills = group(source, &[("Punishment", "Punishment")]);
        let setup = Setup { items: &[("Amulet", &amulet)], skills: &skills, ..Default::default() };
        swap(Game::Poe1, &setup, "Boots", None).map(|answer| answer.before.mana_cost)
    };
    let (Some(granted), Some(own)) = (cost("Item:1:Quick Charm, Coral Amulet"), cost("")) else { return };
    assert!(granted == 0.0 && own > 0.0, "{granted} {own}");
}

fn attack_of(slot: &str, skill: (&str, &str)) -> String {
    group("Default Attack", &[skill]).replace("Amulet", slot).replace("<Skill ", "<Skill set2=\"false\" set3=\"false\" ")
}

#[test]
fn a_new_trap_tool_brings_its_attack_and_needs_both_hands() {
    let trap = "Rarity: NORMAL\nJaw Trap\nImplicits: 1\nGrants Skill: Shrapnel Trap";
    let dagger = item("Quick Edge", "Glass Shank", "+500 to maximum Life");
    let worn = Setup { items: &[("Weapon 1", trap)], ..Default::default() };
    let Some(worn) = swap(Game::Poe2, &worn, "Boots", None) else { return };
    assert!(worn.before.hit_dps > 0.0);
    let skills = attack_of("Weapon 1", ("MeleeDaggerDaggerPlayer", "Dagger Stab"));
    let setup = Setup { items: &[("Weapon 1", &dagger), ("Weapon 2", &dagger)], skills: &skills, ..Default::default() };
    let answer = swap(Game::Poe2, &setup, "Weapon 1", Some(trap)).unwrap();
    assert_eq!((answer.after().hit_dps, answer.after().life), (worn.before.hit_dps, worn.before.life));
}

#[test]
fn the_parry_of_two_swords_leaves_when_a_shield_parries() {
    let sword = item("Broad Edge", "Shortsword", "Adds 10 to 10 Physical Damage");
    let shield = "Rarity: NORMAL\nStratified Targe\nImplicits: 1\nGrants Skill: Parry";
    let fireball = group("", &[("FireballPlayer", "Fireball")]);
    let skills = attack_of("Weapon 1", ("MeleeSwordSwordPlayer", "Sword Slash")) + &attack_of("Weapon 1", ("ParrySwordPlayer", "Parry")) + &fireball;
    let setup = Setup { items: &[("Weapon 1", &sword), ("Weapon 2", &sword)], skills: &skills, ..Default::default() };
    let Some(answer) = swap(Game::Poe2, &setup, "Weapon 2", Some(shield)) else { return };
    let alone = Setup { items: &[("Weapon 1", &sword), ("Weapon 2", shield)], skills: &fireball, ..Default::default() };
    let alone = swap(Game::Poe2, &alone, "Boots", None).unwrap().before;
    assert_eq!(answer.after().hit_dps, alone.hit_dps);
}

#[test]
fn the_skill_in_the_place_of_an_item_skill_follows_it_when_an_attack_leaves_too() {
    let axe = item("Broad Edge", "Dull Hatchet", "Grants Skill: Level 5 Purity of Fire");
    let maul = "Rarity: NORMAL\nFelled Greatclub\nImplicits: 0";
    let (first, second) = (group("", &[("FireballPlayer", "Fireball")]), group("", &[("SparkPlayer", "Spark")]));
    let aura = group("Item:1:Broad Edge, Dull Hatchet", &[("PurityOfFirePlayer", "Purity of Fire")]).replace("Amulet", "Weapon 1").replace("<Skill ", "<Skill set2=\"false\" set3=\"false\" ");
    let skills = attack_of("Weapon 1", ("Melee1HAxePlayer", "Axe Slash")) + &aura + &first + &second;
    let setup = Setup { items: &[("Weapon 1", &axe)], skills: &skills, main_group: 2, ..Default::default() };
    let Some(answer) = swap(Game::Poe2, &setup, "Weapon 1", Some(maul)) else { return };
    let spark = Setup { items: &[("Weapon 1", maul)], skills: &second, ..Default::default() };
    let spark = swap(Game::Poe2, &spark, "Boots", None).unwrap().before;
    assert!(spark.hit_dps > 0.0);
    assert_eq!(answer.after().hit_dps, spark.hit_dps);
}

#[test]
fn minions_gain_from_the_same_charm_twice() {
    let charm = "Rarity: UNIQUE\nRite of Passage\nGolden Charm\nImplicits: 0\nPossessed by Spirit Of The Primate for 20 seconds on use";
    let skills = group("", &[("SummonSkeletalWarriorsPlayer", "Skeletal Warrior")]);
    let hit = |out: &CalcOutput| out.minion.as_ref().unwrap().average_hit;
    let belt = item("Wide Loop", "Rawhide Belt", "Has 3 Charm Slots");
    let toggled = ItemChange::Toggle { slot: None, item: charm };
    let Some(first) = changed(Game::Poe2, &Setup { items: &[("Belt", &belt)], skills: &skills, ..Default::default() }, toggled) else { return };
    let second = changed(Game::Poe2, &Setup { items: &[("Belt", &belt), ("Charm 1", charm)], skills: &skills, ..Default::default() }, toggled).unwrap();
    assert!(hit(first.after()) > hit(&first.before));
    assert!(hit(second.after()) > hit(&second.before));
}

#[test]
fn item_commands_know_of_stone_fists_that_three_lines_describe() {
    const WAY_OF_THE_STONEFIST: [u32; 3] = [11495, 52295, 39595];
    let Some(engine) = engine(Game::Poe2) else { return };
    let stonefist = |nodes: Vec<u32>| {
        let own = xml(Game::Poe2, &Setup { nodes, ..Setup::default() });
        let own = own.replace("Warrior", "Monk").replace("classId=\"6\" ascendClassId=\"0\"", "classId=\"10\" ascendClassId=\"1\"");
        let build = redux_core::parse_build_xml(&own.replace("\"None\"", "\"Martial Artist\"")).unwrap();
        engine.set_build(build).unwrap();
        redux_engine::reads::ItemState::of(engine, &Default::default()).unwrap().bench.facts.stonefist
    };
    assert!(stonefist(WAY_OF_THE_STONEFIST.to_vec()));
    assert!(!stonefist(Vec::new()));
}
