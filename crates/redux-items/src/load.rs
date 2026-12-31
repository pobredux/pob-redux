use crate::data::ItemData;
use crate::item::{flag, Item, ModLine};
use crate::read::sanitise;

pub enum SavedPart {
    Text(String),
    Range { line: usize, range: f64 },
}

#[derive(Default)]
pub struct SavedItem {
    pub id: Option<i64>,
    pub variant: Option<u32>,
    pub alternates: [Option<u32>; 5],
    pub parts: Vec<SavedPart>,
}

fn saved_lines(lines: &[ModLine], poe2: bool) -> usize {
    if !poe2 && lines.first().is_some_and(|l| l.is(flag::ADDED_FROM_BASE)) {
        0
    } else {
        lines.len()
    }
}

impl Item {
    pub fn load(data: &ItemData, saved: &SavedItem) -> Option<Self> {
        let poe2 = data.is_poe2();
        let mut item = Item { id: saved.id, variant: saved.variant, alt: saved.alternates, has_alt: saved.alternates.map(|v| v.is_some()), ..Default::default() };
        let ranges = saved.parts.iter().filter(|p| matches!(p, SavedPart::Range { .. })).count();
        let mut ignore = false;
        for part in &saved.parts {
            match part {
                SavedPart::Text(text) => {
                    item.read(data, &sanitise(text, poe2), None, false, None);
                    let others = item.scourge_lines.len() + item.implicit_lines.len() + item.explicit_lines.len() + item.crucible_lines.len();
                    ignore = !poe2 && ranges > saved_lines(&item.enchant_lines, false) + others;
                }
                SavedPart::Range { line, range } if !ignore => item.set_saved_range(poe2, *line, *range),
                SavedPart::Range { .. } => {}
            }
        }
        item.base.as_ref()?;
        if poe2 && item.jewel_socket_count == 0 {
            item.jewel_socket_count = match item.title.as_deref() {
                Some("Tabula Rasa") => 6,
                Some("Sekhema's Resolve") => 1,
                _ => 0,
            };
        }
        item.build(data);
        Some(item)
    }

    fn set_saved_range(&mut self, poe2: bool, mut line: usize, range: f64) {
        let own = if poe2 { &mut self.rune_lines } else { &mut self.scourge_lines };
        for list in [&mut self.buff_lines, &mut self.enchant_lines, own, &mut self.implicit_lines, &mut self.explicit_lines, &mut self.crucible_lines] {
            let count = saved_lines(list, poe2);
            if line <= count {
                if let Some(entry) = line.checked_sub(1).and_then(|at| list.get_mut(at)).filter(|l| !l.is(flag::RANGE_FROM_VALUE)) {
                    entry.range = Some(range);
                }
                return;
            }
            line -= count;
        }
    }
}
