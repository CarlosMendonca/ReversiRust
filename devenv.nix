{ pkgs, lib, ... }:

let
  sdkVersion = "3.1.2";
  sdkDir = ".playdate-sdk";
in
{
  packages = with pkgs; [
    rustup # respects the checked-in rust-toolchain.toml
    gcc-arm-embedded
    stdenv.cc
    pkg-config
    openssl
    udev
    cmake
    git
    curl
  ];

  # Prebuilt Playdate SDK binaries (`pdc`) need libpng/zlib/libstdc++.
  env.LD_LIBRARY_PATH = lib.makeLibraryPath [ pkgs.libpng pkgs.zlib pkgs.stdenv.cc.cc.lib ];
  env.LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";
  env.PLAYDATE_SDK_PATH = sdkDir;
  # Required by playdate-bindgen on NixOS so libclang finds glibc headers (stdlib.h).
  env.BINDGEN_EXTRA_CLANG_ARGS = "-isystem ${pkgs.glibc.dev}/include";

  # Containerized Playdate Simulator (Podman/Docker) + native device packaging helpers.
  scripts.playdate-image.exec = ''
    PLAYDATE_SDK_VERSION="${sdkVersion}" "$DEVENV_ROOT/playdate-dev.sh" build-image
  '';
  scripts.playdate-sim.exec = ''
    PLAYDATE_SDK_VERSION="${sdkVersion}" "$DEVENV_ROOT/playdate-dev.sh" sim
  '';
  scripts.playdate-shell.exec = ''
    PLAYDATE_SDK_VERSION="${sdkVersion}" "$DEVENV_ROOT/playdate-dev.sh" shell
  '';
  scripts.playdate-device.exec = ''
    (cd "$DEVENV_ROOT/crates/reversi-playdate" && cargo playdate package --device --release)
  '';

  enterShell = ''
    export PLAYDATE_SDK_PATH="$PWD/${sdkDir}"
    export PATH="$HOME/.cargo/bin:$PLAYDATE_SDK_PATH/bin:$PATH"

    if [ ! -x "${sdkDir}/bin/pdc" ]; then
      echo "Fetching Playdate SDK ${sdkVersion}..."
      mkdir -p "${sdkDir}"
      curl -fSL "https://download-cdn.panic.com/playdate_sdk/Linux/PlaydateSDK-${sdkVersion}.tar.gz" -o /tmp/playdate-sdk.tar.gz
      tar xzf /tmp/playdate-sdk.tar.gz -C "${sdkDir}" --strip-components=1
      rm /tmp/playdate-sdk.tar.gz
    fi

    if ! command -v cargo-playdate >/dev/null; then
      echo "Installing cargo-playdate..."
      cargo install cargo-playdate --version 0.5.8 --locked
    fi
  '';
}
