{
  system ? builtins.currentSystem,
  pobResources ? null,
}:
let
  sources = import ./pins;
  pkgs = import sources.nixpkgs { inherit system; };
in
pkgs.callPackage ./package.nix {
  inherit pobResources;
  # Nix copies the whole path for non-flake builds (`nix-build packaging/nix`),
  # so drop build outputs that would otherwise be uploaded to the store.
  source = pkgs.lib.cleanSourceWith {
    src = ../..;
    filter =
      path: _type:
      let
        root = toString (../..);
        name = baseNameOf (toString path);
        rel = pkgs.lib.removePrefix (root + "/") (toString path);
      in
      !(builtins.elem name [
        ".git"
        ".direnv"
        ".serena"
        "dist"
        "node_modules"
        "result"
        "target"
      ])
      && !(pkgs.lib.hasPrefix "project.inlang/cache" rel)
      && !(pkgs.lib.hasPrefix "project.inlang/.lix" rel)
      && !(pkgs.lib.hasPrefix "src/lib/paraglide" rel)
      && rel != "project.inlang/.meta.json";
  };
}
