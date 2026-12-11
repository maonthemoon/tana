#!/bin/sh
# テストを通してからWindows用のTana.exeを作り, 辞書と一緒にout/へ置く.
set -eu
cd "$(dirname "$0")/.."
CARGO="${CARGO:-$HOME/.cargo/bin/cargo}"
"$CARGO" test -q
# exeのエラー文に手元のパスが残らないようにする. 後に書いた置換が優先される.
RUSTFLAGS="--remap-path-prefix=$HOME=/home --remap-path-prefix=$HOME/.cargo/registry/src=/cargo --remap-path-prefix=$PWD=/tana" \
  "$CARGO" build --release --target x86_64-pc-windows-gnu -p tana
OUT=out
mkdir -p "$OUT"
cp target/x86_64-pc-windows-gnu/release/tana.exe "$OUT/Tana.exe"
cp data/SKK-JISYO.L "$OUT/SKK-JISYO.L"
ls -l "$OUT/Tana.exe" "$OUT/SKK-JISYO.L"
