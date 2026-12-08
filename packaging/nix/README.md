# PoB Redux (Nix)

Nix packaging for [PoB Redux](https://github.com/pobredux/pob-redux) on
`x86_64-linux`. Self-contained in `packaging/nix`, with both flake and non-flake
entry points, so the repo root stays clean.

The flake has no inputs; nixpkgs is pinned with npins, and the non-flake
`default.nix`/`shell.nix` entries share it.

## Run it

```sh
# flakes
nix run "github:pobredux/pob-redux?dir=packaging/nix"

# classic Nix
nix-build -E 'import (builtins.fetchGit { url = "https://github.com/pobredux/pob-redux"; } + "/packaging/nix") {}' && ./result/bin/pob-redux
```

The first build downloads the pinned Path of Building sources and compiles Rust,
LuaJIT, whisper.cpp and the frontend. Later runs are cached.

Install it:

```sh
nix profile install "github:pobredux/pob-redux?dir=packaging/nix"
pob-redux
```

## GPU

No GPU driver is bundled. WebKitGTK uses the system GL/EGL/GBM stack and falls back
to software rendering, so the app still runs without acceleration, just slower.

- **NixOS**: no NixGL needed. Enable `hardware.graphics.enable` (or
  `hardware.opengl.enable` on older releases).
- **Other distros**: for hardware acceleration, run it through
  [NixGL](https://github.com/nix-community/nixGL) without installing it first:

  ```sh
  nix shell "github:nix-community/nixGL#nixGLIntel" "github:pobredux/pob-redux?dir=packaging/nix" --command nixGLIntel pob-redux
  ```

  Use `nixGLNvidia` instead of `nixGLIntel` for NVIDIA, matching your installed
  driver branch.

- **Blank window on NVIDIA**: for the installed app, try
  `WEBKIT_DISABLE_DMABUF_RENDERER=1 pob-redux`, then
  `WEBKIT_DISABLE_COMPOSITING_MODE=1`. With the NixGL command above, put
  `env WEBKIT_DISABLE_DMABUF_RENDERER=1` before `nixGLNvidia`.

## Engine data

The `pob/` and `pob1/` trees are generated during the Nix build from the revisions
pinned in `pob-sync.toml`, using the same `pob-sync` pipeline as the release
workflow. You do not need to run `bun run sync` for a Nix build.

Tree art and PoE1's timeless-jewel archives are not bundled; the app downloads
them from `art.pobredux.com` on first use, just like the release packages.
`pob1-data/` is not shipped.

## Development

```sh
git clone https://github.com/pobredux/pob-redux
cd pob-redux
nix develop ./packaging/nix
# inside the shell:
bun install
bun run tauri dev
```

The shell provides Bun, Rust, `pkg-config`, CMake, Clang and the WebKitGTK/GTK/ALSA
headers and libraries the app needs. Run frontend checks without entering it:

```sh
nix develop ./packaging/nix --command bun run check
```

The dev app reads engine data from `src-tauri/resources/`, so generate it once with
`bun run sync` (that command needs the upstream checkouts named in `pob-sync.toml`,
or pass `--source`). Build the packaged app with:

```sh
nix build ./packaging/nix && ./result/bin/pob-redux
```

To skip the build-time engine sync, point the package at a prepared directory
containing `pob/` and `pob1/`:

```sh
nix-build packaging/nix --arg pobResources /path/to/resources
```

## Maintenance

```sh
./packaging/nix/update.sh          # refresh everything
./packaging/nix/update.sh npins    # nixpkgs pin
./packaging/nix/update.sh bun      # bunDepsHash after bun.lock changes
./packaging/nix/update.sh paraglide # plugin pins from project.inlang/settings.json
```

`update.sh` does the work in place and finishes by suggesting a `nix build` to
verify. The npins directory is `pins/`, so use `update.sh npins` (or
`nix-shell -p npins --run "npins -d pins update"` if you invoke npins directly).

PoB revisions are read straight from `pob-sync.toml` with `builtins.fetchGit`, so
there are no PoB hashes to refresh.

Paraglide plugin pins are generated from `project.inlang/settings.json` into
`pins/paraglide.nix`. When the plugin URLs change, run:

```sh
./packaging/nix/update.sh paraglide
```

The default `update.sh` run includes this step.

`.github/workflows/nix.yml` opens a pull request when it changes something. It
runs from the Actions tab, and automatically on `main` pushes that change
`bun.lock`, `package.json` or `project.inlang/settings.json`. It needs
**Settings → Actions → General → Allow GitHub Actions to create and approve pull
requests**, and PRs created with `GITHUB_TOKEN` need a maintainer to approve CI. By
default it only evaluates the flake, which is fast and catches expression errors;
choose `build` for the full compile or `none` to skip verification.

### Files

- `flake.nix` — flake wrapper.
- `default.nix` / `shell.nix` — non-flake package and shell entry points.
- `package.nix` — the `buildRustPackage` derivation.
- `devshell.nix` — development shell.
- `pins/sources.json` — pinned nixpkgs.
- `pins/paraglide.nix` — generated plugin URLs, hashes and cache keys.
- `update.sh` — refreshes the nixpkgs pin and all hashes, with optional targets.
