#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
#
# One tool's turn on a phone on `--fbus-tcp`, `ngfxe fbus reset` before each:
#
#     run.sh HOST PORT gammu            Gammu's identify
#     run.sh HOST PORT gnokii           gnokii's identify, its phonebook write and read back, its read of the Inbox's
#                                       first message
#     run.sh HOST PORT gammu-write      Gammu's write of a file of 30,000 bytes
#     run.sh HOST PORT gammu-read ID    Gammu's ten reads of that file, by the id it was given, in one session
#
# Each tool's output follows a `=== <what>` line and ends with `=== exit N`; the trial `cargo xtask phonetools` runs
# (tests/tests/hostlink_tools.rs) reads them.
#
# Why the reset between turns: Gammu's identify subscribes the PC to the phone's indications (message 0x10 for resources
# 01 02 06 0A 14 17 39), and the phone keeps sending them to whoever is on the cable. gnokii's read of the unread message
# then makes the phone indicate the change (0x14 sub-type 0x1B) just before its answer (0x14/0x03), and gnokii 0.6.31
# fails on the sub-type it does not know ("The current frame isn't handled by the incoming function", exit 24). And the
# phone awaits the sequence number after the last tool's last, which Gammu does not reset: its frames may go unanswered.
set -u
if [ $# -lt 3 ]; then
  echo "usage: run.sh HOST PORT gammu|gnokii|gammu-write|gammu-read [ID]" >&2
  exit 2
fi
HOST=$1
PORT=$2
section() { echo "=== $1"; }
ended() { echo "=== exit $1"; }

# with_gammu ARGS...: Gammu on a pty of its own from socat (Gammu 1.42 has no TCP connection and its proxyfbus cannot
# sync), without the percentages it draws over each other
with_gammu() {
  cat > "$HOME/.gammurc" <<EOF
[gammu]
device = /tmp/phone
connection = fbus
EOF
  socat pty,link=/tmp/phone,raw,echo=0 "tcp:$HOST:$PORT" &
  SOCAT=$!
  sleep 1
  { timeout 600 stdbuf -oL gammu "$@" < /dev/null 2>&1; echo $? > /tmp/code; } | tr '\r' '\n' | grep -av ' percent'
  kill "$SOCAT" 2>/dev/null
  wait "$SOCAT" 2>/dev/null
  return "$(cat /tmp/code)"
}
# the file: lines that say where they are
the_file() { seq -f 'line %05g of the file that is read' 0 999 | head -c 30000; }

case $3 in
gammu)
  section "gammu identify"
  with_gammu identify
  ended $?
  ;;
gammu-write)
  section "gammu write"
  the_file > /tmp/read.txt
  # 2: the Gallery, on every tested build
  with_gammu addfile 'c:\2' /tmp/read.txt
  ended $?
  ;;
gammu-read)
  section "gammu read"
  mkdir -p /tmp/back && cd /tmp/back || exit 2
  with_gammu -d textall -f /tmp/debug getfiles "$4" "$4" "$4" "$4" "$4" "$4" "$4" "$4" "$4" "$4"
  code=$?
  echo "missed parts: $(grep -ac 'Missed part' /tmp/debug)"
  the_file | cmp - read.txt && echo "the file: the same"
  ended $code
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
  echo "run.sh: no tool \`$3\` (gammu, gnokii, gammu-write or gammu-read)" >&2
  exit 2
  ;;
esac
