{
  pkgs,
  craneLib,
  nodejs,
  pnpm,
  tauriInputs,
}:
let
  inherit (pkgs) lib;
  inherit ((lib.importTOML ../Cargo.toml).package) version;
  source =
    fileset:
    lib.fileset.toSource {
      root = ../.;
      inherit fileset;
    };
  frontend = pkgs.stdenvNoCC.mkDerivation (finalAttrs: {
    pname = "t3deck-frontend";
    inherit version;
    src = source (
      lib.fileset.unions [
        ../frontend/package.json
        ../frontend/pnpm-lock.yaml
        ../frontend/pnpm-workspace.yaml
        ../frontend/tsconfig.json
        ../frontend/vite.config.ts
        ../frontend/index.html
        ../frontend/src
        ../frontend/public
      ]
    );
    sourceRoot = "${finalAttrs.src.name}/frontend";
    pnpmDeps = pkgs.fetchPnpmDeps {
      inherit (finalAttrs) pname version sourceRoot;
      src = source (
        lib.fileset.unions [
          ../frontend/package.json
          ../frontend/pnpm-lock.yaml
          ../frontend/pnpm-workspace.yaml
        ]
      );
      inherit pnpm;
      fetcherVersion = 5;
      hash = "sha256-Eu032y1hkvx9tbwT5Pd4WlTXu9QQ+4tAJ0KmxfzP1YA=";
    };
    nativeBuildInputs = [
      nodejs
      pnpm
      pkgs.pnpmConfigHook
    ];
    buildPhase = ''
      runHook preBuild
      node node_modules/vite-plus/bin/vp build
      runHook postBuild
    '';
    doCheck = true;
    checkPhase = ''
      runHook preCheck
      node node_modules/vite-plus/bin/vp test run
      runHook postCheck
    '';
    installPhase = ''
      runHook preInstall
      cp -r dist $out
      runHook postInstall
    '';
  });
  commonArgs = {
    pname = "t3deck";
    inherit version;
    src = source (
      lib.fileset.unions [
        ../Cargo.toml
        ../Cargo.lock
        ../build.rs
        ../tauri.conf.json
        ../capabilities
        ../icons
        ../leanfran.manifest.json
        ../.leanfran/.gitignore
        ../.leanfran/rust/cache
        ../schema.graphql
        ../frontend/src/api.graphql
        ../frontend/src/interceptor.js
        ../frontend/src/key-vectors.json
        ../frontend/src/observer.js
        ../src
        ../tests
      ]
    );
    strictDeps = true;
    cargoExtraArgs = "--locked --features custom-protocol";
    nativeBuildInputs = [
      pkgs.pkg-config
      pkgs.wrapGAppsHook3
    ];
    buildInputs = tauriInputs;
  };
  cargoArtifacts = craneLib.buildDepsOnly (
    commonArgs
    // {
      dontWrapGApps = true;
      # The default also runs `cargo check`, whose results the package build cannot use.
      buildPhaseCargoCommand = "cargoWithProfile build ${commonArgs.cargoExtraArgs}";
    }
  );
  desktopItem = pkgs.makeDesktopItem {
    name = "t3deck";
    desktopName = "t3deck";
    comment = "Multi-tier nested sidebar deck for T3 Code";
    exec = "t3deck";
    icon = "t3deck";
    categories = [ "Development" ];
  };
in
{
  default = craneLib.buildPackage (
    commonArgs
    // {
      inherit cargoArtifacts;
      dontWrapGApps = true;
      preBuild = ''
        mkdir -p frontend
        cp -r ${frontend} frontend/dist
      '';
      postInstall = ''
        install -Dm644 icons/128x128.png $out/share/icons/hicolor/128x128/apps/t3deck.png
        install -Dm644 ${desktopItem}/share/applications/t3deck.desktop $out/share/applications/t3deck.desktop
      '';
      postFixup = ''
        wrapGApp $out/bin/t3deck \
          --argv0 t3deck \
          --set-default WEBKIT_DISABLE_DMABUF_RENDERER 1
      '';
      passthru = { inherit cargoArtifacts frontend; };
      meta = {
        description = "Multi-tier nested sidebar deck for T3 Code";
        homepage = "https://github.com/conao3/rust-t3deck";
        license = lib.licenses.asl20;
        mainProgram = "t3deck";
        platforms = [ "x86_64-linux" ];
      };
    }
  );
  inherit frontend;
}
