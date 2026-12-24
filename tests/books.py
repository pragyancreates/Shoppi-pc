"""Exercise only disposable synthetic books in the collected release binary."""
import os
from pathlib import Path
import subprocess
import tempfile

exe = "shoppi.exe" if os.name == "nt" else "shoppi"
package = Path(os.environ["RUNNER_TEMP"]) / "desktop-binaries" / exe


def run(binary, root, action, expected):
    env = dict(os.environ, TMP=str(root), TEMP=str(root), TMPDIR=str(root),
               SQLITE_TMPDIR=str(root))
    result = subprocess.run([binary, "--synthetic-book", action], cwd=root,
                            env=env, capture_output=True, timeout=45)
    if result.returncode != expected:
        raise RuntimeError((action, result.returncode, result.stderr))
    print(action, result.stdout.decode().strip(), "exit", expected)


with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    run(package, root, "create", 0)
    assert (root / "synthetic.db").stat().st_size > 0
    run(package, root, "read", 0)
