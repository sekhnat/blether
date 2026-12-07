#!/usr/bin/env bash
# Development environment: a real IRC network and real WeeChats for `cargo tauri dev`.
#
#   scripts/dev-relay.sh start   # ergo (podman, loopback only) + main weechat-headless + 2 bots
#   scripts/dev-relay.sh say alice '#blether' 'hello blether'   # make a bot talk (/msg)
#   scripts/dev-relay.sh cmd main '/join #rust'               # run a command in a WeeChat
#   scripts/dev-relay.sh chatter  # scripted conversation (colors, actions, highlight, query, joins)
#   scripts/dev-relay.sh stop
#
# The main WeeChat exposes the api relay on http://127.0.0.1:9900 and on
# $XDG_RUNTIME_DIR/blether-dev/main/relay-api.sock, password "dev-password".
# Without podman, IRC is skipped and only the relay is started.
set -euo pipefail

RUN="${XDG_RUNTIME_DIR:-/tmp}/blether-dev"
IRC_PORT=16667
RELAY_PORT=9900
PASSWORD=dev-password
CONTAINER=blether-ergo
IMAGE=ghcr.io/ergochat/ergo:stable

fifo() { echo "$RUN/$1/fifo"; }

send() { # send <instance> <weechat fifo line>
  local f
  f=$(fifo "$1")
  [[ -p $f ]] || { echo "instance $1 is not running" >&2; exit 1; }
  printf '%s\n' "$2" >"$f"
}

start_ergo() {
  command -v podman >/dev/null || { echo "podman not found: skipping IRC" >&2; return 1; }
  podman container exists "$CONTAINER" && podman rm -f "$CONTAINER" >/dev/null
  mkdir -p "$RUN/ergo"
  # Loopback-only listeners: host networking would otherwise expose plaintext IRC on the LAN.
  podman run --rm --network none --entrypoint cat "$IMAGE" /ircd-bin/default.yaml |
    sed -e 's#path: languages#path: /ircd-bin/languages#' \
      -e "s#^        \":6667\":#        \"127.0.0.1:$IRC_PORT\":#" \
      -e 's#^        ":6697":#        "127.0.0.1:16697":#' \
      -e 's#^\(\s*\)throttle: true#\1throttle: false#' \
      -e '/^fakelag:/,/enabled:/ s#enabled: true#enabled: false#' >"$RUN/ergo/ircd.yaml"
  podman run -d --name "$CONTAINER" --network host -v "$RUN/ergo/ircd.yaml:/ircd/ircd.yaml:ro,Z" "$IMAGE" >/dev/null
  for _ in $(seq 50); do
    (exec 3<>"/dev/tcp/127.0.0.1/$IRC_PORT") 2>/dev/null && return 0
    sleep 0.1
  done
  echo "ergo did not start:" >&2
  podman logs "$CONTAINER" >&2
  return 1
}

start_weechat() { # start_weechat <name> <nick> <extra commands...>
  local name=$1 nick=$2
  shift 2
  local dir="$RUN/$name"
  # Throwaway profile: WeeChat saves its config on quit, so always start clean.
  rm -rf "$dir"
  mkdir -p "$dir"
  local cmds="/set fifo.file.path $dir/fifo;/set fifo.file.enabled on"
  cmds+=";/set weechat.look.buffer_time_format %H:%M:%S;/set logger.file.flush_delay 0"
  if [[ ${IRC:-1} == 1 ]]; then
    cmds+=";/server add ergo 127.0.0.1/$IRC_PORT -notls -nicks=$nick -username=$nick -realname=$nick"
    cmds+=";/set irc.server.ergo.autojoin #blether,#weechat"
    cmds+=";/connect ergo"
  fi
  for c in "$@"; do cmds+=";$c"; done
  weechat-headless --dir "$dir" --daemon -r "$cmds" >/dev/null
  for _ in $(seq 50); do [[ -p $dir/fifo ]] && return 0; sleep 0.1; done
  echo "weechat $name did not start" >&2
  return 1
}

cmd_start() {
  cmd_stop quiet
  mkdir -p "$RUN"
  IRC=1
  start_ergo || IRC=0
  export IRC
  start_weechat main blether \
    "/set relay.network.bind_address 127.0.0.1" \
    "/set relay.network.password $PASSWORD" \
    "/set relay.network.password_hash_iterations 1000" \
    "/relay add ipv4.api $RELAY_PORT" \
    "/relay add unix.api $RUN/main/relay-api.sock"
  if [[ $IRC == 1 ]]; then
    start_weechat alice alice
    start_weechat bob bob
  fi
  echo "relay:  http://127.0.0.1:$RELAY_PORT  (password: $PASSWORD)"
  echo "socket: $RUN/main/relay-api.sock"
  [[ $IRC == 1 ]] && echo "irc:    ergo on 127.0.0.1:$IRC_PORT; nicks blether (main), alice, bob in #blether and #weechat"
}

cmd_stop() {
  for n in alice bob main; do
    [[ -p $(fifo $n) ]] && printf '*/quit\n' >"$(fifo $n)" || true
  done
  command -v podman >/dev/null && podman rm -f "$CONTAINER" >/dev/null 2>&1 || true
  sleep 0.5
  [[ ${1:-} == quiet ]] || echo stopped
}

cmd_chatter() {
  local c='#blether'
  say() { send "$1" "irc.server.ergo */msg $2 $3"; sleep "${4:-0.6}"; }
  # blether (main) joined first, so it is the channel operator.
  send main "irc.server.ergo */mode $c +o alice"
  send main "irc.server.ergo */mode $c +v bob"
  send main "irc.server.ergo */topic $c Welcome to #blether — a modern WeeChat desktop · https://weechat.org"
  sleep 0.5
  say alice "$c" "hey everyone 👋"
  say bob "$c" "morning! anyone tried the new relay api?"
  say alice "$c" "yes — it's JSON over websocket, really pleasant"
  say alice "$c" "and every line has a stable id, so paging scrollback is easy"
  say bob "$c" $'colors still work: \x0304red\x03, \x0303green\x03, \x02bold\x02, \x1ditalic\x1d, \x1funderline\x1f'
  send bob "irc.ergo.$c */me looks at the nicklist"
  sleep 0.6
  say alice "$c" "blether: can you check https://weechat.org/files/doc/weechat/stable/weechat_relay_api.en.html ?"
  send bob "irc.server.ergo */part #weechat bye for now"
  sleep 0.4
  send bob "irc.server.ergo */join #weechat"
  sleep 0.4
  say alice '#weechat' "weechat 4.10 is out"
  say bob blether "psst — private message test"
}

case "${1:-}" in
  start) cmd_start ;;
  stop) cmd_stop ;;
  say) send "$2" "irc.server.ergo */msg $3 $4" ;;
  cmd) send "$2" "*$3" ;;
  chatter) cmd_chatter ;;
  *) sed -n '2,12p' "$0"; exit 2 ;;
esac
