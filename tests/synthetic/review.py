"""Isolated hosted native replays for the main review fixes."""
import csv
import json
import os
import shutil
import tempfile
import traceback
import uuid
from contextlib import contextmanager
from pathlib import Path


def review_cases(groups, replay, login, enter, output, home):
    base = Path(os.environ["RUNNER_TEMP"]) / "fixture-books"

    failures = []

    @contextmanager
    def books(profile):
        previous = os.environ[home]
        with tempfile.TemporaryDirectory() as folder:
            os.environ[home] = str(shutil.copytree(base / profile, Path(folder) / "books"))
            try:
                yield Path(folder)
            except Exception as error:
                # Preserve independent evidence if another fixture fails.
                traceback.print_exc()
                failures.append((profile, str(error)))
            finally:
                os.environ[home] = previous

    def tap(key):
        return dict(type="tap", key=key, hold=.01)

    def scroll(distance=100000):
        return dict(type="wheel", x=715, y=500, dy=-distance, precise=True)

    def reveal(tree, key):
        # Use the actual row location. The order varies with stock and demand.
        todo = [json.loads(tree)["accessibility"]]
        while todo:
            node = todo.pop()
            if node.get("key") == key:
                return [scroll(max(0, node["bounds"][1] - 500)), tap(key)]
            todo.extend(node.get("children", []))
        raise AssertionError(key)

    def show(stage, events, expected, **options):
        name = "dataset-review-" + stage
        size = "1366x1600" if stage.startswith(("F01", "F03", "F09")) else "1366x1080"
        replay(name, login + events, expected, size=size, theme="light", **options)
        return (output / (name + "-tree.json")).read_text(encoding="utf8")

    history = ["g", "v", "Tab"]
    search = dict(type="key", name="k", cmd=True)
    if "setup" in groups:
        with books("owner-draft"):
            show("F03-A", ["Enter"], "1. Review fan")
            show("F03-post", ["Enter", scroll(), tap("post-sale")], "Posted INV/")
            show("F03-reopen", history + [enter("Review fan")], "of 1 invoices")
        with books("owner-confirmation"):
            show("F03-confirm", [], "Saved invoice INV/")
    if "workspace" in groups:
        with books("typical"):
            from .delivery import deliver
            payment = str(uuid.UUID(int=(5 << 96) + 300))
            reference = list("gb") + [enter("PAY/300")] + ["Tab"] * 4 + ["Enter"]
            reference += [tap("reference-" + payment)]
            show("reference", reference, "Payment · PAY/300 · Imported reference only")
            deliver(replay, "reference-pdf", login + reference, ["PAY/300", "PO/300", "Historical copy"])
        with books("established"):
            later = history + [scroll(), tap("Next page"), enter("Later billed item")]
            text = show("F08-A", later, "of 1 invoices")
            assert "AV/000001" in text and "Page 1" in text
            show("F08-detail", later + ["Tab"] * 3 + ["Enter"], "100. Later billed item")
            page = history + [enter("Page boundary item"), scroll(), tap("Next page")]
            show("F08-B", page, "Showing 51–51 of 51 invoices")
            show("F08-clamp", page + [tap("delete-" + str(uuid.UUID(int=2))), scroll(), tap("confirm-delete")],
                 "Showing 1–50 of 50 invoices")
            show("F08-clear", history + [enter("Never billed item")], "No invoices found.")
        with books("recent"):
            insights = [search, enter("/app/ai-insights"), "Enter"]
            item = str(uuid.UUID(int=(3 << 96) + 1200))
            text = show("F06-A", insights, "Apply point 8 · quantity 34")
            assert "4 days (Item override)" in text
            show("F06-apply", insights + reveal(text, "apply-" + item), "Undo reorder change")
            text = show("F06-reopen", insights, "Reorder at 8 · quantity 34")
            show("F06-undo", insights + reveal(text, "undo-" + item), "Apply point 8 · quantity 34")
        with books("imports"):
            directory = ["g", "s"]
            original = str(uuid.UUID(int=(1 << 96) + 1))
            name = "Avenora Regional Appliance Distribution and Service Cooperative 0000"
            view = directory + [tap("history-" + original)]
            text = show("F09-unassigned", view, "without a verified supplier")
            assert "IMP/300" in text and "IMP/285" in text
            show("F09-rename", directory + [tap("edit-" + original), "End", enter(" New"), tap("save")],
                 "Saved to local books.")
            show("F09-reuse", directory + [tap("new-record"), enter(name), tap("save")],
                 "Saved to local books.")
            text = show("F09-A", view, name + " New")
            assert "IMP/300" in text and "IMP/285" in text
            text = show("F09-new", directory + ["Tab"] * 7 + ["Enter"], "No linked items or purchases.")
            assert "IMP/300" not in text and "IMP/285" not in text
        with books("recovery-source") as folder:
            export = folder / "deliveries.csv"
            suppliers = [search, enter("/app/analytics"), "Enter", "Enter"]
            text = show("F10-A", suppliers, "Review deliveries · ₹3.75")
            assert "fulfilled 75%" in text
            show("F10-export", suppliers + [scroll(), tap("report-path"), enter(str(export)), tap("report-save")],
                 "Report saved.")
            with export.open(encoding="utf8", newline="") as stream:
                row = next(r for r in csv.DictReader(stream) if r["Supplier"] == "Review deliveries")
                assert row["Fulfilled %"] == "75" and row["Amount paise"] == "375"
    if "commands" in groups:
        with books("typical"):
            pair = ["n", "v", tap("barcode"), enter("AV-01198"), "Enter",
                    tap("serial-options"), tap("phone-serial"), tap("use-phone")]
            choice = tap("phone-choice-" + str(uuid.UUID(int=(3 << 96) + 1200)))
            batch = "phone=" + json.dumps(dict(model="FAN-REVIEW", serials=["FAN-ONLY"]))
            second_line = pair[:3] + [enter("AV-01197"), "Enter"] + pair[3:]
            text = show("F01-A", second_line + [choice, tap("add-line")], "2. Review fan", outcome=batch)
            assert "5000.00" in text and "FAN-ONLY" in text and "GST 5.00%" in text
            show("F01-resume", ["Enter", scroll(), tap("post-sale")], "Posted INV/")
            detail = history + [enter("Review fan")] + ["Tab"] * 3 + ["Enter"]
            text = show("F01-history", detail, "Serials: FAN-ONLY")
            assert "8414" in text and "FAN-REVIEW" in text and "5000.00" in text
            show("F07-cancel", detail + [tap("delete-invoice"), tap("cancel-delete")], "Review fan")
            show("F07-delete", detail + [tap("delete-invoice"), tap("confirm-delete")], "Invoice deleted.")
            show("F07-reopen", history + [enter("Review fan")], "No invoices found.")
        with books("typical"):
            invalid = "phone=" + json.dumps(dict(model="FAN-REVIEW", serials=["A", "B"]))
            text = show("F01-B", pair + [choice], "one per unit", outcome=invalid)
            text = show("F01-preserved", ["Enter"], "Review television")
            assert "30000.00" in text

    if failures:
        raise AssertionError(failures)
