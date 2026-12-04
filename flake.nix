{
  description = "Clanman: control plane for AI coding agents in persistent tmux sessions";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "x86_64-darwin" "aarch64-darwin" ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system:
        f (import nixpkgs {
          inherit system;
          config = {
            allowUnfree = true; # Android SDK
            android_sdk.accept_license = true;
          };
        }));
      version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;

      # Libraries GPUI (clanman-desktop) links against or dlopen()s at runtime on Linux.
      guiLibs = pkgs: with pkgs; lib.optionals stdenv.hostPlatform.isLinux [
        wayland
        libxkbcommon
        vulkan-loader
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
          rustPackage = { pname, cargoPackage, extraBuildInputs ? [ ], postFixup ? "" }:
            pkgs.rustPlatform.buildRustPackage {
              inherit pname version postFixup;
              src = pkgs.lib.cleanSourceWith {
                src = ./.;
                # Rust sources only, so app/doc edits don't trigger rebuilds.
                filter = path: type:
                  let rel = pkgs.lib.removePrefix (toString ./. + "/") (toString path);
                  in rel == "Cargo.toml" || rel == "Cargo.lock"
                    || rel == "crates" || pkgs.lib.hasPrefix "crates/" rel
                    || rel == "vendor" || pkgs.lib.hasPrefix "vendor/" rel;
              };
              cargoLock.lockFile = ./Cargo.lock;
              cargoBuildFlags = [ "-p" cargoPackage ];
              cargoTestFlags = [ "-p" cargoPackage ];
              # The tmux lifecycle test needs a tmux server; skip it in the sandbox.
              checkFlags = [ "--skip=tmux::tests::tmux_session_lifecycle" ];
              nativeBuildInputs = with pkgs; [ pkg-config makeWrapper ];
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
          clanman-cli = (rustPackage { pname = "clanman"; cargoPackage = "clanman-cli"; });
          clanman-sync = rustPackage { pname = "clanman-sync"; cargoPackage = "clanman-sync"; };
          clanman-desktop = rustPackage {
            pname = "clanman-desktop";
            cargoPackage = "clanman-desktop";
            extraBuildInputs = guiLibs pkgs;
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

      devShells = forAllSystems (pkgs:
        let
          rustTools = with pkgs; [ cargo rustc rustfmt clippy rust-analyzer pkg-config openssl ];
          common = with pkgs; [ tmux git gh just python3 uv sqlite ];
        in
        {
          # `nix develop`: everything for the Rust workspace (daemon, CLI, sync, GPUI app).
          default = pkgs.mkShell ({
            packages = rustTools ++ common ++ guiLibs pkgs;
            LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (guiLibs pkgs);
            RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
          } // pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
            CLANMAN_AGY_LOADER = pkgs.stdenv.cc.bintools.dynamicLinker;
          });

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
