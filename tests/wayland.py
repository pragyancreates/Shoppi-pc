"""Open the exact test AppImage on an isolated Weston compositor without X11."""
import os
from pathlib import Path
import subprocess
import tempfile
import time

with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    env = dict(os.environ, XDG_RUNTIME_DIR=directory, XDG_DATA_HOME=directory,
               WAYLAND_DISPLAY="wayland-shoppi", XDG_SESSION_TYPE="wayland", SHOPPI_OFFLINE="1")
    env.pop("DISPLAY", None)
    trace = root / "display.log"
    with trace.open("wb") as log:
        compositor = subprocess.Popen([
            "weston", "--backend=headless-backend.so", "--socket=wayland-shoppi",
            "--idle-time=0", "--no-config",
        ], env={**env, "WAYLAND_DEBUG":"server"}, stderr=log)
        try:
            for _ in range(100):
                if (root / "wayland-shoppi").is_socket():
                    break
                if compositor.poll() is not None:
                    raise RuntimeError("Weston startup failed")
                time.sleep(.1)
            image = Path("packages/Shoppi-0.1.1.AppImage").resolve()
            app = subprocess.Popen([image, "--appimage-extract-and-run"], env=env, cwd=root)
            try:
                for _ in range(180):
                    data = trace.read_bytes()
                    if app.poll() is not None:
                        raise RuntimeError("Exited before presenting the Wayland window")
                    if b'set_title("Shoppi")' in data and b".attach(wl_buffer" in data:
                        print("Native Wayland title and buffer observed without DISPLAY")
                        break
                    time.sleep(.2)
                else:
                    raise RuntimeError("No Shoppi Wayland surface")
                subprocess.run(["dbus-send", "--session", "--type=signal", "/ScreenSaver",
                                "org.freedesktop.ScreenSaver.ActiveChanged", "boolean:true"], check=True)
                assert app.wait(timeout=15) == 0
            finally:
                if app.poll() is None:
                    app.terminate()
                    app.wait(timeout=10)
        finally:
            compositor.terminate()
            compositor.wait(timeout=10)
