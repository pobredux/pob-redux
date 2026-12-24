use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

const CAP: usize = 100;
const MAX_TEXT: usize = 64 * 1024;
#[cfg(not(target_os = "linux"))]
const POLL: std::time::Duration = std::time::Duration::from_millis(400);

// What password managers offer beside a secret so clipboard history leaves it out.
const PRIVATE_MARKERS: &[&str] = &[
    "x-kde-passwordManagerHint",
    "org.nspasteboard.ConcealedType",
    "org.nspasteboard.TransientType",
    "ExcludeClipboardContentFromMonitorProcessing",
    "Clipboard Viewer Ignore",
    // Windows offers it as 1 too; the watcher lists it only when it is 0.
    HISTORY_FORMAT,
];
const HISTORY_FORMAT: &str = "CanIncludeInClipboardHistory";

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Pob,
    Game,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CopiedItem {
    id: u64,
    // In English: PoB's own text for the item, or the game's text for one PoB cannot read.
    text: String,
    rarity: Option<String>,
    name: String,
    base: Option<String>,
    item_level: Option<u32>,
    advanced: bool,
    kind: Kind,
    stack: Option<u32>,
    #[serde(skip)]
    copied: String,
}

#[derive(Serialize, Clone)]
pub struct Status {
    epoch: u64,
    watching: bool,
    items: Vec<CopiedItem>,
    error: Option<String>,
}

#[derive(Default)]
struct Stopper {
    stopped: AtomicBool,
    wake: Mutex<Option<Box<dyn Fn() + Send>>>,
}

impl Stopper {
    fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        if let Some(wake) = self.wake.lock().unwrap().as_ref() {
            wake();
        }
    }

    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }
}

#[derive(Default)]
struct Collection {
    epoch: u64,
    switching: bool,
    items: Vec<CopiedItem>,
}

impl Collection {
    fn reset(&mut self) {
        self.epoch += 1;
        self.items.clear();
    }

    fn begin_game_change(&mut self) {
        self.switching = true;
        self.reset();
    }

    fn finish_game_change(&mut self) {
        self.reset();
        self.switching = false;
    }

    fn add(&mut self, epoch: u64, item: CopiedItem) -> bool {
        !self.switching && epoch == self.epoch && merge(&mut self.items, item)
    }
}

#[derive(Serialize, Clone)]
struct Candidate {
    epoch: u64,
    copied: String,
}

static ITEMS: Mutex<Collection> = Mutex::new(Collection { epoch: 0, switching: false, items: Vec::new() });
static WATCH: Mutex<Option<Arc<Stopper>>> = Mutex::new(None);
static ERROR: Mutex<Option<String>> = Mutex::new(None);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static NAMES: Mutex<Option<(PathBuf, Arc<HashSet<String>>)>> = Mutex::new(None);

fn status() -> Status {
    let watch = WATCH.lock().unwrap();
    let collection = ITEMS.lock().unwrap();
    Status {
        epoch: collection.epoch,
        watching: watch.is_some(),
        items: collection.items.clone(),
        error: ERROR.lock().unwrap().clone(),
    }
}

fn publish(app: &AppHandle) -> Status {
    let s = status();
    let _ = app.emit("copied-items", s.clone());
    s
}

#[tauri::command]
pub fn copied_items() -> Status {
    status()
}

#[tauri::command]
pub fn copied_items_watch(app: AppHandle, on: bool) -> Status {
    let mut watch = WATCH.lock().unwrap();
    if let Some(stop) = watch.take() {
        stop.stop();
    }
    let epoch = {
        let mut collection = ITEMS.lock().unwrap();
        collection.epoch += 1;
        collection.epoch
    };
    if on {
        *ERROR.lock().unwrap() = None;
        let stop = Arc::new(Stopper::default());
        let (mine, handle) = (stop.clone(), app.clone());
        let spawned = std::thread::Builder::new().name("copied-items".into()).spawn(move || {
            let mut found = |text: String| {
                if let Some(text) = candidate(&text) {
                    let _ = handle.emit_to("main", "copied-items:candidate", Candidate { epoch, copied: text });
                }
            };
            let result = platform::watch(&mine, &mut found);
            let mut watch = WATCH.lock().unwrap();
            if watch.as_ref().is_some_and(|s| Arc::ptr_eq(s, &mine)) {
                *watch = None;
                drop(watch);
                if let Err(e) = result {
                    log::warn!("collect items: {e}");
                    *ERROR.lock().unwrap() = Some(e);
                }
                publish(&handle);
            }
        });
        match spawned {
            Ok(_) => *watch = Some(stop),
            Err(e) => *ERROR.lock().unwrap() = Some(e.to_string()),
        }
    }
    drop(watch);
    publish(&app)
}

// `copied` is the clipboard text, `text` what PoB made of it.
#[tauri::command]
pub fn copied_items_add(app: AppHandle, epoch: u64, copied: String, text: String) -> Status {
    let changed = {
        let watch = WATCH.lock().unwrap();
        let mut collection = ITEMS.lock().unwrap();
        let item = describe(NEXT_ID.fetch_add(1, Ordering::Relaxed), copied, text);
        watch.is_some() && collection.add(epoch, item)
    };
    if changed { publish(&app) } else { status() }
}

// For text PoB's parser rejected; `text` is the game's text in English.
#[tauri::command]
pub fn copied_items_add_game(app: AppHandle, state: tauri::State<'_, crate::AppState>, epoch: u64, copied: String, text: String) -> Status {
    let names = game_names(&state.pob_root());
    let changed = {
        let watch = WATCH.lock().unwrap();
        let mut collection = ITEMS.lock().unwrap();
        let item = describe_game(NEXT_ID.fetch_add(1, Ordering::Relaxed), copied, text, &names);
        watch.is_some() && item.is_some_and(|item| collection.add(epoch, item))
    };
    if changed { publish(&app) } else { status() }
}

pub(crate) fn before_game_change(app: &AppHandle) -> bool {
    let watching = status().watching;
    copied_items_watch(app.clone(), false);
    ITEMS.lock().unwrap().begin_game_change();
    publish(app);
    watching
}

pub(crate) fn after_game_change(app: &AppHandle, watching: bool) {
    ITEMS.lock().unwrap().finish_game_change();
    copied_items_watch(app.clone(), watching);
}

// Without an id, clears the list.
#[tauri::command]
pub fn copied_items_remove(app: AppHandle, id: Option<u64>) -> Status {
    ITEMS.lock().unwrap().items.retain(|i| id.is_some_and(|id| i.id != id));
    publish(&app)
}

pub(crate) fn tool_output() -> Value {
    let s = status();
    let items: Vec<Value> = s
        .items
        .iter()
        .map(|i| json!({ "id": i.id, "kind": i.kind, "rarity": i.rarity, "name": i.name, "base": i.base, "itemLevel": i.item_level, "stack": i.stack, "advanced": i.advanced, "text": i.text }))
        .collect();
    let mut out = json!({ "collecting": s.watching, "items": items });
    if s.items.is_empty() {
        out["note"] = json!("Nothing collected yet. The player turns on Collect items in the Items tab, then copies items in game with Ctrl+C or Ctrl+Alt+C.");
    }
    out
}

// Clipboard text worth showing PoB: every Ctrl+C item text has a `--------` separator.
fn candidate(text: &str) -> Option<String> {
    if text.len() > MAX_TEXT {
        return None;
    }
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.trim();
    text.lines().any(|l| l.trim() == "--------").then(|| text.to_string())
}

fn is_private(offered: &[&str]) -> bool {
    offered.iter().any(|t| PRIVATE_MARKERS.contains(t))
}

// Reads PoB's text: `Rarity:`, the name, and the base below it for a titled item.
fn describe(id: u64, copied: String, text: String) -> CopiedItem {
    let mut lines = text.lines().map(str::trim);
    let rarity = lines.next().and_then(|l| l.strip_prefix("Rarity:")).map(|r| r.trim().to_string());
    let name = lines.next().unwrap_or_default().to_string();
    let base = matches!(rarity.as_deref(), Some("RARE" | "UNIQUE" | "RELIC")).then(|| lines.next().map(str::to_string)).flatten();
    let (item_level, advanced) = (item_level(&text), advanced(&copied));
    CopiedItem { id, text, rarity, name, base, item_level, advanced, kind: Kind::Pob, stack: None, copied }
}

fn item_level(text: &str) -> Option<u32> {
    text.lines().find_map(|l| l.trim().strip_prefix("Item Level:")).and_then(|v| v.trim().parse().ok())
}

fn advanced(copied: &str) -> bool {
    copied.lines().map(str::trim).any(|l| l.len() > 1 && l.starts_with('{') && l.ends_with('}'))
}

// Kept only with the game's full header and a name PoB's data for the active game knows.
fn describe_game(id: u64, copied: String, text: String, names: &HashSet<String>) -> Option<CopiedItem> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    lines.first()?.strip_prefix("Item Class:")?;
    let rarity = lines.get(1)?.strip_prefix("Rarity:")?.trim().to_uppercase();
    let end = lines.iter().position(|l| *l == "--------")?;
    let header = lines.get(2..end)?;
    let (name, base) = (header.first()?.to_string(), (header.len() > 1).then(|| header[header.len() - 1].to_string()));
    if !names.contains(base.as_deref().unwrap_or(&name)) {
        return None;
    }
    let stack = lines.get(end + 1).and_then(|l| stack_size(l));
    let (item_level, advanced) = (item_level(&text), advanced(&copied));
    Some(CopiedItem { id, text, rarity: Some(rarity), name, base, item_level, advanced, kind: Kind::Game, stack, copied })
}

// The line under the header of a stackable, "Stack Size: 1,234/5,000" in any language; the first count is held.
fn stack_size(line: &str) -> Option<u32> {
    let (held, max) = line.rsplit_once(':')?.1.split_once('/')?;
    let count = |s: &str| {
        let s = s.trim();
        let digits: String = s.chars().filter(char::is_ascii_digit).collect();
        (!digits.is_empty() && s.chars().all(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | ' ' | '\u{a0}' | '\u{202f}'))).then_some(digits)
    };
    count(max)?;
    count(held)?.parse().ok()
}

fn game_names(pob_root: &Path) -> Arc<HashSet<String>> {
    let mut cache = NAMES.lock().unwrap();
    if let Some((root, names)) = cache.as_ref() {
        if root == pob_root {
            return names.clone();
        }
    }
    let read = |file: &str| std::fs::read_to_string(pob_root.join("Data").join(file)).unwrap_or_default();
    let names = Arc::new(lua_names(&read("CurrencyNames.lua"), &read("ModRunes.lua")));
    *cache = Some((pob_root.to_path_buf(), names.clone()));
    names
}

// CurrencyNames maps metadata ids to names; ModRunes (runes, soul cores, idols) is keyed by name.
fn lua_names(currency: &str, runes: &str) -> HashSet<String> {
    let values = currency.lines().filter_map(|l| l.strip_prefix("\t[\"")?.split_once("\"] = \"")?.1.strip_suffix("\","));
    let keys = runes.lines().filter_map(|l| l.strip_prefix("\t[\"")?.strip_suffix("\"] = {"));
    values.chain(keys).map(str::to_string).collect()
}

// The mod lines both copy styles share: no `{ … }` headers, roll ranges, reminder text or notes after a dash.
fn rolls(copied: &str) -> Vec<String> {
    let mut depth = 0u32;
    let bare: String = copied
        .chars()
        .filter(|c| match c {
            '(' => {
                depth += 1;
                false
            }
            ')' => {
                depth = depth.saturating_sub(1);
                false
            }
            _ => depth == 0,
        })
        .collect();
    let mut lines: Vec<String> = bare
        .lines()
        .map(|l| l.split(" — ").next().unwrap_or_default().trim())
        .filter(|l| !l.is_empty() && !l.starts_with('{'))
        .map(str::to_string)
        .collect();
    lines.sort_unstable();
    lines
}

// A rare's random name identifies it; two of one unique, magic or normal item differ only in their rolls.
fn same_item(a: &CopiedItem, b: &CopiedItem) -> bool {
    a.kind == b.kind && a.name == b.name && a.base == b.base && a.item_level == b.item_level && (a.rarity.as_deref() == Some("RARE") || rolls(&a.copied) == rolls(&b.copied))
}

// Newest first. The same text is kept once, a new count of a stack replaces the old one, and an advanced copy (Ctrl+Alt+C) replaces the plain copy of that item.
fn merge(list: &mut Vec<CopiedItem>, item: CopiedItem) -> bool {
    if list.iter().any(|i| i.copied == item.copied) {
        return false;
    }
    if item.stack.is_some() {
        list.retain(|i| !(i.stack.is_some() && i.kind == item.kind && i.name == item.name));
    } else if let Some(at) = list.iter().position(|i| same_item(i, &item)) {
        match (list[at].advanced, item.advanced) {
            (true, false) => return false,
            (false, true) => {
                list.remove(at);
            }
            _ => {}
        }
    }
    list.insert(0, item);
    list.truncate(CAP);
    true
}

// Change detection over a counter the system bumps on every copy; the first value is what was there before watching.
#[derive(Default)]
struct Changes(Option<u64>);

impl Changes {
    fn changed(&mut self, stamp: u64) -> bool {
        let new = self.0.is_some_and(|last| last != stamp);
        self.0 = Some(stamp);
        new
    }
}

#[cfg(windows)]
mod platform {
    use super::{is_private, Changes, Stopper, HISTORY_FORMAT, POLL, PRIVATE_MARKERS};
    use clipboard_win::{raw, Clipboard};

    pub(super) fn watch(stop: &Stopper, found: &mut dyn FnMut(String)) -> Result<(), String> {
        let mut changes = Changes::default();
        while !stop.stopped() {
            if changes.changed(raw::seq_num().map_or(0, |n| u64::from(n.get()))) {
                if let Some(text) = read() {
                    found(text);
                }
            }
            std::thread::sleep(POLL);
        }
        Ok(())
    }

    fn read() -> Option<String> {
        let _open = Clipboard::new_attempts(10).ok()?;
        let offered: Vec<&str> = PRIVATE_MARKERS.iter().copied().filter(|name| marked(name)).collect();
        if is_private(&offered) {
            return None;
        }
        let mut out = Vec::new();
        raw::get_string(&mut out).ok()?;
        String::from_utf8(out).ok()
    }

    fn marked(name: &str) -> bool {
        let Some(format) = raw::register_format(name).map(|f| f.get()).filter(|f| raw::is_format_avail(*f)) else {
            return false;
        };
        if name != HISTORY_FORMAT {
            return true;
        }
        let mut value = [1u8; 4];
        raw::get(format, &mut value).is_ok() && u32::from_le_bytes(value) == 0
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{is_private, Changes, Stopper, POLL};
    use objc2::rc::autoreleasepool;
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};

    pub(super) fn watch(stop: &Stopper, found: &mut dyn FnMut(String)) -> Result<(), String> {
        let mut changes = Changes::default();
        while !stop.stopped() {
            autoreleasepool(|_| {
                let board = NSPasteboard::generalPasteboard();
                if changes.changed(board.changeCount() as u64) {
                    if let Some(text) = read(&board) {
                        found(text);
                    }
                }
            });
            std::thread::sleep(POLL);
        }
        Ok(())
    }

    fn read(board: &NSPasteboard) -> Option<String> {
        let types: Vec<String> = board.types().map(|t| t.iter().map(|t| t.to_string()).collect()).unwrap_or_default();
        if is_private(&types.iter().map(String::as_str).collect::<Vec<_>>()) {
            return None;
        }
        board.stringForType(unsafe { NSPasteboardTypeString }).map(|s| s.to_string())
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::io::Read;
    use std::time::Duration;

    use super::{is_private, Changes, Stopper, MAX_TEXT, PRIVATE_MARKERS};

    const TEXT_TYPES: &[&str] = &["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];

    // Wayland data-control selection events where the compositor has them (KWin, wlroots), else X11 XFixes (GNOME through Xwayland, X11 sessions).
    pub(super) fn watch(stop: &Stopper, found: &mut dyn FnMut(String)) -> Result<(), String> {
        match wayland(stop, found) {
            Err(e) if std::env::var_os("DISPLAY").is_some() => x11(stop, found).map_err(|x| format!("{e}; X11: {x}")),
            Err(e) => Err(e),
            Ok(result) => result,
        }
    }

    // The outer error means data-control is unavailable here.
    fn wayland(stop: &Stopper, found: &mut dyn FnMut(String)) -> Result<Result<(), String>, String> {
        use wl_clipboard_rs::paste::Seat;
        use wl_clipboard_rs::watch::{ClipboardEvent, ClipboardType, Watcher};

        let mut watcher = Watcher::new(ClipboardType::Regular, Seat::Unspecified).map_err(|e| e.to_string())?;
        let cancel = watcher.cancel_handle();
        *stop.wake.lock().unwrap() = Some(Box::new(move || cancel.cancel()));
        if stop.stopped() {
            return Ok(Ok(()));
        }
        let (mut changes, mut events) = (Changes::default(), 0);
        Ok(loop {
            let event = match watcher.next_event() {
                Ok(Some(event)) => event,
                Ok(None) => break Ok(()),
                Err(e) => break Err(e.to_string()),
            };
            events += 1;
            let fresh = changes.changed(events);
            let ClipboardEvent::Changed { mime_types, mut offer, .. } = event else { continue };
            let offered: Vec<&str> = mime_types.iter().map(String::as_str).collect();
            let Some(mime) = TEXT_TYPES.iter().find(|t| offered.contains(t)) else { continue };
            if !fresh || is_private(&offered) {
                continue;
            }
            if let Some(text) = offer.receive(mime).ok().and_then(read_pipe) {
                found(text);
            }
        })
    }

    // A source that never closes its end must not stall the watcher.
    fn read_pipe(mut pipe: impl Read + Send + 'static) -> Option<String> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let ok = (&mut pipe).take(MAX_TEXT as u64 + 1).read_to_end(&mut buf).is_ok();
            let _ = tx.send(ok.then_some(buf));
        });
        String::from_utf8(rx.recv_timeout(Duration::from_secs(2)).ok()??).ok()
    }

    fn x11(stop: &Stopper, found: &mut dyn FnMut(String)) -> Result<(), String> {
        use x11rb::connection::Connection;
        use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
        use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, CreateWindowAux, WindowClass};
        use x11rb::protocol::Event;

        let (conn, screen) = x11rb::connect(None).map_err(|e| e.to_string())?;
        let root = conn.setup().roots[screen].root;
        let window = conn.generate_id().map_err(|e| e.to_string())?;
        conn.create_window(0, window, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new()).map_err(|e| e.to_string())?;
        conn.xfixes_query_version(5, 0).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
        let atom = |name: &str| -> Result<u32, String> {
            Ok(conn.intern_atom(false, name.as_bytes()).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?.atom)
        };
        let [clipboard, targets, utf8, property, incr] =
            ["CLIPBOARD", "TARGETS", "UTF8_STRING", "POB_REDUX_CLIPBOARD", "INCR"].map(|n| atom(n));
        let (clipboard, targets, utf8, property, incr) = (clipboard?, targets?, utf8?, property?, incr?);
        let markers = PRIVATE_MARKERS.iter().map(|m| atom(m)).collect::<Result<Vec<_>, _>>()?;
        conn.xfixes_select_selection_input(window, clipboard, SelectionEventMask::SET_SELECTION_OWNER).map_err(|e| e.to_string())?;
        conn.flush().map_err(|e| e.to_string())?;

        let fetch = |target: u32, time: u32| -> Option<x11rb::protocol::xproto::GetPropertyReply> {
            conn.convert_selection(window, clipboard, target, property, time).ok()?;
            conn.flush().ok()?;
            let deadline = std::time::Instant::now() + Duration::from_secs(1);
            loop {
                match conn.poll_for_event().ok()? {
                    Some(Event::SelectionNotify(n)) if n.requestor == window => {
                        if n.property == x11rb::NONE {
                            return None;
                        }
                        break;
                    }
                    Some(_) => {}
                    None if std::time::Instant::now() > deadline => return None,
                    None => std::thread::sleep(Duration::from_millis(10)),
                }
            }
            let reply = conn.get_property(true, window, property, AtomEnum::ANY, 0, (MAX_TEXT / 4) as u32).ok()?.reply().ok()?;
            (reply.type_ != incr).then_some(reply)
        };

        while !stop.stopped() {
            while let Some(event) = conn.poll_for_event().map_err(|e| e.to_string())? {
                let Event::XfixesSelectionNotify(e) = event else { continue };
                if e.owner == x11rb::NONE {
                    continue;
                }
                let Some(offered) = fetch(targets, e.selection_timestamp) else { continue };
                let offered: Vec<u32> = offered.value32().map(|v| v.collect()).unwrap_or_default();
                if offered.iter().any(|a| markers.contains(a)) || !offered.contains(&utf8) {
                    continue;
                }
                if let Some(text) = fetch(utf8, e.selection_timestamp).and_then(|r| String::from_utf8(r.value).ok()) {
                    found(text);
                }
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: &str = "Item Class: Rings\r\nRarity: Rare\r\nDusk Loop\r\nSapphire Ring\r\n--------\r\nItem Level: 80\r\n--------\r\n+20% to Cold Resistance (implicit)\r\n--------\r\n+50 to maximum Life";
    const ADVANCED: &str = "Item Class: Rings\nRarity: Rare\nDusk Loop\nSapphire Ring\n--------\nItem Level: 80\n--------\n{ Implicit Modifier — Elemental, Cold, Resistance }\n+20% to Cold Resistance (implicit)\n--------\n{ Prefix Modifier \"Hale\" (Tier: 9) — Life }\n+50(40-59) to maximum Life";
    const POB: &str = "Rarity: RARE\nDusk Loop\nSapphire Ring\nItem Level: 80\nImplicits: 1\n+20% to Cold Resistance\n+50 to maximum Life";

    fn item(copied: &str, text: &str) -> CopiedItem {
        describe(0, candidate(copied).unwrap(), text.to_string())
    }

    #[test]
    fn game_change_clears_items_and_fences_pending_candidates() {
        let mut collection = Collection::default();
        let old = collection.epoch;
        assert!(collection.add(old, item(PLAIN, POB)));
        collection.begin_game_change();
        assert!(collection.items.is_empty());
        assert!(!collection.add(old, item(ADVANCED, POB)), "a completed preview from the old game is discarded");
        let during = collection.epoch;
        assert!(!collection.add(during, item(PLAIN, POB)), "copies are blocked while the engine is switching");
        collection.finish_game_change();
        assert!(!collection.add(during, item(PLAIN, POB)), "a copy started during the switch is discarded too");
        assert!(collection.items.is_empty());
        assert!(collection.add(collection.epoch, item(PLAIN, POB)), "new-game copies are accepted");
        collection.begin_game_change();
        collection.finish_game_change();
        assert!(!collection.add(old, item(PLAIN, POB)), "switching back must not revive old candidates");
    }

    #[test]
    fn changes_need_a_new_stamp_after_the_first() {
        let mut c = Changes::default();
        assert!(!c.changed(7), "what was copied before watching is not collected");
        assert!(!c.changed(7));
        assert!(c.changed(8));
        assert!(!c.changed(8));
        assert!(c.changed(3), "a counter that wraps or restarts still counts as a change");
    }

    #[test]
    fn password_manager_markers_are_private() {
        assert!(is_private(&["text/plain;charset=utf-8", "x-kde-passwordManagerHint"]));
        assert!(is_private(&["public.utf8-plain-text", "org.nspasteboard.ConcealedType"]));
        assert!(is_private(&["org.nspasteboard.TransientType"]));
        assert!(is_private(&["ExcludeClipboardContentFromMonitorProcessing"]));
        assert!(is_private(&["Clipboard Viewer Ignore"]));
        assert!(is_private(&["CanIncludeInClipboardHistory"]));
        assert!(!is_private(&["text/plain;charset=utf-8", "application/x.winewayland.tag"]));
        assert!(!is_private(&[]));
    }

    #[test]
    fn candidates_need_a_separator_and_lose_crlf() {
        let tr = "Eşya Sınıfı: Biriktirilebilir Para\r\nNadirlik: Para Birimi\r\nBilgelik Parşömeni\r\n--------\r\nİstif Boyutu: 27/40\r\n";
        assert_eq!(candidate(tr).unwrap(), "Eşya Sınıfı: Biriktirilebilir Para\nNadirlik: Para Birimi\nBilgelik Parşömeni\n--------\nİstif Boyutu: 27/40");
        assert!(candidate("Rarity: Rare\nhunter2").is_none());
        assert!(candidate("hello").is_none());
        assert!(candidate(&format!("--------\n{}", "a".repeat(MAX_TEXT))).is_none());
    }

    #[test]
    fn describe_reads_pob_text() {
        let i = item(PLAIN, POB);
        assert_eq!((i.rarity.as_deref(), i.name.as_str(), i.base.as_deref(), i.item_level), (Some("RARE"), "Dusk Loop", Some("Sapphire Ring"), Some(80)));
        assert!(!i.advanced);
        assert!(item(ADVANCED, POB).advanced);
        let magic = describe(0, "x".into(), "Rarity: MAGIC\nHale Sapphire Ring\nItem Level: 12".into());
        assert_eq!((magic.name.as_str(), magic.base, magic.item_level), ("Hale Sapphire Ring", None, Some(12)));
    }

    #[test]
    fn merge_dedupes_and_prefers_advanced_copies() {
        let mut list = Vec::new();
        assert!(merge(&mut list, item(PLAIN, POB)));
        assert!(!merge(&mut list, item(PLAIN, POB)), "the same text once");
        assert!(merge(&mut list, item(ADVANCED, POB)));
        assert_eq!(list.len(), 1, "the advanced copy replaces the plain one");
        assert!(list[0].advanced);
        assert!(!merge(&mut list, item(PLAIN, POB)), "a plain copy does not replace an advanced one");
        let other = POB.replace("Item Level: 80", "Item Level: 81");
        assert!(merge(&mut list, item(&PLAIN.replace("80", "81"), &other)));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].item_level, Some(81), "newest first");
    }

    #[test]
    fn merge_keeps_two_rolls_of_one_unique() {
        let belt = |life: u32, advanced: bool| {
            let (header, range) = if advanced { ("{ Unique Modifier — Life }\n", "(40-60)") } else { ("", "") };
            let copied = format!("Item Class: Belts\nRarity: Unique\nHeadhunter\nHeavy Belt\n--------\nItem Level: 82\n--------\n{header}+{life}{range} to maximum Life\n(Reminder text)");
            item(&copied, &format!("Rarity: UNIQUE\nHeadhunter\nHeavy Belt\nItem Level: 82\n+{life} to maximum Life"))
        };
        let state = |list: &[CopiedItem]| list.iter().map(|i| (i.text.contains("+40"), i.advanced)).collect::<Vec<_>>();
        let mut list = Vec::new();
        assert!(merge(&mut list, belt(40, false)));
        assert!(merge(&mut list, belt(60, false)));
        assert!(merge(&mut list, belt(40, true)));
        assert_eq!(state(&list), [(true, true), (false, false)], "the advanced copy replaces its own plain copy only");
        assert!(!merge(&mut list, belt(40, false)));
        list.remove(1);
        assert!(merge(&mut list, belt(60, false)), "a plain copy of the other roll is kept");
    }

    const SCROLLS: &str = "Item Class: Stackable Currency\r\nRarity: Currency\r\nScroll of Wisdom\r\n--------\r\nStack Size: 27/40\r\n--------\r\nIdentifies an item\r\n";
    // What the game-locale translation makes of the Turkish copy.
    const SCROLLS_TR: &str = "Item Class: Stackable Currency\nRarity: Currency\nScroll of Wisdom\n--------\nİstif Boyutu: 27/40";

    fn names() -> HashSet<String> {
        let currency = "return {\r\n\t[\"Metadata/Items/Currency/CurrencyIdentification\"] = \"Scroll of Wisdom\",\r\n}\r\n";
        let runes = "return {\n\t[\"Lesser Iron Rune\"] = {\n\t\t[\"weapon\"] = {\n\t\t},\n\t},\n}\n";
        let mut names = lua_names(currency, runes);
        names.insert("Waystone (Tier 15)".into());
        names
    }

    fn game(copied: &str, english: &str) -> Option<CopiedItem> {
        describe_game(0, candidate(copied)?, candidate(english)?, &names())
    }

    #[test]
    fn lua_names_read_currency_values_and_rune_keys() {
        let n = names();
        assert!(n.contains("Scroll of Wisdom") && n.contains("Lesser Iron Rune"));
        assert!(!n.contains("weapon") && !n.contains("Metadata/Items/Currency/CurrencyIdentification"));
    }

    #[test]
    fn game_items_keep_an_english_currency_stack() {
        let i = game(SCROLLS, SCROLLS).unwrap();
        assert_eq!((i.kind, i.name.as_str(), i.rarity.as_deref(), i.stack), (Kind::Game, "Scroll of Wisdom", Some("CURRENCY"), Some(27)));
        assert!(!i.text.contains('\r'));
        let rune = game("Item Class: Socketable\nRarity: Currency\nLesser Iron Rune\n--------\nStack Size: 1,234/5,000", "Item Class: Socketable\nRarity: Currency\nLesser Iron Rune\n--------\nStack Size: 1,234/5,000").unwrap();
        assert_eq!(rune.stack, Some(1234));
    }

    #[test]
    fn game_items_keep_a_turkish_copy_after_translation() {
        let copied = "Eşya Sınıfı: Biriktirilebilir Para\r\nNadirlik: Para Birimi\r\nBilgelik Parşömeni\r\n--------\r\nİstif Boyutu: 27/40";
        let i = game(copied, SCROLLS_TR).unwrap();
        assert_eq!((i.name.as_str(), i.stack), ("Scroll of Wisdom", Some(27)));
        assert!(game(copied, copied).is_none(), "an untranslated header is not the game's English header");
    }

    #[test]
    fn game_items_need_a_known_name_the_header_and_a_separator() {
        assert!(game(&SCROLLS.replace("Scroll of Wisdom", "Scroll of Wealth"), &SCROLLS.replace("Scroll of Wisdom", "Scroll of Wealth")).is_none());
        let no_separator = "Item Class: Stackable Currency\nRarity: Currency\nScroll of Wisdom\nStack Size: 27/40";
        assert!(describe_game(0, no_separator.into(), no_separator.into(), &names()).is_none());
        assert!(game("Rarity: Currency\nScroll of Wisdom\n--------", "Rarity: Currency\nScroll of Wisdom\n--------").is_none(), "a Rarity line alone is not enough");
        assert!(game("Item Class: Stackable Currency\nRarity: Currency\n--------\nScroll of Wisdom", "Item Class: Stackable Currency\nRarity: Currency\n--------\nScroll of Wisdom").is_none());
    }

    #[test]
    fn game_item_names_come_from_the_active_game() {
        let read = |game: &str, file: &str| std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("resources").join(game).join("Data").join(file)).unwrap_or_default();
        let poe2 = lua_names(&read("pob", "CurrencyNames.lua"), &read("pob", "ModRunes.lua"));
        let poe1 = lua_names(&read("pob1", "CurrencyNames.lua"), &read("pob1", "ModRunes.lua"));
        for name in ["Scroll of Wisdom", "Exalted Orb", "Lesser Iron Rune", "Soul Core of Tacati", "Greater Essence of Battle"] {
            assert!(poe2.contains(name), "PoE2 data names {name}");
        }
        assert!(poe1.contains("Omen of Fortune") && !poe2.contains("Omen of Fortune"), "a PoE1 currency is not accepted in PoE2");
        assert!(!poe1.contains("Lesser Iron Rune"));
    }

    #[test]
    fn a_new_stack_size_replaces_the_row() {
        let mut list = Vec::new();
        assert!(merge(&mut list, game(SCROLLS, SCROLLS).unwrap()));
        assert!(!merge(&mut list, game(SCROLLS, SCROLLS).unwrap()), "the same text once");
        assert!(merge(&mut list, item(PLAIN, POB)));
        let more = SCROLLS.replace("27/40", "28/40");
        assert!(merge(&mut list, game(&more, &more).unwrap()));
        assert_eq!(list.iter().map(|i| (i.kind, i.stack)).collect::<Vec<_>>(), [(Kind::Game, Some(28)), (Kind::Pob, None)]);
    }

    #[test]
    fn two_waystones_of_one_tier_are_both_kept() {
        let waystone = |mod_line: &str| {
            let text = format!("Item Class: Waystones\r\nRarity: Magic\r\nWaystone (Tier 15)\r\n--------\r\nWaystone Tier: 15\r\n--------\r\nItem Level: 79\r\n--------\r\n{mod_line}");
            game(&text, &text).unwrap()
        };
        let mut list = Vec::new();
        assert!(merge(&mut list, waystone("20% increased Monster Damage")));
        assert!(merge(&mut list, waystone("30% more Monster Life")));
        assert_eq!(list.len(), 2);
        assert!(list.iter().all(|i| i.stack.is_none() && i.item_level == Some(79)));
    }

    #[test]
    fn game_items_follow_the_game_change_fence() {
        let mut collection = Collection::default();
        let old = collection.epoch;
        collection.begin_game_change();
        assert!(!collection.add(collection.epoch, game(SCROLLS, SCROLLS).unwrap()), "a copy during the switch is not kept");
        collection.finish_game_change();
        assert!(!collection.add(old, game(SCROLLS, SCROLLS).unwrap()));
        assert!(collection.add(collection.epoch, game(SCROLLS, SCROLLS).unwrap()));
    }

    #[test]
    fn merge_caps_the_list() {
        let mut list = Vec::new();
        for n in 0..CAP + 5 {
            let pob = format!("Rarity: RARE\nItem {n}\nSapphire Ring\nItem Level: 80");
            assert!(merge(&mut list, item(&format!("Rarity: Rare\nItem {n}\n--------"), &pob)));
        }
        assert_eq!(list.len(), CAP);
        assert_eq!(list[0].name, format!("Item {}", CAP + 4));
    }
}
