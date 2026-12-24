"""Replay cashier input against the release executable."""
import json
import os
from pathlib import Path
import subprocess

from PIL import Image

binary = Path("target/release") / ("shoppi.exe" if os.name == "nt" else "shoppi")
output = Path("startup")
shop = json.loads(Path("tests/shop.json").read_text())


def key(name):
    return {"type": "key", "name": name}


def replay(stage, events, expected, scale=1):
    prefix = output / f"{stage}-{scale}"
    script = prefix.with_suffix(".json")
    tree = output / f"{stage}-{scale}-tree.json"
    png = prefix.with_suffix(".png")
    script.write_text(json.dumps([dict(event, t=i * .2)
                                  for i, event in enumerate(events, 1)]))
    subprocess.run([binary, "--script", script, "--settle", "--tree", tree,
                    "--snap", png, "--scale", str(scale)], check=True, timeout=120)
    data = json.dumps(json.loads(tree.read_text(encoding="utf-8")), ensure_ascii=False)
    for value in expected:
        if value not in data:
            raise AssertionError(f"{stage}: missing {value}")
    with Image.open(png) as image:
        return image.size


buyer = shop["customers"][1]
select = [key("Tab"), {"type": "type", "text": "Test"}, {"paste": " Buyer"},
          key("Down"), key("Enter")]
selected = f'Buyer: {buyer["name"]} · {buyer["address"]}'
replay("buyer", select, [selected])
