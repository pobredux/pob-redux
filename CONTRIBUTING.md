# Contributing

Issues and pull requests are welcome.

Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md). Report security problems privately, as
[SECURITY.md](SECURITY.md) describes, not in a public issue.

Before a pull request, run `bun run check` and the headless checks below, then open one of your builds
in the app and compare the sidebar against Path of Building itself.

Keep the numbers PoB's own. Do not reimplement calculations in Rust or TypeScript.

Add a code comment only where the code cannot show why, such as a PoB quirk, a workaround or an invariant
that is easy to break. Keep it to one short line.

## AI tools

You can use AI tools to write a change. If you do:

- Name the tool and the model in the pull request.
- Read every line before you open the pull request, and be ready to explain any of it.
- Run the checks yourself and report what they printed. A tool's own report that the checks passed does not count.
- Keep one feature or fix per pull request, branched from current `main`.
- Commit under your own name and email.

We may close a pull request that skips these steps without a full review.

## Build

You need:

- Rust stable. On Windows, the MSVC toolchain. The first build compiles LuaJIT.
- CMake and libclang. The first build of the app also compiles whisper.cpp for voice input. On
  Windows, the "C++ Clang tools" component of Visual Studio provides libclang.
- Bun 1.4 or newer. This is what CI uses.
- Tauri's platform prerequisites. Windows: WebView2. Linux: `libwebkit2gtk-4.1-dev`,
  `libappindicator3-dev`, `librsvg2-dev`, `patchelf`, `libssl-dev`, `libasound2-dev`,
  `libclang-dev`. macOS: the Command Line Tools, with the licence accepted
  (`sudo xcodebuild -license accept`); the system WKWebView needs nothing installed. See
  [MACOS.md](MACOS.md).
- Checkouts of [PathOfBuilding-PoE2](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2)
  and [PathOfBuilding](https://github.com/PathOfBuildingCommunity/PathOfBuilding) next to this repo.
  To sync one game from somewhere else, run `bun run sync:poe2` or `bun run sync:poe1` with
  `POB_SOURCE` set to that checkout.

```sh
bun install
bun run sync          # copy both games' PoB Lua and data into src-tauri/resources/pob and pob1. Run this first.
bun run sync:fast     # same, but keep the decoded tree art from the last sync
bun run tauri dev     # run the app with hot reload
bun run tauri build   # installers land in target/release/bundle/
bun run check         # type-check the frontend
```

CI type-checks and compiles on every push. Installers are built only when a `v*` tag is pushed; see
`.github/workflows/release.yml`.

If `NoDefaultCurrentDirectoryInExePath` is set in your shell, unset it before the first build. LuaJIT's
`msvcbuild.bat` needs cmd.exe to find `minilua` in the current directory.

## Layout

```
pob-redux/
  crates/pob-engine/   headless PoB: LuaJIT host shim, JSON bridge, worker engine pool, `pobctl` CLI
  crates/pob-sync/     copies a PathOfBuilding-PoE2 checkout into src-tauri/resources/pob
  src-tauri/           Tauri app: engine thread, commands, `pob://` asset protocol, MCP server
  src/                 Svelte frontend
  plugins/             optional features, off until switched on (see Write a plugin)
  crates/pobredux-plugin-api/  what a plugin's Rust half may use from the app
  pob-sync.toml        upstream checkout path and pinned commit
```

## Write a plugin

A plugin is an optional feature in `plugins/<id>/`. It ships with the app and stays off until the user
switches it on in Settings > Plugins. `plugins/atlas/`, the atlas tree planner, uses every part below.

```
plugins/<id>/
  src/index.ts             definePlugin({ id, name, description, author, games, views, data })
  src/*.svelte, *.ts       app imports go through $lib/plugin-api only
  messages/<locale>.json   keys start with the id, dashes as underscores
  data.json                files to download when the plugin is switched on (optional)
  scripts/                 how the plugin makes those files (optional)
  native/                  Rust crate pobredux-plugin-<id> (optional)
```

- The id is the folder name: lowercase letters, digits and dashes.
- `author` and `games` (`["poe1"]`, `["poe2"]` or both) are required; Settings shows them.
- Add `./plugins/<id>/messages/{locale}.json` to `pathPattern` in `project.inlang/settings.json`.
- A view with `needsBuild: false` opens without a build, and the build sidebar collapses while it is open.

**Data.** Large files such as game data and art stay out of the repository and the installer. The
plugin's script writes each one to `target/plugin-data/<id>/store/<sha256>.<ext>` and lists it in
`data.json` under its game. A maintainer uploads the files to the download server. When the user
switches the plugin on, the app downloads the open game's files and checks every hash; switching it
off deletes them. `pluginHost(id).file(path)` and `.json(path)` read them, and dev builds read
`target/plugin-data` directly.

**Rust.** `native/` depends on `crates/pobredux-plugin-api` and on nothing else from the app. Implement
`Plugin`: `command` answers `pluginHost(id).invoke(...)`, `tools` adds MCP tools, and `guide` adds a
section to the assistant's guide to the app. `Host::dir(Dir::Data)` is the plugin's own folder for
files it keeps. `Dir::Cache` is for files it can download again; the app deletes it when the plugin is
switched off. Register the crate in the workspace members in `Cargo.toml`, the dependencies in
`src-tauri/Cargo.toml` and `PLUGINS` in `src-tauri/src/plugins.rs`.

**Checks.** `bun run check:plugins` checks the id, imports, message keys, `data.json` and the Rust
wiring. Also run `bun run check`, `bun test plugins` and, with a native half,
`cargo test -p pobredux-plugin-<id>`.

## Translate the interface

The interface is translated with [Paraglide JS](https://paraglidejs.com). English lives in
`messages/en.json`; each other language is a file beside it, named for its locale. A key a language
does not have compiles to the English text, so a partial translation is safe to merge.

```sh
bun run i18n          # compile messages into src/lib/paraglide (bun run check and the dev server do this too)
```

To translate, copy a key and its English text into your language's file and replace the text. Keep
every `{placeholder}` exactly as it appears in English; the compiler rejects a message that invents
one. Leave proper nouns alone: Path of Building, PoB Redux, Discord, Wraeclast and key names such as
`Ctrl+B`. Where a string names something from the game, prefer the wording the game itself uses in
that language.

In the app, `m.some_key()` returns the text for the current language and re-renders when it changes.
Build a table of labels inside `$derived`, never at module scope, or it keeps the language it was
first built with.

To add a language, put its tag in `locales` in `project.inlang/settings.json`, add
`messages/<tag>.json`, add the language's own name to `LOCALE_LABEL` in
`src/lib/state/locale.svelte.ts`, and add its flag in `src/lib/components/LocaleFlag.svelte`.

Some labels come from Path of Building: the stat labels in the sidebar and the Compare summary, the
item slot labels, and the labels on the Config and Calcs tabs. Their English text is generated into
`messages/pob/en.json`, so never edit that file by hand. To translate them, create
`messages/pob/<tag>.json` and add keys the same way as above. Each key is named after its English
text: `pob_stat_*`, `pob_slot_*`, `pob_config_*` or `pob_calc_*`.

- A numbered slot shares one key, such as `pob_slot_flask_n` for "Flask {n}".
- Some Config labels carry PoB colour codes, such as `^x7070FF` before a word and `^7` after it.
  Keep each code and move it with the word it colours.
- A label that ends with a colon has none in the file. The app adds it back.

After a PoB update, `bun run i18n:labels` regenerates the English file and `bun run check:labels`
fails if it is out of date.

### Game data and languages not in GGG's game files

PoB's Lua engine always runs in English internally so calculations, imports, and assistant tools
stay intact. The frontend localizes displayed game data (classes, item bases, uniques, gems,
passives, descriptions, keywords, tooltips, and stat lines) and converts localized Ctrl+C item
pastes back to English.

- **Languages in GGG's international CDN** (`de`, `es`, `fr`, `ja`, `ko`, `pt-BR`, `ru`, `th`,
  `zh-TW`, plus `zh-CN` stat templates) are exported into compressed packs on R2 (manifested in
  `locales/poe1.json` and `locales/poe2.json`) and downloaded on demand when selected.
- **Languages not shipped by GGG** (for example Turkish `tr`, Polish `pl`, or Italian `it`), or
  corrections and missing proper nouns (such as `zh-CN`), use plain JSON override files in
  `messages/game/poe2/<tag>.json` and `messages/game/poe1/<tag>.json`.

To add a language that GGG's game files do not provide yet:

1. Register the locale in `project.inlang/settings.json`, `src/lib/state/locale.svelte.ts`, and
   `src/lib/components/LocaleFlag.svelte`.
2. Add app UI strings in `messages/<tag>.json`.
3. Add Path of Building labels in `messages/pob/<tag>.json`.
4. Optionally add community game-data translations in `messages/game/poe2/<tag>.json` and
   `messages/game/poe1/<tag>.json` (see `messages/game/README.md` for the schema). Every section
   is optional and works standalone when no R2 pack exists; any omitted entry falls back to English.
   When GGG later ships official game files for that language, the app automatically merges your
   override file on top of the R2 pack.

## Update the bundled PoB data

The installer bundles PoB's Lua and game data. The app never downloads data while it runs, and PoB's
built-in updater is stubbed out. To move to a newer PoB:

1. Pull the PathOfBuilding-PoE2 checkout.
2. Put the new commit hash in `pob-sync.toml`. `bun run sync` refuses to run if the checkout's HEAD
   differs from that pin. Pass `--allow-commit-mismatch` to override.
3. Run `bun run sync`. Use the full sync when the tree changed, because tree art is decoded only with
   `--tree-assets`.
4. Run the checks below, then open one of your builds and compare the sidebar against Path of
   Building. `lua/bridge.lua` drives PoB's internals, so an upstream refactor can break it.
5. Build and release. CI reads the pin from `pob-sync.toml` and checks out that exact commit, so the
   repo alone describes a release.

Users get new data with a new app release. The status bar shows the bundled PoB version and commit.
Do not edit files under `src-tauri/resources/pob/`, because the next sync overwrites them.

## Run checks without the UI

`pobctl` drives the engine from the command line.

```sh
bun run ctl -- --pob-root src-tauri/resources/pob methods            # list bridge methods
bun run ctl -- --pob-root src-tauri/resources/pob call get_build     # call one method
bun run ctl -- --pob-root src-tauri/resources/pob stats build.xml    # load a build, print its sidebar
bun run ctl -- --pob-root src-tauri/resources/pob bench              # time full recalculations
bun run ctl -- --pob-root src-tauri/resources/pob serve --workers 2  # JSON lines on stdin/stdout, engines stay booted (see `serve --help`)
bun run ctl -- --pob-root src-tauri/resources/pob optimise build.code  # exilegen optimiser sidecar (crates/pob-engine/LAB.md)

# parallel scoring against the sequential path; mismatches must be 0
bun run ctl -- --pob-root src-tauri/resources/pob power build.xml --stat Life --pool 8
bun run ctl -- --pob-root src-tauri/resources/pob gems build.xml --group 1 --pool 8
```

With the app running and its MCP server on, `bun run mcp` calls the same tools an AI client would, and
`bun run check:tools` guards the assistant's tool lists against the live registry.

## Where builds are stored

PoB Redux reads and writes the same folder as Path of Building:
`Documents/Path of Building (PoE2)/Builds`. It reads PoB's `Settings.xml` to find a custom build path,
and never writes that file.

| Variable | Effect |
|---|---|
| `POB_REDUX_USER_DIR` | Parent folder for `Path of Building (PoE2)/`. Default: Documents |
| `POB_REDUX_POB_ROOT` | Use this PoB data folder instead of the bundled one |
| `POB_REDUX_OPEN` | Build XML to open at launch. The first argument does the same |
| `POB_REDUX_POOL` | Worker engines for node power and gem scoring. They boot on the first scan and are released two minutes after the last. Default: half the cores, at most 8 |
| `POB_REDUX_MCP` | Start the MCP server on this port at launch, whatever the saved setting says |
