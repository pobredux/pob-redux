use redux_core::{Item, PassiveTree};
use redux_mods::{ModFlags, ModParser, ModTag, ModType, Modifier};

const TO_BOW: &str = "Melee and Melee Weapon Type modifiers in Radius are Transformed to Bow Modifiers";
const INSTEAD: &str = "Notable Passive Skills in Radius are Transformed to instead grant: ";
const BONUS: &str = "Dexterity and Intelligence from passives in Radius count towards Strength Melee Damage bonus";
const LIGHTNING: &str = "Adds 1 maximum Lightning Damage to Attacks";
const ATTRIBUTES: [&str; 3] = ["Strength", "Dexterity", "Intelligence"];

/// A jewel that turns melee modifiers around it into bow modifiers.
pub(crate) struct ToBow {
    pub socket: u32,
    pub radius: f64,
}

impl ToBow {
    pub fn read(socket: u32, jewel: &Item) -> Option<Self> {
        let radius = crate::env::poe1_radius(jewel.radius.as_deref());
        jewel.all_mod_lines().any(|line| line.text.trim() == TO_BOW).then_some(Self { socket, radius })
    }

    pub fn reaches(&self, tree: &PassiveTree, node: u32) -> bool {
        tree.node_distance(node, self.socket).is_some_and(|distance| distance <= self.radius)
    }

    pub fn apply(mods: &mut [Modifier], parser: &ModParser) {
        let kinds = ModFlags::AXE | ModFlags::CLAW | ModFlags::DAGGER | ModFlags::MACE | ModFlags::STAFF | ModFlags::SWORD | ModFlags::MELEE;
        let hands = ModFlags::ONE_HAND | ModFlags::TWO_HAND | ModFlags::WEAPON_MELEE;
        let using = ["UsingAxe", "UsingClaw", "UsingDagger", "UsingMace", "UsingStaff", "UsingSword", "UsingMeleeWeapon"];
        let using: Vec<_> = using.iter().filter_map(|name| parser.cond_id(name)).collect();
        for own in mods {
            let is_handed = own.flags.contains(ModFlags::WEAPON_MELEE) && own.flags.intersects(ModFlags::ONE_HAND | ModFlags::TWO_HAND);
            if own.flags.intersects(kinds) || is_handed {
                own.flags = own.flags - kinds - hands | ModFlags::BOW;
                continue;
            }
            let held = own.tags.iter_mut().find_map(|tag| match tag {
                ModTag::Condition { id, .. } if using.contains(id) => Some(id),
                _ => None,
            });
            if let (Some(held), Some(bow)) = (held, parser.cond_id("UsingBow")) {
                *held = bow;
            }
        }
    }
}

/// What the notables around a jewel grant in place of their own modifiers.
pub(crate) fn notables_grant(jewel: &Item, parser: &ModParser) -> Option<Vec<Modifier>> {
    let text = jewel.all_mod_lines().map(|line| line.text.trim()).collect::<Vec<_>>().join(" ");
    let granted = text.split_once(INSTEAD)?.1;
    let granted = granted.split_once(" Corrupted").map_or(granted, |(own, _)| own);
    Some(granted.split(" and ").flat_map(|own| parser.parse_line(own, 270_000 + jewel.id).mods).collect())
}

pub(crate) struct PerAttribute<'a> {
    granted: &'a str,
    pub per: f64,
    pub attribute: usize,
    pub is_allocated: bool,
}

impl<'a> PerAttribute<'a> {
    pub fn read(line: &'a str) -> Option<Self> {
        let (granted, rest) = line.split_once(" per ").filter(|(_, rest)| rest.ends_with("in Radius")).or_else(|| line.split_once(" for every "))?;
        let (amount, place) = rest.split_once(' ')?;
        let attribute = ATTRIBUTES.iter().position(|name| place.starts_with(name))?;
        let is_allocated = match place[ATTRIBUTES[attribute].len()..].trim() {
            "on Allocated Passives in Radius" | "from Allocated Passives in Radius" | "Allocated in Radius" | "in Radius" => true,
            "on Unallocated Passives in Radius" => false,
            _ => return None,
        };
        Some(Self { granted, per: amount.parse().ok()?, attribute, is_allocated })
    }

    pub fn mods(&self, parser: &ModParser, source: u32, total: f64) -> Vec<Modifier> {
        let mut mods = if self.granted == LIGHTNING {
            let stats = parser.resolve_pob_stat("LightningMax", None).into_iter();
            let own = stats.map(|stat| Modifier::new(stat, ModType::Base, 1.0).with_source(source));
            own.map(|mut own| { own.flags |= ModFlags::ATTACK; own }).collect()
        } else {
            let named = self.granted.split_once(' ').filter(|(_, name)| *name == ATTRIBUTES[self.attribute]);
            let adds = self.granted.strip_prefix("Adds ").map(|own| format!("+{own}"));
            let line = named.map_or_else(|| adds.unwrap_or_else(|| self.granted.to_string()), |(value, name)| format!("{value} to {name}"));
            parser.parse_line(&line, source).mods.into_iter().collect::<Vec<_>>()
        };
        mods.iter_mut().for_each(|own| own.value = (own.value * total / self.per).floor());
        mods
    }
}

/// The dexterity and intelligence around a jewel that count as strength for melee damage.
pub(crate) fn melee_bonus(line: &str, parser: &ModParser, source: u32, totals: impl Iterator<Item = [f64; 3]>) -> Option<Modifier> {
    let total: f64 = Some(totals).filter(|_| line == BONUS)?.map(|own| own[1] + own[2]).sum();
    Some(Modifier::new(parser.stats.dex_int_to_melee, ModType::Base, total).with_source(source))
}
