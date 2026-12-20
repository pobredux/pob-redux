use super::{text, Game, Host};

const MAX_PAGE: usize = 256 * 1024;

pub(super) fn resolve(host: &dyn Host, url: &str) -> Result<String, String> {
    if !valid_guide(host.game(), url) {
        return Err("external_builds_unknown_source".into());
    }
    extract(&text(host, url, MAX_PAGE)?)
}

fn valid_guide(game: Game, url: &str) -> bool {
    let prefix = match game {
        Game::Poe1 => "https://poebuilds.app/poe1/builds/",
        Game::Poe2 => "https://poebuilds.app/builds/",
    };
    let Some(slug) = url.strip_prefix(prefix).and_then(|s| s.strip_suffix('/')) else {
        return false;
    };
    valid_slug(slug)
}

pub(super) fn valid_slug(slug: &str) -> bool {
    slug.len() <= 180
        && slug.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

fn extract(page: &str) -> Result<String, String> {
    if page.len() > MAX_PAGE {
        return Err("source_too_large".into());
    }
    // Article metadata can repeat or omit links; only use the guide's labelled PoB anchors.
    let mut share = None;
    let mut rest = page;
    while let Some((anchor, after)) = rest.split_once(r#"<span class="source-type">PoB</span>"#) {
        rest = after;
        let (_, url) = anchor
            .trim_end()
            .strip_suffix(r#"" target="_blank" rel="noopener noreferrer">"#)
            .and_then(|s| s.rsplit_once(r#"<a href=""#))
            .ok_or("source_no_export")?;
        let id = url
            .strip_prefix("https://pobb.in/")
            .ok_or("source_no_export")?;
        if id.len() != 12
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err("source_no_export".into());
        }
        if share.is_some_and(|previous| previous != url) {
            return Err("source_no_export".into());
        }
        share = Some(url);
    }
    share
        .map(str::to_owned)
        .ok_or_else(|| "source_no_export".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUIDE: &str = "https://poebuilds.app/poe1/builds/chains-of-command-necromancer/";
    const SHARE: &str = "https://pobb.in/MI01a3vKy0yC";
    const LINK: &str = r#"<a href="https://pobb.in/MI01a3vKy0yC" target="_blank" rel="noopener noreferrer">
      <span class="source-type">PoB</span> 3.29 Absolution leveling loadout</a>"#;

    #[test]
    fn one_unique_pob_source() {
        assert!(extract(&"x".repeat(MAX_PAGE + 1)).is_err());
        assert_eq!(extract(&LINK.repeat(2)).unwrap(), SHARE);
        assert!(extract(&format!(
            "{LINK}{}",
            LINK.replace("MI01a3vKy0yC", "8zRIqztIGNif")
        ))
        .is_err());
        assert!(extract(&LINK.replace(">PoB<", ">Guide<")).is_err());
        for bad in [
            "https://pobb.in.evil/id",
            "https://evil/?https://pobb.in/id",
            "https://pobb.in/MI01a3vKy0#C",
            "https://pobb.in/MI01a3vKy0/C",
            "https://pobb.in/MI01a3vKy0yC?query",
            "http://pobb.in/id",
            "https://pobb.in/",
        ] {
            assert!(extract(&LINK.replace(SHARE, bad)).is_err());
        }
    }

    #[test]
    fn exact_game_and_path() {
        assert!(valid_guide(Game::Poe1, GUIDE));
        assert!(valid_guide(
            Game::Poe2,
            "https://poebuilds.app/builds/permafrost-bolt-witchhunter/"
        ));
        assert!(!valid_guide(Game::Poe2, GUIDE));
        for bad in [
            "http://poebuilds.app",
            "https://poebuilds.app.example",
            "https://user@poebuilds.app",
            "https://poebuilds.app:443",
        ] {
            assert!(!valid_guide(
                Game::Poe1,
                &GUIDE.replace("https://poebuilds.app", bad)
            ));
        }
        for slug in [
            "",
            "..",
            "x/y",
            "x%2Fy",
            "x?y",
            "x#y",
            "x--y",
            &"x".repeat(181),
        ] {
            assert!(!valid_guide(
                Game::Poe1,
                &GUIDE.replace("chains-of-command-necromancer", slug)
            ));
        }
    }
}
