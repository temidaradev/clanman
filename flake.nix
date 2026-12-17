{
  description = "Clanman: control plane for AI coding agents in persistent tmux sessions";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    # akort-client (akortd's SDK) needs Rust >= 1.100, newer than nixpkgs' rustc.
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, rust-overlay }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "aarch64-darwin" ];
      overlays = [ rust-overlay.overlays.default ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system:
        f (import nixpkgs { inherit system overlays; }));
      forAndroidSystems = f: nixpkgs.lib.genAttrs systems (system:
        f (import nixpkgs {
          inherit system overlays;
          config = {
            allowUnfree = true; # Android SDK
            android_sdk.accept_license = true;
          };
        }));
      rustToolchain = pkgs: pkgs.rust-bin.stable.latest.default.override {
        extensions = [ "rust-src" "rustfmt" "clippy" "rust-analyzer" ];
      };
      rustPlatformFor = pkgs: pkgs.makeRustPlatform {
        cargo = rustToolchain pkgs;
        rustc = rustToolchain pkgs;
      };
      version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;

      # Libraries GPUI (clanman-desktop) links against or dlopen()s at runtime on Linux.
      guiLibs = pkgs: with pkgs; lib.optionals stdenv.hostPlatform.isLinux [
        wayland
        libxkbcommon
        vulkan-loader
        libglvnd
        libx11
        libxcb
        libxcursor
        libxrandr
        libxi
        fontconfig
        freetype
        alsa-lib
        zstd
      ];
    in
    {
      packages = forAllSystems (pkgs:
        let
          rustPackage = { pname, cargoPackage, extraBuildInputs ? [ ], postInstall ? "", postFixup ? "" }:
            (rustPlatformFor pkgs).buildRustPackage {
              inherit pname version postInstall postFixup;
              src = pkgs.lib.cleanSourceWith {
                src = ./.;
                # Rust sources only, so app/doc edits don't trigger rebuilds.
                filter = path: type:
                  let rel = pkgs.lib.removePrefix (toString ./. + "/") (toString path);
                  in rel == "Cargo.toml" || rel == "Cargo.lock"
                    || rel == "crates" || pkgs.lib.hasPrefix "crates/" rel
                    || rel == "vendor" || pkgs.lib.hasPrefix "vendor/" rel;
              };
              cargoLock = {
                lockFile = ./Cargo.lock;
                # akort-client tracks akort master; fetch git deps by the locked rev, no hash pinning.
                allowBuiltinFetchGit = true;
              };
              cargoBuildFlags = [ "-p" cargoPackage ];
              cargoTestFlags = [ "-p" cargoPackage ];
              # The tmux lifecycle test needs a tmux server; skip it in the sandbox.
              checkFlags = [ "--skip=tmux::tests::tmux_session_lifecycle" ];
              nativeBuildInputs = with pkgs; [ pkg-config makeWrapper protobuf ];
              buildInputs = with pkgs; [ openssl ] ++ extraBuildInputs;
              meta.mainProgram = pname;
            };
        in
        rec {
          # Daemon: needs tmux + git at runtime.
          clanmand = rustPackage {
            pname = "clanmand";
            cargoPackage = "clanmand";
            postFixup = ''
              wrapProgram $out/bin/clanmand \
                --suffix PATH : ${pkgs.lib.makeBinPath [ pkgs.tmux pkgs.git ]} ${pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isLinux
                  "--set-default CLANMAN_AGY_LOADER ${pkgs.stdenv.cc.bintools.dynamicLinker}"}
            '';
          };
          clanman-cli = rustPackage {
            pname = "clanman";
            cargoPackage = "clanman-cli";
            postFixup = ''
              wrapProgram $out/bin/clanman \
                --suffix PATH : ${pkgs.lib.makeBinPath [ pkgs.tmux ]}
            '';
          };
          clanman-sync = rustPackage { pname = "clanman-sync"; cargoPackage = "clanman-sync"; };
          clanman-desktop = rustPackage {
            pname = "clanman-desktop";
            cargoPackage = "clanman-desktop";
            extraBuildInputs = guiLibs pkgs;
            postInstall = pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
              install -Dm644 crates/clanman-desktop/assets/dev.clanman.Clanman.svg \
                $out/share/icons/hicolor/scalable/apps/dev.clanman.Clanman.svg
              mkdir -p $out/share/applications
              cat > $out/share/applications/dev.clanman.Clanman.desktop <<EOF
              [Desktop Entry]
              Type=Application
              Name=Clanman
              GenericName=AI Agent Sessions
              Comment=Run and watch AI coding agents in persistent sessions
              Exec=$out/bin/clanman-desktop
              Icon=dev.clanman.Clanman
              Terminal=false
              Categories=Development;
              StartupWMClass=dev.clanman.Clanman
              EOF
            '';
            postFixup = pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
              wrapProgram $out/bin/clanman-desktop \
                --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath (guiLibs pkgs)} \
                --suffix PATH : ${pkgs.lib.makeBinPath [ pkgs.tmux ]}
            '';
          };
          default = pkgs.symlinkJoin {
            name = "clanman-${version}";
            paths = [ clanmand clanman-cli clanman-sync clanman-desktop ];
          };
        });

      devShells = forAndroidSystems (pkgs:
        let
          rustTools = with pkgs; [ (rustToolchain pkgs) pkg-config openssl protobuf ];
          common = with pkgs; [ tmux git gh just curl git-cliff python3 uv sqlite ];
        in
        {
          # `nix develop`: everything for the Rust workspace (daemon, CLI, sync, GPUI app).
          default = pkgs.mkShell ({
            packages = rustTools ++ common ++ guiLibs pkgs;
            RUST_SRC_PATH = "${rustToolchain pkgs}/lib/rustlib/src/rust/library";
            shellHook = pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
              export LD_LIBRARY_PATH="${pkgs.lib.makeLibraryPath (guiLibs pkgs)}''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
            '';
          } // pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
            CLANMAN_AGY_LOADER = pkgs.stdenv.cc.bintools.dynamicLinker;
          });
        } // pkgs.lib.optionalAttrs (pkgs.stdenv.hostPlatform.system != "aarch64-linux") {
          # `nix develop .#android`: JDK 17 + Android SDK for apps/android.
          android =
            let
              buildTools = "36.0.0";
              sdk = (pkgs.androidenv.composeAndroidPackages {
                platformVersions = [ "37" ];
                buildToolsVersions = [ buildTools ];
                includeNDK = false;
                includeEmulator = false;
              }).androidsdk;
              sdkRoot = "${sdk}/libexec/android-sdk";
            in
            pkgs.mkShell {
              packages = [ pkgs.jdk17 sdk ] ++ common;
              JAVA_HOME = "${pkgs.jdk17}";
              ANDROID_HOME = sdkRoot;
              ANDROID_SDK_ROOT = sdkRoot;
              # AGP downloads a prebuilt aapt2 that can't run on NixOS; use the SDK's.
              GRADLE_OPTS = "-Dorg.gradle.project.android.aapt2FromMavenOverride=${sdkRoot}/build-tools/${buildTools}/aapt2";
            };
        });

      formatter = forAllSystems (pkgs: pkgs.nixfmt);
    };
}
