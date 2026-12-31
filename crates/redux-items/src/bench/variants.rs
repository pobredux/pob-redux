use serde_json::{json, Value};

use super::{as_number, as_text};
use crate::data::ItemData;
use crate::item::Item;

pub(super) enum Pick {
    Group(u32),
    First,
    Other(usize),
}

pub(super) struct VariantSlot {
    pub pick: Pick,
    pub value: Option<u32>,
}

impl Item {
    pub(super) fn version_count(&self) -> usize {
        self.versions.as_ref().map(Vec::len).filter(|n| *n > 1).unwrap_or(0)
    }

    fn variant_names(&self) -> &[String] {
        self.variants.as_deref().unwrap_or(&[])
    }

    pub(super) fn choice_count(&self) -> usize {
        self.version_count() + self.variant_names().len()
    }

    pub(super) fn choice_names(&self, limit: Option<usize>) -> Vec<&str> {
        let versions = self.version_count();
        let named = self.versions.iter().flatten().take(versions).map(String::as_str);
        let most = limit.map_or(usize::MAX, |l| l.saturating_sub(versions));
        named.chain(self.variant_names().iter().take(most).map(String::as_str)).collect()
    }

    pub(super) fn variant_slots(&self) -> Vec<VariantSlot> {
        if self.has_groups() {
            let groups = self.variant_groups.keys().filter(|g| !self.group_options(**g, false).is_empty());
            return groups.map(|g| VariantSlot { pick: Pick::Group(*g), value: self.group_selections.get(g).copied() }).collect();
        }
        if self.variants.is_none() {
            return Vec::new();
        }
        let first = VariantSlot { pick: Pick::First, value: Some(self.variant.unwrap_or(1)) };
        let others = (0..5).filter(|i| self.has_alt[*i]).map(|i| VariantSlot { pick: Pick::Other(i), value: Some(self.alt[i].unwrap_or(1)) });
        std::iter::once(first).chain(others).collect()
    }

    pub(super) fn pick_count(&self) -> usize {
        self.variant_slots().len() + usize::from(self.version_count() > 0)
    }

    pub(super) fn picked_names(&self) -> Vec<&str> {
        let version = self.selected_version.filter(|_| self.version_count() > 0).and_then(|v| self.versions.as_ref()?.get(v as usize - 1));
        let picked = self.variant_slots().into_iter().filter_map(|s| self.variant_names().get((s.value? as usize).checked_sub(1)?));
        version.into_iter().chain(picked).map(String::as_str).collect()
    }

    fn pick(&mut self, slot: &VariantSlot, value: u32) {
        match slot.pick {
            Pick::Group(group) => {
                self.group_selections.insert(group, value);
            }
            Pick::First => self.variant = Some(value),
            Pick::Other(index) => self.alt[index] = Some(value),
        }
    }

    pub(super) fn set_picks(&mut self, poe2: bool, picks: &[u32]) -> bool {
        let slots = self.variant_slots();
        if picks.len() > slots.len() {
            return false;
        }
        if self.has_groups() {
            let groups: Vec<(u32, Vec<u32>)> =
                slots.iter().filter_map(|s| if let Pick::Group(g) = s.pick { Some((g, self.group_options(g, false))) } else { None }).collect();
            let mut chosen: Vec<Option<u32>> = vec![None; groups.len()];
            if !place(&groups, picks, &mut chosen) {
                return false;
            }
            for (at, slot) in slots.iter().enumerate() {
                if chosen[at].is_none() && slot.value.is_some_and(|v| !chosen.contains(&Some(v))) {
                    chosen[at] = slot.value;
                }
            }
            self.group_selections = groups.iter().zip(chosen).filter_map(|((g, _), v)| Some((*g, v?))).collect();
            self.normalise_variants(poe2);
        } else if !self.variant_names().is_empty() {
            let count = self.variant_names().len() as u32;
            let first = picks.first().copied().or(self.variant).unwrap_or(count).min(count).max(1);
            for (at, slot) in slots.iter().enumerate() {
                self.pick(slot, picks.get(at).copied().unwrap_or(first).min(count).max(1));
            }
        }
        true
    }

    fn find_choice(&self, wanted: &Value) -> Result<usize, String> {
        let names = self.choice_names(None);
        if names.is_empty() {
            return Err(format!("{} has no variants", self.name));
        }
        let shown = as_text(wanted).unwrap_or_default();
        if let Some(index) = as_number(wanted) {
            if index < 1.0 || index > names.len() as f64 {
                return Err(format!("{} has {} variants; {shown} is out of range", self.name, names.len()));
            }
            return Ok(index as usize);
        }
        let query = shown.trim().to_ascii_lowercase();
        if let Some(at) = names.iter().position(|n| n.to_ascii_lowercase() == query) {
            return Ok(at + 1);
        }
        let hits: Vec<usize> = (0..names.len()).filter(|i| names[*i].to_ascii_lowercase().contains(&query)).collect();
        match hits.as_slice() {
            [one] => Ok(one + 1),
            [] => Err(format!("no variant of {} matches {shown}", self.name)),
            _ => {
                let named: Vec<&str> = hits.iter().take(8).map(|i| names[*i]).collect();
                Err(format!("{shown} matches {} variants of {}: {}", hits.len(), self.name, named.join("; ")))
            }
        }
    }

    pub(super) fn apply_choices(&mut self, poe2: bool, wanted: &[Value], keep: bool) -> Result<(), String> {
        let versions = self.version_count();
        let (mut version, mut picks) = (None, Vec::new());
        for choice in wanted {
            let index = self.find_choice(choice)?;
            if index <= versions {
                version = Some(index as u32);
            } else {
                picks.push((index - versions) as u32);
            }
        }
        if version.is_some() {
            self.selected_version = version;
            self.normalise_variants(poe2);
        }
        let slots = self.variant_slots();
        if picks.len() > slots.len() {
            return Err(format!("{} takes {} variant pick{}, not {}", self.name, slots.len(), if slots.len() == 1 { "" } else { "s" }, picks.len()));
        }
        let given = picks.len();
        if keep && !self.has_groups() {
            picks.extend(slots[given..].iter().filter_map(|s| s.value));
        }
        if !picks.is_empty() && !self.set_picks(poe2, &picks) {
            let names: Vec<&str> = picks.iter().filter_map(|p| self.variant_names().get(*p as usize - 1)).map(String::as_str).collect();
            let on = self.selected_version.filter(|_| versions > 0).and_then(|v| self.versions.as_ref()?.get(v as usize - 1));
            return Err(format!("{} cannot have {}{}", self.name, names.join(" with "), on.map_or_else(String::new, |v| format!(" on version {v}"))));
        }
        Ok(())
    }

    /// Only database uniques carry their Runeforged bases, so a pasted or imported one gets the list here.
    fn with_bases(&self, data: &ItemData) -> Option<Item> {
        let listed = |item: &Item| item.base_list.as_ref().is_some_and(|l| l.len() > 1);
        if listed(self) {
            return Some(self.clone());
        }
        let name = self.base_name.as_deref()?;
        if !data.is_poe2() || self.rarity != "UNIQUE" || !data.rest.get("runeforgingCrafts").has(name) {
            return None;
        }
        let mut copy = self.clone();
        copy.reread(data);
        copy.add_runeforging_bases(data);
        listed(&copy).then_some(copy)
    }

    pub(super) fn set_base_choice(&mut self, data: &ItemData, value: &Value) -> Result<(), String> {
        let with = self.with_bases(data).ok_or("unknown base")?;
        let count = with.base_list.as_ref().map_or(0, Vec::len);
        let value = as_number(value).filter(|v| v.fract() == 0.0 && *v >= 1.0 && *v <= count as f64).ok_or("unknown base")?;
        *self = with;
        self.selected_base = Some(value as u32);
        self.normalise_variants(data.is_poe2());
        Ok(())
    }

    pub(super) fn set_variant(&mut self, data: &ItemData, params: &Value) -> Result<(), String> {
        let poe2 = data.is_poe2();
        if params["pick"].is_null() {
            let picks = params["picks"].as_array().map_or(&[][..], Vec::as_slice);
            return self.apply_choices(poe2, picks, true);
        }
        let versions = self.version_count();
        let at = as_number(&params["pick"]).unwrap_or(0.0) as i64 - i64::from(versions > 0);
        let value = as_number(&params["value"]).filter(|v| *v >= 1.0 && *v <= self.choice_count() as f64 && (at <= 0 || *v > versions as f64)).ok_or("unknown variant")? as usize;
        if at == 0 {
            self.selected_version = Some(value as u32);
        } else {
            let slot = usize::try_from(at - 1).ok().and_then(|i| self.variant_slots().into_iter().nth(i)).ok_or("unknown variant pick")?;
            self.pick(&slot, value.saturating_sub(versions) as u32);
        }
        if versions > 0 || self.has_groups() {
            self.normalise_variants(poe2);
        }
        Ok(())
    }
}

fn place(groups: &[(u32, Vec<u32>)], picks: &[u32], chosen: &mut Vec<Option<u32>>) -> bool {
    let Some((pick, rest)) = picks.split_first() else {
        return true;
    };
    for at in 0..groups.len() {
        if chosen[at].is_none() && !chosen.contains(&Some(*pick)) && groups[at].1.contains(pick) {
            chosen[at] = Some(*pick);
            if place(groups, rest, chosen) {
                return true;
            }
            chosen[at] = None;
        }
    }
    false
}

pub(super) fn show(data: &ItemData, item: &Item) -> Value {
    let versions = item.version_count();
    let mut picks = Vec::new();
    if versions > 0 {
        picks.push(json!({ "value": item.selected_version, "options": (1..=versions).collect::<Vec<_>>() }));
    }
    for slot in item.variant_slots() {
        let options: Vec<usize> = match slot.pick {
            Pick::Group(group) => item.group_options(group, true).iter().map(|v| *v as usize + versions).collect(),
            _ => (versions + 1..=versions + item.variant_names().len()).collect(),
        };
        picks.push(json!({ "value": slot.value.map(|v| v as usize + versions), "options": options }));
    }
    let bases = item.with_bases(data).map(|with| json!({ "value": with.selected_base.unwrap_or(1), "names": with.base_list }));
    json!({ "names": item.choice_names(None), "picks": picks, "bases": bases })
}
