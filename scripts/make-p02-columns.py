"""生成无网络、无交互的双栏选区测试样例。重建时使用 ReportLab 4.4.9。"""
from pathlib import Path

from reportlab.pdfgen.canvas import Canvas

target = Path(__file__).resolve().parents[1] / "fixtures" / "Glosel-P02-columns.pdf"
page = Canvas(str(target), pagesize=(720, 300), invariant=True)
page.setTitle("Glosel-P02-columns")
page.setFillColorRGB(0.965, 0.980, 0.976)
page.rect(0, 0, 720, 300, fill=1, stroke=0)
page.setStrokeColorRGB(0.09, 0.55, 0.46)
page.setLineWidth(2)
page.line(360, 95, 360, 210)
# 左栏末词与单栏样例相同，右栏使用独立的文末标记，便于区分串栏与漏选。
page.setFillColorRGB(0.08, 0.24, 0.28)
for x, first, last in [(64, "GloselAlpha", "GloselBravo"), (422, "GloselCharlie", "GloselDelta")]:
    column = page.beginText(x, 172)
    column.setFont("Courier", 24, 40)
    column.textLine(first)
    column.textLine(last)
    page.drawText(column)
page.showPage()
page.save()
