#!/bin/sh
# 実機の確認のページ(check-src/)を1ファイル(out/check.html)にする. hikidashiの確認のページと同じ作り方.
# anthropic-htmlスキルのbuild_html.pyでCSSと書体を埋め込み, CSSのコメントから他社名を消す.
set -eu
cd "$(dirname "$0")/.."
export SOURCE_DATE_EPOCH=1767225600
SKILL="${ANTHROPIC_HTML:-$HOME/.claude/skills/anthropic-html}"
mkdir -p out
uv run "$SKILL/scripts/build_html.py" check-src/index.html out/check.html
python3 - <<'PY'
import re
p = "out/check.html"
s = open(p, encoding="utf-8").read()
words = r"(?:Anthropic|anthropic|Claude|公開CSS|research/)"
s = re.sub(r"/\*(?:(?!\*/)[\s\S])*?" + words + r"(?:(?!\*/)[\s\S])*?\*/", "", s)
open(p, "w", encoding="utf-8").write(s)
PY
ls -l out/check.html
