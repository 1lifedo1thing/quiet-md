#!/bin/zsh
# Build the web client (docs/design/cloud-sync.md §12) into the web Worker's
# static files (served at the site's root), cloud/web/public/app/ by default: the editor as for the demo
# (web/build.sh) with cloud.html as its page, and the sync worker
# (crates/web-sync, as quiet_sync.js) beside it.
# usage: [FAST=1] web/build-cloud.sh [out dir]
set -e
here=${0:A:h}; repo=${here:h}
final=${1:-$repo/cloud/web/public/app}
mkdir -p "$final"; final=${final:A}
# Built beside it and swapped in at the end (a running `wrangler dev` reloads on every change).
out=$(mktemp -d "${TMPDIR:-/tmp}/quiet-web-client.XXXXXX")
"$here/build.sh" "$out"
rmdir "$out/libraries" 2>/dev/null || true
ver=$(grep -A1 '^name = "wasm-bindgen"$' "$repo/Cargo.lock" | sed -n 's/version = "\(.*\)"/\1/p')
wb=${WASM_BINDGEN:-$HOME/.local/wasm-bindgen-$ver/bin/wasm-bindgen}
cd "$repo"
profile=${FAST:+release}; profile=${profile:-web}
cargo build --profile $profile --target wasm32-unknown-unknown -p quiet_web_sync --lib
"$wb" --target web --no-typescript --out-name quiet_sync --out-dir "$out" "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/$profile/quiet_web_sync.wasm"
if [ -z "$FAST" ] && command -v wasm-opt > /dev/null; then
  wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals --enable-reference-types \
    "$out/quiet_sync_bg.wasm" -o "$out/quiet_sync_bg.wasm.opt" && mv "$out/quiet_sync_bg.wasm.opt" "$out/quiet_sync_bg.wasm"
fi
# Kept compressed: the editor's wasm is near Workers' 25 MiB limit for one file, and the
# web Worker serves *.wasm from *.wasm.gz as it is (cloud/web/src/index.ts, app()).
for f in "$out"/*.wasm; do gzip -9 -n -c "$f" > "$f.gz"; rm "$f"; done
cp "$here/cloud.html" "$out/index.html"
cp "$here/cloud.css" "$here/boot.js" "$here/sync-worker.js" "$out/"
rm -rf "$final"; mv "$out" "$final"
ls -la "$final"/*.wasm.gz
