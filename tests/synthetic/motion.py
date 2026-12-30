"""Native, timed gesture evidence kept separate from approved settled baselines."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from PIL import Image, ImageChops


def sample_motion(replay, source, action, keys, expected, rapid=0):
    """Repeat an identical script from independent synthetic books on one host."""
    home = "LOCALAPPDATA" if os.name == "nt" else "XDG_DATA_HOME"
    previous = os.environ[home]
    try:
        for repetition in range(6):  # zero is warm-up, excluded from comparisons
            for mode in ("off", "1", "4"):
                with tempfile.TemporaryDirectory() as folder:
                    copy = shutil.copytree(source, Path(folder) / "books")
                    os.environ[home] = str(copy)
                    if mode == "off":
                        (copy / "Shoppi/motion-off").write_bytes(b"off")
                    else:
                        (copy / "Shoppi/motion-speed").write_text(mode)
                    replay(f"perf-{action}-{mode}-{repetition}", keys, expected, size="1080x900",
                           frame_ms=650, cadence=.15, rapid=rapid, theme="light")
    finally:
        os.environ[home] = previous


def record_timing(command, env, output, stage):
    # Rune measures UI frame work on the hosted runner. Headless playback
    # cannot measure physical display drops or input-to-display latency.
    result = subprocess.run(command, env=env, check=True, timeout=180, stderr=subprocess.PIPE)
    log = result.stderr.decode("utf8", errors="replace")
    sample = re.search(r"rune: (\d+) frames at .*?frame cpu mean .*? p95 ([\d.]+)", log)
    misses = re.search(r"over budget (\d+) of (\d+) frames after the first", log)
    metrics = {"source": "Rune headless frame CPU, 60 Hz", "warmup": stage.endswith("-0")}
    if sample and misses:
        metrics.update(frames=int(sample[1]), p95_ms=float(sample[2]),
                       over_budget=int(misses[1]), steady_frames=int(misses[2]))
    else:
        metrics["pending"] = "Rune did not emit frame CPU statistics"
    (output / f"{stage}-metrics.json").write_text(json.dumps(metrics))


def button_ink(output, stage, key, offset=None):
    tree = json.loads((output / f"{stage}-tree.json").read_text(encoding="utf-8"))
    x, y, w, h = next(e["rect"] for e in tree["elements"] if e.get("key") == key)
    cx, cy = round(x + (offset or w / 2)), round(y + h / 2)
    with Image.open(output / f"{stage}.png") as image:
        assert 12 <= cx <= image.width - 12 and 12 <= cy <= image.height - 12, stage
        return image.convert("RGB").crop((cx - 12, cy - 12, cx + 12, cy + 12))


def glyph_changed(first, last):
    # A released button still has 0.995 opacity at 130 ms. Ignore this small
    # fade and count only high-contrast pixels from displaced icon strokes.
    difference = ImageChops.difference(first, last).convert("L")
    return sum(difference.histogram()[40:]) >= 4


def sidebar(replay, login, root, home, output, search, enter, preview):
    routes = [
        ("dashboard", "Dashboard", 320), ("invoices", "Create Invoice", 360),
        ("customers", "Customers", 300), ("daybook", "Daybook", 340),
        ("ledgers", "Ledgers", 380), ("catalog", "Stock Catalog", 440),
        ("suppliers", "Suppliers", 420), ("purchase-orders", "Purchase Orders", 300),
        ("tally-import", "Tally XML Import", 320), ("settings", "Settings", 340),
        ("help", "Help & Shortcuts", 280),
    ]

    def tap(key):
        # Release before the next 33ms input. Rune's default 80ms hold
        # overlaps rapid clicks and shifts the sampled midpoint.
        return dict(type="tap", key=key, hold=.01)

    os.environ[home] = str(root / "typical")
    gestures = [tap("menu"), tap("menu")] + [tap("nav-" + route) for route, _, _ in routes]
    settings = [tap("settings"), "Left", "Left", dict(type="wheel", x=300, y=400, dy=-16000, precise=True)]
    # Keep one continuous take from the user's choice to the next action.
    for mode in ("normal", "off", "reduced"):
        reduced = mode == "reduced"
        # Help focuses its query. Leave that editor before issuing a navigation chord.
        keys = login + ["?", "Escape"] + gestures + [tap("nav-dashboard"), "g", "c"]
        replay("rail-film-" + mode, keys, "Current page: Stock Catalog",
               size="1080x920", frame_ms=700, cadence=.48, video=True, rapid=2, reduced=reduced,
               theme="light" if mode == "normal" else "dark")
        toolbar = [tap("refresh"), tap("theme"), tap("theme"), tap("open-search"),
                   enter("catalog"), "Escape", search, enter("catalog")]
        replay("tools-" + mode, login + toolbar, "Stock Catalog", size="1080x820",
               frame_ms=520, cadence=.42, video=True, rapid=2, theme="light", reduced=reduced)
        if mode != "normal":
            # A disabled morph must also suppress Rune's implicit palette fade.
            for ms in (65, 460):
                (root / "typical" / "Shoppi/theme").unlink()
                replay(f"theme-{mode}-{ms}", login + [tap("theme")], "Switch to light mode",
                       size="1080x820", frame_ms=ms, theme="light", reduced=reduced)
            with Image.open(output / f"theme-{mode}-65.png") as first, \
                 Image.open(output / f"theme-{mode}-460.png") as last:
                # Use the empty header between search and the action buttons.
                assert first.getpixel((660, 30)) == last.getpixel((660, 30)), mode
        # Leave subsequent OS-theme scenarios independent of this local override.
        (root / "typical" / "Shoppi/theme").unlink()
        # Reach the offscreen system print button by keyboard through four paper sizes.
        request = login + preview + ["Tab"] * 5 + [
            dict(type="wheel", x=600, y=450, dy=-16000, precise=True), "Enter"]
        os.environ["SHOPPI_PRINT_REPLAY"] = "accepted"
        try:
            replay("print-" + mode, request, "Print dialog requested.", size="1100x900",
                   frame_ms=600, video=True, reduced=reduced)
            if mode == "normal":
                replay("print-feed", request, "Print dialog requested.", size="1100x900", frame_ms=190)
                for outcome, message in (("cancelled", "Print cancelled."), ("failed", "Cannot open print dialog.")):
                    os.environ["SHOPPI_PRINT_REPLAY"] = outcome
                    replay("print-" + outcome, request, message, size="1100x900", frame_ms=190)
        finally:
            os.environ.pop("SHOPPI_PRINT_REPLAY")
        if mode == "normal":
            def ink(stage):
                return button_ink(output, "print-" + stage, "print-document", 22)
            assert ImageChops.difference(ink("feed"), ink("normal")).getbbox()
            assert not ImageChops.difference(ink("failed"), ink("cancelled")).getbbox()
        if reduced:
            break
        expect = "Off" if mode == "normal" else "On"
        replay("rail-switch-" + mode, login + settings + [tap("menu"), tap("interactive-animations")],
               "Interactive animations · " + expect, size="1080x920", frame_ms=500,
               rapid=2, video=True)
    os.environ[home] = str(root / "established")
    replay("tools-reverse", login + [tap("theme"), tap("theme")], "Switch to dark mode",
           size="1080x820", frame_ms=400, theme="light", rapid=2, video=True)
    for ms in (160, 460):
        replay(f"tools-theme-{ms}", login + [tap("theme")], "Switch to light mode",
               size="1366x900", theme="light", frame_ms=ms)
        # Restore light before the next independent launch.
        (root / "established" / "Shoppi/theme").unlink()
    assert ImageChops.difference(button_ink(output, "tools-theme-160", "theme"),
                                button_ink(output, "tools-theme-460", "theme")).getbbox()
    for action, label, ms in (("refresh", "Local books refreshed.", 130),
                              ("open-search", "Search items, pages, actions", 120)):
        for at in (ms, 500):
            replay(f"tools-{action}-{at}", login + [tap(action)], label, size="1366x900",
                   frame_ms=at, theme="light")
    assert glyph_changed(button_ink(output, "tools-refresh-130", "refresh"),
                         button_ink(output, "tools-refresh-500", "refresh")), "toolbar rotation"
    for stage, ms in (("tools-list-mid", 130), ("tools-list", 500)):
        replay(stage, login + ["g", "v", tap("refresh-list")], "Local books refreshed.",
               size="1366x900", frame_ms=ms, theme="light", video=ms == 500)
    assert glyph_changed(button_ink(output, "tools-list-mid", "refresh-list", 20),
                         button_ink(output, "tools-list", "refresh-list", 20)), "list rotation"
    replay("tools-failed", login + [tap("refresh")], "Cannot refresh local books.",
           outcome="refresh=failed", size="1366x900", frame_ms=130, theme="light")
    replay("tools-repeat", login + [tap("refresh"), tap("refresh")], "Local books refreshed.",
           size="1366x900", rapid=2, frame_ms=500, video=True, theme="light")
    replay("tools-compact-reduced", login + [tap("refresh"), search, enter("catalog")],
           "Stock Catalog", size="780x680", scale=1.25, reduced=True, frame_ms=110)
    for key, label in (("logout", "Choose a company"), ("change-password", "Current password")):
        stage = "rail-exit-" + key
        for mode in ("normal", "off", "reduced"):
            marker = root / "established" / "Shoppi/motion-off"
            if mode == "off":
                marker.write_bytes(b"off")
            name = stage + "-" + mode
            replay(name, login + [tap("nav-tally-import"), tap(key)], label, size="1080x820",
                   rapid=2, frame_ms=500, video=True, reduced=mode == "reduced")
            if mode == "off":
                marker.unlink()
            tree = (output / f"{name}-tree.json").read_text(encoding="utf-8")
            assert "Current page:" not in tree and "synthetic-pass" not in tree
    for ms in (160, 460):
        replay(f"rail-key-{ms}", login + [tap("change-password")], "Current password",
               size="1080x820", frame_ms=ms)
    # Align the 4 px diagonal advance so a slide alone cannot pass as a turn.
    turned = button_ink(output, "rail-key-160", "access-glyph").crop((4, 0, 24, 20))
    resting = button_ink(output, "rail-key-460", "access-glyph").crop((0, 4, 20, 24))
    assert glyph_changed(turned, resting), "access key rotation"
    for route, label, duration in routes:
        times = [duration // 2, duration + 100]
        if route == "suppliers":
            times += [150, 270]
        if route == "catalog":
            times += [110, 330]
        for ms in times:
            stage = f"rail-{route}-{ms}"
            replay(stage, login + [tap("nav-" + route)], f"Current page: {label}",
                   size="1366x900", frame_ms=ms)
        frames = [button_ink(output, f"rail-{route}-{ms}", "nav-" + route) for ms in times[:2]]
        assert ImageChops.difference(*frames).getbbox(), route
    replay("rail-expanded", login + [tap("menu"), tap("nav-customers")],
           "Current page: Customers", size="1366x1000", frame_ms=150, theme="dark")
    for ms in (110, 300):
        replay(f"rail-divider-{ms}", login + [tap("menu")], "Collapse navigation",
               frame_ms=ms, size="1366x900")
    replay("rail-rapid", login + [tap("menu"), tap("menu"), tap("nav-dashboard")],
           "Current page: Dashboard", rapid=3, frame_ms=650, size="900x680", video=True)
    replay("rail-interrupt", login + [tap("nav-suppliers"), tap("nav-customers"), tap("nav-catalog")],
           "Current page: Stock Catalog", rapid=3, frame_ms=110, size="1366x900")
    replay("rail-reduced", login + ["g", "c"], "Current page: Stock Catalog",
           size="900x680", theme="dark", scale=1.25, reduced=True, frame_ms=110)
