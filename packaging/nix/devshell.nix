{ pkgs }:
let
  inherit (pkgs) lib;

  # Runtime libraries for WebKitGTK, the Tauri window and native crates
  # (cpal -> ALSA, keyring -> D-Bus, whisper-rs -> libstdc++).
  runtimeLibs = with pkgs; [
    alsa-lib
    at-spi2-core
    cairo
    cups
    dbus
    expat
    gdk-pixbuf
    glib
    glib-networking
    gsettings-desktop-schemas
    gtk3
    libdrm
    libgbm
    libglvnd
    libpulseaudio
    librsvg
    libsoup_3
    libx11
    libxcb
    libxcomposite
    libxcursor
    libxdamage
    libxext
    libxfixes
    libxi
    libxinerama
    libxkbcommon
    libxrandr
    libxrender
    libxscrnsaver
    libxt
    libxtst
    nspr
    nss
    pango
    stdenv.cc.cc.lib
    wayland
    webkitgtk_4_1
  ];

  gioModules = lib.makeSearchPath "lib/gio/modules" [
    pkgs.dconf
    pkgs.glib-networking
  ];

  xdgDataDirs = lib.makeSearchPath "share" [
    pkgs.gsettings-desktop-schemas
    pkgs.gtk3
    pkgs.hicolor-icon-theme
  ];

  shell = pkgs.mkShell {
    name = "pob-redux";

    packages = with pkgs; [
      bun
      cargo
      clang
      clippy
      cmake
      curl
      git
      llvmPackages.libclang
      nodejs_22
      patchelf
      pkg-config
      python3
      rust-analyzer
      rustc
      rustfmt
    ];

    buildInputs = runtimeLibs;

    shellHook = ''
      export LIBCLANG_PATH="${pkgs.llvmPackages.libclang.lib}/lib"
      export PKG_CONFIG_PATH="${lib.makeSearchPath "lib/pkgconfig" runtimeLibs}:${lib.makeSearchPath "share/pkgconfig" runtimeLibs}''${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
      export LD_LIBRARY_PATH="${lib.makeLibraryPath runtimeLibs}''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
      export GIO_EXTRA_MODULES="${gioModules}''${GIO_EXTRA_MODULES:+:$GIO_EXTRA_MODULES}"
      export GDK_PIXBUF_MODULE_FILE="${pkgs.librsvg}/lib/gdk-pixbuf-2.0/2.10.0/loaders.cache"
      export XDG_DATA_DIRS="${xdgDataDirs}''${XDG_DATA_DIRS:+:$XDG_DATA_DIRS}"

      echo
      echo "  pob-redux dev shell"
      echo "    bun      $(bun --version)"
      echo "    rustc    $(rustc --version | cut -d' ' -f2)"
      echo "    cargo    $(cargo --version | cut -d' ' -f2)"
      echo
      echo "  bun install          install frontend dependencies"
      echo "  bun run tauri dev    run the desktop app"
      echo "  bun run check        type-check the frontend"
      echo
    '';
  };
in
{
  default = shell;
}
