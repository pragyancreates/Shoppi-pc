"""Hosted render only. These images do not supply a comparison baseline."""
import json
import os
from pathlib import Path
import subprocess
import sys
from parity_cases import cases

root = Path(os.environ["RUNNER_TEMP"])
windows = os.name == "nt"
binary = root / "desktop-binaries" / ("shoppi.exe" if windows else "shoppi")
env = os.environ.copy()
env["LOCALAPPDATA" if windows else "XDG_DATA_HOME"] = str(root / "fixture-books" / "typical")
env["SHOPPI_INVOICE_AS_OF"] = "2026-03-31"
if windows:
    env["RUNE_CPU_FIRST"] = "only"
login = ["Tab", "Enter", {"paste": "owner"}, "Tab", {"paste": "synthetic-pass"}, "Enter"]
missing = []
size = sys.argv[1]

def earlier():
    """Revisit the previously approved routes on the same desktop revision."""
    search = dict(type="key", name="k", cmd=True)

    def page(name):
        return [search, {"paste": "/app/" + name}, "Enter"]

    def scroll(x, distance):
        return dict(type="wheel", x=x, y=420, dy=-distance, precise=True)

    yield "01", "established", [], "Recent Activity"
    for ref, distance in [("02", 560), ("03", 980)]:
        yield ref, "established", [scroll(400, distance)], "Suggested Orders & Restock"
    draft = list("gv") + ["Enter"]
    customers = page("customers")
    ledgers = page("ledgers")
    expanded = ledgers + ["Tab", "Tab", "Enter"]
    debt = ledgers + [{"paste": "Zelora"}, "Tab", "Enter", "Tab", "Tab", "Enter"]
    picker = list("gc") + ["Enter"]
    tv = picker + [{"paste": "Television"}, "Tab", "Enter"]
    product = list("gc") + ["Tab", {"paste": "AV-01199"}] + ["Tab"] * 9 + ["Enter"]
    for ref, events, expected in [
            ("04", list("gv"), "AV/002000"), ("05", draft, "Create GST Tax Invoice"),
            ("06", draft + [scroll(600, 433 if size == "1910x980" else 1800)], "Save & Print"),
            ("07", draft + [dict(type="tap", key="mode-receipt")], "Record Customer Receipt"),
            ("08", customers, "1000 customers"),
            ("09", customers + [{"paste": "Zelora"}] + ["Tab"] * 5 + ["Enter"], "AV/000001"),
            ("19", ledgers, "customers with debt"), ("20", expanded, "No outstanding debt."),
            ("21", expanded + ["Tab", "Tab", "Enter"], "Save opening debt"),
            ("22", expanded + ["Tab"] * 3 + ["Enter"], "Total due"),
            ("23", debt, "Outstanding bills"),
            ("24", debt + [scroll(600, 124 if size == "1910x980" else 740)], "Transaction history"),
            ("25", list("gc"), "Product Catalog"), ("26", picker, "Search preset"),
            ("27", tv, "Preset: Television"),
            ("28", tv + [scroll(int(size.split("x")[0])-260, 2400)], "Supplier:"),
            ("29", product, "Overview"), ("30", product + ["Tab", "Enter"], "On hand")]:
        yield ref, "typical", events, expected
    for ref, tabs, label in [
            ("10", 0, "AV/000250"), ("11", 6, "AV/000250"),
            ("12", 7, "View All Dates"), ("13", 9, "View All Dates"),
            ("14", 8, "Fixture settlement"), ("15", 9, "PAY/"),
            ("16", 7, "PO/"), ("17", 6, "AV/000250"), ("18", 5, "AV/000250")]:
        events = list("gb") + ["Tab"] * (2 if int(ref) <= 13 else 4) + ["Enter"]
        yield ref, "directory", events + (["Tab"] * tabs + ["Enter"] if tabs else []), label
    for ref, tabs, label in [("31", None, "150 suppliers"), ("32", 0, "Supplier name"),
                             ("33", 7, "Purchases ₹"), ("34", 5, "Edit supplier")]:
        yield ref, "established", list("gs") + ([] if tabs is None else ["Tab"] * tabs + ["Enter"]), label


env["SHOPPI_DAYBOOK_AS_OF"] = "2026-04-01"
for ref, profile, steps, expected in [*cases(size, interactions=True), *earlier()]:
    keys = login + steps
    env["LOCALAPPDATA" if windows else "XDG_DATA_HOME"] = str(root / "fixture-books" / profile)
    print(f"Rendering {ref} at {size}", flush=True)
    stem = Path("startup") / f"parity-{ref}-{size}"
    events = [dict(dict(type="key", name=k) if isinstance(k, str) else k, t=n * .2)
                  for n, k in enumerate(keys, 1)]
    script = root / "parity-script.json"
    script.write_text(json.dumps(events))
    subprocess.run([binary, "--size", size, "--scale", "1", "--script", script, "--settle", "--theme", "light",
                        "--tree", str(stem) + "-tree.json", "--snap", stem.with_suffix(".png")],
                       check=True, env=env, timeout=120)

    tree = Path(str(stem) + "-tree.json").read_text(encoding="utf8")
    if expected not in tree:
        missing.append((ref, size, expected))
        print("Missing", missing[-1], flush=True)
assert not missing, missing
