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
  HAS_GUI=0
  local has_wayland=0
  local has_x11=0

  if [ -n "${XDG_RUNTIME_DIR:-}" ] && [ -n "${WAYLAND_DISPLAY:-}" ] && [ -S "${XDG_RUNTIME_DIR}/${WAYLAND_DISPLAY}" ]; then
    has_wayland=1
    HAS_GUI=1
    GUI_FLAGS+=(
      -v "${XDG_RUNTIME_DIR}/${WAYLAND_DISPLAY}:${XDG_RUNTIME_DIR}/${WAYLAND_DISPLAY}"
      -e "WAYLAND_DISPLAY=${WAYLAND_DISPLAY}"
      -e "XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR}"
    )
  fi

  if [ -n "${DISPLAY:-}" ] && [ -d /tmp/.X11-unix ]; then
    has_x11=1
    HAS_GUI=1
    # --net=host keeps the host's hostname so X11 MIT-MAGIC-COOKIE entries in XAUTHORITY match.
    GUI_FLAGS+=(
      --net=host
      -v "/tmp/.X11-unix:/tmp/.X11-unix"
      -e "DISPLAY=${DISPLAY}"
    )
    local xauth_file="${XAUTHORITY:-${HOME}/.Xauthority}"
    if [ -f "${xauth_file}" ]; then
      GUI_FLAGS+=(
        -v "${xauth_file}:/tmp/.Xauthority:ro"
        -e "XAUTHORITY=/tmp/.Xauthority"
      )
    fi
  fi

  if [ "$has_wayland" -eq 1 ] && [ "$has_x11" -eq 1 ]; then
    GUI_FLAGS+=(-e "GDK_BACKEND=wayland,x11")
  elif [ "$has_wayland" -eq 1 ]; then
    GUI_FLAGS+=(-e "GDK_BACKEND=wayland")
  elif [ "$has_x11" -eq 1 ]; then
    GUI_FLAGS+=(-e "GDK_BACKEND=x11")
  fi

  if [ -n "${XDG_RUNTIME_DIR:-}" ] && [ -d "${XDG_RUNTIME_DIR}/pulse" ]; then
    GUI_FLAGS+=(
      -v "${XDG_RUNTIME_DIR}/pulse:${XDG_RUNTIME_DIR}/pulse"
      -e "PULSE_SERVER=unix:${XDG_RUNTIME_DIR}/pulse/native"
    )
  fi

  if [ -d /dev/dri ]; then
    GUI_FLAGS+=(-v /dev/dri:/dev/dri)
  fi

  if [ "$HAS_GUI" -eq 1 ]; then
    # Prevent SELinux (e.g. Fedora) from blocking Wayland/X11/PulseAudio socket connects.
    GUI_FLAGS+=(--security-opt label=disable)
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
    if [ "$HAS_GUI" -eq 0 ]; then
      echo "Error: no Wayland or X11 display socket detected (WAYLAND_DISPLAY='${WAYLAND_DISPLAY:-}', DISPLAY='${DISPLAY:-}', XDG_RUNTIME_DIR='${XDG_RUNTIME_DIR:-}')." >&2
      echo "Run './playdate-dev.sh sim' from a graphical desktop session, or use './playdate-dev.sh build-sim' for a headless build." >&2
      exit 1
    fi
    # Persist Simulator save data (e.g. highscores.bin) inside gitignored target/container/sim-data.
    mkdir -p "${PROJECT_DIR}/target/container/sim-data"
    exec "$ENGINE" run --rm -it \
      -v "${PROJECT_DIR}:/workspace:rw" \
      -v "${PROJECT_DIR}/target/container/sim-data:/opt/playdate-sdk/Disk/Data:rw" \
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
