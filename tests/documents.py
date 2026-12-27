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
        compact = "".join(text.split())
        ids = [("V" if name == "daybook" else "SKU") + f"{n:03}" for n in range(80)]
        assert all(compact.count(k) == 1 for k in ids), (name, [k for k in ids if compact.count(k) != 1])
        assert sorted(ids, key=compact.index) == ids
        if name == "daybook":
            assert compact.count("Café") == 80 and "18880.00" in compact
        else:
            assert all(x in compact for x in ("2024-01-05", "0099", "36.00", "200.00", "TwoHundredThirtySix"))
            assert ("Previousbalance" in compact) == (width < 100)
            if width < 100:
                assert "300.00" in compact
        print(name, len(pdf), "pages, 80 ordered rows verified")
