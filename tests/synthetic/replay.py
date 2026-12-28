"""Hosted only. Keep the SQLCipher files and process traces outside startup/."""
import json
import os
from pathlib import Path
import subprocess
import time

from PIL import Image
import psutil


def measure(command, env, output, stage):
    start = time.monotonic()
    peak = 0
    # Leave the application's query and indexes untouched. Retain a warning
    # at the normal replay limit while allowing the slow directory to settle.
    limit = 600 if stage.startswith(("dataset-typical-ledger-", "dataset-typical-customer-")) else 180
    with subprocess.Popen(command, env=env) as app:
        try:
            parent = psutil.Process(app.pid)
            while app.poll() is None:
                if time.monotonic() - start > limit:
                    raise TimeoutError(stage)
                try:
                    processes = [parent] if os.name == "nt" else parent.children(recursive=True)
                    peak = max(peak, sum(p.memory_info().rss for p in processes))
                except (psutil.NoSuchProcess, psutil.AccessDenied):
                    pass
                time.sleep(.05)
            if app.returncode:
                raise subprocess.CalledProcessError(app.returncode, command)
        finally:
            if app.poll() is None:
                app.kill()
    elapsed = time.monotonic() - start
    if elapsed > 180:
        print(f"::warning::{stage} took {elapsed:.1f}s to finish")
    (output / f"{stage}-metrics.json").write_text(json.dumps({
        "replay_ms": round(1000 * elapsed), "sampled_peak_rss": peak,
    }))


def capture(replay, login, search, enter, output):
    root = Path(os.environ["RUNNER_TEMP"]) / "fixture-books"
    home = "LOCALAPPDATA" if os.name == "nt" else "XDG_DATA_HOME"
    previous = os.environ[home]
    index = []

    def check(profile, screen, keys, expected, size="1366x768", theme="light", scale=1):
        os.environ[home] = str(root / profile)
        stage = f"dataset-{profile}-{screen}-{size}-{theme}-{scale}"
        # Exercise the existing fast-input path for directory navigation.
        rapid = len(keys) if screen in ("customer", "ledger") else 0
        replay(stage, login + keys, expected, size=size, theme=theme, scale=scale, rapid=rapid)
        tree = json.loads((output / f"{stage}-tree.json").read_text(encoding="utf-8"))
        with Image.open(output / f"{stage}.png") as image:
            assert image.convert("RGB").getcolors(1) is None, stage
            pixels = image.size
        issues = []
        # Report geometry candidates for review. Offscreen scroll children and
        # overlays are legitimate, so don't make them a pixel baseline gate.
        def inspect(node):
            siblings = []
            for child in node.get("children", []):
                bounds = child.get("bounds")
                if bounds and child.get("name"):
                    x, y, w, h = bounds
                    if w > 0 and h > 0:
                        if x < 0 or x+w > int(size.split("x")[0]):
                            issues.append(["horizontal overflow", child["name"]])
                        for a, b, cw, ch, label in siblings:
                            if min(a+cw, x+w) > max(a, x) and min(b+ch, y+h) > max(b, y):
                                issues.append(["intersection", label, child["name"]])
                        siblings.append((*bounds, child["name"]))
                inspect(child)
        inspect(tree["accessibility"])
        index.append(dict(stage=stage, profile=profile, theme=theme, viewport=size,
                          scale=scale, pixels=pixels, candidates=issues[:50], count=len(issues)))
        (output / "dataset-index.json").write_text(json.dumps(index, indent=2))

    try:
        check("empty", "onboarding", [], "Step 1 of 4: Welcome")
        check("typical", "dashboard", [], "Workspace: Dashboard")
        for size in ("1366x768", "1920x1080"):
            for theme in ("light", "dark"):
                check("established", "dashboard", [], "Workspace: Dashboard", size, theme)
        for keys, label in [("gc", "Stock Catalog"), ("gb", "Daybook"), ("gs", "Suppliers"),
                            ("gp", "Purchase Orders"), ("gv", "Create Invoice")]:
            check("established", keys, list(keys), f"Workspace: {label}")
        for scale in (1.25, 1.5):
            check("typical", "catalog", ["g", "c"], "Workspace: Stock Catalog",
                  "1366x768", "dark", scale)
        check("typical", "supplier-history", ["g", "s"] + ["Tab"]*5 + ["Enter"], "Purchases ₹")
        analytics = [search, enter("/app/analytics"), "Enter"]
        check("recent", "analytics", analytics, "below reorder")
        check("recent", "deliveries", analytics + ["Enter"], "All deliveries")
        check("typical", "catalog-search", ["g", "c", "Tab", enter("AV-01199")], "AV-01199")
        customer = [search, enter("customers"), "Enter", enter("Zelora")]
        check("typical", "customer", customer, "Zelora Test House")
        check("typical", "ledger", customer + ["Tab"]*4 + ["Enter"], "Opening debt")
        check("typical", "scroll", ["g", "p"] + ["Tab"]*3 +
              [{"type": "resize", "dw": -480, "dur": .1}], "Current page: Purchase Orders", "900x600")
        history = ["n", "v"] + ["Tab"]*24 + ["Enter", enter("AV/000002")]
        check("typical", "history", history, "AV/000002")
        preview = history + ["Tab"]*3 + ["Enter", "Tab", "Enter"]
        check("typical", "preview", preview, "Amount in words", "900x900")
        check("typical", "roll", preview + ["Tab"]*3 + ["Enter"], "55 mm", "900x900")
        if (root / "stress").exists():
            check("stress", "dashboard", [], "Workspace: Dashboard")
            check("stress", "catalog", ["g", "c"], "Workspace: Stock Catalog")
    finally:
        os.environ[home] = previous
