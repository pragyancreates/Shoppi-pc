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
    with subprocess.Popen(command, env=env) as app:
        try:
            parent = psutil.Process(app.pid)
            while app.poll() is None:
                if time.monotonic() - start > 180:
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
    (output / f"{stage}-metrics.json").write_text(json.dumps({
        "replay_ms": round(1000 * elapsed), "sampled_peak_rss": peak,
    }))


def capture(replay, login, search, enter, output, shard="all"):
    root = Path(os.environ["RUNNER_TEMP"]) / "fixture-books"
    home = "LOCALAPPDATA" if os.name == "nt" else "XDG_DATA_HOME"
    previous = os.environ[home]
    index = []

    def check(profile, screen, keys, expected, size="1366x768", theme="light", scale=1, **options):
        os.environ[home] = str(root / profile)
        stage = f"dataset-{profile}-{screen}-{size}-{theme}-{scale}"
        # Exercise the existing fast-input path for directory navigation.
        rapid = len(keys) if screen in ("customer", "ledger") else 0
        replay(stage, login + keys, expected, size=size, theme=theme, scale=scale, rapid=rapid, **options)
        tree = json.loads((output / f"{stage}-tree.json").read_text(encoding="utf-8"))
        fixture = json.loads((output / "datasets" / f"{profile}.json").read_text(encoding="utf-8"))
        if screen == "dashboard":
            content = json.dumps(tree, ensure_ascii=False)
            for label, count in zip(("Total SKUs", "In Stock", "Low Stock", "Out of Stock",
                                     "Negative stock"), fixture["timings"]["stock_counts"]):
                assert f"{label} · {count}" in content, (stage, label, count)
            assert fixture["timings"]["latest"] in content, (stage, fixture["timings"]["latest"])
            assert "Needs Attention" in content and "Recent Activity" in content, stage
            if profile == "established":
                assert "28% of SKUs in stock" in content and "View Daybook" in content, stage
                if size in ("1366x768", "1920x1080"):
                    for text, family, px, weight, line, spacing in [
                            ("Dashboard", "Geist", 30, 700, 36, -0.75),
                            ("Needs Attention", "Geist", 16, 600, 24, -0.4),
                            ("TOTAL SKUS", "Geist", 12, 500, 16, 0.3),
                            ("5,000", "Geist Mono", 36, 600, 45, -0.9)]:
                        style = next(e["textStyle"] for e in tree["elements"] if e.get("text") == text)
                        assert (style["family"], style["size"], style["weight"], style["lineHeight"]) == (
                            family, px, weight, line), (stage, text, style)
                        assert abs(style["tracking"] - spacing) < 0.001, (stage, text, style)
                assert all(value in content for value in ("5,000", "1,399", "1,384", "1,594")), stage
        if screen in ("10", "11", "12", "13", "14", "15", "16", "17", "18"):
            content = json.dumps(tree, ensure_ascii=False)
            assert ("This month ✓" if int(screen) < 14 else "All dates ✓") in content, stage
            if screen in ("10", "11"):
                assert "Debit ₹90,918.00 · Credit ₹0.00" in content, stage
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
        reference = "01" if screen == "dashboard" and profile == "established" else (
            screen if screen.isdecimal() else None)
        if reference:
            logical = list(map(int, size.split("x")))
            assert pixels == tuple(round(n * scale) for n in logical), (stage, pixels)
            bounds = tree["accessibility"]["bounds"]
            assert list(bounds) == [0, 0, *logical], (stage, bounds)
        index.append(dict(stage=stage, profile=profile, theme=theme, viewport=size,
                          reference=reference, platform="Windows" if os.name == "nt" else "Linux",
                          revision=(output / "environment.txt").read_text().split()[0],
                          environment="environment.txt", client=tree["accessibility"].get("bounds"),
                          fixture_version=fixture["version"], digest=fixture["sha256"],
                          png=f"{stage}.png", tree=f"{stage}-tree.json",
                          scale=scale, pixels=pixels, candidates=issues[:50], count=len(issues)))
        (output / "dataset-index.json").write_text(json.dumps(index, indent=2))
        return {e["key"]: e for e in tree["elements"] if e.get("key")}

    from .parity_cases import cases

    try:
        variants = [
                ("1366x768", 1, "light"), ("1920x1080", 1, "light"),
                ("1536x864", 1.25, "light"), ("1280x720", 1.5, "light"),
                ("420x680", 1, "light"), ("1366x768", 1, "dark")]
        for n, (size, scale, theme) in enumerate(variants):
            if shard not in ("all", f"capture-parity-{n % 3}"):
                continue
            for ref, profile, keys, expected in cases(size):
                check(profile, ref, keys, expected, size, theme, scale)
        recent = list("gv")
        draft = recent + ["Enter"]
        receipt = draft + [dict(type="tap", key="mode-receipt")]
        customers = [search, enter("customers"), "Enter"]
        zelora = customers + [enter("Zelora")]
        purchases = zelora + ["Tab"] * 5 + ["Enter"]
        ledgers = [search, enter("/app/ledgers"), "Enter"]
        expanded = ledgers + ["Tab", "Tab", "Enter"]
        debt = ledgers + [enter("Zelora"), "Tab", "Enter", "Tab", "Tab", "Enter"]
        catalog = list("gc")
        picker = catalog + ["Enter"]
        television = picker + [enter("Television"), "Tab", "Enter"]
        item = catalog + ["Tab", enter("AV-01199")] + ["Tab"]*9 + ["Enter"]
        if shard in ("all", "capture-wide"):
            check("empty", "onboarding", [], "Step 1 of 4: Welcome")
            check("typical", "dashboard", [], "Workspace: Dashboard")
            speed = [dict(type="tap", key="settings"), "Left", "Left",
                     dict(type="wheel", x=650, y=440, dy=-16000, precise=True),
                     dict(type="tap", key="animation-speed")]
            for stage, keys, rate in [
                    ("speed-open", [], "1 time"),
                    ("speed-preview", ["Right"], "2 times"),
                    ("speed-cancel", ["Right", "Escape"], "1 time")]:
                controls = check("typical", stage, speed + keys, f"Animation speed · {rate}")
                focus = "animation-speed" if stage == "speed-cancel" else "speed-slider"
                assert controls[focus]["focused"], stage
            blocked = root / "typical/Shoppi/motion-speed"
            blocked.mkdir()
            try:
                controls = check("typical", "speed-error", speed + ["End", "Tab"],
                                 "Unable to save animation speed.")
                assert controls["idle-5"]["focused"]
                assert controls["animation-speed"]["label"] == "Animation speed · 1 time"
            finally:
                blocked.rmdir()
            for size in ("1366x768", "1920x1080"):
                for theme in ("light", "dark"):
                    check("established", "dashboard", [], "Workspace: Dashboard", size, theme)
                for ref, distance in [("02", 560), ("03", 980)]:
                    check("established", ref, [dict(type="wheel", x=400, y=400, dy=-distance, precise=True)],
                          "Suggested Orders & Restock", size)
                controls = check("typical", "04", recent, "AV/002000", size)
                assert controls["start-invoice"]["focused"], size
                focus = "barcode" if size == "1920x1080" else "bill-0"
                assert check("typical", "05", draft, "Create GST Tax Invoice", size)[focus]["focused"]
                lower = draft + [dict(type="wheel", x=600, y=420, dy=-1800, precise=True)]
                check("typical", "06", lower, "Save & Print", size)
                assert check("typical", "07", receipt, "Record Customer Receipt", size)["receipt-search"]["focused"]
                check("typical", "08", customers, "1000 customers", size)
                check("typical", "09", purchases, "AV/000001", size)
                check("typical", "19", ledgers, "customers with debt", size)
                check("typical", "20", expanded, "No outstanding debt.", size)
                check("typical", "21", expanded + ["Tab", "Tab", "Enter"], "Save opening debt", size)
                check("typical", "22", expanded + ["Tab"]*3 + ["Enter"], "Total due ₹0.00 · Settled", size)
                check("typical", "23", debt, "Outstanding bills", size)
                check("typical", "statement-with-dues", debt + ["Tab"]*3 + ["Enter"], "Total due ₹1192825.00 Dr", size)
                check("typical", "24", debt + [dict(type="wheel", x=600, y=480, dy=-740, precise=True)],
                      "Transaction history", size)
                check("typical", "25", catalog, "Product Catalog", size)
                check("typical", "26", picker, "Search preset", size)
                check("typical", "27", television, "Preset: Television", size)
                bottom = [dict(type="wheel", x=int(size.split("x")[0])-260, y=440, dy=-2400, precise=True)]
                check("typical", "28", television + bottom, "Supplier:", size)
                check("typical", "29", item, "Overview", size)
                check("typical", "30", item + ["Tab", "Enter"], "On hand", size)
                month = list("gb") + ["Tab", "Tab", "Enter"]
                all_dates = list("gb") + ["Tab"] * 4 + ["Enter"]
                for ref, start, tabs, label in [
                        ("10", month, 0, "AV/000250"), ("11", month, 6, "AV/000250"),
                        ("12", month, 7, "View All Dates"), ("13", month, 9, "View All Dates"),
                        ("14", all_dates, 8, "Fixture settlement"), ("15", all_dates, 9, "PAY/"),
                        ("16", all_dates, 7, "PO/"), ("17", all_dates, 6, "AV/000250"),
                        ("18", all_dates, 5, "AV/000250")]:
                    keys = start + (["Tab"] * tabs + ["Enter"] if tabs else [])
                    check("directory", ref, keys, label, size)
                for ref, tabs, label in [("31", None, "150 suppliers"), ("32", 0, "Supplier name"),
                                         ("33", 7, "Purchases ₹"), ("34", 5, "Edit supplier")]:
                    keys = list("gs") + ([] if tabs is None else ["Tab"] * tabs + ["Enter"])
                    check("established", ref, keys, label, size)
            search_bills = recent + ["Tab"]
            from .delivery import activate
            import tempfile
            from unittest.mock import patch
            invoice = search_bills + [enter("AV/000006")] + ["Tab"] * 3 + ["Enter", "Tab", "Enter"]
            with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, SHOPPI_PROOF=tmp):
                for kind, preview, label in [
                        ("invoice", invoice, "AV/000006"),
                        ("statement", debt + ["Tab"] * 3 + ["Enter"], "Total due ₹1192825.00 Dr")]:
                    check("typical", kind + "-review", preview, label)
                    busy = activate(preview, Path(tmp) / "review.pdf", kind)
                    controls = check("typical", kind + "-busy", busy, "Document output in progress.",
                                     outcome="delivery=hold", frame_ms=650)
                    assert controls["save-pdf"]["focused"], kind
                    _, top, _, height = controls["document-status"]["rect"]
                    assert 72 <= top and top + height <= 768, (kind, top, height)
                    reopened = check("typical", kind + "-reopened", busy + ["Escape", "Enter"], label,
                                     outcome="delivery=hold")
                    assert reopened["close-preview"]["focused"] and "document-status" not in reopened
                assert not (Path(tmp) / "review.pdf").exists()
            check("typical", "empty-invoice-search", search_bills + [enter("missing-000")], "No invoices found.")
            long_bill = search_bills + [enter("AV/000001")] + ["Tab"]*3 + ["Enter"]
            check("typical", "long-bill", long_bill, "100. ")
            returned = check("typical", "back-to-bills", long_bill + ["Escape"], "+ 99 more")
            assert returned["history-search"]["focused"]
            check("typical", "ledger-empty", ledgers + [enter("missing-000")], "No customers found.")
            check("typical", "ledger-collapse", expanded + ["Enter"], "Expand ledger")
            for stage, keys, expected, prefix in [
                    ("purchases-return", purchases, "Zelora Test House", "history-"),
                    ("debt-cancel", debt + ["Tab", "Tab", "Enter"], "Outstanding bills", "debt-"),
                    ("statement-return", debt + ["Tab"]*3 + ["Enter"], "Outstanding bills", "statement-"),
                    ("product-return", item + ["Tab", "Enter"], "AV-01199", "details-")]:
                controls = check("typical", stage, keys + ["Escape"], expected)
                assert any(key.startswith(prefix) and value["focused"] for key, value in controls.items()), stage
            custom = picker + [dict(type="tap", key="create-custom")]
            assert check("typical", "preset-custom", custom, "Required fields")["custom-0"]["focused"]
            assert check("typical", "preset-custom-cancel", custom + ["Escape"], "Search preset")["create-custom"]["focused"]
            check("typical", "preset-cancel", television + [enter("Cancelled-TV-000"), "Escape", "Tab", enter("Cancelled-TV-000")], "No products found.")
            check("established", "repeat", [], "Workspace: Dashboard", "1366x768")
        if shard in ("all", "capture-variants"):
            for size, scale, theme in [("1536x864", 1.25, "light"), ("1280x720", 1.5, "light"),
                                       ("420x680", 1, "light"), ("1366x768", 1, "dark")]:
                for ref, keys, label in [
                        ("04", recent, "AV/002000"), ("05", draft, "Create GST Tax Invoice"),
                        ("06", draft + [dict(type="wheel", x=int(size.split("x")[0])//2, y=420, dy=-2900, precise=True)], "Save & Print"),
                        ("07", receipt, "Record Customer Receipt"), ("08", customers, "1000 customers"),
                        ("09", purchases, "AV/000001"), ("19", ledgers, "customers with debt"),
                        ("20", expanded, "Transaction history"), ("21", expanded + ["Tab", "Tab", "Enter"], "Save opening debt"),
                        ("22", expanded + ["Tab"]*3 + ["Enter"], "Total due"),
                        ("23", debt, "Outstanding bills"),
                        ("24", debt + [dict(type="wheel", x=int(size.split("x")[0])//2, y=480, dy=-740, precise=True)], "Transaction history"),
                        ("25", catalog, "Product Catalog"), ("26", picker, "Search preset"),
                        ("27", television, "Preset: Television"), ("29", item, "Overview"),
                        ("28", television + [dict(type="wheel", x=int(size.split("x")[0])-222, y=420, dy=-3200, precise=True)], "Supplier:"),
                        ("30", item + ["Tab", "Enter"], "On hand")]:
                    check("typical", ref, keys, label, size, theme, scale)
        if shard not in ("all", "workspace"):
            return
        scroll = [dict(type="wheel", x=400, y=400, dy=-860, precise=True)]
        original = check("established", "actions", scroll, "Suggested Orders & Restock")
        preset = "preset-television"
        add = scroll + [dict(type="tap", key=preset)]
        check("established", "quick-add", add, "Preset: Television")
        restored = check("established", "cancel-add", add + ["Escape"], "Suggested Orders & Restock")
        assert restored[preset]["focused"] and restored[preset]["rect"] == original[preset]["rect"]
        remove = [key for key in original if key.startswith("dismiss-")]
        assert len(remove) >= 2
        dismissed = check("established", "dismiss", scroll + [dict(type="tap", key=remove[1])],
                          "Restore dismissed suggestions")
        assert remove[1] not in dismissed and remove[0] in dismissed
        for ref, profile, keys, label in [
                ("03", "established", scroll, "Suggested Orders & Restock"),
                ("10", "directory", list("gb") + ["Tab", "Tab", "Enter"], "AV/000250"),
                ("34", "established", list("gs") + ["Tab"] * 5 + ["Enter"], "Edit supplier")]:
            check(profile, ref, keys, label, "1366x768", "dark")
        for size, scale in [("1536x864", 1.25), ("1280x720", 1.5), ("420x680", 1)]:
            check("established", "dashboard", [], "Negative stock", size, "light", scale)
            check("directory", "10", ["g", "b", "Tab", "Tab", "Enter"], "AV/000250", size, "light", scale)
            check("established", "34", list("gs") + ["Tab"] * 5 + ["Enter"], "Edit supplier", size, "light", scale)
        for keys, label in [("gc", "Stock Catalog"), ("gb", "Daybook"), ("gs", "Suppliers"),
                            ("gp", "Purchase Orders"), ("gv", "Create Invoice")]:
            check("established", keys, list(keys), f"Workspace: {label}")
        for scale in (1.25, 1.5):
            check("typical", "catalog", ["g", "c"], "Workspace: Stock Catalog",
                  "1366x768", "dark", scale)
        check("typical", "supplier-history", ["g", "s"] + ["Tab"]*7 + ["Enter"], "Purchases ₹")
        analytics = [search, enter("/app/analytics"), "Enter"]
        points = check("recent", "analytics", analytics, "below reorder")
        if "movement-0" in points:
            periods = [dict(type="tap", key=f"range-{days}", hold=.01) for days in (90, 365)]
            replay("movement-recent", login + analytics + periods, "Movement by day",
                   size="1366x900", theme="light", frame_ms=420, rapid=2, video=True)
            check("recent", "movement", analytics + periods, "Movement by day",
                  "900x760", "dark", 1.25)
        check("recent", "deliveries", analytics + ["Enter"], "All deliveries")
        check("typical", "catalog-search", ["g", "c", "Tab", enter("AV-01199")], "AV-01199")
        customer = [search, enter("customers"), "Enter", enter("Zelora")]
        check("directory", "customer", customer, "Edit Zelora Test House")
        check("directory", "ledger", customer + ["Tab"]*4 + ["Enter"], "Opening debt")
        check("typical", "scroll", ["g", "p"] + ["Tab"]*3 +
              [{"type": "resize", "dw": -480, "dur": .1}], "Current page: Purchase Orders", "900x600")
        history = ["g", "v", "Tab", enter("AV/000002")]
        check("typical", "history", history, "AV/000002")
        preview = history + ["Tab"]*3 + ["Enter", "Tab", "Enter"]
        check("typical", "preview", preview, "Amount in words", "900x900")
        check("typical", "roll", preview + ["Tab"]*3 + ["Enter"], "55 mm", "900x900")
        from synthetic.motion import sidebar
        sidebar(replay, login, root, home, output, search, enter, preview)
        if (root / "stress").exists():
            check("stress", "dashboard", [], "Workspace: Dashboard")
            check("stress", "catalog", ["g", "c"], "Workspace: Stock Catalog")
    finally:
        os.environ[home] = previous
