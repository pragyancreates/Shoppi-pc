"""Assemble independently captured screens before running the unchanged pixel checks."""
import json
import os
from pathlib import Path
import shutil

SHARDS = ("capture-parity-0", "capture-parity-1", "capture-parity-2",
          "capture-wide", "capture-variants")


def read(path):
    return json.loads(path.read_text(encoding="utf8"))


def combine():
    platform = os.environ["RUNNER_OS"]
    revision = os.environ["GITHUB_SHA"]
    base = Path("pieces") / f"pieces-{platform}-{revision}"
    workspace = Path(str(base) + ("-workspace" if platform == "Windows" else ""))
    output = Path("startup")
    workspace.rename(output)
    rows = read(output / "dataset-index.json")
    for shard in SHARDS:
        part = Path(f"{base}-{shard}")
        assert read(part / "completed-shard.json") == shard
        for fixture in (output / "datasets").glob("*.json"):
            assert read(fixture)["sha256"] == read(part / "datasets" / fixture.name)["sha256"], fixture
        environment = f"environment-{shard}.txt"
        shutil.move(part / "environment.txt", output / environment)
        captures = read(part / "dataset-index.json")
        assert captures, shard
        for row in captures:
            row["environment"] = environment
        rows.extend(captures)
        for path in part.glob("dataset-*"):
            if path.name != "dataset-index.json":
                assert not (output / path.name).exists(), path
                shutil.move(path, output / path.name)
        print(shard, len(captures))
    # Full CI includes non-reference interaction captures as well as the 286 baselines.
    assert len(rows) >= 342, len(rows)
    assert len({row["stage"] for row in rows}) == len(rows)
    for row in rows:
        assert (row["platform"], row["revision"]) == (platform, revision)
        for key in ("png", "tree", "environment"):
            assert (output / row[key]).is_file(), row[key]
        assert (output / (row["stage"] + "-metrics.json")).is_file(), row["stage"]
    (output / "dataset-index.json").write_text(json.dumps(rows, indent=2))
    print(platform, len(rows), "unique captures")


if __name__ == "__main__":
    combine()
