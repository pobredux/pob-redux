{
  description = "PoB Redux: Path of Building for Path of Exile 1 and 2, rebuilt";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { nixpkgs, ... }:
    let
      release = builtins.fromJSON (builtins.readFile ./release.json);
      forEachSystem =
        f: nixpkgs.lib.genAttrs (builtins.attrNames release.debs) (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forEachSystem (pkgs: rec {
        pob-redux = pkgs.callPackage ./package.nix { inherit release; };
        default = pob-redux;
      });

      overlays.default = final: _prev: {
        pob-redux = final.callPackage ./package.nix { inherit release; };
      };
    };
}
