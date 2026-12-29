"""Exercise only disposable synthetic books in the collected binary."""
from concurrent.futures import ThreadPoolExecutor
import os
import re
from pathlib import Path
import subprocess
import tempfile

exe = "shoppi.exe" if os.name == "nt" else "shoppi"
package = Path(os.environ["RUNNER_TEMP"]) / "desktop-binaries" / exe
control = Path.cwd() / "target" / os.environ.get("BOOKS_PROFILE", "release") / exe


def run(binary, root, action, expected, seed=None):
    env = dict(os.environ, TMP=str(root), TEMP=str(root), TMPDIR=str(root),
               SQLITE_TMPDIR=str(root), LOCALAPPDATA=str(root), XDG_DATA_HOME=str(root))
    result = subprocess.run([binary, "--synthetic-book", action], cwd=root,
                            env=env, input=seed, capture_output=True, timeout=45)
    if result.returncode != expected:
        raise RuntimeError((action, result.returncode))
    lines = result.stdout.splitlines()
    if expected != 20:
        assert lines and re.fullmatch(rb"SQLCipher [0-9.]+(?: community)?", lines.pop(0))
    assert lines == ([b"Checked database, live rollback journal and memory temp table"]
                     if action == "create" and expected == 0 else [])
    assert result.stderr.splitlines() == ([b"Synthetic book check failed"] if expected == 1 else [])
    print(action, "exit", expected)


with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    run(package, root, "store-sale-neighbor", 0)
    run(package, root, "store-sale-setup", 0)
    for crash in (False, True):
        with subprocess.Popen([package, "--synthetic-book", "store-hold-neighbor"],
                              cwd=root, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              env=dict(os.environ, LOCALAPPDATA=directory, XDG_DATA_HOME=directory)) as holder:
            try:
                assert holder.stdout.readline().startswith(b"SQLCipher ")
                assert holder.stdout.readline().strip() == b"ready"
                run(package, root, "store-open-neighbor", 1)
                run(package, root, "store-sale-empty", 0)
                if crash:
                    holder.kill()
                else:
                    holder.stdin.close()
                assert (holder.wait(timeout=15) != 0) == crash
            finally:
                if holder.poll() is None:
                    holder.kill()
        run(package, root, "store-open-neighbor", 0)


def sale_failure(case):
    fault, code = case
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        run(package, root, "store-sale-setup", 0)
        run(package, root, f"store-sale-{fault}", code)
        run(package, root, "store-sale-one" if fault == "after" else "store-sale-empty", 0)
        run(package, root, "store-sale-retry", 0)
        run(package, root, "store-sale-one", 0)


with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    run(package, root, "store-sale-setup", 0)
    run(package, root, "store-sale-retry", 0)
    run(package, root, "store-sale-backup", 0)
    saved = root / "saved.shoppi"
    before = saved.read_bytes()
    for fault, code in [("full", 0), ("interrupt", 44), ("duplicate", 1)]:
        run(package, root, f"store-sale-backup-{fault}", code)
        assert saved.read_bytes() == before
        assert not (root / "new.shoppi").exists()
        run(package, root, "store-sale-one", 0)
        run(package, root, "store-sale-backup-read", 0)
    damaged = bytearray(before)
    damaged[len(damaged) // 2] ^= 1
    saved.write_bytes(damaged)
    run(package, root, "store-sale-backup-read", 1)
    with tempfile.TemporaryDirectory() as replacement:
        target = Path(replacement)
        run(package, target, "store-sale-neighbor", 0)
        companies = target / "Shoppi" / "companies"
        def snapshot(company):
            return {p.name: p.read_bytes() for p in (companies / company).iterdir()}

        neighbor = snapshot("11")
        copy = target / "saved.shoppi"
        copy.write_bytes(damaged)
        run(package, target, "store-sale-restore", 1)
        assert not (companies / "10").exists()
        copy.write_bytes(before)
        run(package, target, "store-sale-restore", 0)
        restored = snapshot("10")
        run(package, target, "store-sale-restore", 1)
        assert snapshot("10") == restored
        assert snapshot("11") == neighbor
        assert copy.read_bytes() == before
        copy.unlink()
        run(package, target, "store-sale-one", 0)
        run(package, target, "store-sale-retry", 0)
        run(package, target, "store-sale-one", 0)
        seed = (root / "fixture.seed").read_bytes()
        assert len(seed) == 32 and seed not in before
        unchanged = snapshot("10")
        assert all(seed not in data for data in unchanged.values())
        run(package, target, "store-sale-recover", 1, bytes(32))
        assert snapshot("10") == unchanged
        run(package, target, "store-sale-recover", 0, seed)
        run(package, target, "store-sale-one", 1)
        run(package, target, "store-sale-recovered", 0)
        assert snapshot("11") == neighbor


with ThreadPoolExecutor(max_workers=3) as workers:
    list(workers.map(sale_failure, (("before", 42), ("after", 43), ("full", 0))))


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
    run(control, root, "create", 20)
    run(control, root, "store-create", 20)
    assert not list(root.iterdir()), "plain SQLite touched storage"

with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    run(package, root, "store-private", 0)
    files = {p: p.read_bytes() for p in root.rglob("*") if p.is_file()}
    assert files.keys() == {root / "Shoppi" / "companies" / str(i) / "books.db"
                            for i in (11, 12)}
    run(control, root, "store-private", 20)
    assert files == {p: p.read_bytes() for p in root.rglob("*") if p.is_file()}


def migration(scenario):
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
            return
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


with ThreadPoolExecutor(max_workers=3) as workers:
    list(workers.map(migration, ("upgrade", "interrupt", "future")))

if os.environ.get("BOOKS_PROFILE") == "quick":
    print("TRANSFER_BUFFERS", (Path(os.environ["RUNNER_TEMP"])/"transfer-buffers.json").read_text())
