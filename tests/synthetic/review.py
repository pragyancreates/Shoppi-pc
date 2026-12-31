"""Isolated hosted native replays for the main review fixes."""
import csv
import json
import os
import shutil
import tempfile
import uuid
from contextlib import contextmanager
from pathlib import Path


def review_cases(groups, replay, login, enter, output, home):
    base = Path(os.environ["RUNNER_TEMP"]) / "fixture-books"

    @contextmanager
    def books(profile):
        previous = os.environ[home]
        with tempfile.TemporaryDirectory() as folder:
            os.environ[home] = str(shutil.copytree(base / profile, Path(folder) / "books"))
            try:
                yield Path(folder)
            finally:
                os.environ[home] = previous

    def tap(key):
        return dict(type="tap", key=key, hold=.01)

    def show(stage, events, expected, **options):
        name = "dataset-review-" + stage
        replay(name, login + events, expected, size="1366x1080", theme="light", **options)
        return (output / (name + "-tree.json")).read_text(encoding="utf8")

    history = ["g", "v", "Tab"]
    search = dict(type="key", name="k", cmd=True)
    if "setup" in groups:
        with books("owner-draft"):
            show("F03-A", ["Enter"], "1. Review fan")
            show("F03-post", ["Enter", tap("post-sale")], "Posted INV/")
            show("F03-reopen", history + [enter("Review fan")], "of 1 invoices")
        with books("owner-confirmation"):
            show("F03-confirm", [], "Saved invoice INV/")
    if "workspace" in groups:
        with books("established"):
            later = history + [tap("Next page"), enter("Later billed item")]
            text = show("F08-A", later, "of 1 invoices")
            assert "AV/000001" in text and "Page 1" in text
            show("F08-detail", later + ["Tab"] * 3 + ["Enter"], "100. Later billed item")
            page = history + [enter("Page boundary item"), tap("Next page")]
            show("F08-B", page, "Showing 51–51 of 51 invoices")
            show("F08-clamp", page + [tap("delete-" + str(uuid.UUID(int=2))), tap("confirm-delete")],
                 "Showing 1–50 of 50 invoices")
            show("F08-clear", history + [enter("Never billed item")], "No invoices found.")
        with books("recent"):
            insights = [search, enter("/app/ai-insights"), "Enter"]
            item = str(uuid.UUID(int=(3 << 96) + 1200))
            text = show("F06-A", insights, "Apply point 8 · quantity 34")
            assert "4 days (Item override)" in text
            show("F06-apply", insights + [tap("apply-" + item)], "Undo reorder change")
            show("F06-reopen", insights, "Reorder at 8 · quantity 34")
            show("F06-undo", insights + [tap("undo-" + item)], "Apply point 8 · quantity 34")
        with books("imports"):
            show("F09-unassigned", ["g", "s"] + ["Tab"] * 7 + ["Enter"],
                 "without a verified supplier")
        with books("recovery-source") as folder:
            export = folder / "deliveries.csv"
            suppliers = [search, enter("/app/analytics"), "Enter", "Enter"]
            text = show("F10-A", suppliers, "Review deliveries · ₹3.75")
            assert "fulfilled 75%" in text
            show("F10-export", suppliers + [tap("report-path"), enter(str(export)), tap("report-save")],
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
            show("F01-resume", ["Enter", tap("post-sale")], "Posted INV/")
            detail = history + [enter("Review fan")] + ["Tab"] * 3 + ["Enter"]
            text = show("F01-history", detail, "Serials: FAN-ONLY")
            assert "8414" in text and "FAN-REVIEW" in text and "5000.00" in text
            show("F07-cancel", detail + [tap("delete-invoice"), tap("cancel-delete")], "Review fan")
            show("F07-delete", detail + [tap("delete-invoice"), tap("confirm-delete")], "Invoice deleted.")
            show("F07-reopen", history + [enter("Review fan")], "No invoices found.")
        with books("typical"):
            invalid = "phone=" + json.dumps(dict(model="FAN-REVIEW", serials=["A", "B"]))
            text = show("F01-B", pair + [choice], "one per unit", outcome=invalid)
            text = show("F01-preserved", pair + [choice, tap("cancel-scan")], "Review television", outcome=invalid)
            assert "30000.00" in text
