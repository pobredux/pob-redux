use super::{entry, text, Game, Host, Regex, Value};
use std::collections::HashSet;

const APP: &str = "https://poebuilds.app/sitemap.xml";
const VAULT2: &str = "https://www.poe2vault.com/sitemaps/builds.xml";
const VAULT1: &str = "https://www.poe-vault.com/guides/builds-for-path-of-exile";

pub(super) fn catalogue(host: &dyn Host, source: &str) -> Result<Vec<Value>, String> {
    let (index, prefix, author) = match (host.game(), source) {
        (Game::Poe1, "app1") => (APP, "https://poebuilds.app/poe1/builds/", "PoEBuilds.app"),
        (Game::Poe2, "app2") => (APP, "https://poebuilds.app/builds/", "PoEBuilds.app"),
        (Game::Poe2, "vault2") => (VAULT2, "https://www.poe2vault.com/builds/", "PoE2 Vault"),
        (Game::Poe1, "vault1") => return Ok(vault(&text(host, VAULT1, 2 << 20)?)),
        _ => return Err("external_builds_unknown_source".into()),
    };
    let body = text(host, index, 2 << 20)?;
    Ok(sitemap(&body, index, prefix, author))
}

fn guide(title: &str, author: &str, url: &str, index: &str, patch: Option<&str>) -> Value {
    let mut row = entry(title, author, url, index);
    row["url"] = url.into();
    row["guideOnly"] = true.into();
    if let Some(version) = patch {
        row["patch"] = version.into();
    }
    row
}

fn title(slug: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for word in slug.split('-') {
        let numeric = word.bytes().all(|b| b.is_ascii_digit());
        // Slugs spell versions as "1-0"; keep them as "1.0".
        if let Some(last) = words
            .last_mut()
            .filter(|w| numeric && w.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
        {
            last.push('.');
            last.push_str(word);
            continue;
        }
        words.push(match word {
            "coc" => "CoC".into(),
            "ed" => "ED".into(),
            "dot" => "DoT".into(),
            "of" | "the" | "on" if !words.is_empty() => word.to_owned(),
            _ => format!("{}{}", word[..1].to_ascii_uppercase(), &word[1..]),
        });
    }
    words.join(" ")
}

fn sitemap(body: &str, index: &str, prefix: &str, author: &str) -> Vec<Value> {
    let locations = Regex::new(r"<loc>\s*([^<\s]+)\s*</loc>").unwrap();
    let mut seen = HashSet::new();
    locations
        .captures_iter(body)
        .filter_map(|c| {
            let url = c.get(1)?.as_str();
            let path = url.strip_prefix(prefix)?;
            let slug = if index == VAULT2 {
                path
            } else {
                path.strip_suffix('/')?
            };
            if !super::guide_export::valid_slug(slug) || !seen.insert(url) {
                return None;
            }
            let (name, patch) = match (index, slug.strip_prefix("conquerors-1-0-")) {
                (VAULT2, Some(name)) => (name, Some("1.0")),
                _ => (slug, None),
            };
            Some(guide(&title(name), author, url, index, patch))
        })
        .take(500)
        .collect()
}

fn vault(body: &str) -> Vec<Value> {
    let links = Regex::new(concat!(
        r#"<th\s+data-tablerow-subtitle="([^"<>\p{Cc}]{1,100})">\s*"#,
        r#"<a\s+href="(https://www\.poe-vault\.com/guides/[a-z0-9]+(?:-[a-z0-9]+)*-build-?guide)">"#,
        r"\s*([^<>\p{Cc}]{1,256})\s*</a>",
    )).unwrap();
    let poe2 = Regex::new(r"(?i)\b(?:poe|path[ -]of[ -]exile)[ -]?2\b").unwrap();
    let version = Regex::new(r"\(PoE [^()]* (3\.[0-9]{1,2})\)$").unwrap();
    let mut seen = HashSet::new();
    links
        .captures_iter(body)
        .filter_map(|c| {
            let url = c.get(2)?.as_str();
            let name = c[3].trim().replace("&#039;", "'").replace("&amp;", "&");
            if name.is_empty()
                || poe2.is_match(url)
                || poe2.is_match(&name)
                || url.len() > 220
                || !seen.insert(url)
            {
                return None;
            }
            let patch = version
                .captures(&name)
                .and_then(|v| v.get(1))
                .map(|m| m.as_str());
            Some(guide(&name, &c[1], url, VAULT1, patch))
        })
        .take(500)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sitemap_requires_exact_host_and_path() {
        assert_eq!(
            title("lightning-arrow-deadeye-1-0"),
            "Lightning Arrow Deadeye 1.0"
        );
        assert_eq!(
            title("plants-disciple-of-varashta"),
            "Plants Disciple of Varashta"
        );
        assert_eq!(title("the-coc-build"), "The CoC Build");
        let prefix = "https://poebuilds.app/builds/";
        let body = [
            "classes/druid/",
            "../",
            "foo%2fbar/",
            "foo/?q=x",
            "foo//",
            "foo-bar",
            "spark-coc-comet/",
            "spark-coc-comet/",
        ]
        .map(|path| format!("<loc>{prefix}{path}</loc>"))
        .join("");
        let rows = sitemap(&body, APP, prefix, "PoEBuilds.app");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["title"], "Spark CoC Comet");
        assert!(sitemap(
            &body.replace(".app/", ".app.evil/"),
            APP,
            prefix,
            "PoEBuilds.app"
        )
        .is_empty());
        let apps = "<loc>https://poebuilds.app/poe1/builds/fire-trap/</loc><loc>https://poebuilds.app/builds/ice-shot/</loc>";
        for (path, expected) in [("poe1/builds/", "Fire Trap"), ("builds/", "Ice Shot")] {
            let rows = sitemap(
                apps,
                APP,
                &format!("https://poebuilds.app/{path}"),
                "PoEBuilds.app",
            );
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0]["title"], expected);
        }
    }

    #[test]
    fn vault_sitemap_ignores_other_sections_and_unverified_versions() {
        let prefix = "https://www.poe2vault.com/builds/";
        let body = format!("<loc>{prefix}conquerors-1-0-amazon-twister</loc><loc>{prefix}other-build</loc><loc>{prefix}another/</loc><loc>{prefix}a/b</loc><loc>https://www.poe2vault.com/guides/other</loc>");
        let rows = sitemap(&body, VAULT2, prefix, "PoE2 Vault");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["title"], "Amazon Twister");
        assert_eq!(rows[0]["patch"], "1.0");
        assert!(rows[1].get("patch").is_none());
    }

    #[test]
    fn vault_table_requires_poe1_build_rows() {
        let row = r#"<th data-tablerow-subtitle="Creator"><a href="https://www.poe-vault.com/guides/toxic-rain-buildguide">Creator&#039;s Toxic Rain (PoE Covens of Umbra 3.30)</a></th>"#;
        let rows = vault(&row.repeat(2));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["author"], "Creator");
        assert_eq!(rows[0]["patch"], "3.30");
        assert_eq!(
            rows[0]["title"],
            "Creator's Toxic Rain (PoE Covens of Umbra 3.30)"
        );
        for path in [
            "tag/fire-build-guide",
            "builds-for-path-of-exile",
            "foo-build-guide#x",
            "poe2-monk-build-guide",
        ] {
            assert!(
                vault(&row.replace("toxic-rain-buildguide", path)).is_empty(),
                "{path}"
            );
        }
    }
}
