#!/bin/sh
# マニュアル(docs/manual.html)と紹介のページ(docs/index.html. GitHub Pagesのトップ)を,
# 元のファイル(manual-src/, site-src/)から作り直す. hikidashiのtools/build-manual.shと同じ作り方.
# anthropic-htmlスキルのbuild_html.pyでCSSを埋め込み, 見出しの明朝を使う文字だけ埋め込む.
# 公開するファイルのCSSのコメントから, 他社のサイト名と出どころの記述を消す.
# 本文とコードの書体も埋め込み, 会社PCで開いてもWebを見にいかないようにする(tools/embed-fonts.py).
set -eu
cd "$(dirname "$0")/.."
export SOURCE_DATE_EPOCH=1767225600 # 埋め込む書体の日時を固定し, 中身が同じなら同じファイルになるようにする
SKILL="${ANTHROPIC_HTML:-$HOME/.claude/skills/anthropic-html}"
mkdir -p docs
uv run "$SKILL/scripts/build_html.py" manual-src/index.html docs/manual.html
if [ -f site-src/index.html ]; then
  uv run "$SKILL/scripts/build_html.py" site-src/index.html docs/index.html
fi
python3 - <<'PY'
import re, os
words = r"(?:Anthropic|anthropic|Claude|公開CSS|research/)"
for p in ["docs/manual.html", "docs/index.html"]:
    if not os.path.exists(p):
        continue
    s = open(p, encoding="utf-8").read()
    s = re.sub(r"/\*(?:(?!\*/)[\s\S])*?" + words + r"(?:(?!\*/)[\s\S])*?\*/", "", s)
    open(p, "w", encoding="utf-8").write(s)
    left = re.findall(r"(?i)anthropic", s)
    print(p + ": 他社名の残り", len(left), "件")
PY
uv run tools/embed-fonts.py docs/manual.html
if [ -f docs/index.html ]; then
  uv run tools/embed-fonts.py docs/index.html
fi
ls -l docs/*.html
