FROM docker.io/library/ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive

# Playdate SDK + ARM cross-compiler + bindgen + Linux Simulator GUI/audio deps.
RUN apt-get update && apt-get install -y \
    build-essential \
    clang \
    cmake \
    curl \
    gcc-arm-none-eabi \
    gdb \
    git \
    libasound2t64 \
    libclang-dev \
    libegl1 \
    libgl1-mesa-dri \
    libgtk-3-0 \
    libpulse0 \
    libssl-dev \
    libudev-dev \
    libwayland-client0 \
    libwayland-egl1 \
    libwebkit2gtk-4.1-0 \
    libx11-6 \
    pkg-config \
    && rm -rf /var/lib/apt/lists/*

ARG PLAYDATE_SDK_VERSION=3.1.2
RUN curl -fSL "https://download-cdn.panic.com/playdate_sdk/Linux/PlaydateSDK-${PLAYDATE_SDK_VERSION}.tar.gz" \
      -o /tmp/playdate-sdk.tar.gz \
    && mkdir -p /opt/playdate-sdk \
    && tar xzf /tmp/playdate-sdk.tar.gz -C /opt/playdate-sdk --strip-components=1 \
    && rm /tmp/playdate-sdk.tar.gz

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y \
    --default-toolchain nightly-2025-04-25 \
    --profile minimal \
    --component rust-src,rustfmt \
    --target thumbv7em-none-eabihf \
    && . /root/.cargo/env \
    && cargo install cargo-playdate --version 0.5.8 --locked

ENV PLAYDATE_SDK_PATH=/opt/playdate-sdk
ENV ARM_GCC_PATH=/usr/bin/arm-none-eabi-gcc
ENV PATH="/root/.cargo/bin:${PLAYDATE_SDK_PATH}/bin:${PATH}"
# Keep container build artifacts separate from host NixOS target/ binaries.
ENV CARGO_TARGET_DIR=/workspace/target/container

WORKDIR /workspace
