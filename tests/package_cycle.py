"""Hosted release runners only. Install into a disposable runner directory."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

root = Path(os.environ["RUNNER_TEMP"]).resolve()
dest = root / "desktop-binaries"
windows = os.name == "nt"
binary = dest / ("shoppi.exe" if windows else "shoppi")
original = root / "unpackaged-binary"


def run_setup(exe, *args):
    process = subprocess.Popen([exe, "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", *args])
    assert process.wait(timeout=120) == 0


def install(version):
    package = Path("packages").resolve() / ("Shoppi-" + version)
    if windows:
        run_setup(str(package) + ".exe", "/DIR=" + str(dest))
    else:
        with tempfile.TemporaryDirectory(dir=root) as folder:
            image = str(package) + ".AppImage"
            subprocess.run([image, "--appimage-extract"], check=True, cwd=folder, stdout=subprocess.DEVNULL)
            app = Path(folder) / "squashfs-root"
            assert (app / "version").read_text().strip() == version
            dest.mkdir(exist_ok=True)
            shutil.copy2(app / "AppRun", dest / "incoming")
            (dest / "incoming").replace(binary)
    assert hashlib.sha256(binary.read_bytes()).digest() == hashlib.sha256(original.read_bytes()).digest()


def remove():
    if windows:
        run_setup(dest / "unins000.exe")
    else:
        binary.unlink()
    assert not binary.exists()


if __name__ == "__main__":
    binary.rename(original)
    install("0.1.0")
