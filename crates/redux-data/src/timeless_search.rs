use std::sync::Arc;

use rustc_hash::{FxHashMap, FxHashSet};

use crate::timeless::{
    read_u16, skip_ascendancy_record, skip_modification, skip_socket_record, AbyssTable, LegionPassive, SkipRecord, TimelessData, ADDITION_COUNT, FIRST_ABYSS_TYPE,
    JEWEL_FILES,
};

/// One thing a seed does to a passive: it becomes another, or gains an addition.
#[derive(Clone, Debug, PartialEq)]
pub struct SeedPart<'a> {
    pub passive: &'a LegionPassive,
    pub replaces: bool,
    /// In the order of the stats' own indices, which count from one.
    pub rolls: Vec<f64>,
}

impl SeedPart<'_> {
    pub fn roll(&self, index: usize) -> Option<f64> {
        self.rolls.get(index.checked_sub(1)?).copied()
    }
}

/// What each seed of a jewel does to some passives, ready to be read seed after seed.
pub struct SeedRows<'a> {
    data: &'a TimelessData,
    table: &'a [u8],
    kind: usize,
    /// Where the row of each seed starts and ends, for Glorious Vanity.
    starts: FxHashMap<u32, Vec<u32>>,
}

/// Each seed of an Abyss jewel in one socket.
pub struct AbyssRows<'a> {
    data: &'a TimelessData,
    table: Arc<AbyssTable>,
    lord: usize,
    blocks: FxHashMap<u32, Vec<u32>>,
    socket: Option<u32>,
    path: Vec<u32>,
    ascendancy: Option<Vec<u32>>,
}

impl TimelessData {
    /// The seeds the archive of a jewel counts. Elegant Hubris counts one for each twenty.
    pub fn archive_seeds(kind: usize) -> Option<(u32, u32)> {
        JEWEL_FILES.get(kind.checked_sub(1)?).map(|file| (file.1, file.2))
    }

    pub fn abyss_seeds(&self, kind: usize) -> Option<(u32, u32)> {
        let table = self.abyss_table(kind.checked_sub(FIRST_ABYSS_TYPE)?)?;
        Some((*table.seeds.start() as u32, *table.seeds.end() as u32))
    }

    /// Frees the archives of the Abyss jewels, about 80 MB each, except for these.
    pub fn free_abyss_archives(&self, keep: &[usize]) {
        for (_, table) in self.abyss.iter().enumerate().filter(|(lord, _)| !keep.contains(&(lord + FIRST_ABYSS_TYPE))) {
            if let Ok(mut table) = table.write() {
                *table = None;
            }
        }
    }

    pub fn seed_rows(&self, kind: usize, nodes: &[u32]) -> Option<SeedRows<'_>> {
        let (first, last) = Self::archive_seeds(kind)?;
        let table = self.seed_table(kind - 1);
        if table.is_empty() {
            return None;
        }
        let count = (last - first) as usize + 1;
        let mut starts = FxHashMap::default();
        for node in nodes.iter().filter(|_| kind == 1) {
            let Some(&(index, _)) = self.seed_index.nodes.get(node) else { continue };
            let (Some(sizes), Some(offset)) = (table.get(index * count..(index + 1) * count), self.vaal_offsets.get(index)) else { continue };
            let mut at = (self.vaal_offsets.len() * count + offset) as u32;
            let ends = sizes.iter().map(|size| {
                at += u32::from(*size);
                at
            });
            starts.insert(*node, std::iter::once((self.vaal_offsets.len() * count + offset) as u32).chain(ends).collect());
        }
        Some(SeedRows { data: self, table, kind, starts })
    }

    pub fn abyss_rows(&self, kind: usize, socket: u32, path: &[u32], ascendancy: &str) -> Option<AbyssRows<'_>> {
        let lord = kind.checked_sub(FIRST_ABYSS_TYPE)?;
        let table = self.abyss_table(lord)?;
        let mut out = AbyssRows { data: self, lord, blocks: FxHashMap::default(), socket: None, path: Vec::new(), ascendancy: None, table: table.clone() };
        if table.ascendancies.is_empty() {
            let offsets = table.offsets(*table.blocks.get(&socket)?, skip_socket_record)?;
            out.socket = Some(socket);
            out.blocks.insert(socket, offsets);
            return Some(out);
        }
        let mut wanted: FxHashSet<u32> = path.iter().copied().collect();
        if let Some(&(_, block)) = table.ascendancies.iter().find(|(name, _)| name == ascendancy) {
            let offsets = table.offsets(block, skip_ascendancy_record)?;
            for &at in &offsets {
                wanted.extend(table.picked(at as usize));
            }
            out.ascendancy = Some(offsets);
        }
        for node in wanted {
            let block = table.blocks.get(&node).and_then(|&block| table.offsets(block, skip_modification));
            out.blocks.extend(block.map(|offsets| (node, offsets)));
        }
        out.path = path.to_vec();
        Some(out)
    }
}

impl AbyssTable {
    fn offsets(&self, block: usize, skip: SkipRecord) -> Option<Vec<u32>> {
        let count = (self.seeds.end() - self.seeds.start()) / self.seed_step + 1;
        let mut at = block;
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            out.push(at as u32);
            at = skip(&self.bytes, at)?;
        }
        Some(out)
    }

    fn picked(&self, at: usize) -> Vec<u32> {
        let count = usize::from(self.bytes.get(at).copied().unwrap_or(0));
        (0..count).filter_map(|n| read_u16(&self.bytes, at + 1 + n * 2)).map(|node| node as u32).collect()
    }
}

impl<'a> SeedRows<'a> {
    pub fn parts(&self, seed: u32, node: u32) -> Vec<SeedPart<'a>> {
        self.read(seed, node).unwrap_or_default()
    }

    fn read(&self, seed: u32, node: u32) -> Option<Vec<SeedPart<'a>>> {
        let (first, last) = TimelessData::archive_seeds(self.kind)?;
        let at = seed.checked_sub(first).filter(|_| seed <= last)? as usize;
        let of = |local: u8| self.data.global_ids.get(&(self.kind, usize::from(local))).copied().unwrap_or(usize::from(local));
        let part = |id: usize, rolls: Vec<f64>| {
            let replaces = id >= ADDITION_COUNT;
            let passive = if replaces { self.data.replacement(id)? } else { self.data.passives.additions.get(id)? };
            Some(SeedPart { passive, replaces, rolls })
        };
        if self.kind != 1 {
            let &(index, _) = self.data.seed_index.nodes.get(&node)?;
            let count = (last - first) as usize + 1;
            let id = (index <= self.data.seed_index.notable_count).then(|| self.table.get(index * count + at)).flatten()?;
            return Some(vec![part(of(*id), Vec::new())?]);
        }
        let ends = self.starts.get(&node)?;
        let row = self.table.get(*ends.get(at)? as usize..*ends.get(at + 1)? as usize)?;
        let numbers = |rolls: &[u8]| rolls.iter().map(|roll| f64::from(*roll)).collect();
        match row.len() {
            2 | 3 => Some(vec![part(of(row[0]), numbers(&row[1..]))?]),
            6 | 8 => {
                let (ids, rolls) = row.split_at(row.len() / 2);
                ids.iter().zip(rolls).map(|(id, roll)| part(of(*id), numbers(&[*roll]))).collect()
            }
            _ => None,
        }
    }
}

impl<'a> AbyssRows<'a> {
    pub fn seeds(&self) -> (u32, u32) {
        (*self.table.seeds.start() as u32, *self.table.seeds.end() as u32)
    }

    /// Every passive that some seed changes.
    pub fn reached(&self) -> FxHashSet<u32> {
        let (first, last) = self.seeds();
        (first..=last).flat_map(|seed| self.changed(seed)).map(|(node, _)| node).collect()
    }

    fn place(&self, seed: u32) -> Option<usize> {
        let offset = (seed as usize).checked_sub(*self.table.seeds.start())?;
        (offset % self.table.seed_step == 0).then_some(offset / self.table.seed_step)
    }

    fn changed(&self, seed: u32) -> Vec<(u32, usize)> {
        let Some(place) = self.place(seed) else { return Vec::new() };
        let bytes = &self.table.bytes;
        if let Some(at) = self.socket.and_then(|socket| self.blocks.get(&socket)?.get(place)) {
            let mut at = *at as usize;
            let count = bytes.get(at).copied().unwrap_or(0);
            at += 1;
            let mut out = Vec::with_capacity(usize::from(count));
            for _ in 0..count {
                let (Some(node), Some(next)) = (read_u16(bytes, at), skip_modification(bytes, at + 2)) else { break };
                out.push((node as u32, at + 2));
                at = next;
            }
            return out;
        }
        let picked = self.ascendancy.as_ref().and_then(|own| own.get(place)).map(|at| self.table.picked(*at as usize)).unwrap_or_default();
        let own = |node: u32| Some((node, *self.blocks.get(&node)?.get(place)? as usize));
        let on_path = self.path.iter().filter_map(|node| own(*node)).filter(|(_, at)| bytes.get(*at).is_some_and(|parts| *parts > 0));
        on_path.chain(picked.into_iter().filter_map(own)).collect()
    }

    pub fn parts(&self, seed: u32) -> Vec<(u32, Vec<SeedPart<'a>>)> {
        self.changed(seed).into_iter().filter_map(|(node, at)| Some((node, self.data.abyss_parts(self.lord, &self.table.bytes, at)?))).collect()
    }
}
