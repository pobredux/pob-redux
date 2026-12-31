use redux_calc::ItemChange;
use redux_core::{Build, Result};
use redux_data::display_stats::Answered;
use redux_items::bench::{Bench, Calculation, Outcome, Total, Trial};
use redux_items::data::ItemData;
use redux_items::item::Item;

use super::super::sidebar::Panel;
use super::super::Read;
use super::numbers::Numbers;

/// The open build, and what a change of gear makes of it.
pub(super) struct Calculated<'a> {
    pub read: &'a Read<'a>,
    pub data: &'a ItemData,
    pub bench: &'a Bench,
    pub build: Build,
    pub now: Panel<'a>,
}

pub(super) fn value(panel: &Panel, minion: bool, name: &str) -> Option<f64> {
    if matches!(name, "FullDPS" | "FullDotDPS") && !panel.has_full_dps() {
        return None;
    }
    if let Answered::Number(own) = panel.number(minion, name) { Some(own) } else { None }
}

impl<'a> Calculated<'a> {
    pub fn new(read: &'a Read<'a>, data: &'a ItemData, bench: &'a Bench) -> Result<Self> {
        let build = read.settled();
        let now = Panel::new(read, &build)?;
        Ok(Self { read, data, bench, build, now })
    }

    pub fn numbers<'p>(&'p self, panel: &'p Panel, build: &Build) -> Numbers<'p> {
        Numbers::new(self.read.engine, panel.view(), build)
    }

    pub fn wearing(&self, slot: &str, item: Option<&Item>) -> Result<Build> {
        let text = item.map(|item| item.text(self.data));
        self.read.engine.changed(ItemChange::Replace { slot, item: text.as_deref(), edits: false })
    }

    fn switched(&self, item: &Item) -> Result<Build> {
        let text = item.text(self.data);
        let slot = item.id.and_then(|id| self.bench.slots.iter().find(|slot| slot.item == id));
        if let Some(slot) = slot.filter(|slot| self.in_use(&slot.name)) {
            return self.wearing(&slot.name, None);
        }
        self.read.engine.changed(ItemChange::Toggle { slot: slot.map(|slot| slot.name.as_str()), item: &text })
    }

    /// Some flasks work with their switch off, so only taking them away stops them.
    fn in_use(&self, slot: &str) -> bool {
        self.build.equipped_in(slot).is_some()
    }

    pub fn panel(&self, build: &Build) -> Result<Panel<'a>> {
        Panel::new(self.read, build)
    }

    fn outcome(&self, after: &Panel) -> Outcome {
        let summons = self.now.has_minion() && after.has_minion();
        Outcome {
            full_dps: value(after, false, "FullDPS"),
            combined_dps: value(after, false, "CombinedDPS"),
            effective_life: value(after, false, "TotalEHP"),
            minion: summons.then(|| self.now.differences(after, true, None)),
            player: self.now.differences(after, false, None),
        }
    }
}

impl Calculation for Calculated<'_> {
    fn total(&self, kind: Total, name: &str) -> f64 {
        let own = self.numbers(&self.now, &self.build);
        match kind {
            Total::Base => own.base(name),
            Total::Increased => own.increased(name),
            Total::More => own.more(name),
        }
    }

    fn flag(&self, name: &str) -> bool {
        self.numbers(&self.now, &self.build).flag(name)
    }

    fn stat(&self, name: &str) -> f64 {
        if name == "LifeRecoveryRateMod" && self.flag("CannotRecoverLifeOutsideLeech") {
            return 1.0;
        }
        match name.strip_suffix("RecoveryRateMod") {
            Some(resource) => self.numbers(&self.now, &self.build).scaled(&[&format!("{resource}RecoveryRate")]),
            None => value(&self.now, false, name).unwrap_or(0.0),
        }
    }

    fn always_full_life(&self) -> bool {
        self.read.config_is_on("conditionFullLife").unwrap_or(false)
    }

    fn active(&self, item: &Item) -> bool {
        item.id.is_some_and(|id| self.bench.slots.iter().any(|slot| slot.item == id && self.in_use(&slot.name)))
    }

    fn with(&self, change: Trial) -> std::result::Result<Outcome, String> {
        let build = match change {
            Trial::Worn { slot, item } => self.wearing(&slot.name, item),
            Trial::Switched(item) => self.switched(item),
        };
        Ok(match build.and_then(|build| self.panel(&build)) {
            Ok(after) => self.outcome(&after),
            Err(reason) => {
                let reason = reason.to_string();
                let line = format!("^8Not compared: {}", reason.strip_prefix("invalid data: ").unwrap_or(&reason));
                Outcome { full_dps: None, combined_dps: None, effective_life: None, minion: None, player: vec![line] }
            }
        })
    }
}
