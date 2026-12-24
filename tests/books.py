"""Exercise only disposable synthetic books in the collected release binary."""
import os
from pathlib import Path
import subprocess
import tempfile

exe = "shoppi.exe" if os.name == "nt" else "shoppi"
package = Path(os.environ["RUNNER_TEMP"]) / "desktop-binaries" / exe


def run(binary, root, action, expected):
    env = dict(os.environ, TMP=str(root), TEMP=str(root), TMPDIR=str(root),
               SQLITE_TMPDIR=str(root), LOCALAPPDATA=str(root), XDG_DATA_HOME=str(root))
    result = subprocess.run([binary, "--synthetic-book", action], cwd=root,
                            env=env, capture_output=True, timeout=45)
    if result.returncode != expected:
        raise RuntimeError((action, result.returncode, result.stderr))
    print(action, result.stdout.decode().strip(), "exit", expected)


with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    run(package, root, "create", 0)
    assert b"SHOPPI-06-SYNTHETIC-INVOICE-81492" not in (root / "synthetic.db").read_bytes()
    assert [p.name for p in root.iterdir()] == ["synthetic.db"]
    run(package, root, "wrong", 21)
    assert (root / "synthetic.db").stat().st_size > 0
    run(package, root, "read", 0)

with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    run(Path.cwd() / "target" / "release" / exe, root, "create", 20)
    assert not list(root.iterdir()), "plain SQLite touched storage"


for scenario in ("upgrade", "interrupt", "future"):
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        run(package, root, "store-future" if scenario == "future" else "store-old", 0)
        live = root / "Shoppi" / "companies" / "10" / "books.db"
        before = live.read_bytes()
        assert before and not before.startswith(b"SQLite format")
        safety = live.with_suffix(".v1")
        if scenario == "future":
            run(package, root, "store-open", 1)
            assert not safety.exists() and live.read_bytes() == before
            continue
        if scenario == "interrupt":
            run(package, root, "store-interrupt", 42)
            run(package, root, "store-open", 1)
            assert live.read_bytes() == before
        else:
            run(package, root, "store-open", 0)
            run(package, root, "store-open", 0)
        assert safety.read_bytes() == before
        for file in live.parent.iterdir():
            assert b"synthetic-invoice-10" not in file.read_bytes()
