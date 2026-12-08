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
  # Drop build outputs before Nix copies the working tree for non-flake builds.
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
