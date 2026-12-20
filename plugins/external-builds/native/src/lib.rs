use pobredux_plugin_api::{Game, Host, Plugin};
use regex::Regex;
use serde_json::{json, Value};

mod directories;
mod guide_export;

pub struct ExternalBuilds;
pub static PLUGIN: ExternalBuilds = ExternalBuilds;
const POHX: &str = "https://pohx.net/";
const QUANTRIK: &str = "https://gist.githubusercontent.com/Quantrik/fa28c91162b907b74951d359b8aba307/raw/dcee902b522c24979d4ac059e3aa89d8af0852e0/builds.md";
const QUANTRIK_PAGE: &str = "https://gist.github.com/Quantrik/fa28c91162b907b74951d359b8aba307";

fn text(host: &dyn Host, url: &str, max: usize) -> Result<String, String> {
    String::from_utf8(host.fetch(url, max as u64)?).map_err(|_| "source_not_text".into())
}

fn entry(title: &str, author: &str, url: &str, catalogue: &str) -> Value {
    json!({ "title": title.trim(), "author": author.trim(), "buildUrl": url, "url": catalogue, "catalogue": catalogue })
}

fn pohx(body: &str) -> Vec<Value> {
    let labels = Regex::new(r#"(?s)<label\b[^>]*title="(https://pobb\.in/[A-Za-z0-9_-]+)"[^>]*>\s*([^<]+)\s*</label>"#).unwrap();
    labels.captures_iter(body).take(40).map(|c| entry(&c[2], "Pohx", &c[1], POHX)).collect()
}

fn quantrik(body: &str) -> Vec<Value> {
    let links = Regex::new(r"\[([^\]]+)\]\(\s*(https://pobb\.in/[A-Za-z0-9_-]+)\s*\)").unwrap();
    let mut builds = Vec::new();
    for line in body.lines().filter(|l| l.starts_with('|')).take(100) {
        let cols: Vec<_> = line.split('|').map(str::trim).collect();
        if cols.len() < 5 { continue; }
        for c in links.captures_iter(line).take(8) {
            builds.push(entry(&format!("3.19 · {} · {} · {}", cols[2], cols[3], &c[1]), cols[1], &c[2], QUANTRIK_PAGE));
        }
    }
    builds
}

const POE2BRAIN_INDEX: &str = "https://github.com/lifan-builds/poe2brain/releases/download/build-index/web_builds.json";

fn brain_export(url: &str) -> bool {
    url.strip_prefix("https://poe2brain.clifan.com/guides/")
        .and_then(|s| s.strip_suffix("/PoB2_ShareCode.txt"))
        .is_some_and(|s| !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
}

fn label(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
}

fn poe2brain(body: &str) -> Result<Vec<Value>, String> {
    let index: Value = serde_json::from_str(body).map_err(|_| "external_builds_invalid_catalogue")?;
    if index["schema_version"] != 1 { return Err("external_builds_invalid_catalogue".into()); }
    let rows = index["builds"].as_array().ok_or("external_builds_invalid_catalogue")?;
    let mut seen = std::collections::HashSet::new();
    Ok(rows.iter().filter_map(|row| {
        if row["source"] != "community_pob" { return None; }
        let title = label(&row["character"])?;
        let author = label(&row["account"])?;
        let url = row["ninja_url"].as_str()?;
        if !brain_export(url) || !seen.insert(url) { return None; }
        let mut build = entry(title, author, url, "https://github.com/lifan-builds/poe2brain/releases/tag/build-index");
        for (key, value) in [
            ("patch", &index["patch"]), ("league", &index["league"]),
            ("className", &row["class_name"]), ("ascendancy", &row["ascendancy"]), ("skill", &row["main_skill"]),
        ] {
            if let Some(text) = label(value) { build[key] = json!(text); }
        }
        Some(build)
    }).take(500).collect())
}

impl Plugin for ExternalBuilds {
    fn id(&self) -> &'static str { "external-builds" }
    fn games(&self) -> &'static [Game] { &[Game::Poe1, Game::Poe2] }
    fn command(&self, host: &dyn Host, name: &str, args: Value) -> Result<Value, String> {
        if name == "guide_export" {
            return guide_export::resolve(host, args["url"].as_str().unwrap_or_default()).map(Value::String);
        }
        if name == "export" && matches!(host.game(), Game::Poe2) {
            let url = args["url"].as_str().unwrap_or_default();
            if !brain_export(url) { return Err("external_builds_unknown_source".into()); }
            return text(host, url, 1024 * 1024).map(Value::String);
        }
        if name != "catalogue" { return Err("external_builds_unknown_command".into()); }
        let source = args["source"].as_str().unwrap_or_default();
        let builds = match (host.game(), source) {
            (Game::Poe1, "pohx") => pohx(&text(host, POHX, 512 * 1024)?),
            (Game::Poe1, "quantrik") => quantrik(&text(host, QUANTRIK, 512 * 1024)?),
            (Game::Poe2, "poe2brain") => poe2brain(&text(host, POE2BRAIN_INDEX, 2 << 20)?)?,
            (Game::Poe2, "ninja") => return Err("source_ninja_browser_required".into()),
            _ => directories::catalogue(host, source)?,
        };
        if builds.is_empty() { return Err("external_builds_unavailable".into()); }
        Ok(json!({ "builds": builds, "snapshot": false }))
    }
    fn guide(&self, _game: Game) -> Option<&'static str> {
        Some(include_str!("../library/guide.md"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pobredux_plugin_api::Dir;
    use std::path::{Path, PathBuf};

    struct Offline(Game, Option<&'static [u8]>);
    impl Host for Offline {
        fn game(&self) -> Game { self.0 }
        fn fetch(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
            assert_eq!((url, max), (POE2BRAIN_INDEX, 2 << 20));
            self.1.map(<[u8]>::to_vec).ok_or_else(|| "source_http:403".into())
        }
        fn engine(&self, _: &str, _: Value) -> Result<Value, String> { panic!("read-only catalogue") }
        fn dir(&self, _: Dir) -> Result<PathBuf, String> { panic!("no user files") }
        fn download(&self, _: &str, _: &Path, _: u64, _: &str) -> Result<(), String> { panic!("no downloads") }
        fn write_atomic(&self, _: &Path, _: &[u8]) -> Result<(), String> { panic!("no writes") }
        fn emit(&self, _: &str, _: Value) { panic!("no state changes") }
    }

    #[test]
    fn game_and_export_scope_are_enforced_before_fetching() {
        for source in ["maxroll", "mobalytics", "ninja", "poe2brain", "app2", "vault2"] {
            assert!(PLUGIN.command(&Offline(Game::Poe1, None), "catalogue", json!({ "source": source })).is_err());
        }
        for source in ["pohx", "quantrik", "app1", "vault1"] {
            assert!(PLUGIN.command(&Offline(Game::Poe2, None), "catalogue", json!({ "source": source })).is_err());
        }
        for url in ["https://poe2brain.clifan.com.evil.org/guides/a/PoB2_ShareCode.txt", "https://poe2brain.clifan.com/guides/../PoB2_ShareCode.txt", "https://poe2brain.clifan.com/guides/a%2fb/PoB2_ShareCode.txt", "https://127.0.0.1/PoB2_ShareCode.txt"] {
            assert_eq!(PLUGIN.command(&Offline(Game::Poe2, None), "export", json!({ "url": url })).unwrap_err(), "external_builds_unknown_source");
        }
        assert_eq!(PLUGIN.command(&Offline(Game::Poe2, None), "catalogue", json!({ "source": "ninja" })).unwrap_err(), "source_ninja_browser_required");
    }

    #[test]
    fn unavailable_catalogues_never_return_static_entries() {
        assert_eq!(PLUGIN.command(&Offline(Game::Poe2, None), "catalogue", json!({ "source": "poe2brain" })).unwrap_err(), "source_http:403");
        assert!(PLUGIN.command(&Offline(Game::Poe2, None), "catalogue", json!({ "source": "maxroll" })).is_err());
    }

    #[test]
    fn brain_accepts_only_unique_community_exports_and_string_metadata() {
        let url = "https://poe2brain.clifan.com/guides/example-1/PoB2_ShareCode.txt";
        let row = json!({"source":"community_pob", "character":"Example", "account":"Creator",
            "class_name":"Ranger", "main_skill":"Example skill", "ascendancy":3, "ninja_url":url});
        let mut foreign = row.clone();
        foreign["ninja_url"] = json!("https://example.org/guides/example-1/PoB2_ShareCode.txt");
        let mut other = row.clone();
        other["source"] = json!("profile");
        other["ninja_url"] = json!(url.replace("example-1", "example-2"));
        let data = json!({"schema_version":1, "patch":"1.0", "league":"Test", "builds":[foreign,other,row,row]});
        let builds = poe2brain(&data.to_string()).unwrap();
        assert_eq!(builds.len(), 1);
        let build = &builds[0];
        assert_eq!(build["buildUrl"], url);
        assert_eq!(build["title"], "Example");
        assert_eq!(build["author"], "Creator");
        assert_eq!(build["patch"], "1.0");
        assert_eq!(build["league"], "Test");
        assert_eq!(build["className"], "Ranger");
        assert_eq!(build["skill"], "Example skill");
        assert!(build.get("ascendancy").is_none());
        assert!(poe2brain("<html>challenge</html>").is_err());
        assert!(poe2brain(r#"{"schema_version":2,"builds":[]}"#).is_err());
    }

    #[test]
    fn host_bytes_must_be_utf8_text() {
        let catalogue = |body: &'static [u8]| PLUGIN.command(&Offline(Game::Poe2, Some(body)), "catalogue", json!({ "source": "poe2brain" }));
        assert_eq!(catalogue(b"\xff{}").unwrap_err(), "source_not_text");
        let index = br#"{"schema_version":1,"builds":[{"source":"community_pob","character":"A","account":"B","ninja_url":"https://poe2brain.clifan.com/guides/a/PoB2_ShareCode.txt"}]}"#;
        assert_eq!(catalogue(index).unwrap()["builds"][0]["author"], "B");
    }

    #[test]
    fn real_catalogue_formats_and_attribution() {
        let builds = pohx(include_str!("../../tests/pohx.html"));
        assert_eq!(builds.len(), 3);
        assert_eq!(builds[0]["author"], "Pohx");
        assert_eq!(builds[0]["buildUrl"], "https://pobb.in/cYgy70giDjbo");
        let builds = quantrik(include_str!("../../tests/quantrik.md"));
        assert_eq!(builds[0]["author"], "Ruetoo");
        assert_eq!(builds[0]["buildUrl"], "https://pobb.in/Ol4vcjp6bBun");
        assert!(builds[0]["title"].as_str().unwrap().contains("3.19"));
        assert!(pohx("<title>Just a moment</title>").is_empty());
        assert!(quantrik("unavailable").is_empty());
    }
}
