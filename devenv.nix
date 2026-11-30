{ pkgs, ... }:

let
  sdkVersion = "3.1.2";
in
{
  # Minimal host toolchain for desktop crates (reversi-core, reversi-ai, reversi-cli, reversi-bench).
  # All Playdate SDK, ARM cross-compilation, cargo-playdate, and Simulator GUI deps live in Dockerfile.
  packages = with pkgs; [
    rustup # respects the checked-in rust-toolchain.toml
    stdenv.cc
    git
  ];

  # Containerized Playdate workflows (Podman/Docker).
  scripts.playdate-image.exec = ''
    PLAYDATE_SDK_VERSION="${sdkVersion}" "$DEVENV_ROOT/playdate-dev.sh" build-image
  '';
  scripts.playdate-sim.exec = ''
    PLAYDATE_SDK_VERSION="${sdkVersion}" "$DEVENV_ROOT/playdate-dev.sh" sim
  '';
  scripts.playdate-build-sim.exec = ''
    PLAYDATE_SDK_VERSION="${sdkVersion}" "$DEVENV_ROOT/playdate-dev.sh" build-sim
  '';
  scripts.playdate-device.exec = ''
    PLAYDATE_SDK_VERSION="${sdkVersion}" "$DEVENV_ROOT/playdate-dev.sh" build-device
  '';
  scripts.playdate-shell.exec = ''
    PLAYDATE_SDK_VERSION="${sdkVersion}" "$DEVENV_ROOT/playdate-dev.sh" shell
  '';

  enterShell = ''
    export PATH="$HOME/.cargo/bin:$PATH"
  '';
}
