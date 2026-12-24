import ctypes
import os
from pathlib import Path
import subprocess
import time

windows = os.name == "nt"
binary = Path("target/release") / ("shoppi.exe" if windows else "shoppi")


def visible(pid):
    if windows:
        ui = ctypes.windll.user32
        ui.FindWindowW.restype = ctypes.c_void_p
        hwnd = ctypes.c_void_p(ui.FindWindowW(None, "Shoppi"))
        owner = ctypes.c_ulong()
        ui.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        return owner.value == pid and ui.IsWindowVisible(hwnd)
    return subprocess.run([
        "xdotool", "search", "--onlyvisible", "--all", "--pid", str(pid),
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
