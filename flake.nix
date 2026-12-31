{
  description = "t3deck: multi-tier nested sidebar deck for T3 Code";
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    leanfran.url = "github:conao3/lean-leanfran";
    leanfran.inputs.nixpkgs.follows = "nixpkgs";
    leankeel = {
      url = "github:conao3/rust-leankeel";
      inputs.nixpkgs.follows = "nixpkgs";
      inputs.leanfran.follows = "leanfran";
    };
    crane.url = "github:ipetkov/crane";
    flake-parts.url = "github:hercules-ci/flake-parts";
    treefmt-nix = {
      url = "github:numtide/treefmt-nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };
  outputs =
    inputs:
    inputs.flake-parts.lib.mkFlake { inherit inputs; } {
      imports = [ inputs.treefmt-nix.flakeModule ];
      systems = [ "x86_64-linux" ];
      perSystem =
        {
          config,
          pkgs,
          system,
          ...
        }:
        let
          leanfran = inputs.leanfran.packages.${system}.leanfran;
          lean =
            assert pkgs.lib.assertMsg (
              pkgs.lean4.version == "4.37.1"
            ) "t3deck requires nixpkgs Lean 4.37.1; update lean-toolchain together with the lock file";
            pkgs.lean4;
          nodejs = pkgs.nodejs_26;
          pnpm = pkgs.pnpm.override { nodejs-slim = pkgs.nodejs-slim_26; };
          tauriInputs = with pkgs; [
            webkitgtk_4_1
            gtk3
            libsoup_3
            glib-networking
            librsvg
            openssl
          ];
          # Runs the Vite+ CLI pinned in frontend/ on the Node of this flake.
          vp = pkgs.writeShellApplication {
            name = "vp";
            runtimeInputs = [
              nodejs
              pnpm
              pkgs.git
            ];
            text = ''
              frontend="$PWD"
              if [[ ! -f "$frontend/pnpm-workspace.yaml" ]]; then
                frontend="$(git rev-parse --show-toplevel)/frontend"
              fi
              cd "$frontend"
              if [[ "''${1:-}" == install ]]; then
                shift
                exec pnpm install "$@"
              fi
              vp_cli="$frontend/node_modules/vite-plus/bin/vp"
              if [[ ! -f "$vp_cli" ]]; then
                printf '%s\n' "The local Vite+ CLI is missing; run 'vp install' first" >&2
                exit 1
              fi
              # The glibc build of the type-aware linter does not start on NixOS.
              export TSRS_BINARY="$frontend/node_modules/.pnpm/node_modules/@tsrs/linux-x64-musl/tsrs"
              exec node "$vp_cli" "$@"
            '';
          };
        in
        {
          packages = import ./nix/package.nix {
            inherit
              pkgs
              nodejs
              pnpm
              tauriInputs
              ;
            craneLib = inputs.crane.mkLib pkgs;
          };
          checks.package = config.packages.default;
          treefmt = {
            projectRootFile = "flake.nix";
            programs.nixfmt.enable = true;
            programs.rustfmt.enable = true;
            programs.shfmt.enable = true;
          };
          devShells.default = pkgs.mkShell {
            packages = [
              leanfran
              (inputs.leanfran.packages.${system}.cargo-leanfran.overrideAttrs { doCheck = false; })
              (inputs.leankeel.packages.${system}.default.overrideAttrs { doCheck = false; })
              lean
              pkgs.cargo
              pkgs.rustc
              pkgs.rustfmt
              pkgs.clippy
              pkgs.rust-analyzer
              pkgs.cargo-tauri
              pkgs.gnumake
              pkgs.pkg-config
              nodejs
              pnpm
              vp
            ];
            buildInputs = tauriInputs;
            LEANFRAN_CLI = "${leanfran}/bin/leanfran";
            WEBKIT_DISABLE_DMABUF_RENDERER = "1";
            shellHook = ''
              export GIO_EXTRA_MODULES="${pkgs.glib-networking}/lib/gio/modules''${GIO_EXTRA_MODULES:+:$GIO_EXTRA_MODULES}"
              export XDG_DATA_DIRS="$GSETTINGS_SCHEMAS_PATH''${XDG_DATA_DIRS:+:$XDG_DATA_DIRS}"
            '';
          };
        };
    };
}
