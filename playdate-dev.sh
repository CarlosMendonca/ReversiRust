#!/usr/bin/env bash
# playdate-dev.sh -- Podman/Docker workflow for building and running the
# Playdate Simulator GUI (with Wayland/X11, PulseAudio, and DRI passthrough).
set -euo pipefail

PROJECT_DIR="$(cd "$(dirname "$0")" && pwd)"
IMAGE_NAME="${PLAYDATE_IMAGE_NAME:-reversi-playdate-dev}"
CONTAINER_NAME="${PLAYDATE_CONTAINER_NAME:-reversi-playdate-dev}"
SDK_VERSION="${PLAYDATE_SDK_VERSION:-3.1.2}"

if [ -n "${CONTAINER_ENGINE:-}" ]; then
  ENGINE="$CONTAINER_ENGINE"
elif command -v podman >/dev/null 2>&1; then
  ENGINE="podman"
elif command -v docker >/dev/null 2>&1; then
  ENGINE="docker"
else
  echo "Error: neither 'podman' nor 'docker' was found on PATH." >&2
  exit 1
fi

ensure_image() {
  if ! "$ENGINE" image inspect "$IMAGE_NAME" >/dev/null 2>&1; then
    echo "Container image '$IMAGE_NAME' not found; building (Playdate SDK ${SDK_VERSION})..."
    "$ENGINE" build \
      --build-arg "PLAYDATE_SDK_VERSION=${SDK_VERSION}" \
      -t "$IMAGE_NAME" \
      "$PROJECT_DIR"
  fi
}

# Build GUI/audio/GPU passthrough flags only for resources present on the host,
# so this script works on Wayland, X11, and headless SSH sessions alike.
gui_args() {
  GUI_FLAGS=()
  if [ -n "${XDG_RUNTIME_DIR:-}" ] && [ -n "${WAYLAND_DISPLAY:-}" ] && [ -e "${XDG_RUNTIME_DIR}/${WAYLAND_DISPLAY}" ]; then
    GUI_FLAGS+=(
      -v "${XDG_RUNTIME_DIR}/${WAYLAND_DISPLAY}:${XDG_RUNTIME_DIR}/${WAYLAND_DISPLAY}:ro"
      -e "WAYLAND_DISPLAY=${WAYLAND_DISPLAY}"
      -e "XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR}"
    )
  fi
  if [ -n "${DISPLAY:-}" ] && [ -d /tmp/.X11-unix ]; then
    GUI_FLAGS+=(
      -v "/tmp/.X11-unix:/tmp/.X11-unix:ro"
      -e "DISPLAY=${DISPLAY}"
    )
    if [ -n "${XAUTHORITY:-}" ] && [ -f "${XAUTHORITY}" ]; then
      GUI_FLAGS+=(
        -v "${XAUTHORITY}:${XAUTHORITY}:ro"
        -e "XAUTHORITY=${XAUTHORITY}"
      )
    fi
  fi
  if [ -n "${XDG_RUNTIME_DIR:-}" ] && [ -d "${XDG_RUNTIME_DIR}/pulse" ]; then
    GUI_FLAGS+=(
      -v "${XDG_RUNTIME_DIR}/pulse:${XDG_RUNTIME_DIR}/pulse:ro"
      -e "PULSE_SERVER=unix:${XDG_RUNTIME_DIR}/pulse/native"
    )
  fi
  if [ -d /dev/dri ]; then
    GUI_FLAGS+=(-v /dev/dri:/dev/dri)
  fi
}

case "${1:-}" in
  build-image|build)
    "$ENGINE" build \
      --build-arg "PLAYDATE_SDK_VERSION=${SDK_VERSION}" \
      -t "$IMAGE_NAME" \
      "$PROJECT_DIR"
    ;;

  sim|run)
    ensure_image
    gui_args
    exec "$ENGINE" run --rm -it \
      -v "${PROJECT_DIR}:/workspace:rw" \
      "${GUI_FLAGS[@]}" \
      "$IMAGE_NAME" \
      bash -c 'cd crates/reversi-playdate && cargo playdate run'
    ;;

  build-sim)
    ensure_image
    exec "$ENGINE" run --rm \
      -v "${PROJECT_DIR}:/workspace:rw" \
      "$IMAGE_NAME" \
      bash -c 'cd crates/reversi-playdate && cargo playdate package'
    ;;

  build-device)
    ensure_image
    exec "$ENGINE" run --rm \
      -v "${PROJECT_DIR}:/workspace:rw" \
      "$IMAGE_NAME" \
      bash -c 'cd crates/reversi-playdate && cargo playdate package --device --release'
    ;;

  shell)
    ensure_image
    gui_args
    exec "$ENGINE" run --rm -it \
      -v "${PROJECT_DIR}:/workspace:rw" \
      "${GUI_FLAGS[@]}" \
      "$IMAGE_NAME" \
      /bin/bash
    ;;

  start)
    ensure_image
    gui_args
    exec "$ENGINE" run -it \
      --name "$CONTAINER_NAME" \
      -v "${PROJECT_DIR}:/workspace:rw" \
      "${GUI_FLAGS[@]}" \
      "$IMAGE_NAME" \
      /bin/bash
    ;;

  enter)
    exec "$ENGINE" exec -it "$CONTAINER_NAME" /bin/bash
    ;;

  stop)
    "$ENGINE" stop "$CONTAINER_NAME" || true
    "$ENGINE" rm "$CONTAINER_NAME" || true
    ;;

  clean)
    "$ENGINE" stop "$CONTAINER_NAME" 2>/dev/null || true
    "$ENGINE" rm "$CONTAINER_NAME" 2>/dev/null || true
    "$ENGINE" rmi "$IMAGE_NAME" || true
    ;;

  *)
    printf 'Usage: %s {build-image|sim|build-sim|build-device|shell|start|enter|stop|clean}\n' "$0"
    exit 1
    ;;
esac
