{
  system ? builtins.currentSystem,
}:
let
  sources = import ./pins;
  pkgs = import sources.nixpkgs { inherit system; };
in
(import ./devshell.nix { inherit pkgs; }).default
