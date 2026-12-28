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
for size in ("1910x980", "1920x1080", "1366x768", "420x680"):
    x = int(size.split("x")[0]) // 2
    for ref, keys in [
        ("05", draft),
        ("06", draft + [dict(type="wheel", x=x, y=420, dy=-433 if size=="1910x980" else -3500, precise=True)]),
        ("07", draft + [dict(type="tap", key="mode-receipt")]),
    ]:
        stem = Path("startup") / f"invoice-{ref}-{size}"
        events = [dict(dict(type="key", name=k) if isinstance(k, str) else k, t=n * .2)
                  for n, k in enumerate(keys, 1)]
        script = root / "invoice-script.json"
        script.write_text(json.dumps(events))
        subprocess.run([binary, "--size", size, "--scale", "1", "--script", script, "--settle", "--theme", "light",
                        "--tree", str(stem) + "-tree.json", "--snap", stem.with_suffix(".png")],
                       check=True, env=env, timeout=120)
