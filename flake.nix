{
  description = "Lume, a compiled language that reads like Ruby";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";

  outputs =
    { nixpkgs, ... }:
    {
      packages = nixpkgs.lib.genAttrs [ "aarch64-darwin" "aarch64-linux" "x86_64-linux" ] (system: rec {
        lume = nixpkgs.legacyPackages.${system}.callPackage ./package.nix { };
        default = lume;
      });
    };
}
