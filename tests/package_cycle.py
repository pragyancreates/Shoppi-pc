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
    import base64
    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey
    key = Ed25519PublicKey.from_public_bytes(base64.b64decode(os.environ["SHOPPI_UPDATE_KEY"]))
    notice, = Path("packages").glob("*-x64.txt")
    message, signature = notice.read_bytes().rsplit(b" ", 1)
    key.verify(base64.b64decode(signature), message)
    package, = Path("packages").glob("Shoppi-0.1.1.*")
    assert message.split()[3].decode() == hashlib.sha256(package.read_bytes()).hexdigest()
    if not windows:
        with tempfile.TemporaryDirectory(dir=root) as work:
            subprocess.run([package.resolve(), "--appimage-extract-and-run", "--synthetic-book", "create"],
                           cwd=work, check=True)
            subprocess.run([package.resolve(), "--appimage-extract-and-run", "--synthetic-book", "read"],
                           cwd=work, check=True)
    binary.rename(original)
    install("0.1.0")
