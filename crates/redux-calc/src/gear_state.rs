use redux_core::{Build, Game, Item, ItemRarity, PassiveTree};
use redux_data::skills::{GrantedEffectDef, SkillDatabase};
use redux_data::{ItemBaseDef, ItemBaseIndex};
use redux_mods::{CondId, EvalContext, ModParser};
use rustc_hash::FxHashMap;
use std::borrow::Cow;

#[derive(Clone, Copy, Debug)]
pub enum AttributeOrder {
    TwoHighestEqual,
    Higher(usize, usize),
    Highest(usize),
    SingleHighest(usize),
}

impl AttributeOrder {
    pub fn holds(self, attrs: [f64; 3]) -> bool {
        match self {
            Self::TwoHighestEqual => {
                let mut sorted = attrs;
                sorted.sort_by(f64::total_cmp);
                sorted[1] == sorted[2]
            }
            Self::Higher(a, b) => attrs[a] > attrs[b],
            Self::Highest(a) => attrs.iter().all(|&v| attrs[a] >= v),
            Self::SingleHighest(a) => attrs
                .iter()
                .enumerate()
                .all(|(i, &v)| i == a || attrs[a] > v),
        }
    }
}

pub fn attribute_conditions(parser: &ModParser) -> Vec<(AttributeOrder, CondId)> {
    const NAMES: [&str; 3] = ["Str", "Dex", "Int"];
    let mut out = Vec::new();
    let mut push = |order, name: &str| {
        if let Some(id) = parser.cond_id(name) {
            out.push((order, id));
        }
    };
    push(AttributeOrder::TwoHighestEqual, "TwoHighestAttributesEqual");
    for (a, name) in NAMES.iter().enumerate() {
        push(AttributeOrder::Highest(a), &format!("{name}HighestAttribute"));
        push(
            AttributeOrder::SingleHighest(a),
            &format!("{name}SingleHighestAttribute"),
        );
        for b in (0..3).filter(|&b| b != a) {
            push(
                AttributeOrder::Higher(a, b),
                &format!("{name}HigherThan{}", NAMES[b]),
            );
        }
    }
    out
}

struct WeaponType {
    flag: &'static str,
    one_hand: bool,
    melee: bool,
}

fn weapon_type(game: Game, class: &str) -> Option<WeaponType> {
    let (flag, one_hand, melee) = match class {
        "Bow" => ("Bow", false, false),
        "Crossbow" => ("Crossbow", false, false),
        "Claw" => ("Claw", true, true),
        "Dagger" => ("Dagger", true, true),
        "Spear" => ("Spear", true, true),
        "Flail" => ("Flail", true, true),
        "Staff" => ("Staff", false, game == Game::Poe1),
        "Quarterstaff" => ("Quarterstaff", false, true),
        "Wand" => ("Wand", true, false),
        "Sceptre" if game == Game::Poe1 => ("Mace", true, true),
        "Fishing Rod" => ("Fishing", false, true),
        "Talisman" => ("Talisman", false, true),
        _ => {
            let one_hand = class.contains("One Hand");
            if !one_hand && !class.starts_with("Two Hand") {
                return None;
            }
            let flag = ["Axe", "Mace", "Sword"]
                .into_iter()
                .find(|f| class.ends_with(f))?;
            (flag, one_hand, true)
        }
    };
    Some(WeaponType { flag, one_hand, melee })
}

fn canonical_slot(slot: &str) -> &str {
    match slot {
        "Weapon 1 Swap" | "Weapon 1 Set 3" => "Weapon 1",
        "Weapon 2 Swap" | "Weapon 2 Set 3" => "Weapon 2",
        other => other,
    }
}

fn rarity_key(rarity: ItemRarity) -> &'static str {
    match rarity {
        ItemRarity::Unique | ItemRarity::Relic => "Unique",
        ItemRarity::Rare => "Rare",
        ItemRarity::Magic => "Magic",
        ItemRarity::Normal => "Normal",
    }
}

pub(crate) fn has_influence(item: &Item, names: &[&str]) -> bool {
    item.influences
        .iter()
        .any(|i| names.iter().any(|n| i.to_ascii_lowercase().contains(n)))
}

pub(crate) struct Hands {
    main: String,
    off: String,
    any_one_handed: bool,
    fights_as: Option<&'static str>,
}

impl Hands {
    pub(crate) fn of_set(build: &Build, tree: Option<&PassiveTree>, bases: Option<&ItemBaseIndex>, weapon_set: u32) -> Self {
        let suffix = match weapon_set {
            2 => " Swap",
            3 => " Set 3",
            _ => "",
        };
        let worn = |hand: &str| {
            let id = build.active_item_set_ref()?.slots.get(&format!("{hand}{suffix}"))?;
            build.items.get(id)
        };
        let base = |hand: &str| bases?.for_item(worn(hand)?);
        let class = |hand: &str| base(hand).map(|b| b.item_class.clone()).unwrap_or_default();
        let main = Some(class("Weapon 1")).filter(|c| !c.is_empty()).unwrap_or_else(|| "None".to_string());
        let counts_as_all = |item: &Item| {
            item.all_mod_lines()
                .any(|line| line.text.to_ascii_lowercase().contains("counts as all one handed melee weapon types"))
        };
        let off = class("Weapon 2");
        let off = if main == "Bow" && off == "Wand" { String::new() } else { off };
        let fights_as = (main == "None" && off.is_empty()).then(|| unarmed_style(build, tree)).flatten();
        Self { main, off, any_one_handed: worn("Weapon 1").is_some_and(counts_as_all), fights_as }
    }

    pub(crate) fn can_use<'a>(
        &self,
        game: Game,
        eff: &'a GrantedEffectDef,
        supports: impl Iterator<Item = &'a GrantedEffectDef>,
    ) -> bool {
        let needs_shield = ["RequiresShield", "ShieldSkill"].iter().any(|ty| eff.has_skill_type(ty)) || eff.has_base_flag("shieldAttack");
        if needs_shield && !SHIELDS.contains(&self.off.as_str()) {
            return false;
        }
        let own = std::iter::once(eff).filter(|_| !needs_shield);
        let limits: Vec<&[String]> =
            own.chain(supports).map(|e| e.weapon_types.as_slice()).filter(|types| !types.is_empty()).collect();
        let fits = |class: &str| limits.iter().all(|types| types.iter().any(|t| t == class));
        let main_fits = fits(&self.main)
            || self.any_one_handed && ONE_HANDED_MELEE.into_iter().any(fits)
            || self.fights_as.is_some_and(fits);
        let off_is_weapon = weapon_type(game, &self.off).is_some();
        main_fits
            && (eff.has_skill_type("MainHandOnly")
                || (!off_is_weapon || fits(&self.off)) && (off_is_weapon || !eff.has_skill_type("DualWieldOnly")))
    }
}

const ONE_HANDED_MELEE: [&str; 9] = [
    "Claw",
    "Dagger",
    "Spear",
    "One Hand Axe",
    "One Hand Mace",
    "One Hand Sword",
    "One Handed Axe",
    "One Handed Mace",
    "One Handed Sword",
];

const SHIELDS: [&str; 5] = ["Shield", "Targe", "Buckler", "Crest Shield", "Tower Shield"];

fn unarmed_style(build: &Build, tree: Option<&PassiveTree>) -> Option<&'static str> {
    let allocated = build.active_spec_ref().into_iter().flat_map(|spec| &spec.allocated);
    let nodes = allocated.filter_map(|id| tree?.node_by_id(*id));
    let items = build.equipped_items();
    let lines = || items.iter().flat_map(|(_, item)| item.all_mod_lines()).map(|line| line.text.to_ascii_lowercase());
    if nodes.into_iter().any(|node| node.name == "Hollow Palm Technique") || lines().any(|l| l.contains("hollow palm technique")) {
        return Some("Quarterstaff");
    }
    lines().any(|l| l.contains("as though using a one hand")).then_some("One Hand Mace")
}

pub(crate) fn move_to_usable_sets(
    build: &mut Cow<'_, Build>,
    tree: Option<&PassiveTree>,
    bases: Option<&ItemBaseIndex>,
    skills: &SkillDatabase,
) {
    let (Game::Poe2, Some(skill_set), Some(item_set)) =
        (build.game, build.active_skill_set_ref(), build.active_item_set_ref())
    else {
        return;
    };
    let current = build.active_weapon_set();
    let has_third = item_set.weapon_set == 3 || item_set.slots.get("Weapon 1 Set 3").is_some_and(|id| *id != 0);
    let hands: Vec<Hands> =
        (1..=if has_third { 3 } else { 2 }).map(|set| Hands::of_set(build, tree, bases, set)).collect();
    let mut moves = Vec::new();
    for (index, group) in skill_set.groups.iter().enumerate() {
        let from_gear = group.source.as_deref().is_some_and(|s| s == "Default Attack" || s.starts_with("Item:"));
        let locked = from_gear && group.slot.as_deref().is_some_and(|slot| slot.starts_with("Weapon"));
        if !group.enabled || locked || build.group_weapon_set(Some(group)) != current {
            continue;
        }
        let active = group.gems.iter().filter(|gem| gem.enabled).flat_map(|gem| {
            let effect = skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec);
            effect
                .into_iter()
                .flat_map(|eff| skills.granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &eff.id))
                .filter(|eff| !eff.support)
                .map(move |eff| (gem, eff))
        });
        let Some((gem, eff)) = active.into_iter().nth(group.main_active_skill.saturating_sub(1) as usize) else {
            continue;
        };
        let usable = |hands: &Hands| {
            let supports = crate::skill_scope::compatible_supports(build.game, skills, group, gem, eff);
            hands.can_use(build.game, eff, supports.map(|(_, sup)| sup))
        };
        if hands.get(current as usize - 1).is_none_or(usable) {
            continue;
        }
        let valid: Vec<bool> = hands.iter().map(usable).collect();
        let excluded = group.excluded_weapon_sets;
        let any_valid = valid.contains(&true);
        let any_allowed = valid.iter().zip(excluded).any(|(ok, out)| *ok && !out);
        let mut next = excluded;
        for (out, ok) in next.iter_mut().zip(&valid) {
            *out = any_valid && !(*ok && (!*out || !any_allowed));
        }
        if next != excluded {
            moves.push((index, next));
        }
    }
    if moves.is_empty() {
        return;
    }
    let id = skill_set.id;
    let owned = build.to_mut();
    if let Some(set) = owned.skill_sets.iter_mut().find(|set| set.id == id) {
        for (index, next) in moves {
            set.groups[index].excluded_weapon_sets = next;
        }
    }
}

struct GearState<'a> {
    parser: &'a ModParser,
    ctx: &'a mut EvalContext,
    counts: FxHashMap<String, f64>,
}

impl GearState<'_> {
    fn set(&mut self, name: &str) {
        if let Some(id) = self.parser.cond_id(name) {
            self.ctx.set_condition(id, true);
        }
    }

    fn count(&mut self, name: String, by: f64) {
        *self.counts.entry(name).or_insert(0.0) += by;
    }

    fn weapon(&mut self, game: Game, base: Option<&ItemBaseDef>) -> Option<(bool, String)> {
        let class = &base?.item_class;
        let info = weapon_type(game, class)?;
        self.set(&format!("Using{}", info.flag));
        if info.melee {
            self.set("UsingMeleeWeapon");
        }
        self.set(if info.one_hand {
            "UsingOneHandedWeapon"
        } else {
            "UsingTwoHandedWeapon"
        });
        if game == Game::Poe1 || base?.phys_max.is_some() {
            self.set("UsingMartialWeapon");
        }
        Some((info.one_hand, class.replace("Thrusting ", "")))
    }

    fn item_counts(&mut self, game: Game, slot: &str, item: &Item, base: Option<&ItemBaseDef>) {
        let rarity = format!("{}Item", rarity_key(item.rarity));
        self.set(&format!("{rarity}In{slot}"));
        self.count(rarity, 1.0);
        self.count("CorruptedItem".to_string(), f64::from(u8::from(item.corrupted)));
        self.count("NonCorruptedItem".to_string(), f64::from(u8::from(!item.corrupted)));
        if let Some(b) = base {
            let class = b.item_class.replace(' ', "");
            let class = class.rsplit("Handed").next().unwrap_or(&class);
            self.count(format!("{class}Item"), 1.0);
            if class == "Ring" {
                self.count(format!("{}Equipped", item.base_name.replace(' ', "")), 1.0);
            }
        }
        if game != Game::Poe1 {
            return;
        }
        for (name, aliases) in [
            ("ShaperItem", &["shaper"][..]),
            ("ElderItem", &["elder"][..]),
            ("WarlordItem", &["warlord", "adjudicator"][..]),
            ("HunterItem", &["hunter", "basilisk"][..]),
            ("CrusaderItem", &["crusader"][..]),
            ("RedeemerItem", &["redeemer", "eyrie"][..]),
        ] {
            let prefix = if has_influence(item, aliases) { "" } else { "Non" };
            self.count(format!("{prefix}{name}"), 1.0);
        }
        if has_influence(item, &["shaper", "elder"]) {
            self.count("ShaperOrElderItem".to_string(), 1.0);
        }
        if item.raw.lines().any(|l| l.trim().eq_ignore_ascii_case("Foulborn Unique"))
            || item.name.starts_with("Foulborn ")
        {
            self.count("FoulbornUniqueItem".to_string(), 1.0);
        }
    }

    fn socketed_gems(&mut self, build: &Build, slot: &str, item: &Item) {
        let sockets = item
            .sockets
            .split(|c: char| c.is_whitespace() || c == '-')
            .filter(|t| matches!(*t, "R" | "G" | "B" | "W"))
            .count();
        let gems = build
            .active_skill_set_ref()
            .into_iter()
            .flat_map(|set| &set.groups)
            .filter(|g| g.enabled && g.source.is_none() && g.slot.as_deref() == Some(slot))
            .flat_map(|g| &g.gems)
            .filter(|g| g.enabled)
            .count();
        for (letter, colour) in [('R', "Red"), ('G', "Green"), ('B', "Blue"), ('W', "White")] {
            let count = item.sockets.chars().filter(|&c| c == letter).count();
            self.count(format!("{colour}SocketIn{slot}"), count as f64);
        }
        let unlinked = item.sockets.split_whitespace().filter(|link| matches!(*link, "R" | "G" | "B" | "W" | "A")).count();
        self.count(format!("UnlinkedSocketIn{slot}"), unlinked as f64);
        self.count(format!("SocketedGemsIn{slot}"), sockets.min(gems) as f64);
        self.count(format!("EmptySocketIn{slot}"), sockets.saturating_sub(gems) as f64);
    }

    fn abyss_jewel(&mut self, item: &Item, base_name: &str) {
        let name = base_name.replace(' ', "");
        self.set(&format!("Have{name}"));
        if !self.counts.contains_key(&name) {
            self.count("AbyssJewelType".to_string(), 1.0);
        }
        self.count(name, 1.0);
        self.count("AbyssJewel".to_string(), 1.0);
        self.count(format!("{}AbyssJewels", rarity_key(item.rarity)), 1.0);
    }

    fn flask(&mut self, game: Game, base: Option<&ItemBaseDef>, item: &Item) {
        let name = base.map_or(&item.base_name, |b| &b.name).replace(' ', "");
        self.set(&format!("Have{name}"));
        if game == Game::Poe1 && recovers_instantly(item) {
            return;
        }
        self.set("UsingFlask");
        self.set(&format!("Using{name}"));
        for kind in ["Life", "Mana"] {
            if base.is_some_and(|b| b.item_class == format!("{kind} Flask"))
                || item.base_name.contains(&format!("{kind} Flask"))
                || item.base_name.contains("Hybrid Flask")
            {
                self.set(&format!("Using{kind}Flask"));
            }
        }
    }
}

pub fn apply_gear_state(
    build: &Build,
    bases: Option<&ItemBaseIndex>,
    parser: &ModParser,
    ctx: &mut EvalContext,
) {
    let mut state = GearState {
        parser,
        ctx,
        counts: FxHashMap::default(),
    };
    let equipped = build.equipped_items();
    let mut main: Option<(bool, String)> = None;
    let mut off: Option<(bool, String)> = None;
    let mut slots: FxHashMap<&str, &Item> = FxHashMap::default();
    let primordial = equipped.iter().filter(|(_, item)| item.explicits.iter().any(|line| line.text == "Primordial"));
    state.count("PrimordialItem".to_string(), primordial.count() as f64);
    for &(raw_slot, item) in &equipped {
        let base = bases.and_then(|b| b.for_item(item));
        let slot = canonical_slot(raw_slot);
        if slot.starts_with("Flask") {
            if base.is_some_and(|b| b.item_class == "Tincture") {
                state.set("UsingTincture");
            } else {
                state.flask(build.game, base, item);
            }
            continue;
        }
        if slot.starts_with("Charm") {
            state.set("UsingCharm");
            continue;
        }
        if slot.contains("Jewel") || slot.contains("Abyssal") || item.base_name.ends_with("Jewel") {
            let base_name = base.map_or(&item.base_name, |b| &b.name);
            if base_name.ends_with("Eye Jewel") {
                state.abyss_jewel(item, base_name);
            } else if slot == "Jewel" {
                state.set(&format!("{}SocketedInTree", item.base_name));
            }
            continue;
        }
        slots.insert(slot, item);
        state.count(format!("StrRequirementsOn{slot}"), base.map_or(0.0, |b| f64::from(b.req_str)));
        state.item_counts(build.game, slot, item, base);
        match slot {
            "Weapon 1" => main = state.weapon(build.game, base),
            "Weapon 2" => {
                off = state.weapon(build.game, base);
                if base.is_some_and(|b| b.item_class == "Focus") {
                    state.set("UsingFocus");
                }
            }
            "Helmet" | "Body Armour" | "Gloves" | "Boots" => state.set(&format!("Using{slot}")),
            _ => {}
        }
        if build.game == Game::Poe1 {
            state.socketed_gems(build, slot, item);
        }
        if !item.runes.is_empty() {
            state.count(format!("RunesSocketedIn{slot}"), item.runes.len() as f64);
            let augments = item.runes.iter().filter(|rune| *rune != "None");
            let (idols, others): (Vec<&String>, Vec<&String>) = augments.partition(|rune| is_idol(rune));
            state.count("IdolsInEquipment".to_string(), idols.len() as f64);
            state.count("NonIdolAugmentsInEquipment".to_string(), others.len() as f64);
        }
    }
    if !slots.contains_key("Weapon 2") {
        state.set("OffHandIsEmpty");
    }
    if !slots.contains_key("Helmet") {
        state.set("NoHelmet");
    }
    match (&main, &off) {
        (Some(a), Some(b)) => {
            if a.0 && b.0 && a.1 != b.1 {
                state.set("WieldingDifferentWeaponTypes");
            }
            for class in ["Claw", "Dagger"] {
                if a.1 == class && b.1 == class {
                    state.set(&format!("DualWielding{class}s"));
                }
            }
        }
        (None, _) if !slots.contains_key("Weapon 1") => {
            state.set("Unarmed");
            if !slots.contains_key("Weapon 2") && !slots.contains_key("Gloves") {
                state.set("Unencumbered");
            }
        }
        _ => {}
    }
    for test in &parser.item_tests {
        let items: Vec<&Item> = if test.both_slots {
            let pair = [1, 2].map(|n| slots.get(format!("{} {n}", test.slot).as_str()).copied());
            match pair {
                [Some(a), Some(b)] => vec![a, b],
                _ => Vec::new(),
            }
        } else {
            slots.get(test.slot.as_str()).copied().into_iter().collect()
        };
        let holds = if items.is_empty() {
            test.neg
        } else {
            items.iter().all(|i| item_matches(i, &test.slot, &test.kind) != test.neg)
        };
        state.ctx.set_condition(test.cond, holds);
    }
    let GearState { ctx, counts, .. } = state;
    for (name, n) in counts {
        if let Some(stat) = parser.named_multiplier(&name) {
            ctx.set_stat_value(stat, n);
        }
    }
}

fn recovers_instantly(flask: &Item) -> bool {
    let instant: f64 = flask
        .all_mod_lines()
        .map(|line| match line.text.trim().to_ascii_lowercase().as_str() {
            "instant recovery" => 100.0,
            text => text
                .strip_suffix("% of recovery applied instantly")
                .and_then(|pct| pct.parse().ok())
                .unwrap_or(0.0),
        })
        .sum();
    instant >= 100.0
}

const LIFE_LINE_EXCEPTIONS: [(&str, &[&str]); 9] = [
    ("Amulet", &["lower life on hit", "spectres' life"]),
    (
        "Body Armour",
        &[
            "life as physical damage",
            "life as extra maximum energy shield",
            "maximum life as fire damage",
            "while on full life",
            "while you are on full life",
            "void spawns' life",
            "^socketed gems are supported by level",
        ],
    ),
    ("Boots", &["enemy's life", "^enemies cannot leech life", "their life as chaos damage"]),
    (
        "Belt",
        &["life as extra maximum energy shield", "life recovery from flasks is applied to nearby allies", "life flasks gain"],
    ),
    ("Gloves", &["maximum life as physical damage", "traps cost life"]),
    (
        "Helmet",
        &[
            "recouped as life",
            "life when you suppress",
            "leech when on low life",
            "while no life is reserved",
            "^socketed gems are supported by level",
        ],
    ),
    ("Ring", &["energy shield instead of life", "increased damage while leeching life"]),
    (
        "Weapon 1",
        &[
            "^socketed gems are supported by level",
            "maximum life as chaos damage",
            "total maximum life and energy shield as fire damage",
            "life as physical damage",
            "maximum life as fire damage",
        ],
    ),
    (
        "Weapon 2",
        &[
            "maximum life as chaos damage",
            "^socketed gems cost and reserve life",
            "increased damage while leeching life",
            "life as physical damage",
            "maximum life as fire damage",
        ],
    ),
];
const BODY_LIFE_KEYSTONES: [&str; 7] =
    ["blood magic", "eternal youth", "ghost reaver", "mind over matter", "the agnostic", "vaal pact", "zealot's oath"];

fn counts_as_life_line(slot: &str, line: &str) -> bool {
    let has = |part: &str| part.strip_prefix('^').map_or_else(|| line.contains(part), |start| line.starts_with(start));
    let excluded = ["when on full life", "when on low life", "^allocates"].into_iter().any(has)
        || LIFE_LINE_EXCEPTIONS
            .iter()
            .any(|(name, parts)| slot.starts_with(name) && parts.iter().any(|part| has(part)));
    (line.contains("life") && !line.contains("life modifier") && !excluded)
        || (slot == "Body Armour" && (line == "cannot leech" || BODY_LIFE_KEYSTONES.into_iter().any(has)))
}

pub(crate) fn has_life_line(slot: &str, item: &Item) -> bool {
    item.all_mod_lines().any(|l| counts_as_life_line(slot, &l.text.to_ascii_lowercase()))
}

fn item_matches(item: &Item, slot: &str, kind: &redux_mods::ItemTestKind) -> bool {
    use redux_mods::ItemTestKind::{Name, Rarity, Text};
    match kind {
        Rarity(r) => rarity_key(item.rarity).eq_ignore_ascii_case(r),
        Name(n) => format!("{}, {}", item.name, item.base_name).eq_ignore_ascii_case(n),
        Text(search) if search == "life" => has_life_line(slot, item),
        Text(search) => {
            let (needle, explicit_only) = match search.strip_prefix("explicit ") {
                Some(rest) => (rest, true),
                None => (search.as_str(), false),
            };
            let modifier_ref = format!("{needle} modifier");
            item.explicits
                .iter()
                .chain(item.implicits.iter().filter(|_| !explicit_only))
                .map(|l| l.text.to_ascii_lowercase())
                .any(|l| l.contains(needle) && !l.contains(&modifier_ref))
        }
    }
}

fn is_idol(augment: &str) -> bool {
    const CARVED_IDOLS: [&str; 4] = ["Carved Majesty", "Carved Tenacity", "Carved Mischief", "Carved Cunning"];
    augment.contains("Idol") || CARVED_IDOLS.contains(&augment)
}
