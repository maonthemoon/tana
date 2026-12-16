# /// script
# requires-python = ">=3.10"
# dependencies = ["openpyxl==3.1.5", "reportlab==4.2.5", "python-pptx==1.0.2"]
# ///
"""自前のPCの確認(own-check.ps1)で使う見本のファイルを作る. 名前と中身は架空のもの.

使い方: uv run tools/own-pc/make-fixtures.py <出力のフォルダー>
"""
import sys
from pathlib import Path

from openpyxl import Workbook
from pptx import Presentation
from pptx.util import Pt
from reportlab.lib.pagesizes import A4
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.cidfonts import UnicodeCIDFont
from reportlab.pdfgen import canvas

out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)


def book(path: Path, sheets: dict[str, list[list]]) -> None:
    wb = Workbook()
    wb.remove(wb.active)
    for name, rows in sheets.items():
        ws = wb.create_sheet(name)
        for row in rows:
            ws.append(row)
    wb.save(path)


book(out / "見積書_A社.xlsx", {
    "見積": [["品名", "数量", "単価", "金額"], ["基板の試作", 3, 120000, 360000], ["評価用ケーブル", 10, 2500, 25000], ["合計", None, None, 385000]],
    "条件": [["項目", "内容"], ["納期", "受注から4週間"], ["支払い", "月末締め翌月末払い"]],
})
book(out / "2026見積一覧.xlsx", {"一覧": [["番号", "相手", "金額"], [1, "A社", 385000], [2, "B社", 120000]]})

pdfmetrics.registerFont(UnicodeCIDFont("HeiseiKakuGo-W5"))
for name, pages in [("見積依頼.pdf", 3), ("名刺_発注.pdf", 1)]:
    c = canvas.Canvas(str(out / name), pagesize=A4)
    for n in range(1, pages + 1):
        c.setFont("HeiseiKakuGo-W5", 24)
        c.drawString(72, 760, f"{Path(name).stem} ページ{n}")
        c.setFont("HeiseiKakuGo-W5", 12)
        c.drawString(72, 730, "棚の確認用の見本です. 中身は架空のものです.")
        c.showPage()
    c.save()

prs = Presentation()
slide = prs.slides.add_slide(prs.slide_layouts[0])
slide.shapes.title.text = "提案資料"
slide.placeholders[1].text = "棚の確認用の見本"
slide.shapes.title.text_frame.paragraphs[0].runs[0].font.size = Pt(40)
prs.save(out / "提案資料.pptx")

for name in ["打合せメモ.txt", "議事録_定例.txt", "未提出_一覧.txt", "会議室の予約.txt"]:
    (out / name).write_text(f"{name}\n", encoding="utf-8")
print("\n".join(sorted(p.name for p in out.iterdir())))
