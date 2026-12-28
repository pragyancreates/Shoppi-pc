"""Compare the hosted synthetic client renders against an owner-pinned commit."""
import json
import os
from pathlib import Path
import shutil

from PIL import Image, ImageChops

root = Path("startup")
platform = os.environ["RUNNER_OS"]
approved = Path("approved/visual") / platform
report = root / "differences"
report.mkdir(exist_ok=True)


def read(folder):
    rows = json.loads((folder / "dataset-index.json").read_text(encoding="utf8"))
    indexed = {}
    for row in rows:
        if not row["reference"]:
            continue
        assert row["platform"] == platform
        key = tuple(row[k] for k in ("reference", "viewport", "theme", "scale"))
        assert key not in indexed, key
        for kind in ("png", "tree", "environment"):
            name = row[kind]
            assert Path(name).name == name and (folder / name).is_file(), name
        indexed[key] = row
    return indexed


def difference(expected, actual):
    if expected.size != actual.size:
        raise ValueError(f"Size mismatch {expected.size} vs {actual.size}")
    delta = ImageChops.difference(expected, actual)
    mask = delta.convert("L", matrix=(1, 1, 1, 0)).point(lambda v: 255 if v else 0)
    count = mask.histogram()[255]
    return count, Image.composite(Image.new("RGB", actual.size, "magenta"), actual, mask)


def load(folder, row):
    image = Image.open(folder / row["png"]).convert("RGB")
    assert list(image.size) == row["pixels"]
    return image


actual = read(root)
for number in [*range(1, 45), *range(50, 62)]:
    for size in ("1366x768", "1920x1080"):
        assert (f"{number:02}", size, "light", 1) in actual, (number, size)
sample = actual["01", "1366x768", "light", 1]
first = load(root, sample)
repeat = Image.open(root / "dataset-established-repeat-1366x768-light-1.png").convert("RGB")
count, highlighted = difference(first, repeat)
if count:
    highlighted.save(report / "unstable.png")
    raise AssertionError(f"Repeated dashboard changed {count} pixels")
# Shift the first stock control, leaving the rest of the image unchanged.
def nodes(node):
    yield node
    for child in node.get("children", []):
        yield from nodes(child)


tree = json.loads((root / sample["tree"]).read_text(encoding="utf8"))
control = next(n for n in nodes(tree["accessibility"]) if n.get("key") == "metric-0")
x, y, w, h = map(round, control["bounds"])
shifted = first.copy()
shifted.paste(first.crop((x, y, x+w, y+h)), (x+2, y))
assert difference(first, shifted)[0] > 0
print("Repeat matched exactly and a two-pixel control shift was detected")
pin = os.environ.get("VISUAL_BASELINE")
if not pin:
    if os.environ["GITHUB_EVENT_NAME"] == "workflow_dispatch" and os.environ["SUITE"] == "full":
        print("::warning::Review only. No approved visual baseline. Merge blocked.")
        raise SystemExit(0)
    raise RuntimeError("Missing approved visual baseline")
assert pin != os.environ["GITHUB_SHA"]
expected = read(approved)
missing = sorted(actual.keys() - expected.keys())
removed = sorted(expected.keys() - actual.keys())
(report / "coverage.json").write_text(json.dumps({
    "missing_baselines": missing, "missing_captures": removed,
}, indent=2))
changes = {}
for key, row in actual.items():
    if key not in expected:
        continue
    baseline = expected[key]
    assert baseline["revision"] != row["revision"], "Candidate cannot supply its own baseline"
    for field in ("digest", "fixture_version", "profile", "client", "pixels"):
        assert baseline[field] == row[field], (key, field)
    count, diff = difference(load(approved, baseline), load(root, row))
    if count:
        folder = report / row["stage"]
        folder.mkdir()
        changes[row["stage"]] = count
        for label, source, entry in [("expected", approved, baseline), ("actual", root, row)]:
            shutil.copyfile(source / entry["png"], folder / (label + ".png"))
            shutil.copyfile(source / entry["tree"], folder / (label + "-tree.json"))
        diff.save(folder / "diff.png")
(report / "counts.json").write_text(json.dumps(changes, indent=2))
assert not missing and not removed, (len(missing), len(removed), "see coverage.json")
assert not changes, changes
print("All approved images matched", pin)
