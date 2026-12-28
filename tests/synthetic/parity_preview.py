"""Hosted render only. These images do not supply a comparison baseline."""
import json
import os
from pathlib import Path
import subprocess
import shutil

root = Path(os.environ["RUNNER_TEMP"])
windows = os.name == "nt"
binary = root / "desktop-binaries" / ("shoppi.exe" if windows else "shoppi")
env = os.environ.copy()
env["LOCALAPPDATA" if windows else "XDG_DATA_HOME"] = str(root / "fixture-books" / "typical")
env["SHOPPI_INVOICE_AS_OF"] = "2026-03-31"
if windows:
    env["RUNE_CPU_FIRST"] = "only"
login = ["Tab", "Enter", {"paste": "owner"}, "Tab", {"paste": "synthetic-pass"}, "Enter"]
tally = login + [dict(type="key", name="k", cmd=True), {"paste": "/app/tally-import"}, "Enter"]
def tap(key):
    return dict(type="tap", key=key)

palette = login + [dict(type="key", name="k", cmd=True)]
alerts = login + [tap("notifications")]
prefs = alerts + [tap("preferences")]
# Make a disposable copy so muted alerts never change a shared fixture.
shutil.copytree(root / "fixture-books" / "imports", root / "quiet")
mute = prefs + [tap(f"pref-{bit}") for bit in (1, 2, 4, 8)] + [tap("save-alerts")]
missing = []
settings = login + [tap("settings")]
presets = settings + [tap("settings-tab-6")]
custom = presets + [tap("create-template")]
orders = login + ["g", "p"]
history = orders + [dict(type="tap", key="po-history")]
drawer = history + [dict(type="tap", key="new-order")]
selected = drawer + [{"paste": "Veltrix"}, "Tab", "Enter", {"paste": "AV-00003"}, "Enter"]
for size in ("1910x980",):
    for ref, profile, keys, expected in [
        ("51", "typical", presets, "What you sell"),
        ("52", "typical", presets + [tap("preset-library")], "Search preset library"),
        ("53", "typical", custom, "Save preset"),
        ("54", "typical", custom + [tap("add-field")], "Field label"),
        ("55", "typical", palette, "Selected: Dashboard"),
        ("56", "typical", palette + [{"paste":"Veltrix"}], "Items"),
        ("57-live", "typical", alerts, "Mark all read"),
        ("57", "quiet", mute + [tap("notifications")] if size == "1910x980" else alerts, "No notifications"),
        ("58", "quiet", alerts + [tap("alert-tab-1")], "Unread · selected"),
        ("59", "quiet", alerts + [tap("alert-tab-2")], "Stock · selected"),
        ("60", "quiet", alerts + [tap("alert-tab-3")], "PO · selected"),
        ("61", "quiet", prefs, "Low Stock Alerts · Off"),
        ("40", "imports", settings, "Seller Profile"),
        ("41", "imports", settings + [dict(type="wheel", x=740,y=440,dy=-2400,precise=True)], "Account number"),
        ("42", "typical", settings + [tap("settings-tab-1")], "Add Category"),
        ("43", "typical", settings + [tap("settings-tab-2")], "Reset to Defaults"),
        ("44", "imports", settings + [tap("settings-tab-3")], "Primary Owner"),
        ("handoff", "typical", settings + [tap("settings-tab-4")], "WhatsApp status in browser"),
        ("50", "typical", settings + [tap("settings-tab-5")], "System Information"),
        ("39", "typical", tally, "Choose Tally files"),
        ("35", "imports", orders, "No purchase orders created"),
        ("36", "imports", history, "IMP/300"),
        ("35-live", "typical", orders, "Submitted"),
        ("37", "imports", drawer, "Additional notes"),
        ("38", "imports", selected, "Quantity for"),
    ]:
        env["LOCALAPPDATA" if windows else "XDG_DATA_HOME"] = str(root / "quiet" if profile == "quiet" else root / "fixture-books" / profile)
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
