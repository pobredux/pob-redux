use redux_core::Result;
use redux_items::bench::{answer_shared, SharedChange};
use serde_json::{json, Value};

use super::{failed, place, Method, Session};
use crate::reads::ItemState;

pub(super) const METHODS: &[(&str, Method)] = &[
    ("get_shared_items", |s, p| s.shared_items("get_shared_items", p)),
    ("add_shared_item", |s, p| s.shared_items("add_shared_item", p)),
    ("remove_shared_item", |s, p| s.shared_items("remove_shared_item", p)),
    ("equip_shared_item", |s, p| {
        let at = place(&p["index"], s.shared.len()).ok_or_else(|| failed("unknown shared item index"))?;
        let text = s.shared[at].text(s.engine.words().items(s.game())?);
        s.item_command("equip_item_raw", &json!({ "text": text, "slot": p["slotName"] }))
    }),
];

impl Session {
    /// The host keeps this list between runs and hands it back with `add_shared_item`.
    fn shared_items(&mut self, method: &str, params: &Value) -> Result<Value> {
        let state = ItemState::of(&self.engine, &self.known())?;
        let data = self.engine.words().items(self.game())?;
        let answer = answer_shared(data, &state.bench, &self.shared, method, params).ok_or_else(|| failed(format!("no shared item command is called {method}")))?;
        let (answer, change) = answer.map_err(failed)?;
        match change {
            SharedChange::None => {}
            SharedChange::Add(item) => self.shared.push(*item),
            SharedChange::Remove(at) => drop(self.shared.remove(at)),
        }
        Ok(answer.value)
    }
}
