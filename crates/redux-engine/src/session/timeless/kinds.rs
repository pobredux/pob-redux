use redux_core::{Game, Result};
use serde_json::Value;

use crate::session::{failed, number};

pub(super) struct Kind {
    pub id: usize,
    pub label: &'static str,
    /// What the ids of its passives start with.
    pub name: &'static str,
    base: Option<&'static str>,
    /// The seed line up to the seed, and after it.
    line: (&'static str, &'static str),
    by: &'static str,
    pub conquerors: &'static [&'static str],
    pub total: Option<&'static str>,
    pub keystone_ids: &'static [&'static str],
}

impl Kind {
    const fn new(id: usize, label: &'static str, name: &'static str, line: (&'static str, &'static str), by: &'static str, conquerors: &'static [&'static str]) -> Self {
        Self { id, label, name, base: None, line, by, conquerors, total: None, keystone_ids: &[] }
    }

    const fn eye(self, base: &'static str) -> Self {
        Self { base: Some(base), ..self }
    }

    const fn total(self, total: &'static str) -> Self {
        Self { total: Some(total), ..self }
    }

    const fn trade(self, keystone_ids: &'static [&'static str]) -> Self {
        Self { keystone_ids, ..self }
    }
}

const POE2: [Kind; 2] = [
    Kind::new(1, "Heroic Tragedy", "kalguur", ("Remembrancing ", " songworthy deeds by the line of "), "Kalguur", &["Any", "Vorana (Black Scythe Training)", "Medved (Circular Teachings)", "Olroth (Knightly Tenets)"])
        .trade(&["explicit.stat_3418580811|21", "explicit.stat_3418580811|22", "explicit.stat_3418580811|23"]),
    Kind::new(2, "Undying Hate", "abyss", ("Glorifying the defilement of ", " souls in tribute to "), "Abyssals", &["Any", "Amanamu (Sacrifice of Flesh)", "Kulemak (Sacrifice of Loyalty)", "Kurgal (Sacrifice of Mind)", "Tecrod (Sacrifice of Blood)", "Ulaman (Sacrifice of Sight)"])
        .trade(&["explicit.stat_3418580811|24", "explicit.stat_3418580811|25", "explicit.stat_3418580811|26", "explicit.stat_3418580811|27", "explicit.stat_3418580811|28"]),
];

const THRALL: (&str, &str) = ("Subjugating ", " souls in the thrall of ");

const POE1: [Kind; 11] = [
    Kind::new(1, "Glorious Vanity", "vaal", ("Bathed in the blood of ", " sacrificed in the name of "), "Vaal", &["Any", "Doryani (Corrupted Soul)", "Xibaqua (Divine Flesh)", "Ahuana (Immortal Ambition)"])
        .trade(&["explicit.pseudo_timeless_jewel_doryani", "explicit.pseudo_timeless_jewel_xibaqua", "explicit.pseudo_timeless_jewel_ahuana"]),
    Kind::new(2, "Lethal Pride", "karui", ("Commanded leadership over ", " warriors under "), "Karui", &["Any", "Kaom (Strength of Blood)", "Rakiata (Tempered by War)", "Akoya (Chainbreaker)"])
        .total("Strength")
        .trade(&["explicit.pseudo_timeless_jewel_kaom", "explicit.pseudo_timeless_jewel_rakiata", "explicit.pseudo_timeless_jewel_akoya"]),
    Kind::new(3, "Brutal Restraint", "maraketh", ("Denoted service of ", " dekhara in the akhara of "), "Maraketh", &["Any", "Asenath (Dance with Death)", "Nasima (Second Sight)", "Balbala (The Traitor)"])
        .total("Dexterity")
        .trade(&["explicit.pseudo_timeless_jewel_asenath", "explicit.pseudo_timeless_jewel_nasima", "explicit.pseudo_timeless_jewel_balbala"]),
    Kind::new(4, "Militant Faith", "templar", ("Carved to glorify ", " new faithful converted by High Templar "), "Templars", &["Any", "Avarius (Power of Purpose)", "Dominus (Inner Conviction)", "Maxarius (Transcendence)"])
        .total("Devotion")
        .trade(&["explicit.pseudo_timeless_jewel_avarius", "explicit.pseudo_timeless_jewel_dominus", "explicit.pseudo_timeless_jewel_maxarius"]),
    Kind::new(5, "Elegant Hubris", "eternal", ("Commissioned ", " coins to commemorate "), "Eternal Empire", &["Any", "Cadiro (Supreme Decadence)", "Victario (Supreme Grandstanding)", "Caspiro (Supreme Ostentation)"])
        .trade(&["explicit.pseudo_timeless_jewel_cadiro", "explicit.pseudo_timeless_jewel_victario", "explicit.pseudo_timeless_jewel_caspiro"]),
    Kind::new(6, "Heroic Tragedy", "kalguur", ("Remembrancing ", " songworthy deeds by the line of "), "Kalguur", &["Any", "Vorana (Black Scythe Training)", "Uhtred (Celestial Mathematics)", "Medved (The Unbreaking Circle)"])
        .trade(&["explicit.pseudo_timeless_jewel_vorana", "explicit.pseudo_timeless_jewel_uhtred", "explicit.pseudo_timeless_jewel_medved"]),
    Kind::new(7, "Festering Vengeance", "abyss_murderous", THRALL, "Abyssal", &["Tecrod (Overwhelming Hate)"]).eye("Murderous Eye Jewel").trade(&["explicit.pseudo_timeless_jewel_tecrod"]),
    Kind::new(8, "Extinguishing Grasp", "abyss_searching", THRALL, "Abyssal", &["Ulaman (Weighted Exchange)"]).eye("Searching Eye Jewel").trade(&["explicit.pseudo_timeless_jewel_ulaman"]),
    Kind::new(9, "Baleful Dominion", "abyss_hypnotic", THRALL, "Abyssal", &["Kurgal (Reconstructed Essence)"]).eye("Hypnotic Eye Jewel").trade(&["explicit.pseudo_timeless_jewel_kurgal"]),
    Kind::new(10, "Destructive Aspiration", "abyss_ghastly", THRALL, "Abyssal", &["Amanamu (The Loyal Few)"]).eye("Ghastly Eye Jewel").trade(&["explicit.pseudo_timeless_jewel_amanamu"]),
    Kind::new(11, "Reclaimed Malevolence", "abyss_special", ("Binding ", " souls to phylacteries to sustain "), "Abyssal", &["Zorath"]).eye("Assembled Eye Jewel").trade(&["explicit.pseudo_timeless_jewel_zorath"]),
];

pub(super) const FOLLOWS_PATH: usize = 11;

pub(super) const DEVOTION: [&str; 17] = [
    "Any", "Totem Damage", "Brand Damage", "Channelling Damage", "Area Damage", "Elemental Damage", "Elemental Resistances", "Effect of non-Damaging Ailments",
    "Elemental Ailment Duration", "Duration of Curses", "Minion Attack and Cast Speed", "Minions Accuracy Rating", "Mana Regen", "Mana Cost (legacy)",
    "Non-Curse Aura Effect", "Defences from Shield", "Mana Cost Efficiency",
];
/// The trade ids of the devotion lines, in the order the choices above list them. The last has none.
pub(super) const DEVOTION_IDS: [&str; 15] = [
    "explicit.stat_2566390555", "explicit.stat_2697019412", "explicit.stat_970844066", "explicit.stat_1724614884", "explicit.stat_3103189267",
    "explicit.stat_1910205563", "explicit.stat_1810368194", "explicit.stat_730530528", "explicit.stat_4235333770", "explicit.stat_3808469650",
    "explicit.stat_2830135449", "explicit.stat_2042813020", "explicit.stat_3293275880", "explicit.stat_2803981661", "explicit.stat_2585926696",
];

pub(super) fn kinds(game: Game) -> &'static [Kind] {
    if game == Game::Poe2 { &POE2 } else { &POE1 }
}

pub(super) fn kind_of(game: Game, id: &Value) -> Result<&'static Kind> {
    let wanted = number(id).unwrap_or(0.0);
    kinds(game).iter().find(|own| own.id as f64 == wanted).ok_or_else(|| failed(format!("jewel type {wanted} cannot be searched by seed")))
}

/// A jewel by its number or its name.
pub(super) fn named_kind(game: Game, jewel: &Value) -> Result<&'static Kind> {
    if jewel.is_null() {
        return Ok(&kinds(game)[0]);
    }
    if number(jewel).is_some() {
        return kind_of(game, jewel);
    }
    let name = jewel.as_str().unwrap_or_default();
    let labels = || kinds(game).iter().map(|own| own.label).collect::<Vec<_>>().join(", ");
    kinds(game).iter().find(|own| own.label.eq_ignore_ascii_case(name)).ok_or_else(|| failed(format!("unknown timeless jewel '{name}'; one of: {}", labels())))
}

impl Kind {
    pub fn is_abyss(&self) -> bool {
        self.base.is_some()
    }

    pub fn conqueror_named(&self, conqueror: &Value) -> Result<usize> {
        if let Some(own) = number(conqueror) {
            return Ok(own.max(1.0) as usize);
        }
        let Some(name) = conqueror.as_str() else { return Ok(1) };
        let wanted = name.to_lowercase();
        let is_it = |label: &&str| label.to_lowercase() == wanted || label.to_lowercase().starts_with(&format!("{wanted} "));
        let own = self.conquerors.iter().position(is_it).map(|at| at + 1);
        own.ok_or_else(|| failed(format!("unknown conqueror '{name}'; one of: {}", self.conquerors.join(", "))))
    }

    /// The first conqueror stands in for any of them.
    pub fn conqueror(&self, choice: usize) -> &'static str {
        self.conquerors[choice.max(2).min(self.conquerors.len()) - 1]
    }

    pub fn seed_line(&self, conqueror: usize, seed: u32) -> String {
        let name = self.conqueror(conqueror).split(' ').next().unwrap_or_default();
        format!("{}{seed}{}{name}", self.line.0, self.line.1)
    }

    pub fn item_text(&self, game: Game, title: &str, conqueror: usize, seed: u32, extra: &[String]) -> String {
        let mut out: Vec<String> = ["Rarity: Unique", title, self.base.unwrap_or("Timeless Jewel"), "Limited to: 1 Historic"].map(str::to_string).into();
        if !self.is_abyss() {
            out.push(format!("Radius: {}", if game == Game::Poe2 { "Very Large" } else { "Large" }));
        }
        out.push("Implicits: 0".into());
        out.push(self.seed_line(conqueror, seed));
        out.extend(extra.iter().filter(|line| !line.contains(['\r', '\n'])).cloned());
        out.push(format!("{} are Conquered by the {}", if self.is_abyss() { "Passives affected" } else { "Passives in radius" }, self.by));
        out.push("Historic".into());
        out.join("\n")
    }

    /// The seed on a jewel of this kind.
    pub fn seed_on(&self, line: &str) -> Option<(u32, &'static str)> {
        let (seed, name) = line.trim().strip_prefix(self.line.0)?.split_once(self.line.1)?;
        let own = self.conquerors.iter().find(|label| label.split(' ').next() == Some(name))?;
        Some((seed.parse().ok()?, own))
    }
}

pub(super) fn extra_lines(params: &Value) -> Vec<String> {
    params["extra"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}
