//! The NSIS hooks call `--links-install` / `--links-uninstall` so the installer shares these handler rules.

use serde::Serialize;

use crate::game::Game;

#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Owner {
    Redux,
    Other,
    None,
}

#[derive(Serialize, Clone, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct LinkHandler {
    pub scheme: &'static str,
    pub game: Game,
    pub owner: Owner,
    pub app: Option<String>,
}

pub fn installer_step() -> bool {
    let Some(step) = std::env::args().nth(1) else { return false };
    if step != "--links-install" && step != "--links-uninstall" {
        return false;
    }
    #[cfg(windows)]
    if let Ok(me) = std::env::current_exe() {
        for scheme in &imp::SCHEMES {
            let _ = if step == "--links-install" { imp::install(scheme, &me) } else { imp::release(scheme, &me) };
        }
    }
    true
}

#[tauri::command]
pub fn link_handlers() -> Vec<LinkHandler> {
    #[cfg(windows)]
    if let Ok(me) = std::env::current_exe() {
        return imp::SCHEMES.iter().map(|s| imp::status(s, &me)).collect();
    }
    Vec::new()
}

#[tauri::command]
pub fn set_link_handler(scheme: String, on: bool) -> Result<Vec<LinkHandler>, String> {
    #[cfg(windows)]
    {
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        let s = imp::SCHEMES.iter().find(|s| s.name == scheme).ok_or_else(|| format!("unknown link scheme {scheme}"))?;
        let done = if on { imp::claim(s, &me) } else { imp::release(s, &me).and_then(|_| imp::set_off(s, true)) };
        done.map_err(|e| e.to_string())?;
        Ok(link_handlers())
    }
    #[cfg(not(windows))]
    {
        let _ = on;
        Err(format!("{scheme}:// links are set by the system on this platform"))
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn exe_of(command: &str) -> Option<&str> {
    let c = command.trim();
    let path = match c.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => match c.to_ascii_lowercase().find(".exe") {
            Some(i) => &c[..i + 4],
            None => c.split_whitespace().next()?,
        },
    };
    let path = path.trim();
    (!path.is_empty()).then_some(path)
}

#[cfg(windows)]
mod imp {
    use std::path::{Path, PathBuf};

    use windows_registry::{Key, Result, CLASSES_ROOT, CURRENT_USER};

    use super::{exe_of, LinkHandler, Owner};
    use crate::game::Game;

    /// Under the key Tauri's installer keeps for the app, so "delete app data" on uninstall clears it.
    const STATE: &str = r"Software\pobredux\PoB Redux\Links";
    const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

    pub struct Scheme {
        pub name: &'static str,
        game: Game,
        pob_key: &'static str,
        pob_exe: &'static str,
    }

    pub const SCHEMES: [Scheme; 2] = [
        Scheme { name: "pob", game: Game::Poe1, pob_key: "Path of Building Community", pob_exe: "Path of Building.exe" },
        Scheme {
            name: "pob2",
            game: Game::Poe2,
            pob_key: "Path of Building Community (PoE2)",
            pob_exe: "Path of Building-PoE2.exe",
        },
    ];

    struct Handler {
        name: String,
        icon: String,
        command: String,
    }

    impl Handler {
        fn for_exe(scheme: &str, exe: &Path) -> Handler {
            let exe = exe.display();
            Handler { name: format!("URL:{scheme}"), icon: format!("\"{exe}\",0"), command: format!("\"{exe}\" \"%1\"") }
        }
    }

    fn classes(s: &Scheme) -> String {
        format!(r"Software\Classes\{}", s.name)
    }

    fn saved_key(s: &Scheme) -> String {
        format!(r"{STATE}\{}", s.name)
    }

    fn read(root: &Key, base: &str) -> Option<Handler> {
        let command = root.open(format!(r"{base}\shell\open\command")).ok()?.get_string("").ok()?;
        Some(Handler {
            name: root.open(base).and_then(|k| k.get_string("")).unwrap_or_default(),
            icon: root.open(format!(r"{base}\DefaultIcon")).and_then(|k| k.get_string("")).unwrap_or_default(),
            command,
        })
    }

    fn write(s: &Scheme, h: &Handler) -> Result<()> {
        let base = classes(s);
        let _ = CURRENT_USER.remove_tree(&base);
        let key = CURRENT_USER.create(&base)?;
        key.set_string("", &h.name)?;
        key.set_string("URL Protocol", "")?;
        if !h.icon.is_empty() {
            CURRENT_USER.create(format!(r"{base}\DefaultIcon"))?.set_string("", &h.icon)?;
        }
        CURRENT_USER.create(format!(r"{base}\shell\open\command"))?.set_string("", &h.command)
    }

    fn same_file(a: &Path, b: &Path) -> bool {
        match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
            (Ok(a), Ok(b)) => a == b,
            _ => a.as_os_str().eq_ignore_ascii_case(b.as_os_str()),
        }
    }

    fn ours(h: &Handler, me: &Path) -> bool {
        exe_of(&h.command).is_some_and(|p| same_file(Path::new(p), me))
    }

    fn live(h: &Handler) -> bool {
        exe_of(&h.command).is_some_and(|p| Path::new(p).is_file())
    }

    fn off(s: &Scheme) -> bool {
        CURRENT_USER.open(STATE).and_then(|k| k.get_string(s.name)).is_ok_and(|v| v == "off")
    }

    pub fn set_off(s: &Scheme, off: bool) -> Result<()> {
        let key = CURRENT_USER.create(STATE)?;
        if off {
            key.set_string(s.name, "off")
        } else {
            let _ = key.remove_value(s.name);
            Ok(())
        }
    }

    fn installed_pob(s: &Scheme) -> Option<PathBuf> {
        let dir = CURRENT_USER.open(format!(r"{UNINSTALL}\{}", s.pob_key)).ok()?.get_string("InstallLocation").ok()?;
        let exe = Path::new(dir.trim().trim_matches('"')).join(s.pob_exe);
        exe.is_file().then_some(exe)
    }

    /// The merged per-user and machine view decides, so a machine-wide handler counts as taken.
    fn owner(s: &Scheme, me: &Path) -> (Owner, Option<Handler>) {
        match read(CLASSES_ROOT, s.name) {
            Some(h) if ours(&h, me) => (Owner::Redux, Some(h)),
            Some(h) if live(&h) => (Owner::Other, Some(h)),
            _ => (Owner::None, None),
        }
    }

    pub fn status(s: &Scheme, me: &Path) -> LinkHandler {
        let (owner, handler) = owner(s, me);
        let app = handler.filter(|_| owner == Owner::Other).and_then(|h| {
            let exe = PathBuf::from(exe_of(&h.command)?);
            let pob = installed_pob(s).is_some_and(|p| same_file(&p, &exe));
            let stem = exe.file_stem()?.to_string_lossy().into_owned();
            Some(if pob {
                s.game.user_subdir().to_string()
            } else if stem.eq_ignore_ascii_case("pob-redux") {
                "PoB Redux".to_string()
            } else {
                stem
            })
        });
        LinkHandler { scheme: s.name, game: s.game, owner, app }
    }

    pub fn install(s: &Scheme, me: &Path) -> Result<()> {
        if off(s) || owner(s, me).0 == Owner::Other {
            return Ok(());
        }
        write(s, &Handler::for_exe(s.name, me))
    }

    pub fn claim(s: &Scheme, me: &Path) -> Result<()> {
        if let Some(h) = read(CURRENT_USER, &classes(s)).filter(|h| !ours(h, me) && live(h)) {
            let saved = CURRENT_USER.create(saved_key(s))?;
            saved.set_string("Name", &h.name)?;
            saved.set_string("Icon", &h.icon)?;
            saved.set_string("Command", &h.command)?;
        }
        write(s, &Handler::for_exe(s.name, me))?;
        set_off(s, false)
    }

    pub fn release(s: &Scheme, me: &Path) -> Result<()> {
        let base = classes(s);
        if !read(CURRENT_USER, &base).is_some_and(|h| ours(&h, me)) {
            return Ok(());
        }
        let saved = CURRENT_USER.open(saved_key(s)).ok().and_then(|k| {
            Some(Handler {
                name: k.get_string("Name").unwrap_or_default(),
                icon: k.get_string("Icon").unwrap_or_default(),
                command: k.get_string("Command").ok()?,
            })
        });
        let back = saved.filter(live).or_else(|| installed_pob(s).map(|exe| Handler::for_exe(s.name, &exe)));
        match back {
            Some(h) => write(s, &h)?,
            None => CURRENT_USER.remove_tree(&base)?,
        }
        let _ = CURRENT_USER.remove_tree(saved_key(s));
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const TEST: Scheme =
            Scheme { name: "pobreduxlinktest", game: Game::Poe1, pob_key: "PoB Redux link test", pob_exe: "Path of Building.exe" };

        struct Cleanup(PathBuf);

        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = CURRENT_USER.remove_tree(classes(&TEST));
                let _ = CURRENT_USER.remove_tree(saved_key(&TEST));
                let _ = CURRENT_USER.remove_tree(format!(r"{UNINSTALL}\{}", TEST.pob_key));
                let _ = set_off(&TEST, false);
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        fn command() -> String {
            read(CURRENT_USER, &classes(&TEST)).map(|h| h.command).unwrap_or_default()
        }

        #[test]
        fn hands_links_back() {
            let dir = std::env::temp_dir().join(format!("pob-redux-link-test-{}", std::process::id()));
            let _cleanup = Cleanup(dir.clone());
            std::fs::create_dir_all(dir.join("PoB")).unwrap();
            let (me, other, pob) = (dir.join("pob-redux.exe"), dir.join("Other.exe"), dir.join(r"PoB\Path of Building.exe"));
            for exe in [&me, &other, &pob] {
                std::fs::write(exe, b"").unwrap();
            }
            let other_cmd = Handler::for_exe(TEST.name, &other).command;

            write(&TEST, &Handler::for_exe(TEST.name, &other)).unwrap();
            install(&TEST, &me).unwrap();
            assert_eq!(command(), other_cmd);
            let st = status(&TEST, &me);
            assert_eq!((st.owner, st.app.as_deref()), (Owner::Other, Some("Other")));

            claim(&TEST, &me).unwrap();
            assert_eq!(status(&TEST, &me).owner, Owner::Redux);
            release(&TEST, &me).unwrap();
            assert_eq!(command(), other_cmd);
            assert!(CURRENT_USER.open(saved_key(&TEST)).is_err());

            CURRENT_USER.remove_tree(classes(&TEST)).unwrap();
            set_off(&TEST, true).unwrap();
            install(&TEST, &me).unwrap();
            assert_eq!(status(&TEST, &me).owner, Owner::None);
            set_off(&TEST, false).unwrap();
            install(&TEST, &me).unwrap();
            assert_eq!(status(&TEST, &me).owner, Owner::Redux);

            CURRENT_USER
                .create(format!(r"{UNINSTALL}\{}", TEST.pob_key))
                .unwrap()
                .set_string("InstallLocation", format!("\"{}\"", dir.join("PoB").display()))
                .unwrap();
            release(&TEST, &me).unwrap();
            assert_eq!(command(), Handler::for_exe(TEST.name, &pob).command);
            assert_eq!(status(&TEST, &me).app.as_deref(), Some("Path of Building"));

            std::fs::remove_file(&pob).unwrap();
            claim(&TEST, &me).unwrap();
            release(&TEST, &me).unwrap();
            assert_eq!(status(&TEST, &me).owner, Owner::None);
            assert!(CURRENT_USER.open(classes(&TEST)).is_err());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::exe_of;

    #[test]
    fn exe_paths() {
        assert_eq!(exe_of(r#""C:\Apps\Path of Building\Path of Building.exe" "%1""#), Some(r"C:\Apps\Path of Building\Path of Building.exe"));
        assert_eq!(exe_of(r#"C:\Program Files\PoB\pob.EXE "%1""#), Some(r"C:\Program Files\PoB\pob.EXE"));
        assert_eq!(exe_of(r"C:\tools\open %1"), Some(r"C:\tools\open"));
        assert_eq!(exe_of(r#""" "%1""#), None);
        assert_eq!(exe_of("  "), None);
    }
}
