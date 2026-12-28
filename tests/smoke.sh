#!/usr/bin/env bash
set -eu
if [[ ${1:-} != --session ]]; then
  cargo test --locked --no-run
  export WAYLAND_DISPLAY="$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
  XDG_RUNTIME_DIR=$(mktemp -d /tmp/tmp.XXXXXXXXXX)
  export XDG_RUNTIME_DIR
  export XDG_CONFIG_HOME=$XDG_RUNTIME_DIR/config XDG_STATE_HOME=$XDG_RUNTIME_DIR/state
  export PIPEWIRE_RUNTIME_DIR=$XDG_RUNTIME_DIR PULSE_SERVER=unix:$XDG_RUNTIME_DIR/pulse/native
  export GRAPHITE_PRIVATE=yes GTK_A11Y=none
  cleanup() {
    for attempt in {1..30}; do
      if ! mountpoint -q "$XDG_RUNTIME_DIR/doc"; then
        rm -rf --one-file-system -- "$XDG_RUNTIME_DIR"
        return
      fi
      sleep .1
    done
    echo "Temporary runtime still mounted: $XDG_RUNTIME_DIR" >&2
  }
  trap cleanup EXIT
  dbus-run-session -- bash "$0" --session
  exit
fi
[[ "$GRAPHITE_PRIVATE" == yes && "$XDG_RUNTIME_DIR" == /tmp/tmp.* ]]
mkdir -p "$XDG_CONFIG_HOME/wireplumber/wireplumber.conf.d"
echo 'wireplumber.profiles = { main = { monitor.alsa = disabled monitor.bluez = disabled monitor.v4l2 = disabled monitor.libcamera = disabled } }' > "$XDG_CONFIG_HOME/wireplumber/wireplumber.conf.d/test.conf"
trap 'kill $(jobs -pr) 2>/dev/null || true' EXIT
pipewire & sleep .4
wireplumber & pipewire-pulse & sleep 1
for d in graphite_a graphite_b; do pactl load-module module-null-sink sink_name=$d; done
sleep .5
pactl set-default-sink graphite_a
pactl load-module module-remap-source master=graphite_a.monitor source_name=mic_a
pactl load-module module-remap-source master=graphite_b.monitor source_name=mic_b
sleep .5
pactl set-default-source mic_a
python3 -c 'import sys;sys.stdout.buffer.write(bytes([0,8,0,8])*1000000)' | pacat -d graphite_a --client-name=GraphiteSmoke &
sleep .4
cargo test --locked smoke -- --ignored --nocapture
