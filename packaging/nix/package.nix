{
  lib,
  pkgs,
  # Repository root. `default.nix` passes a filtered copy of `../..`.
  source ? ../..,
  # Vendored Path of Building programs and data, produced by `bun run sync`.
  # Defaults to <source>/src-tauri/resources when that directory exists, and is
  # otherwise generated from the upstream revisions in pob-sync.toml.
  # `pob1-data` is not bundled; the app downloads it at runtime.
  # Override it to package a prepared resource directory:
  #
  #   nix-build packaging/nix --arg pobResources /path/to/resources
  pobResources ? null,
}:
let
  pname = "pob-redux";
  version = (lib.importJSON (source + "/package.json")).version;

  # node_modules produced by `bun install --frozen-lockfile`. Regenerate with
  # `packaging/nix/update.sh bun` after changing bun.lock.
  bunDepsHash = "sha256-cJHKsN4QKQAJKmk9ZkY5TFTsVO0dj1Hh1DhlN1s1L5U=";

  # project.inlang/settings.json loads the plugins from a CDN. The build sandbox
  # has no network, so seed the paraglide cache with the pinned copies generated
  # by `packaging/nix/update.sh paraglide`.
  paraglidePlugins = import ./pins/paraglide.nix;

  defaultResources = source + "/src-tauri/resources";
  sourceResources = if builtins.pathExists defaultResources then defaultResources else null;
  resourcesDir = if pobResources != null then pobResources else sourceResources;

  # When the checkout has no vendored trees, generate them during the build
  # from the upstream revisions pinned in pob-sync.toml.
  resourcesFromBuild = resourcesDir == null;
  resourceSource = if resourcesDir != null then toString resourcesDir else "src-tauri/resources";

  # Match the revisions pinned in pob-sync.toml, exactly like release.yml's
  # checkout. Only the tarball hashes below need updating when a pin moves.
  pobPins = lib.importTOML (source + "/pob-sync.toml");
  pobPoe2Rev = pobPins.poe2.commit;
  pobPoe1Rev = pobPins.poe1.commit;

  pobPoe2Source = pkgs.fetchzip {
    url = "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/archive/${pobPoe2Rev}.tar.gz";
    # update.sh rewrites this line.
    sha256 = "1qwm05m916qhgrgdzx7m4jkkhfcylm9jh1cy7yl6qxfwwx8y6n4x"; # poe2
  };
  pobPoe1Source = pkgs.fetchzip {
    url = "https://github.com/PathOfBuildingCommunity/PathOfBuilding/archive/${pobPoe1Rev}.tar.gz";
    # update.sh rewrites this line.
    sha256 = "0wdzn6dw8jhnmxz7i4d4f0ivrb7k1fp0niks9r4qaysvl2nvi4dm"; # poe1
  };

  # pob-sync installs the offline tree-art copies from R2. Fetch them up front
  # so its later `curl` call is never needed inside the sandbox.
  artEntries =
    game:
    let
      art = lib.importJSON (source + "/trees/${game}/art.json");
    in
    map (
      rel:
      let
        file = art.files.${rel};
        parts = lib.splitString "." rel;
        ext = if lib.length parts > 1 then lib.last parts else "bin";
      in
      {
        key = "${file.hash}.${ext}";
        hash = file.hash;
      }
    ) art.offline;
  artByKey = lib.foldl' (acc: entry: acc // { ${entry.key} = entry; }) { } (
    artEntries "poe1" ++ artEntries "poe2"
  );
  artFetches = lib.mapAttrs (
    key: entry:
    pkgs.fetchurl {
      url = "https://art.pobredux.com/tree/${key}";
      sha256 = entry.hash;
    }
  ) artByKey;

  # node_modules only depend on the manifest and lockfile, so keep the
  # generated PoB resources out of this derivation's input.
  bunSrc = pkgs.runCommandLocal "${pname}-bun-src-${version}" { } ''
    mkdir -p $out
    cp ${source}/package.json ${source}/bun.lock $out/
  '';

  bunDeps = pkgs.stdenvNoCC.mkDerivation {
    name = "${pname}-bun-deps-${version}";
    src = bunSrc;

    nativeBuildInputs = [ pkgs.bun ];

    dontConfigure = true;
    dontFixup = true;

    buildPhase = ''
      runHook preBuild

      export HOME=$TMPDIR
      export BUN_INSTALL_CACHE_DIR=$TMPDIR/bun-cache
      bun install --frozen-lockfile --no-progress

      runHook postBuild
    '';

    installPhase = ''
      runHook preInstall

      mkdir -p $out
      cp -a node_modules $out/node_modules

      runHook postInstall
    '';

    outputHashMode = "recursive";
    outputHashAlgo = "sha256";
    outputHash = bunDepsHash;
  };
in
pkgs.rustPlatform.buildRustPackage {
  inherit pname version;
  src = source;

  cargoLock.lockFile = source + "/Cargo.lock";

  # Only the desktop app ships; pobctl and pob-sync stay developer tools.
  cargoBuildFlags = [
    "--package"
    pname
  ];

  # Packaging does not run the test suite; CI does that separately.
  doCheck = false;

  passthru = {
    inherit bunDeps;
  };

  nativeBuildInputs = with pkgs; [
    bun
    nodejs_22
    pkg-config
    cmake
    git
    rustPlatform.bindgenHook
    wrapGAppsHook3
  ];

  buildInputs = with pkgs; [
    alsa-lib
    dbus
    gdk-pixbuf
    glib-networking
    gsettings-desktop-schemas
    gtk3
    librsvg
    libsoup_3
    webkitgtk_4_1
  ];

  env = {
    LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";
  };

  preBuild = ''
    cp -a ${bunDeps}/node_modules .
    patchShebangs node_modules

    # tauri-build validates every bundle.resources path at compile time.
    mkdir -p src-tauri/resources/pob src-tauri/resources/pob1

    ${lib.optionalString resourcesFromBuild ''
      mkdir -p target/tree-art/store
      ${lib.concatStrings (
        lib.mapAttrsToList (key: drv: ''
          cp ${drv} target/tree-art/store/${key}
        '') artFetches
      )}

      # fs::copy preserves the source mode; Nix store files are read-only, so
      # pob-sync would fail when it rewrites a patched file. Work on copies.
      cp -a ${pobPoe2Source} pob-upstream-poe2
      cp -a ${pobPoe1Source} pob-upstream-poe1
      chmod -R u+w pob-upstream-poe2 pob-upstream-poe1

      cargo run --offline --locked --release -p pob-sync -- \
        --source pob-upstream-poe2 --allow-commit-mismatch
      cargo run --offline --locked --release -p pob-sync -- \
        --game poe1 --source pob-upstream-poe1 --allow-commit-mismatch

      # Tarballs carry no .git, so pob-sync records the commit as unknown. The
      # tarball is the pinned revision; write it down like the release build.
      sed -i "s/\"upstream_commit\": \"unknown\"/\"upstream_commit\": \"${pobPoe2Rev}\"/" \
        src-tauri/resources/pob/SYNC.json
      sed -i "s/\"upstream_commit\": \"unknown\"/\"upstream_commit\": \"${pobPoe1Rev}\"/" \
        src-tauri/resources/pob1/SYNC.json

      # Timeless-jewel archives are not bundled; the app downloads them from R2
      # on first use, like the release packages do.
      rm -rf src-tauri/resources/pob1-data

      # Pin the only remaining wall-clock field for reproducibility.
      find src-tauri/resources -name SYNC.json \
        -exec sed -i -E 's/"synced_at_unix": [0-9]+/"synced_at_unix": 0/' {} +
    ''}

    mkdir -p project.inlang/cache/plugins
    ${lib.concatMapStrings (plugin: ''
      cp ${pkgs.fetchurl { inherit (plugin) url sha256; }} project.inlang/cache/plugins/${plugin.cacheKey}
      chmod u+w project.inlang/cache/plugins/${plugin.cacheKey}
    '') paraglidePlugins}

    export HOME=$TMPDIR
    bun run i18n
    bun run build
  '';

  postInstall = ''
    # cargoInstallHook also installs this crate's staticlib/cdylib outputs.
    # Nothing loads them at runtime, and the archive is large.
    rm -f "$out/lib/libpob_redux_lib.a" "$out/lib/libpob_redux_lib.so"

    mkdir -p "$out/lib/PoB Redux" \
      "$out/share/applications" \
      "$out/share/icons/hicolor/32x32/apps" \
      "$out/share/icons/hicolor/128x128/apps" \
      "$out/share/icons/hicolor/256x256/apps" \
      "$out/share/icons/hicolor/512x512/apps" \
      "$out/share/licenses/${pname}"

    resources="${resourceSource}"
    for resource in pob pob1; do
      if [ -d "$resources/$resource" ]; then
        cp -a "$resources/$resource" "$out/lib/PoB Redux/$resource"
      fi
    done

    for game in pob pob1; do
      if [ ! -f "$out/lib/PoB Redux/$game/Launch.lua" ]; then
        echo "error: $game is missing from the bundled PoB resources." >&2
        echo "error: run 'bun run sync', or pass a complete pobResources directory." >&2
        exit 1
      fi
    done

    install -Dm644 src-tauri/icons/32x32.png "$out/share/icons/hicolor/32x32/apps/${pname}.png"
    install -Dm644 src-tauri/icons/128x128.png "$out/share/icons/hicolor/128x128/apps/${pname}.png"
    install -Dm644 src-tauri/icons/128x128@2x.png "$out/share/icons/hicolor/256x256/apps/${pname}.png"
    install -Dm644 src-tauri/icons/icon.png "$out/share/icons/hicolor/512x512/apps/${pname}.png"
    install -Dm644 LICENSE "$out/share/licenses/${pname}/LICENSE"

    cat > "$out/share/applications/${pname}.desktop" <<'EOF'
    [Desktop Entry]
    Type=Application
    Name=PoB Redux
    GenericName=Path of Building
    Comment=Path of Building for Path of Exile 1 and 2, rebuilt
    Exec=${pname} %U
    Icon=${pname}
    Terminal=false
    Categories=Game;Utility;
    Keywords=Path of Exile;PoB;build;planner;
    MimeType=x-scheme-handler/pob;x-scheme-handler/pob2;
    EOF
  '';

  meta = {
    description = "Path of Building for Path of Exile 1 and 2, rebuilt";
    homepage = "https://pobredux.com";
    license = lib.licenses.mit;
    mainProgram = pname;
    platforms = lib.platforms.linux;
  };
}
