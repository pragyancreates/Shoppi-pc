"""Hosted render only. These images do not supply a comparison baseline."""
import json
import os
from pathlib import Path
import subprocess

root = Path(os.environ["RUNNER_TEMP"])
windows = os.name == "nt"
binary = root / "desktop-binaries" / ("shoppi.exe" if windows else "shoppi")
env = os.environ.copy()
env["LOCALAPPDATA" if windows else "XDG_DATA_HOME"] = str(root / "fixture-books" / "typical")
env["SHOPPI_INVOICE_AS_OF"] = "2026-03-31"
if windows:
    env["RUNE_CPU_FIRST"] = "only"
login = ["Tab", "Enter", {"paste": "owner"}, "Tab", {"paste": "synthetic-pass"}, "Enter"]
draft = login + ["g", "v", "Enter"]
search = {"type": "key", "name": "k", "cmd": True}
customers = login + [search, {"paste": "customers"}, "Enter"]
ledgers = login + [search, {"paste": "/app/ledgers"}, "Enter"]
buyer = [{"paste": "Zelora"}]
expanded = ledgers + buyer + ["Tab", "Tab", "Enter"]
debt = ledgers + buyer + ["Tab", "Enter", "Tab", "Tab", "Enter"]
catalog = login + ["g", "c"]
picker = catalog + ["Enter"]
television = picker + [{"paste": "Television"}, "Tab", "Enter"]
item = catalog + ["Tab", {"paste": "AV-01199"}] + ["Tab"] * 9 + ["Enter"]


def scroll(x, distance):
    return dict(type="wheel", x=x, y=420, dy=-distance, precise=True)


for size in ("1910x980", "1366x768", "1920x1080"):
    x = int(size.split("x")[0]) // 2
    for ref, keys in [
        ("04", login + list("gv")),
        ("05", draft),
        ("06", draft + [scroll(x, 433 if size == "1910x980" else 3500)]),
        ("07", draft + [dict(type="tap", key="mode-receipt")]),
        ("08", customers),
        ("09", customers + buyer + ["Tab"] * 5 + ["Enter"]),
        ("19", ledgers),
        ("20", expanded),
        ("21", expanded + ["Tab", "Tab", "Enter"]),
        ("22", expanded + ["Tab"] * 3 + ["Enter"]),
        ("23", debt),
        ("24", debt + [scroll(x, 480)]),
        ("25", catalog),
        ("26", picker),
        ("27", television),
        ("28", television + [scroll(x * 2 - 240, 3200)]),
        ("29", item),
        ("30", item + ["Tab", "Enter"]),
    ]:
        print(f"Rendering {ref} at {size}", flush=True)
        stem = Path("startup") / f"invoice-{ref}-{size}"
        events = [dict(dict(type="key", name=k) if isinstance(k, str) else k, t=n * .2)
                  for n, k in enumerate(keys, 1)]
        script = root / "invoice-script.json"
        script.write_text(json.dumps(events))
        subprocess.run([binary, "--size", size, "--scale", "1", "--script", script, "--settle", "--theme", "light",
                        "--tree", str(stem) + "-tree.json", "--snap", stem.with_suffix(".png")],
                       check=True, env=env, timeout=120)
