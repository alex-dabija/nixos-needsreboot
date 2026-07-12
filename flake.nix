{
  description = "nixos-needsreboot - Determine if you need to reboot your NixOS machine";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    flake-parts.url = "github:hercules-ci/flake-parts";
    crane.url = "github:ipetkov/crane";
    nix-dev = {
      url = "git+ssh://git@git.tools.kbee.xyz/alex/nix-dev.git";
      inputs.nixpkgs.follows = "nixpkgs";
      inputs.flake-parts.follows = "flake-parts";
      inputs.crane.follows = "crane";
    };
  };

  outputs =
    inputs@{
      self,
      nixpkgs,
      flake-parts,
      crane,
      nix-dev,
    }:
    flake-parts.lib.mkFlake { inherit inputs; } {
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];

      imports = let
        pkgs = import nixpkgs {
          system = "x86_64-linux";
          overlays = [
            nix-dev.inputs.rust-overlay.overlays.default
            nix-dev.inputs.nix-devctr.overlays.default
          ];
        };
      in [
        ./flake/formatter.nix
        (nix-dev.lib.mkRustModule {
          inherit pkgs;

          toolchain.nightlyDate = "2026-01-09";

          crane.cargoToml = ./Cargo.toml;
          crane.src = ./.;

          projectName = "nixos-needsreboot";
          shellHook = ''
            echo "Available make targets:"
            make help
          '';

          docs.files = [ ./doc/nixos-needsreboot.1.md ];
        })
      ];

      # Overlay for downstream consumers
      flake = {
        overlays.default = final: prev: {
          nixos-needsreboot = inputs.self.packages.${prev.stdenv.hostPlatform.system}.default;
        };
      };
    };
}
