# PoB Redux for Nix

This flake packages the PoB Redux release for x86_64-linux and aarch64-linux. It repackages the release's `.deb`.
The `nix` branch is generated from `packaging/nix` on `main` each time a release is published, so do not edit it
there.

## Run or install

```sh
nix run github:pobredux/pob-redux/nix
nix profile install github:pobredux/pob-redux/nix
```

## NixOS or Home Manager

```nix
{
  inputs.pob-redux.url = "github:pobredux/pob-redux/nix";
  inputs.pob-redux.inputs.nixpkgs.follows = "nixpkgs";
}
```

Then add `inputs.pob-redux.packages.${pkgs.stdenv.hostPlatform.system}.default` to `environment.systemPackages` or
`home.packages`. The flake also has `overlays.default`, which adds `pkgs.pob-redux`.

## Updates

The app's own updater cannot replace files in the Nix store. Update through Nix instead:

- Profile: `nix profile upgrade --all`
- Flake: `nix flake update pob-redux`, then rebuild.
