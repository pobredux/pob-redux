{
  description = "pob-redux: Path of Building for Path of Exile 1 and 2, rebuilt";

  outputs =
    { self }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems =
        f:
        builtins.listToAttrs (
          map (system: {
            name = system;
            value = f system;
          }) systems
        );
    in
    {
      packages = forAllSystems (system: {
        default = import ./default.nix { inherit system; };
        pob-redux = import ./default.nix { inherit system; };
      });

      devShells = forAllSystems (system: {
        default = import ./shell.nix { inherit system; };
      });

      apps = forAllSystems (system: {
        default = {
          type = "app";
          program = "${self.packages.${system}.default}/bin/pob-redux";
        };
      });

      checks = forAllSystems (system: {
        default = self.packages.${system}.default;
      });
    };
}
