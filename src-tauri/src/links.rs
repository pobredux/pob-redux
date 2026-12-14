use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use serde::Serialize;

use crate::game::Game;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Link {
    pub game: Game,
    pub url: String,
}

/// PoB's site ids for each game (Modules/BuildSiteTools.lua) and their share link prefixes.
const SITES_POE1: &[(&str, &str)] = &[
    ("maxroll", "https://maxroll.gg/poe/pob/"),
    ("pobcodes", "https://pob.codes/b/"),
    ("pobbin", "https://pobb.in/"),
    ("poeninja", "https://poe.ninja/poe1/pob/"),
    ("pastebin", "https://pastebin.com/"),
    ("pastebinproxy", "https://pastebin.com/"),
    ("rentry", "https://rentry.co/"),
    ("poedb", "https://poedb.tw/pob/"),
];
const SITES_POE2: &[(&str, &str)] = &[
    ("maxroll", "https://maxroll.gg/poe2/pob/"),
    ("pobbin", "https://pobb.in/"),
    ("poeninja", "https://poe.ninja/poe2/pob/"),
    ("poe2db", "https://poe2db.tw/pob/"),
    ("pastebin", "https://pastebin.com/"),
    ("pastebinproxy", "https://pastebin.com/"),
    ("rentry", "https://rentry.co/"),
];

pub fn parse(raw: &str) -> Option<Link> {
    let (scheme, rest) = raw.trim().split_once(':')?;
    let (game, sites) = match scheme.to_ascii_lowercase().as_str() {
        "pob" => (Game::Poe1, SITES_POE1),
        "pob2" => (Game::Poe2, SITES_POE2),
        _ => return None,
    };
    let rest = rest.trim_start_matches(['/', '\\']);
    let (site, id) = rest.split_once(['/', '\\'])?;
    let id = id.trim_matches(['/', '\\']);
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_graphic()) {
        return None;
    }
    let (_, prefix) = sites.iter().find(|(s, _)| s.eq_ignore_ascii_case(site))?;
    Some(Link { game, url: format!("{prefix}{id}") })
}

pub fn from_args() -> Option<Link> {
    std::env::args().skip(1).find_map(|a| parse(&a))
}

static OWNED: std::sync::Mutex<Option<(u16, String)>> = std::sync::Mutex::new(None);

fn handoff_file() -> PathBuf {
    #[cfg(unix)]
    {
        if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute()) {
            return dir.join("pob-redux-links.json");
        }
        let uid = unsafe { libc::geteuid() };
        return std::env::temp_dir().join(format!("pob-redux-links-{uid}.json"));
    }
    #[cfg(not(unix))]
    {
        std::env::temp_dir().join("pob-redux-links.json")
    }
}

fn read_handoff() -> Option<(u16, String)> {
    let text = std::fs::read_to_string(handoff_file()).ok()?;
    let info = serde_json::from_str::<serde_json::Value>(&text).ok()?;
    let port = info.get("port").and_then(|v| v.as_u64())? as u16;
    let token = info.get("token").and_then(|v| v.as_str())?.to_string();
    Some((port, token))
}

pub fn instance_running() -> bool {
    let Some((port, token)) = read_handoff() else { return false };
    let Ok(mut stream) = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_millis(300)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    if writeln!(stream, "{token}\nping").is_err() {
        return false;
    }
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).is_ok() && reply.trim() == "ok"
}

pub fn hand_off(raw: &str) -> bool {
    let Some((port, token)) = read_handoff() else { return false };
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(400)) else { return false };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    if writeln!(stream, "{token}\n{}", raw.trim()).is_err() {
        return false;
    }
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).is_ok() && reply.trim() == "ok"
}

pub fn cleanup() {
    let Some((port, token)) = OWNED.lock().unwrap().take() else { return };
    if read_handoff().as_ref() == Some(&(port, token)) {
        let _ = std::fs::remove_file(handoff_file());
    }
}

fn write_handoff(path: &PathBuf, content: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let _ = std::fs::remove_file(path);
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)?;
        f.write_all(content)
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, content)
    }
}

/// The token in the hand-off file keeps other local programs from injecting links.
pub fn listen(deliver: impl Fn(Link) + Send + 'static) {
    let Ok(listener) = TcpListener::bind(("127.0.0.1", 0)) else { return };
    let Ok(port) = listener.local_addr().map(|a| a.port()) else { return };
    let mut bytes = [0u8; 24];
    if getrandom::fill(&mut bytes).is_err() {
        return;
    }
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let path = handoff_file();
    let payload = serde_json::json!({ "port": port, "token": token }).to_string();
    if write_handoff(&path, payload.as_bytes()).is_err() {
        return;
    }
    *OWNED.lock().unwrap() = Some((port, token.clone()));
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let (mut given, mut raw) = (String::new(), String::new());
            {
                let mut reader = BufReader::new((&stream).take(4096));
                if reader.read_line(&mut given).is_err() || reader.read_line(&mut raw).is_err() {
                    continue;
                }
            }
            if given.trim() != token {
                continue;
            }
            if raw.trim() == "ping" {
                let _ = stream.write_all(b"ok\n");
                continue;
            }
            let Some(link) = parse(&raw) else { continue };
            let _ = stream.write_all(b"ok\n");
            deliver(link);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{parse, Link};
    use crate::game::Game;

    #[test]
    fn links() {
        assert_eq!(parse("pob://pobbin/abc123"), Some(Link { game: Game::Poe1, url: "https://pobb.in/abc123".into() }));
        assert_eq!(parse("pob://PoeNinja/xyz/"), Some(Link { game: Game::Poe1, url: "https://poe.ninja/poe1/pob/xyz".into() }));
        assert_eq!(parse("pob2://poeninja/xyz"), Some(Link { game: Game::Poe2, url: "https://poe.ninja/poe2/pob/xyz".into() }));
        assert_eq!(
            parse("pob://poeninja/overview/code?account=Some-1234&name=Char%25C3%25A9&overview=covens&type=exp"),
            Some(Link { game: Game::Poe1, url: "https://poe.ninja/poe1/pob/overview/code?account=Some-1234&name=Char%25C3%25A9&overview=covens&type=exp".into() })
        );
        assert_eq!(parse("pob2://maxroll/g312000h"), Some(Link { game: Game::Poe2, url: "https://maxroll.gg/poe2/pob/g312000h".into() }));
        assert_eq!(parse(r"pob:\\poedb\abc"), Some(Link { game: Game::Poe1, url: "https://poedb.tw/pob/abc".into() }));
        assert_eq!(parse("pob2://poedb/abc"), None);
        assert_eq!(parse("pob://pobbin/a b"), None);
        assert_eq!(parse("pob://pobbin/"), None);
        assert_eq!(parse("https://pobb.in/abc"), None);
    }
}
