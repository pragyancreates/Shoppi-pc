"""Replay cashier input against the collected desktop executable."""
import json
import os
from pathlib import Path
import subprocess

from PIL import Image

# Match startup.py's headless renderer on hosted Windows (ticket 50A).
if os.name == "nt":
    os.environ["RUNE_CPU_FIRST"] = "only"

binary = Path(os.environ["RUNNER_TEMP"]) / "desktop-binaries" / ("shoppi.exe" if os.name == "nt" else "shoppi")
output = Path("startup")
shop = json.loads(Path("tests/shop.json").read_text())


def key(name):
    return {"type": "key", "name": name}


def replay(stage, events, expected, scale=1, theme="light"):
    prefix = output / f"{stage}-{theme}-{scale}"
    script = Path(f"{prefix}.json")
    tree = Path(f"{prefix}-tree.json")
    png = Path(f"{prefix}.png")
    script.write_text(json.dumps([dict(event, t=i * .2)
                                  for i, event in enumerate(events, 1)]))
    subprocess.run([binary, "--script", script, "--settle", "--tree", tree,
                    "--snap", png, "--scale", str(scale)], check=True, timeout=120,
                   env=dict(os.environ, SHOPPI_SYNTHETIC_BILLING="1", SHOPPI_BILLING_THEME=theme))
    data = json.dumps(json.loads(tree.read_text(encoding="utf-8")), ensure_ascii=False)
    for value in expected:
        if value not in data:
            raise AssertionError(f"{stage}: missing {value}")
    with Image.open(png) as image:
        background = image.convert("RGB").getpixel((5, 5))
        if not (max(background) < 40 if theme == "dark" else min(background) > 235):
            raise AssertionError((prefix, background))
        return image.size


buyer = shop["customers"][1]
select = [key("Tab"), {"type": "type", "text": "Test"}, {"paste": " Buyer"},
          key("ArrowDown"), key("Enter")]
selected = f'Buyer: {buyer["name"]} · {buyer["address"]}'
replay("buyer", select, [selected])

edit = select + [{"type": "type", "text": "1"}, key("PageDown"),
                 {"paste": "2"}, key("Enter")]
finish = edit + [key("Escape"), key("Backspace"), {"type": "type", "text": "3"},
                 key("F8"), {"type": "ime", "preedit": "न"},
                 {"type": "ime", "commit": "नकद"}, {"paste": " ₹472"}, key("Enter")]
expected = [selected, "Draft ready · ₹472", "Note: नकद ₹472", "Line 21 · ₹354"]
normal = (900, 600)
for theme in ("light", "dark"):
    for scale in (1, 1.25, 1.5):
        for stage, events, labels in [
            ("item", edit, ["Item details · Line 21", "Test Pack", "₹236"]),
            ("ready", finish, expected),
        ]:
            size = replay(stage, events, labels, scale, theme)
            if size != tuple(round(n * scale) for n in normal):
                raise AssertionError((stage, theme, scale, size))
large = replay("ready", finish, expected, 2)
if large != tuple(2 * n for n in normal):
    raise AssertionError((normal, large))
