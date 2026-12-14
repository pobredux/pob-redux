{
  lib,
  stdenv,
  fetchurl,
  dpkg,
  autoPatchelfHook,
  wrapGAppsHook3,
  alsa-lib,
  dbus,
  gdk-pixbuf,
  glib-networking,
  gsettings-desktop-schemas,
  gtk3,
  librsvg,
  libsoup_3,
  webkitgtk_4_1,
  xdg-utils,
  release,
}:

let
  deb =
    release.debs.${stdenv.hostPlatform.system}
      or (throw "pob-redux has no release build for ${stdenv.hostPlatform.system}");
in
stdenv.mkDerivation {
  pname = "pob-redux";
  inherit (release) version;

  src = fetchurl { inherit (deb) url hash; };

  nativeBuildInputs = [
    dpkg
    autoPatchelfHook
    wrapGAppsHook3
  ];

  buildInputs = [
    alsa-lib
    dbus
    gdk-pixbuf
    glib-networking
    gsettings-desktop-schemas
    gtk3
    librsvg
    libsoup_3
    stdenv.cc.cc.lib
    webkitgtk_4_1
  ];

  installPhase = ''
    runHook preInstall
    mkdir -p $out
    cp -r usr/* $out/
    runHook postInstall
  '';

  preFixup = ''
    gappsWrapperArgs+=(--prefix PATH : ${lib.makeBinPath [ xdg-utils ]})
  '';

  meta = {
    description = "Path of Building for Path of Exile 1 and 2, rebuilt";
    homepage = "https://pobredux.com";
    license = lib.licenses.mit;
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
    mainProgram = "pob-redux";
    platforms = builtins.attrNames release.debs;
  };
}
