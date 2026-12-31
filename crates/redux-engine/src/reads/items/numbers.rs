use redux_core::Build;
use redux_mods::{BreakdownSink, EvalContext, ModType, StatId};

use crate::outputs::CalcedView;
use crate::ReduxEngine;

/// Where the lines of an item are filed, and what it gives while it is in use.
const ITEM_SOURCES: [u32; 2] = [100_000, 150_000];

/// The modifiers and numbers of a calculated build that item commands show.
pub(in super::super) struct Numbers<'a> {
    pub engine: &'a ReduxEngine,
    pub view: &'a CalcedView,
    used_up: Vec<u32>,
}

/// What a modifier gives without the flasks and charms that keep it for their own use.
struct Shared<'a> {
    used_up: &'a [u32],
    sum: f64,
    product: f64,
}

impl BreakdownSink for Shared<'_> {
    fn begin(&mut self, _: StatId, _: ModType) {}

    fn record(&mut self, _: StatId, _: ModType, value: f64, source: u32) {
        if !self.used_up.contains(&source) {
            self.sum += value;
            self.product *= 1.0 + value / 100.0;
        }
    }
}

impl<'a> Numbers<'a> {
    pub fn new(engine: &'a ReduxEngine, view: &'a CalcedView, build: &Build) -> Self {
        let worn = build.active_item_set_ref().into_iter().flat_map(|set| &set.slots);
        let used_up = worn.filter(|(slot, _)| slot.starts_with("Flask") || slot.starts_with("Charm")).flat_map(|(_, id)| ITEM_SOURCES.map(|from| from + id)).collect();
        Self { engine, view, used_up }
    }

    /// The part of a "taken as" stat that counts for hits only.
    pub fn for_hits(&self, name: &str) -> f64 {
        let parser = self.engine.parser();
        let store = self.view.base.mod_db.overlay(&[]);
        let stats = parser.resolve_pob_stat(name, None);
        let on_hits = stats.iter().filter_map(|&stat| parser.from_hits_only(stat));
        on_hits.map(|stat| store.sum(ModType::Base, stat, self.context(), &mut redux_mods::NoopBreakdown)).sum()
    }

    fn shared(&self, kind: ModType, name: &str) -> Shared<'_> {
        let store = self.view.base.mod_db.overlay(&[]);
        let mut own = Shared { used_up: &self.used_up, sum: 0.0, product: 1.0 };
        for &stat in &self.engine.parser().resolve_pob_stat(name, None) {
            if kind == ModType::More {
                store.more(stat, self.context(), &mut own);
            } else {
                store.sum(kind, stat, self.context(), &mut own);
            }
        }
        own
    }
    pub fn context(&self) -> &EvalContext {
        let own = &self.view.outputs.player;
        own.character_context.as_ref().or(own.context.as_ref()).unwrap_or(&self.view.base.ctx)
    }

    pub fn base(&self, name: &str) -> f64 {
        self.shared(ModType::Base, name).sum
    }

    pub fn increased(&self, name: &str) -> f64 {
        self.shared(ModType::Inc, name).sum
    }

    pub fn more(&self, name: &str) -> f64 {
        self.shared(ModType::More, name).product
    }

    /// Increases and multipliers together.
    pub fn scaled(&self, names: &[&str]) -> f64 {
        let increased: f64 = names.iter().map(|name| self.increased(name)).sum();
        (1.0 + increased / 100.0) * names.iter().map(|name| self.more(name)).product::<f64>()
    }

    pub fn flag(&self, name: &str) -> bool {
        let store = self.view.base.mod_db.overlay(&[]);
        self.engine.parser().resolve_pob_stat(name, None).iter().any(|&stat| store.flag(stat, self.context()))
    }

    pub fn stat(&self, name: &str) -> f64 {
        self.view.outputs.player.get(name).unwrap_or(0.0)
    }
}
