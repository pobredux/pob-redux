//! Bridge methods the native engine answers. One file per area; PoB answers every method not listed here.

pub(crate) mod breakdown;
mod defence_steps;
pub(crate) mod calcs;
mod gear;
pub mod guard;
pub(crate) mod ailment_steps;
mod buildup_steps;
mod drain_steps;
mod enemy_rows;
mod hit_steps;
mod skill_steps;
mod items;
pub(crate) mod number_text;
pub(crate) mod power;
mod sidebar;
mod leech_steps;
mod recoup_steps;
mod recovery_steps;
mod reservation_rows;
mod status_steps;
mod steps;
mod tables;

pub use power::scores_stat;
use redux_core::Result;
use serde_json::Value;

use crate::ReduxEngine;

/// Asks PoB for the answer to a bridge method.
pub type Ask<'a> = &'a dyn Fn(&str, &Value) -> Result<Value>;

/// Asked for in place of a method, it makes the native engine read the build as PoB now holds it.
pub const RESYNC: &str = "native_resync";

#[derive(Clone, Copy)]
pub enum Handler {
    /// Answers without PoB.
    Native(fn(&ReduxEngine, &Value) -> Result<Value>),
    /// Takes PoB's answer and puts the native numbers in it.
    Overlay(fn(&ReduxEngine, &Value, Value) -> Result<Value>),
    /// Asks PoB for the parts it needs.
    Asking(fn(&ReduxEngine, &Value, Ask) -> Result<Value>),
}

const AREAS: &[&[(&str, Handler)]] =
    &[breakdown::METHODS, calcs::METHODS, gear::METHODS, items::METHODS, power::METHODS, sidebar::METHODS];

pub fn handler(method: &str) -> Option<Handler> {
    AREAS.iter().copied().flatten().find(|(name, _)| *name == method).map(|&(_, handler)| handler)
}

pub fn methods() -> impl Iterator<Item = &'static str> {
    AREAS.iter().copied().flatten().map(|&(name, _)| name)
}
