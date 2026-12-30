//! Bridge methods the native engine answers. One file per area; PoB answers every method not listed here.

mod breakdown;
mod calcs;
mod number_text;
mod sidebar;
mod steps;

use redux_core::Result;
use serde_json::Value;

use crate::ReduxEngine;

#[derive(Clone, Copy)]
pub enum Handler {
    /// Answers without PoB.
    Native(fn(&ReduxEngine, &Value) -> Result<Value>),
    /// Takes PoB's answer and puts the native numbers in it.
    Overlay(fn(&ReduxEngine, &Value, Value) -> Result<Value>),
}

const AREAS: &[&[(&str, Handler)]] = &[sidebar::METHODS, calcs::METHODS, breakdown::METHODS];

pub fn handler(method: &str) -> Option<Handler> {
    AREAS.iter().copied().flatten().find(|(name, _)| *name == method).map(|&(_, handler)| handler)
}

pub fn methods() -> impl Iterator<Item = &'static str> {
    AREAS.iter().copied().flatten().map(|&(name, _)| name)
}
