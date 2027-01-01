#!/bin/sh
# Walks the story files against one app from fresh state (the dev app, or STORYWALK_APP). Run on the macOS guest, from a plain shell.
# usage: run.sh [--superuser] [--real] [--tar] [story.json...]
#   --superuser  run only the stories that need the administrator password (STORYWALK_ADMIN_PASSWORD)
#   --real       on an Apple Silicon Mac with libkrun and the installed network helper: run only the steps that need the real hypervisor (`"requires": "real"`)
#   --tar        send the evidence folder as a tar on stdout; progress goes to stderr
# env: STORYWALK_APP (app bundle), STORYWALK_OUT (evidence), STORYWALK_ROOT (per-story state), STORYWALK_BIN (compiled driver)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
bin=${STORYWALK_BIN:-/tmp/storywalk-bin}
out=${STORYWALK_OUT:-/tmp/storywalk-evidence}
extra=
tar_out=
while [ $# -gt 0 ]; do
    case $1 in
        --superuser) extra="$extra --superuser" ;;
        --real) extra="$extra --real" ;;
        --tar) tar_out=1 ;;
        *) break ;;
    esac
    shift
done
[ $# -gt 0 ] || set -- "$here"/stories/*.json
case $extra in
    *--real*)
        unset CLANKERD_INTERNAL_HYPERVISOR_GUESTD
        app=${STORYWALK_APP:-$HOME/work/clankerd/build/app-dev/Roger Roger Dev.app}
        missing=
        [ "$(uname -s)/$(uname -m)" = Darwin/arm64 ] || missing="$missing\n- an Apple Silicon Mac"
        [ -d /opt/homebrew/opt/libkrun ] || missing="$missing\n- libkrun: brew install libkrun"
        [ -d "$app" ] || missing="$missing\n- the dev app at $app: cmake --build --preset dev --target roger-roger-app"
        cli=$(/usr/libexec/PlistBuddy -c "Print :ClankerdChannel:cli_program" "$app/Contents/Info.plist" 2>/dev/null || true)
        if [ -x "$app/Contents/Helpers/$cli" ]; then
            "$app/Contents/Helpers/$cli" helper status --output json 2>/dev/null | grep -q '"installed": *true' ||
                missing="$missing\n- the network helper (for the address steps): sudo \"$app/Contents/Helpers/$cli\" helper install"
        fi
        command -v jq >/dev/null || missing="$missing\n- jq: brew install jq"
        if [ -n "$missing" ]; then
            printf "test-app-walk-real needs:$missing\nAlso needed: Accessibility permission for this terminal (System Settings > Privacy & Security), and registry access to pull alpine:3.20.\n" >&2
            exit 2
        fi
        ;;
esac
mkdir -p "$bin"
echo "building storywalk…" >&2
swiftc -swift-version 5 -O -o "$bin/storywalk" "$here"/Sources/*.swift
case $out in *storywalk*) rm -rf "$out" ;; *) echo "STORYWALK_OUT must contain \"storywalk\": $out" >&2; exit 2 ;; esac
mkdir -p "$out"
[ -z "$extra" ] || set -- $extra "$@"
set -- --out "$out" "$@"
[ -z "${STORYWALK_ROOT:-}" ] || set -- --root "$STORYWALK_ROOT" "$@"
[ -z "${STORYWALK_APP:-}" ] || set -- --app "$STORYWALK_APP" "$@"
echo "launching the walk (progress follows; a story takes a minute or more)…" >&2
if [ -n "$tar_out" ]; then
    status=0
    "$bin/storywalk" run "$@" >&2 || status=$?
    tar -C "$out" -cf - .
    exit $status
fi
exec "$bin/storywalk" run "$@"
