#!/usr/bin/env bash
# hikidashiから写したファイルと hikidashi-core に, 写した後のhikidashiの直しがないかを調べる.
# 使い方:
#   tools/check-hikidashi.sh            調べる(main と wip/v1 の両方)
#   tools/check-hikidashi.sh ack PATH…  棚のPATHの行を, いまの wip/v1 と main の両方を見た印にする
# hikidashiのcloneは ../hikidashi(remote origin = hikidashi, dev = hikidashi-dev)を使う. HIKIDASHI_DIR で変えられる.
set -euo pipefail
cd "$(dirname "$0")/.."
TSV=tools/hikidashi-upstream.tsv
HD=${HIKIDASHI_DIR:-../hikidashi}
REFS=(origin/main dev/wip/v1)

git -C "$HD" fetch -q origin main
git -C "$HD" fetch -q dev wip/v1:refs/remotes/dev/wip/v1

rows() { grep -vE '^\s*(#|$)' "$TSV" || true; }

if [[ ${1:-} == ack ]]; then
  shift
  [[ $# -gt 0 ]] || { echo "ack の後に棚のパスを書く" >&2; exit 2; }
  m=$(git -C "$HD" rev-parse --short=12 origin/main)
  v=$(git -C "$HD" rev-parse --short=12 dev/wip/v1)
  for p in "$@"; do
    grep -qP "^\Q$p\E\t" "$TSV" || { echo "行がない: $p" >&2; exit 1; }
    awk -F'\t' -v OFS='\t' -v p="$p" -v m="$m" -v v="$v" '$1==p{$3=m; $4=v} {print}' "$TSV" > "$TSV.tmp" && mv "$TSV.tmp" "$TSV"
    echo "ack: $p (main $m, wip/v1 $v)"
  done
  exit 0
fi

found=0
while IFS=$'\t' read -r tana src base_main base_v1 note; do
  for i in 0 1; do
    ref=${REFS[$i]}; base=$([[ $i == 0 ]] && echo "$base_main" || echo "$base_v1")
    out=$(git -C "$HD" log --format='  %h %ad %s' --date=short "$base..$ref" -- "$src")
    if [[ -n $out ]]; then
      echo "== $tana ← $src ($ref に $base の後の直し)"; echo "$out"; found=1
    fi
  done
done < <(rows)

# hikidashi-core: Cargo.lock の rev の後の main の直しと, まだ main にない wip/v1 の直し
if [[ -f Cargo.lock ]]; then
  rev=$(grep -A3 '^name = "hikidashi-core"' Cargo.lock | grep -oP 'source = "git\+[^#]+#\K[0-9a-f]+' || true)
  if [[ -n $rev ]]; then
    out=$(git -C "$HD" log --format='  %h %ad %s' --date=short "$rev..origin/main" -- crates/core)
    [[ -n $out ]] && { echo "== hikidashi-core: main に取り込んでいない直し(cargo update -p hikidashi-core)"; echo "$out"; found=1; }
  fi
fi
pending=$(git -C "$HD" log --format='  %h %ad %s' --date=short origin/main..dev/wip/v1 -- crates/core | wc -l)
[[ $pending -gt 0 ]] && echo "(参考) hikidashi-core: wip/v1 にだけある直し $pending 件. v1 が main に入ったら取り込む(F78)"

[[ $found == 0 ]] && echo "写したファイルに, まだ見ていない hikidashi の直しはない"
exit 0
