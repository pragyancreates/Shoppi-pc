"""Inspect the actual offline PDF files produced by the desktop renderer."""
import csv
from pathlib import Path
import pymupdf

root = Path("document-proof")
with (root / "daybook.csv").open(encoding="utf-8", newline="") as stream:
    rows = list(csv.reader(stream))
assert len(rows) == 81 and rows[-1][2:6] == ["V079", "Mira · Café", "Lamp & <cable>", "236.00"]
for name, width, height in [("daybook", 210, 297), ("A4", 210, 297), ("A5", 148, 210),
                            ("55", 55, 200), ("80", 80, 200)]:
    with pymupdf.open(root / f"{name}.pdf") as pdf:
        assert len(pdf) >= 2, name
        for index in (0, len(pdf) - 1):
            pdf[index].get_pixmap(dpi=108).save(root / f"{name}-{index}.png")
        text = ""
        for page in pdf:
            for actual, expected in zip((page.rect.width, page.rect.height), (width, height)):
                assert abs(actual * 25.4 / 72 - expected) < 1, (name, actual, expected)
            text += page.get_text()
            if name == "A4":
                for x0, y0, x1, y1, word, *_ in page.get_text("words"):
                    assert 20 < x0 < x1 < page.rect.width - 20, (word, x0, x1)
                    assert 16 < y0 < y1 < page.rect.height - 16, (word, y0, y1)
        compact = "".join(text.split())
        ids = [("V" if name == "daybook" else "SKU") + f"{n:03}" for n in range(80)]
        assert all(compact.count(k) == 1 for k in ids), (name, [k for k in ids if compact.count(k) != 1])
        assert sorted(ids, key=compact.index) == ids
        if name == "A4":
            assert "SN<01>&A" in compact and "Nos." in compact
            assert "ThirtySixRupeesOnly" in compact
            assert compact.count("Grandtotal") == 1
            assert compact.index("SKU079") < compact.index("Grandtotal")
            assert "AuthorisedSignatory" in "".join(pdf[-1].get_text().split())
            assert all("DescriptionofGoods" in "".join(page.get_text().split())
                       for page in pdf if "SKU" in page.get_text())
        if name == "daybook":
            assert compact.count("Café") == 80 and "18880.00" in compact
        else:
            assert all(x in compact for x in ("2024-01-05", "0099", "36.00", "200.00", "TwoHundredThirtySix"))
            assert ("Previousbalance" in compact) == (width < 100)
            if width < 100:
                assert "300.00" in compact
        print(name, len(pdf), "pages, 80 ordered rows verified")

for kind, heads, total in [
    ("interstate", ("200.00", "0.00", "0.00", "36.00"), "236.00"),
    ("local", ("200.00", "18.00", "18.00", "0.00"), "236.00"),
    ("mixed", ("300.00", "0.00", "0.00", "41.00"), "341.00"),
]:
    for size in ("A4", "A5", "55", "80"):
        with pymupdf.open(root / f"{kind}-{size}.pdf") as pdf:
            text = "".join("".join(page.get_text() for page in pdf).split()).replace("₹", "")
            if size == "A4":
                assert len(pdf) == 1
                assert "118.00" in text and "100.00" in text
                if kind == "local":
                    assert "CGST(9%)" in text and "SGST(9%)" in text
                if kind == "mixed":
                    assert "IGST(5.00%)" in text and "IGST(18.00%)" in text
                    assert "TotalGST41.00" in text and "FortyOneRupeesOnly" in text
                for field in ("Consignee(Shipto)", "Buyer(Billto)", "DescriptionofGoods",
                              "TermsofDelivery", "E.&O.E.", "TotalGST", "AuthorisedSignatory",
                              "ComputerGeneratedInvoice", "DemoBank", "000123"):
                    assert field in text, (kind, field, text)
                grid = pymupdf.Rect()
                for drawing in pdf[0].get_drawings():
                    grid |= drawing["rect"]
                for margin in (grid.x0, pdf[0].rect.width - grid.x1):
                    assert 8 < margin * 25.4 / 72 < 10, grid
            for label, value in zip(("Taxable", "CGST", "SGST", "IGST", "Grandtotal"), (*heads, total)):
                if size == "A4" and value == "0.00":
                    assert label not in text
                    continue
                assert label + value in text, (kind, size, text)
            assert "18.00%" in text and ("5.00%" in text) == (kind == "mixed"), text
            pdf[-1].get_pixmap(dpi=108).save(root / f"{kind}-{size}.png")

for kind, expected in [("receipt", ["RCPT/70", "80.00", "Mira"]),
                       ("statement", ["16000.00", "Mira", "Hill"]),
                       ("order", ["PO/73", "32000.00", "Mill", "80.00"])]:
    for size, width, height in [("A4",210,297),("A5",148,210),("55",55,200),("80",80,200)]:
        with pymupdf.open(root / f"{kind}-{size}.pdf") as pdf:
            assert len(pdf) >= 2
            for page in pdf:
                assert abs(page.rect.width * 25.4 / 72 - width) < 1
                assert abs(page.rect.height * 25.4 / 72 - height) < 1
            compact = "".join("".join(p.get_text() for p in pdf).split())
            labels = [f"V{n:03}" for n in range(80)]
            assert all(compact.count(k) == 1 for k in labels), (kind, size)
            assert sorted(labels, key=compact.index) == labels
            assert all(k in compact for k in expected), (kind, size, compact[-150:])
            pdf[0].get_pixmap(dpi=108).save(root / f"{kind}-{size}.png")

for name, values in [("tally-sale", ["2024-01-02", "0902", "Tea", "117.50", "0.50", "Paid"]),
                     ("tally-purchase", ["2024-01-01", "P/1", "25.00", "Mill", "Imported"]),
                     ("tally-receipt", ["2023-12-31", "R/1", "15.00", "North", "Imported"])]:
    with pymupdf.open(root / f"{name}.pdf") as pdf:
        compact = "".join("".join(p.get_text() for p in pdf).split())
        assert all(value in compact for value in values), (name, compact)
        pdf[0].get_pixmap(dpi=108).save(root / f"{name}.png")

with pymupdf.open(root / "cloud-page.pdf") as pdf:
    assert len(pdf) == 1
    text = "".join(pdf[0].get_text().split())
    assert all(s in text for s in ("SyntheticSouth", "Page2", "Desk&shelf", "3"))
    pdf[0].get_pixmap(dpi=108).save(root / "cloud-page.png")
