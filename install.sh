#!/usr/bin/env bash
# Builds Nemo Monitor and installs it for your user only (~/.local): the program and its launcher entry. Remove with ./install.sh --uninstall
set -euo pipefail
cd "$(dirname "$0")"
BIN="${HOME}/.local/bin"; APPS="${HOME}/.local/share/applications"
if [[ ${1:-} == --uninstall ]]; then
  rm -f "$BIN/nemo-monitor" "$BIN/nemo-monitor-px" "$APPS/nemo-monitor.desktop"; echo "removed"; exit 0
fi
cargo build --release --locked
install -Dm755 target/release/nemo-monitor "$BIN/nemo-monitor"
install -Dm755 target/release/nemo-monitor-px "$BIN/nemo-monitor-px"
install -Dm644 packaging/nemo-monitor.desktop "$APPS/nemo-monitor.desktop"
echo "installed: $BIN/nemo-monitor (and the launcher entry)"
