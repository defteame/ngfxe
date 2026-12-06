#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
#
# One tool's session against a phone on `--fbus-tcp`, each on a phone of its own:
#
#     run.sh HOST PORT gammu     Gammu's identify
#     run.sh HOST PORT gnokii    gnokii's identify, its phonebook write and read back, its read of the Inbox's first
#                                message
#
# Each tool's output follows a `=== <what>` line and ends with `=== exit N`; the trial `cargo xtask phonetools` runs
# (tests/tests/hostlink_tools.rs) reads them.
#
# Why two phones: Gammu's identify subscribes the PC to the phone's indications (message 0x10 for resources 01 02 06 0A
# 14 17 39), and the phone keeps sending them to whoever is on the cable. gnokii's read of the unread message then makes
# the phone indicate the change (0x14 sub-type 0x1B) just before its answer (0x14/0x03), and gnokii 0.6.31 fails on the
# sub-type it does not know ("The current frame isn't handled by the incoming function", exit 24). Gammu cannot come
# after gnokii either: gnokii resets the phone's FBUS sequence counter and Gammu does not, so on 06.34 Gammu's frames go
# unanswered. A user of either tool alone meets the phone as each session here does.
set -u
if [ $# -ne 3 ]; then
  echo "usage: run.sh HOST PORT gammu|gnokii" >&2
  exit 2
fi
HOST=$1
PORT=$2
section() { echo "=== $1"; }
ended() { echo "=== exit $1"; }

case $3 in
gammu)
  cat > "$HOME/.gammurc" <<EOF
[gammu]
device = /tmp/phone
connection = fbus
EOF
  # Gammu 1.42 has no TCP connection and its proxyfbus cannot sync: a pty from socat
  section "gammu identify"
  socat pty,link=/tmp/phone,raw,echo=0 "tcp:$HOST:$PORT" &
  SOCAT=$!
  sleep 1
  timeout 120 stdbuf -oL gammu identify 2>&1
  ended $?
  kill "$SOCAT" 2>/dev/null
  wait "$SOCAT" 2>/dev/null
  ;;
gnokii)
  # gnokii talks TCP itself (no 0x55 preamble over TCP); its error log goes to ~/.cache/gnokii
  mkdir -p "$HOME/.config/gnokii" "$HOME/.cache/gnokii"
  cat > "$HOME/.config/gnokii/config" <<EOF
[global]
port = $HOST:$PORT
model = 6510
connection = tcp
EOF
  section "gnokii identify"
  timeout 120 gnokii --identify 2>&1
  ended $?

  section "gnokii writephonebook"
  echo 'Alice;+15550001;ME;1;5' | timeout 120 gnokii --writephonebook 2>&1
  ended $?

  section "gnokii getphonebook"
  timeout 120 gnokii --getphonebook ME 1 1 2>&1
  ended $?

  section "gnokii getsms"
  timeout 120 gnokii --getsms IN 1 1 2>&1
  ended $?
  ;;
*)
  echo "run.sh: no tool \`$3\` (gammu or gnokii)" >&2
  exit 2
  ;;
esac
