"""Native, timed gesture evidence kept separate from approved settled baselines."""
import os
from PIL import Image, ImageChops


def sidebar(replay, login, root, home, output):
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
    for mode in ("normal", "off"):
        keys = login + ["?", "Escape"] + gestures + ["g", "c"]
        replay("rail-film-" + mode, keys, "Current page: Stock Catalog",
               size="1080x920", frame_ms=700, cadence=.48, video=True, rapid=2,
               theme="light" if mode == "normal" else "dark")
        expect = "Off" if mode == "normal" else "On"
        replay("rail-switch-" + mode, login + settings + [tap("menu"), tap("interactive-animations")],
               "Interactive animations · " + expect, size="1080x920", frame_ms=500,
               rapid=2, video=True)
    os.environ[home] = str(root / "established")
    for i, (route, label, duration) in enumerate(routes):
        times = [duration // 2, duration + 100]
        if route == "suppliers":
            times += [150, 270]
        if route == "catalog":
            times += [110, 330]
        for ms in times:
            stage = f"rail-{route}-{ms}"
            replay(stage, login + [tap("nav-" + route)], f"Current page: {label}",
                   size="1366x900", frame_ms=ms)
        # Fixed 44px buttons, 8px gaps and a 92px rail. Compare only the ink.
        y = 96 + 52 * i
        frames = []
        for ms in times[:2]:
            with Image.open(output / f"rail-{route}-{ms}.png") as image:
                frames.append(image.convert("RGB").crop((34, y-12, 58, y+12)))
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
