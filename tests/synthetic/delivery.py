"""Scripted preview output without starting a browser or using a system queue."""
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import tempfile
from threading import Event
from unittest.mock import patch

import pymupdf


def render(folder, stop):
    # Render exactly the HTML sent by the preview. Browser pagination, fonts
    # and physical dimensions are checked by the separate workspace proofs.
    request = folder / "request.html"
    while not request.exists():
        if stop.wait(.002):
            raise AssertionError("Missing render request")
    html = request.read_text(encoding="utf8")
    with pymupdf.open() as pdf:
        page = pdf.new_page(width=900, height=1600)
        page.insert_htmlbox(page.rect, html)
        data = pdf.tobytes()
    temp = folder / "rendered.tmp"
    temp.write_bytes(data)
    temp.replace(folder / "rendered.pdf")
    return data


def activate(preview, path, kind):
    if kind == "roll":
        return preview + ["Tab"] * 10 + ["Enter"]
    if kind == "statement":
        fields = [dict(type="tap", key="pdf-options", hold=.01)]
    else:
        fields = ["Tab"] * (2 if kind == "daybook" else 6)
    return preview + fields + [{"paste": str(path)}, "Tab", "Enter"]


def deliver(replay, stage, preview, expected, kind="pdf"):
    queue = kind == "roll"
    message = "Submitted. Check the selected queue before any retry." if queue else "PDF saved."
    with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, SHOPPI_PROOF=tmp):
        folder = Path(tmp)
        path = folder / ("queue-55.pdf" if queue else "chosen.pdf")
        stop = Event()
        with ThreadPoolExecutor(max_workers=1) as worker:
            proof = worker.submit(render, folder, stop)
            try:
                replay(stage, activate(preview, path, kind), message, size="900x900",
                       frame_ms=3500, outcome="delivery=proof")
            finally:
                stop.set()
        assert path.read_bytes() == proof.result(), stage
        with pymupdf.open(path) as pdf:
            text = "".join("".join(p.get_text() for p in pdf).split()).replace("₹", "")
            for field in expected:
                assert "".join(field.split()) in text, (stage, field, text)
        assert sorted(folder.glob("*.pdf")) == sorted([folder / "rendered.pdf", path])


def close_busy(replay, output, control, preview, kind):
    with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, SHOPPI_PROOF=tmp):
        path = Path(tmp) / "cancelled.pdf"
        keys = activate(preview, path, kind) + ["Enter"]
        stage = "busy-" + kind
        replay(stage, keys, "Document output in progress.", size="900x900",
               rapid=2, frame_ms=250, outcome="delivery=hold")
        button = "direct-print" if kind == "roll" else "save-pdf"
        assert "focused" in control(stage, button, "key")["states"], stage
        replay(stage + "-close", keys + ["Escape"], "Saved invoice INV/",
               size="900x900", outcome="delivery=hold")
        assert "focused" in control(stage + "-close", "preview-invoice", "key")["states"]
        replay(stage + "-reopen", keys + ["Escape", "Enter"], "Received ₹11.00",
               size="900x900", outcome="delivery=hold")
        tree = (output / f"{stage}-reopen-tree.json").read_text(encoding="utf8")
        assert "focused" in control(stage + "-reopen", "close-preview", "key")["states"]
        assert all(label not in tree for label in ("PDF saved.", "Submitted.", "output in progress"))
        assert not list(Path(tmp).glob("*.pdf"))
