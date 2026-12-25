import ctypes
import json
import os
from pathlib import Path
import subprocess
import time

from PIL import Image

windows = os.name == "nt"
binary = Path(os.environ["RUNNER_TEMP"]) / "desktop-binaries" / ("shoppi.exe" if windows else "shoppi")


def visible(pid):
    if windows:
        ui = ctypes.windll.user32
        ui.FindWindowW.restype = ctypes.c_void_p
        hwnd = ctypes.c_void_p(ui.FindWindowW(None, "Shoppi"))
        owner = ctypes.c_ulong()
        ui.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        return owner.value == pid and ui.IsWindowVisible(hwnd)
    # CI starts a dedicated Xvfb display for this single process.
    return subprocess.run([
        "xdotool", "search", "--onlyvisible",
        "--name", "^Shoppi$",
    ]).returncode == 0


with subprocess.Popen([binary]) as app:
    try:
        for _ in range(120):
            if app.poll() is not None:
                raise RuntimeError(f"Exited before startup: {app.returncode}")
            if visible(app.pid):
                print("Visible Shoppi window found")
                break
            time.sleep(0.25)
        else:
            raise TimeoutError("No visible Shoppi window")
    finally:
        app.kill()

output = Path("startup")
output.mkdir(exist_ok=True)
png = output / "window.png"
tree = output / "tree.json"
for flag, path in [("--snap", png), ("--tree", tree)]:
    subprocess.run([binary, flag, path, "--settle"], check=True, timeout=60)

with Image.open(png) as image:
    if image.format != "PNG" or image.convert("RGB").getcolors(1) is not None:
        raise ValueError("Expected a non-blank PNG")


def contains_title(node):
    if isinstance(node, dict):
        return any(map(contains_title, node.values()))
    if isinstance(node, list):
        return any(map(contains_title, node))
    return node == "Shoppi"


if not contains_title(json.loads(tree.read_text(encoding="utf-8"))):
    raise ValueError("Missing Shoppi label in Rune tree")

if "Create a company" not in tree.read_text(encoding="utf-8"):
    raise ValueError("Clean launch must open company creation")
