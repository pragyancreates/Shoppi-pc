"""Cancel only the synthetic browser's print window on a hosted runner."""
import ctypes
import os
import subprocess
import sys
import time

pid = int(sys.argv[1])
if os.name == "nt":
    ui = ctypes.windll.user32
    callback = ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
    found = []

    @callback
    def visit(handle, _):
        window = ctypes.c_void_p(handle)
        owner = ctypes.c_ulong()
        ui.GetWindowThreadProcessId(window, ctypes.byref(owner))
        if owner.value == pid and ui.IsWindowVisible(window):
            title = ctypes.create_unicode_buffer(256)
            ui.GetWindowTextW(window, title, 256)
            if title.value == "Print":
                found.append(window)
        return True

    for _ in range(100):
        ui.EnumWindows(visit, 0)
        if found:
            time.sleep(.4)
            ui.PostMessageW(found[0], 0x10, 0, 0)  # WM_CLOSE
            break
        time.sleep(.2)
    else:
        raise RuntimeError("System Print dialog did not appear")
    for _ in range(50):
        if not ui.IsWindowVisible(found[0]):
            break
        time.sleep(.2)
    else:
        raise RuntimeError("System Print dialog did not close")
else:
    window = subprocess.check_output(
        ["xdotool", "search", "--sync", "--onlyvisible", "--all",
         "--pid", str(pid), "--name", "^Print$"], timeout=20
    ).splitlines()[0].decode()
    time.sleep(.4)
    subprocess.run(["xdotool", "windowfocus", window, "key", "Escape"], check=True, timeout=5)
    for _ in range(50):
        result = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "^Print$"],
                                capture_output=True)
        if window not in result.stdout.decode().splitlines():
            break
        time.sleep(.2)
    else:
        raise RuntimeError("System Print dialog did not close")
print("Cancelled system Print dialog without submitting a job")
