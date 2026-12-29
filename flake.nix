{
  description = "sparkle: a Bluetooth controller for Spark guitar amps, on the Raspberry Pi Pico 2 W";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay.url = "github:oxalica/rust-overlay";
    rust-overlay.inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems =
        f:
        nixpkgs.lib.genAttrs systems (
          system:
          f (
            import nixpkgs {
              inherit system;
              overlays = [ rust-overlay.overlays.default ];
            }
          )
        );

      toolchain = pkgs: pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;

      # Runs cargo offline in the sandbox. The target comes from
      # .cargo/config.toml, which buildRustPackage would override.
      cargoDerivation =
        pkgs: args:
        pkgs.stdenv.mkDerivation (
          {
            version = "0.1.0";
            src = pkgs.lib.cleanSource ./.;
            strictDeps = true;
            cargoDeps = pkgs.rustPlatform.importCargoLock {
              lockFile = ./Cargo.lock;
              allowBuiltinFetchGit = true;
            };
            nativeBuildInputs = [
              (toolchain pkgs)
              pkgs.rustPlatform.cargoSetupHook
              pkgs.picotool
            ];
            # trouble-host's docs include a README from outside its crate, which
            # vendoring leaves out.
            postPatch = "touch ../cargo-vendor-dir/README.md";
            # Leave the firmware as the linker made it.
            dontFixup = true;
          }
          // args
        );
    in
    {
      # sparkle.elf, for a debug probe, and sparkle.uf2, for BOOTSEL mode.
      packages = forAllSystems (pkgs: {
        default = cargoDerivation pkgs {
          pname = "sparkle";
          buildPhase = "cargo build --release --frozen";
          installPhase = ''
            mkdir $out
            cp target/thumbv8m.main-none-eabihf/release/sparkle $out/sparkle.elf
            picotool uf2 convert $out/sparkle.elf $out/sparkle.uf2 --family rp2350-arm-s
          '';
        };
      });

      checks = forAllSystems (pkgs: {
        build = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
        lint = cargoDerivation pkgs {
          pname = "sparkle-lint";
          buildPhase = ''
            cargo fmt --all --check
            cargo clippy --workspace --frozen -- -D warnings
          '';
          installPhase = "touch $out";
        };
        test = cargoDerivation pkgs {
          pname = "sparkle-test";
          buildPhase = "cargo test -p amp-list -p spark-protocol -p touch-calibration -p ui --frozen --target ${pkgs.stdenv.hostPlatform.rust.rustcTarget}";
          installPhase = "touch $out";
        };
      });

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          packages = [
            (toolchain pkgs)
            pkgs.probe-rs-tools
            pkgs.picotool
          ];
        };
      });

      formatter = forAllSystems (pkgs: pkgs.nixfmt);
    };
}
