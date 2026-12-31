#!/bin/sh
# Walks the story files against one app from fresh state (the dev app, or STORYWALK_APP). Run on the macOS guest, from a plain shell.
# usage: run.sh [--superuser] [--tar] [story.json...]
#   --superuser  run only the stories that need the administrator password (STORYWALK_ADMIN_PASSWORD)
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
        --superuser) extra=--superuser ;;
        --tar) tar_out=1 ;;
        *) break ;;
    esac
    shift
done
[ $# -gt 0 ] || set -- "$here"/stories/*.json
mkdir -p "$bin"
swiftc -swift-version 5 -O -o "$bin/storywalk" "$here"/Sources/*.swift
case $out in *storywalk*) rm -rf "$out" ;; *) echo "STORYWALK_OUT must contain \"storywalk\": $out" >&2; exit 2 ;; esac
mkdir -p "$out"
[ -z "$extra" ] || set -- "$extra" "$@"
set -- --out "$out" "$@"
[ -z "${STORYWALK_ROOT:-}" ] || set -- --root "$STORYWALK_ROOT" "$@"
[ -z "${STORYWALK_APP:-}" ] || set -- --app "$STORYWALK_APP" "$@"
if [ -n "$tar_out" ]; then
    status=0
    "$bin/storywalk" run "$@" >&2 || status=$?
    tar -C "$out" -cf - .
    exit $status
fi
exec "$bin/storywalk" run "$@"
