use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Game {
    Poe1,
    Poe2,
}

impl Game {
    pub fn id(self) -> &'static str {
        match self {
            Game::Poe1 => "poe1",
            Game::Poe2 => "poe2",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Game::Poe1 => "Path of Exile 1",
            Game::Poe2 => "Path of Exile 2",
        }
    }

    pub fn other(self) -> Game {
        match self {
            Game::Poe1 => Game::Poe2,
            Game::Poe2 => Game::Poe1,
        }
    }

    pub fn xml_root(self) -> &'static str {
        match self {
            Game::Poe1 => "PathOfBuilding",
            Game::Poe2 => "PathOfBuilding2",
        }
    }

    pub fn from_id(s: &str) -> Option<Game> {
        match s.trim().to_ascii_lowercase().as_str() {
            "poe1" | "1" => Some(Game::Poe1),
            "poe2" | "2" => Some(Game::Poe2),
            _ => None,
        }
    }

    pub fn of_build_xml(head: &str) -> Option<Game> {
        let mut rest = head;
        loop {
            let i = rest.find('<')?;
            rest = &rest[i..];
            if rest.starts_with("<!--") {
                rest = &rest[rest.find("-->")? + 3..];
                continue;
            }
            if rest.starts_with("<?") || rest.starts_with("<!") {
                rest = &rest[rest.find('>')? + 1..];
                continue;
            }
            let name: String = rest[1..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            return match name.as_str() {
                "PathOfBuilding2" => Some(Game::Poe2),
                "PathOfBuilding" => Some(Game::Poe1),
                _ => None,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_both_game_xml_roots() {
        assert_eq!(Game::of_build_xml("<?xml version=\"1.0\"?>\n<PathOfBuilding2>"), Some(Game::Poe2));
        assert_eq!(Game::of_build_xml("<!-- comment -->\n<PathOfBuilding>"), Some(Game::Poe1));
        assert_eq!(Game::of_build_xml("<Build/>"), None);
    }

    #[test]
    fn parses_game_ids() {
        assert_eq!(Game::from_id("poe1"), Some(Game::Poe1));
        assert_eq!(Game::from_id("POE2"), Some(Game::Poe2));
        assert_eq!(Game::from_id("unknown"), None);
    }
}
