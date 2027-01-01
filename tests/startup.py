import argparse
import ctypes
import json
import os
import shutil
from pathlib import Path
import subprocess
import tempfile
import time

from PIL import Image

# Each hosted worker creates its own books. Ungrouped replays are the
# state transitions needed to reach the signed-in North and South fixture.
parser = argparse.ArgumentParser()
from synthetic.shards import SHARDS
available = ("setup", "workspace", "commands", "help")
parser.add_argument("--group", nargs="+", choices=("all", *available, *SHARDS), default=["all"])
requested = parser.parse_args().group
groups = set(available if "all" in requested else requested)
print("Native startup groups:", ", ".join(sorted(groups)), flush=True)
windows = os.name == "nt"
binary = Path(os.environ["RUNNER_TEMP"]) / "desktop-binaries" / ("shoppi.exe" if windows else "shoppi")
fixture = tempfile.TemporaryDirectory()
root = Path(fixture.name)
os.environ["LOCALAPPDATA" if windows else "XDG_DATA_HOME"] = str(root)


def visible(pid):
    if windows:
        ui = ctypes.windll.user32
        ui.FindWindowW.restype = ctypes.c_void_p
        hwnd = ctypes.c_void_p(ui.FindWindowW(None, "Shoppi"))
        owner = ctypes.c_ulong()
        ui.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        return owner.value == pid and ui.IsWindowVisible(hwnd)
    # CI starts a dedicated Xvfb display for this single process.
    return subprocess.run([
        "xdotool", "search", "--onlyvisible",
        "--name", "^Shoppi$",
    ]).returncode == 0


def check_frame(ui):
    from ctypes.wintypes import POINT, RECT
    from PIL import ImageGrab
    hwnd = ctypes.c_void_p(ui.FindWindowW(None, "Shoppi"))
    style = ui.GetWindowLongW(hwnd, -16)
    assert style & 0x000F0000 == 0x000F0000  # resize, system menu, maximize and minimize
    for command, maximized in [(3, True), (9, False)]:
        ui.ShowWindow(hwnd, command)
        time.sleep(0.5)
        assert bool(ui.IsZoomed(hwnd)) == maximized
        bounds, origin = RECT(), POINT()
        assert ui.GetWindowRect(hwnd, ctypes.byref(bounds))
        assert ui.ClientToScreen(hwnd, ctypes.byref(origin))
        # Allow the invisible resize border, but no extra caption above the client.
        assert origin.y - bounds.top <= origin.x - bounds.left + 2
        client = RECT()
        assert ui.GetClientRect(hwnd, ctypes.byref(client))
        scale = ui.GetDpiForWindow(hwnd) / 96
        def hit(x, y):
            point = ((origin.y + round(y * scale)) & 65535) << 16
            point |= (origin.x + round(x * scale)) & 65535
            return ui.SendMessageW(hwnd, 0x84, 0, point)  # WM_NCHITTEST
        assert hit(100, 16) == 2  # HTCAPTION
        assert [hit(client.right / scale - x, 16) for x in (115, 69, 23)] == [8, 9, 20]
        if not maximized:
            assert hit(100, 1) == 12  # HTTOP
        folder = Path("startup")
        folder.mkdir(exist_ok=True)
        state = "maximized" if maximized else "restored"
        ImageGrab.grab(bbox=(origin.x, origin.y, origin.x + client.right,
                             origin.y + client.bottom)).save(folder / f"native-{state}.png")


launch_start = time.monotonic()
with subprocess.Popen([binary]) as app:
    try:
        for _ in range(120):
            if app.poll() is not None:
                raise RuntimeError(f"Exited before startup: {app.returncode}")
            if visible(app.pid):
                visible_ms = round((time.monotonic() - launch_start) * 1000)
                print("Visible Shoppi window found")
                break
            time.sleep(0.25)
        else:
            raise TimeoutError("No visible Shoppi window")
        if windows:
            ui = ctypes.windll.user32
            if "setup" in groups:
                check_frame(ui)
                with binary.open("rb") as exe:
                    exe.seek(0x3C)
                    pe = int.from_bytes(exe.read(4), "little")
                    exe.seek(pe + 24 + 68)
                    assert int.from_bytes(exe.read(2), "little") == 2, "Expected Windows GUI subsystem"
            hwnd = ctypes.c_void_p(ui.FindWindowW("Static", "Shoppi session monitor"))
            owner = ctypes.c_ulong()
            ui.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
            assert owner.value == app.pid
            assert ui.PostMessageW(hwnd, 0x02B1, 7, 0)  # WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK
        else:
            subprocess.run(["dbus-send", "--session", "--type=signal", "/ScreenSaver",
                            "org.freedesktop.ScreenSaver.ActiveChanged", "boolean:true"], check=True)
        assert app.wait(timeout=10) == 0
    finally:
        if app.poll() is None:
            app.kill()

# Keep the visible launch above on the normal desktop renderer. Headless
# snapshots on hosted Windows otherwise hit intermittent D3D WARP crashes.
if windows:
    os.environ["RUNE_CPU_FIRST"] = "only"

output = Path("startup")
output.mkdir(exist_ok=True)
(output / "startup-visible.json").write_text(json.dumps({"empty_visible_ms": visible_ms}))
png = output / "window.png"
tree = output / "tree.json"
for flag, path in [("--snap", png), ("--tree", tree)]:
    subprocess.run([binary, flag, path, "--at", "0.2"], check=True, timeout=60)

with Image.open(png) as image:
    if image.format != "PNG" or image.convert("RGB").getcolors(1) is not None:
        raise ValueError("Expected a non-blank PNG")


def contains_title(node):
    if isinstance(node, dict):
        return any(map(contains_title, node.values()))
    if isinstance(node, list):
        return any(map(contains_title, node))
    return node == "Shoppi"


if not contains_title(json.loads(tree.read_text(encoding="utf-8"))):
    raise ValueError("Missing Shoppi label in Rune tree")

if "Create a company" not in tree.read_text(encoding="utf-8"):
    raise ValueError("Clean launch must open company creation")


def replay(stage, keys, expected, idle=0, scale=1, size=None, theme=None,
           frame_ms=None, reduced=False, rapid=0, video=False, cadence=.2, outcome=None):
    print(f"Native replay {stage}", flush=True)
    script = output / f"{stage}.json"
    target = output / f"{stage}-tree.json"
    events = [dict({"type": "key", "name": key} if isinstance(key, str) else key,
                   t=i * cadence) for i, key in enumerate(keys, 1)]
    if rapid:
        start = events[-rapid]["t"]
        for i, event in enumerate(events[-rapid:]):
            event["t"] = start + i * .033333333
    if idle:
        # Move focus after the idle interval without changing the active Settings tab.
        events.append({"type": "key", "name": "Tab", "t": events[-1]["t"] + idle})
    script.write_text(json.dumps(events))
    trace = root / "network.trace"
    prefix = [] if windows else ["strace", "-f", "-e", "trace=connect,sendto,sendmsg,sendmmsg",
                                 "-o", trace]
    dimensions = ["--size", size] if size else []
    if theme:
        dimensions.extend(["--theme", theme])
    timing = ["--settle"]
    if frame_ms is not None:
        timing = ["--fps", "60", "--at", f'{events[-1]["t"] + frame_ms / 1000:.6f}']
        (output / f"{stage}-timing.json").write_text(json.dumps(
            dict(args=timing, last_input=events[-1]["t"], reduced=reduced)))
    env = os.environ.copy()
    if outcome:
        env["SHOPPI_REPLAY_OUTCOME"] = outcome
    if reduced:
        env["SHOPPI_REDUCE_MOTION"] = "1"
    command = [*prefix, binary, *dimensions, "--script", script, *timing, "--tree", target,
               "--scale", str(scale), "--snap", output / f"{stage}.png"]
    if video:
        import imageio_ffmpeg
        # Supply the same FFmpeg build inside both offline runner environments.
        encoder = root / ("ffmpeg.exe" if windows else "ffmpeg")
        if not encoder.exists():
            shutil.copy2(imageio_ffmpeg.get_ffmpeg_exe(), encoder)
        env["PATH"] = str(root) + os.pathsep + env["PATH"]
        frames = round((events[-1]["t"] + frame_ms / 1000) * 60) + 1
        command.extend(["--video", output / f"{stage}.mp4", "--frames", str(frames)])
    if stage.startswith("perf-"):
        from synthetic.motion import record_timing
        record_timing(command, env, output, stage)
    elif stage.startswith("dataset-"):
        if stage.startswith("dataset-typical-0"):
            env["SHOPPI_INVOICE_AS_OF"] = "2026-03-31"
        if stage.startswith("dataset-directory-1"):
            env["SHOPPI_DAYBOOK_AS_OF"] = "2026-04-01"
        if stage.startswith("dataset-typical-21-"):
            env["SHOPPI_OPENING_AS_OF"] = "2026-12-28"
        from synthetic.replay import measure
        measure(command, env, output, stage)
    else:
        subprocess.run(command, check=True, timeout=480 if video else 90, env=env)
    if not windows and "sa_family=AF_INET" in trace.read_text(errors="replace"):
        raise AssertionError(f"Network request during {stage}")
    data = target.read_text(encoding="utf-8")
    if expected not in data or "synthetic neighbor" in data:
        raise AssertionError(stage)


if "setup" in groups:
    # Reset only the empty fixture's activation marker between independent replays.
    marker = root / "Shoppi/welcome-consumed"
    replay("welcome-still", ["Tab"], "Organize your shop", reduced=True, video=True,
           size="1366x768", scale=1.25, frame_ms=400)
    replay("welcome-compact", ["Tab"], "Organize your shop", size="420x680", frame_ms=600, video=True)
    for viewport in ("1920x1080", "1366x768"):
        replay(f"welcome-final-{viewport}", [dict(type="tap", key="offline")],
               "Company name", size=viewport, frame_ms=1500)
        marker.rmdir()
    replay("welcome-retry", [dict(type="tap", key="cloud"), dict(type="tap", key="back"),
           dict(type="tap", key="offline"), {"paste": "North"}, dict(type="tap", key="prepare"),
           dict(type="tap", key="back"), dict(type="tap", key="offline")], "North",
           size="1366x768", frame_ms=200)
    marker.rmdir()
    (root / "Shoppi").mkdir(exist_ok=True)
    (root / "Shoppi/motion-off").write_bytes(b"off")
    replay("welcome-film", ["Tab", "Enter", {"paste": "North"}], "North",
           size="1200x800", video=True, rapid=2, cadence=1.1, frame_ms=2000)
    marker.rmdir()
    (root / "Shoppi/motion-off").unlink()
    for ms in (33, 1200, 6000, 14000):
        replay(f"welcome-drift-{ms}", ["Tab"], "Organize your shop", frame_ms=ms, size="1200x800", video=ms == 14000)
    paused = ["Tab", {"focus": False}]
    for ms in (200, 900):
        replay(f"welcome-paused-{ms}", paused, "Organize your shop", size="1200x800", frame_ms=ms)
    replay("welcome-resumed", paused + [{"focus": True}], "Organize your shop",
           size="1200x800", frame_ms=900)
    replay("welcome-resize", ["Tab", dict(type="resize", dw=-200, dh=-80, dur=.15),
                              dict(type="tap", key="offline", hold=.01), {"paste": "North"}],
           "North", size="1200x800", cadence=.5, rapid=2, frame_ms=350, video=True)
    marker.rmdir()
    drags = [dict(type="drag", key="welcome-4", dx=398, dy=14, dur=.36),
             dict(type="drag", key="welcome-0", dx=-36, dy=178, dur=.36)]
    replay("welcome-dropped", drags, "Organize your shop", size="1200x800",
           cadence=.65, frame_ms=550)
    dropped = json.loads((output / "welcome-dropped-tree.json").read_text(encoding="utf8"))
    pieces = {e["key"]: e["rect"] for e in dropped["elements"]
              if (e.get("key") or "").startswith("welcome-")}
    assert len(pieces) == 24 and pieces["welcome-4"][0] > 320 and pieces["welcome-0"][1] > 410, pieces
    # Throw toward the outer right wall and let the piece return to autonomous motion.
    replay("welcome-throw", [dict(type="drag", key="welcome-4", dx=530, dy=0, dur=.15)],
           "Organize your shop", size="1200x800", video=True, frame_ms=2200)
    replay("welcome-press", [dict(type="tap", key="welcome-23", hold=.38)],
           "Organize your shop", size="1200x800", video=True, frame_ms=1100)
    replay("welcome-drag", drags + [dict(type="tap", key="offline")], "Company name",
           size="1200x800", cadence=.65, video=True, frame_ms=1500)
    marker.rmdir()
    for ms in (17, 350, 700, 750, 1100, 1500):
        replay(f"welcome-assembly-{ms}", ["Tab", "Enter"], "Company name", frame_ms=ms, size="1200x800")
        marker.rmdir()

    def artwork(stage):
        with Image.open(output / f"welcome-{stage}.png") as image:
            return image.convert("RGB").crop((0, 0, 655, 800)).tobytes()

    def positions(name):
        tree = json.loads((output / f"welcome-{name}-tree.json").read_text(encoding="utf8"))
        return {e["key"]: e["rect"] for e in tree["elements"] if e.get("key")}

    # The first welcome uses its own clock even when everyday motion is off.
    for mode in ("2", "3", "4", "off"):
        setting = root / "Shoppi" / ("motion-off" if mode == "off" else "motion-speed")
        setting.write_text(mode)
        try:
            for name, keys, expected, ms in (
                ("drift-1200", ["Tab"], "Organize your shop", 1200),
                ("assembly-350", ["Tab", "Enter"], "Company name", 350),
                ("assembly-1100", ["Tab", "Enter"], "Company name", 1100),
            ):
                stage = f"{name}-{mode}"
                replay("welcome-" + stage, keys, expected, size="1200x800", frame_ms=ms)
                if len(keys) > 1:
                    marker.rmdir()
                assert artwork(stage) == artwork(name), stage
        finally:
            setting.unlink()
    paused_frame = positions("paused-200")
    assert paused_frame == positions("paused-900")
    assert paused_frame["welcome-4"] != positions("resumed")["welcome-4"]
    for key in ("offline", "cloud"):
        assert positions("drift-33")[key] == positions("drift-14000")[key]
    assert artwork("drift-33") != artwork("drift-1200")
    assert positions("drift-33")["welcome-10"][0] - positions("drift-6000")["welcome-10"][0] > 25
    assert 0 < positions("throw")["welcome-4"][0] < 640
    for name in ("drift-33", "assembly-350", "assembly-750"):
        tree = json.loads((output / f"welcome-{name}-tree.json").read_text(encoding="utf8"))
        letters = [e for e in tree["elements"] if len(e.get("text") or "") == 1
                   and not (e.get("key") or "").startswith("backdrop-")
                   and e.get("textStyle", {}).get("family") in
                   ("Fraunces", "Bookman Old Style", "URW Bookman", "Bookman")]
        # All letters cross-fade together, without waiting for their reading order.
        assert len(letters) == (32 if name == "assembly-350" else 16), (name, len(letters))
    assert artwork("assembly-350") != artwork("assembly-700")
    assert artwork("drag") == artwork("assembly-750") == artwork("assembly-1100") == artwork("assembly-1500")
    replay("welcome-back", [dict(type="tap", key="offline"), dict(type="tap", key="back")],
           "Organize your shop", size="1200x800", frame_ms=300)
    assert artwork("back") == artwork("assembly-1500")
    for name in ("assembly-1500", "final-1920x1080", "final-1366x768"):
        tree = json.loads((output / f"welcome-{name}-tree.json").read_text(encoding="utf8"))
        letters = [e for e in tree["elements"] if len(e.get("text") or "") == 1
                   and e.get("textStyle", {}).get("family") == "Fraunces"]
        assert len(letters) == 16, name
        fields = {e.get("key"): e for e in tree["elements"]}
        for key in ("company-name", "admin", "admin-password", "prepare"):
            el = fields[key]
            assert el["rect"][3] >= 48 and el["radius"] >= 24, (name, key)
        assert letters[-1]["rect"][1] > letters[0]["rect"][1], name
        assert max(e["rect"][0] + e["rect"][2] for e in letters) < tree["accessibility"]["bounds"][2] * .55 * .96, name
    replay("offline", ["Tab", "Enter"], "Company name")
    assert "Organize your shop" not in (output / "offline-tree.json").read_text(encoding="utf-8")
    replay("cloud", ["Tab", "Tab", "Enter"], "never uploaded automatically")
    replay("cloud-small", ["Tab", "Tab", "Enter", "Enter"], "Cloud password", size="420x680")
    subprocess.run([binary, "--synthetic-book", "store-sale-neighbor"], cwd=root, check=True, timeout=90)
    company = root / "Shoppi" / "companies" / "11"
    (company / "display-name.txt").write_text("Test Grocer", encoding="utf-8")
    replay("picker", [], "Test Grocer")
    for scale in (1, 1.25, 1.5):
        stage = "login" if scale == 1 else f"login-{scale}"
        replay(stage, ["Tab", "Enter"], "Sign in to Test Grocer", scale=scale)
        for size in ("420x680", "1440x900", "1920x990"):
            name = f"{stage}-{size}"
            replay(name, ["Tab", "Enter"], "Sign in to Test Grocer",
                   scale=scale, size=size, theme="dark")
            with Image.open(output / f"{name}.png") as image:
                rgb = image.convert("RGB")
                r, g, b = rgb.getpixel((5, 5))
                assert g - r > 40 and g > b, name
                assert min(rgb.getpixel((image.width - 6, image.height - 6))) > 235, name
                x, y = (32, 24) if size == "420x680" else (64, 48)
                brand = rgb.crop(tuple(round(n * scale) for n in (x, y, x + 80, y + 32)))
                assert sum(min(pixel) > 240 for pixel in brand.getdata()) > 60, name
    neighbor = ["Tab", "Enter", {"paste": "neighbor"}, "Tab", {"paste": "synthetic neighbor"}, "Enter"]
    with subprocess.Popen([binary, "--synthetic-book", "store-hold-neighbor"], cwd=root,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as holder:
        try:
            assert holder.stdout.readline().startswith(b"SQLCipher ")
            assert holder.stdout.readline().strip() == b"ready"
            replay("busy", neighbor, "This company is already open")
            busy = (output / "busy-tree.json").read_text(encoding="utf-8")
            assert "Password" in busy and "Signed in" not in busy and "Unable to sign in" not in busy
        finally:
            holder.stdin.close()
            holder.wait(timeout=15)
    replay("available", neighbor, "Signed in to local books: Test Grocer")
    replay("new-company", ["Tab", "Tab", "Enter"], "Create a company")


def motion_cases(name, keys, expected, size, *, delay=500, rapid=0, cadence=.2):
    """Isolate every rate, including off and forced system reduction."""
    source = os.environ[data_home]
    settled = {}
    for mode in ("1", "2", "3", "4", "off", "reduced"):
        with tempfile.TemporaryDirectory() as folder:
            home = shutil.copytree(source, Path(folder) / "motion")
            (home / "Shoppi/motion-speed").write_text(mode if mode.isdigit() else "1")
            marker = home / "Shoppi/motion-off"
            if mode == "off":
                marker.write_bytes(b"off")
            else:
                marker.unlink(missing_ok=True)
            stage = f"everyday-{name}-{mode}"
            theme = "dark" if mode in ("2", "4", "reduced") else "light"
            try:
                os.environ[data_home] = str(home)
                replay(stage, keys, expected, size=size, frame_ms=delay, rapid=rapid,
                       cadence=cadence, theme=theme,
                       reduced=mode == "reduced", video=True)
            finally:
                os.environ[data_home] = source
            if name in ("discount", "query-replaced", "sort"):
                # Compare the content area against the same theme at normal motion.
                # Exclude the window clock and tolerate a blinking caret.
                with Image.open(output / f"{stage}.png") as image:
                    frame = image.convert("RGB").crop((180, 110, image.width - 40, image.height - 60))
                reference = settled.setdefault(theme, frame)
                changed = sum(a != b for a, b in zip(reference.getdata(), frame.getdata()))
                assert changed < 500, (stage, changed)
            yield stage


def enter(value):
    return {"paste": value}


def control_node(stage, name, attribute="name"):
    tree = json.loads((output / f"{stage}-tree.json").read_text(encoding="utf-8"))
    pending = [tree["accessibility"]]
    while pending:
        node = pending.pop()
        if node.get(attribute) == name:
            return node
        pending.extend(node.get("children", []))
    raise AssertionError((stage, name))


def control_states(stage, name):
    return control_node(stage, name).get("states", [])


fresh = root / "fresh"
fresh.mkdir()
data_home = "LOCALAPPDATA" if windows else "XDG_DATA_HOME"
os.environ[data_home] = str(fresh)
keyfile = root / "owner.txt"
setup = ["Tab", "Enter", enter("North"), "Tab", enter("owner"), "Tab",
         enter("synthetic-pass"), "Tab", "Enter"]
if "setup" in groups:
    assert "focused" in control_states("cloud", "Registered email")
    # Rune redacts the label of an El::secure input in exported trees.
    control_node("cloud-small", "Cloud password")
    secret = control_node("cloud-small", "cloud-password", "key")
    assert secret["role"] == "password-input" and "focused" in secret["states"]
    assert "value" not in secret
    control_node("cloud", "Continue with linked Google")
    control_node("cloud", "Platform administrator login")
    assert "Continue with linked Google" not in (output / "login-tree.json").read_text(encoding="utf-8")
    replay("recovery", setup, "Save or print your key first", size="420x680", scale=1.5)
    long_label = "Northern Valley Hardware and Agricultural Supplies Cooperative Society"
    replay("recovery-long", setup[:2] + [enter(long_label)] + setup[3:], long_label,
           size="420x680")
    replay("recovery-cycle", setup + ["Tab"] * 4, "Full recovery file path")
    assert "focused" in control_states("recovery-cycle", "Full recovery file path")
    assert "disabled" in control_states("recovery", "Confirm safekeeping and create")
    replay("cancel-recovery", setup + ["Tab"] * 3 + ["Enter"], "Company name")
    assert "Full recovery file path" not in (output / "cancel-recovery-tree.json").read_text(encoding="utf-8")
    assert "focused" in control_states("cancel-recovery", "Company name")
    replay("save-error", setup + ["Tab", "Enter"], "Use a new, full file path")
    replay("saved", setup + [enter(str(root / "temporary.txt")), "Tab", "Enter"], "Saved. Check the file")
    assert "disabled" not in control_states("saved", "Confirm safekeeping and create")
    assert not list((fresh / "Shoppi/companies").glob("*/books.db"))
replay("confirmed", setup + [enter(str(keyfile)), "Tab", "Enter", "Tab", "Tab", "Enter"],
       "Sign in to North")
key = keyfile.read_text().splitlines()[1]
assert len(bytes.fromhex(key)) == 32
secrets = [key]
if "setup" in groups:
    secrets.append((root / "temporary.txt").read_text().splitlines()[1])
for secret in secrets:
    assert all(secret.encode() not in p.read_bytes() for p in output.glob("*.json"))
def login(password):
    return ["Tab", "Enter", enter("owner"), "Tab", enter(password), "Enter"]


def check_login_branding():
    for tree_path in output.glob("*-tree.json"):
        cloud_login = tree_path.name in {"cloud-tree.json", "cloud-small-tree.json"}
        assert ("Google" in tree_path.read_text(encoding="utf-8")) == cloud_login, tree_path.name


shard = requested[0] if requested[0] in SHARDS else None
if not shard:
    from synthetic.review import review_cases
    review_cases(groups, replay, login("synthetic-pass"), enter, output, data_home)
if shard or "workspace" in groups:
    from synthetic.replay import capture
    capture(replay, login("synthetic-pass"), {"type": "key", "name": "k", "cmd": True},
            enter, output, shard or ("all" if "all" in requested else "workspace"))
if shard:
    check_login_branding()
    fixture.cleanup()
    (output / "completed-shard.json").write_text(json.dumps(shard))
    raise SystemExit(0)


opened = login("synthetic-pass")
if "setup" in groups:
    reveal = dict(type="tap", key="password-visibility", hold=.01)
    from synthetic.motion import button_ink, glyph_changed
    blank = opened[:4]
    marker = fresh / "Shoppi/motion-off"
    for mode in ("normal", "off", "reduced"):
        if mode == "off":
            marker.write_bytes(b"off")
        frames = []
        for ms in (90, 300):
            stage = f"eye-{mode}-{ms}"
            replay(stage, blank + [reveal], "Hide password", frame_ms=ms,
                   size="1080x820", reduced=mode == "reduced", video=ms == 300)
            field = control_node(stage, "password", "key")
            assert field["role"] == "password-input" and "value" not in field
            assert "focused" in field["states"]
            frames.append(button_ink(output, stage, "password-visibility"))
        assert glyph_changed(*frames) == (mode == "normal"), mode
        replay("eye-close-" + mode, blank + ["Tab", "Enter", "Tab", "Enter"],
               "Show password", frame_ms=310, size="420x680", scale=1.25,
               reduced=mode == "reduced", video=True, theme="dark")
        if mode == "off":
            marker.unlink()
    replay("eye-reverse", blank + [reveal, reveal], "Show password", frame_ms=260,
           rapid=2, video=True, size="1080x820")
    replay("welcome", opened, "Step 1 of 4: Welcome")
replay("details", opened + ["Enter"], "Step 2 of 4: Store details")
if "setup" in groups:
    replay("resume-details", opened, "Store name")
    replay("pause-details", opened + ["Tab"] * 6 + ["Enter"], "Choose a company")
    replay("missing-name", opened + ["Tab"] * 3 + ["Enter"], "Enter a store name",
           size="420x680", scale=1.25)
replay("products", opened + [enter("North Market"), "Tab", "Tab", enter("7"), "Tab", "Enter"],
       "Step 3 of 4: Product types")
replay("review", opened + ["Enter"], "Step 4 of 4: Review")
review = (output / "review-tree.json").read_text(encoding="utf-8")
assert all(value in review for value in ("North Market", "07", "Electronics"))
if "setup" in groups:
    replay("back-products", opened + ["Tab", "Enter"], "Product types")
    replay("keep-type", opened + ["Tab"] * 5 + ["Enter"], "Electronics")
    for mode in ("normal", "off", "reduced"):
        for ms in (140, 550):
            stage = f"completion-{mode}-{ms}"
            copy = Path(shutil.copytree(fresh, root / stage))
            os.environ[data_home] = str(copy)
            if mode == "off":
                (copy / "Shoppi/motion-off").write_bytes(b"off")
            replay(stage, opened + ["Enter"], "Your store is ready.", frame_ms=ms,
                   video=ms == 550, reduced=mode == "reduced")
            assert "focused" in control_states(stage, "Add Item")
            replay(f"empty-box-{mode}-{ms}", opened + ["g", "c"], "No products found.",
                   size="1366x900", theme="dark", frame_ms=ms, reduced=mode == "reduced",
                   video=ms == 550)
    for stage, tabs, destination in (("add-item", 0, "Add Item"), ("new-invoice", 1, "New Invoice")):
        # Each run needs its own unfinished synthetic books: Done lasts one session.
        os.environ[data_home] = str(shutil.copytree(fresh, root / stage))
        replay(stage, opened + ["Enter"] + ["Tab"] * tabs + ["Enter"],
               "Item name" if stage == "add-item" else "Find customer")
    assert "focused" in control_states("new-invoice", "Find customer")
    # One uninterrupted process: finish, enter books, sign out, sign back in,
    # change routes quickly and begin an invoice without waiting for motion.
    os.environ[data_home] = str(shutil.copytree(fresh, root / "journey"))
    journey = opened + ["Enter", "Tab", "Tab", "Enter", "Enter"] + opened[1:]
    journey += [dict(type="tap", key="nav-" + route, hold=.01)
                for route in ("tally-import", "customers", "catalog")]
    journey += ["n", "v"]
    replay("motion-journey", journey, "Find customer", size="1366x900",
           rapid=5, frame_ms=650, video=True)
    os.environ[data_home] = str(fresh)
replay("finish", opened + ["Enter"], "Done")
done = (output / "finish-tree.json").read_text(encoding="utf-8")
assert all(label in done for label in ("Add Item", "New Invoice", "Go to books"))
if "setup" in groups:
    replay("reopened", opened, "Signed in to local books")
    assert "Add Item" not in (output / "reopened-tree.json").read_text(encoding="utf-8")
    replay("logout", opened + ["Enter", "Enter"], "Sign in to North")
change = opened + ["Tab", "Enter"]
if "setup" in groups:
    replay("change", change, "Current password")
    replay("wrong-current", change + [enter("wrong"), "Tab", enter("replacement-pass"), "Enter"],
           "Unable to change password")
replay("changed", change + [enter("synthetic-pass"), "Tab", enter("replacement-pass"), "Enter"],
       "Password changed")
if "setup" in groups:
    replay("old-password", opened, "Unable to sign in")
    replay("new-password", login("replacement-pass"), "Signed in to local books")
south = ["Tab", "Tab", "Enter", "Enter", enter("South"), "Tab", enter("owner"),
         "Tab", enter("south-pass"), "Tab", "Enter", enter(str(root / "south.txt")),
         "Tab", "Enter", "Tab", "Tab", "Enter"]
replay("second-company", south, "Sign in to South")
north = login("replacement-pass")
replay("active-company", north, "Signed in to local books: North")
if "setup" in groups:
    invalid = ["Tab", "Enter", enter("owner"), "Enter", enter("invalid-attempt"), "Enter"]
    replay("invalid", invalid, "Unable to sign in", size="420x680")
    assert "invalid-attempt" not in (output / "invalid-tree.json").read_text(encoding="utf-8")
    for theme in ("light", "dark"):
        stage = f"retry-{theme}"
        replay(stage, invalid + [enter("replacement-pass"), "Enter"],
               "Signed in to local books: North", theme=theme)
        with Image.open(output / f"{stage}.png") as image:
            corner = image.convert("RGB").getpixel((5, 5))
            # The light workspace has a mint glow at the upper left.
            if theme == "dark":
                assert max(corner) < 60, stage
            else:
                red, green, blue = corner
                assert min(corner) > 195 and green > red and green >= blue, (stage, corner)
                assert min(image.convert("RGB").getpixel((image.width - 6, image.height - 6))) > 235, stage
    assert "Sign out or switch company" in (output / "active-company-tree.json").read_text(encoding="utf-8")
switch = north + ["Enter"]
if "setup" in groups:
    replay("switch", switch, "Choose a company")
other = switch + ["Tab", "Enter"]
if "setup" in groups:
    replay("fresh-login", other, "Sign in to South")
    for stage in ("switch", "fresh-login"):
        visible_text = (output / f"{stage}-tree.json").read_text(encoding="utf-8")
        assert all(value not in visible_text for value in ("owner", "replacement-pass", "Signed in"))
    replay("wrong-company", other + north[2:], "Unable to sign in")
# Finish South's first sign-in before the cross-company settings replays.
if "help" in groups:
    replay("south", other + login("south-pass")[2:] + ["Tab", "Enter"], "Signed in to local books: South")
if os.getenv("SHOPPI_PACKAGE_CYCLE"):
    from package_cycle import install, remove
    package_data = root / "package-data"
    package_data.mkdir()
    def package_probe(action):
        env = os.environ.copy()
        env["LOCALAPPDATA" if windows else "XDG_DATA_HOME"] = str(package_data)
        subprocess.run([binary, "--synthetic-book", "store-package-" + action],
                       cwd=package_data, env=env, timeout=120, check=True)
    package_probe("init")
    for stage, version in (("upgrade", "0.1.1"), ("rollback", "0.1.0"), ("reinstall", "0.1.1")):
        if stage == "reinstall":
            remove()
        install(version)
        package_probe("verify")
        replay(stage + "-north", north, "Signed in to local books: North")
        # South completed first-login onboarding before the package cycle.
        replay(stage + "-south", other + login("south-pass")[2:],
               "Signed in to local books: South")
        assert keyfile.is_file() and (root / "south.txt").is_file()
team = north + ["Tab", "Tab", "Enter"]
if "setup" in groups:
    replay("staff-menu", team, "Staff username")
replay("staff-create", team + [enter("clerk"), "Tab", enter("desk-pass"), "Tab", "Enter"],
       "clerk · Inventor")
clerk = ["Tab", "Enter", enter("clerk"), "Tab", enter("desk-pass"), "Enter"]
replay("staff-login", clerk, "Signed in to local books: North")
if "workspace" in groups:
    for role, keys in (("admin", north), ("inventor", clerk)):
        for theme in ("light", "dark"):
            for size in ("420x680", "1920x990"):
                stage = f"workspace-{role}-{theme}-{size}"
                replay(stage, keys + ["g", "p"], "Current page: Purchase Orders",
                       size=size, theme=theme)
                tree_text = (output / f"{stage}-tree.json").read_text(encoding="utf-8")
                assert "Signed in to local books: North" in tree_text
                assert ("Manage staff" in tree_text) == (role == "admin")
                assert "New purchase order" in tree_text and "No purchase orders created" in tree_text
                assert "Create PO" in tree_text


def rail_state(stage):
    nav = control_node(stage, "navigation", "key")
    focused = next(n for n in nav["children"] if "focused" in n.get("states", []))
    return focused["name"], nav["scroll"][1]


if "workspace" in groups:
    scrolled = north + ["g", "p", "Tab", "Tab", "Tab"]
    replay("scroll-before", scrolled, "Current page: Purchase Orders", size="900x600")
    replay("scroll-after", scrolled + [{"type": "resize", "dw": -480, "dur": 0.1}],
           "Current page: Purchase Orders", size="900x600")
    name, offset = rail_state("scroll-before")
    assert name == "Help & Shortcuts" and offset > 0, (name, offset)
    assert rail_state("scroll-after") == (name, offset)
    if windows:
        for stage in ("scroll-before", "scroll-after"):
            buttons = control_node(stage, "rune-caption", "key")["children"]
            assert [button["name"] for button in buttons] == ["Minimize", "Maximize", "Close"]
            left, top, _, height = buttons[0]["bounds"]
            for key in ("menu", "open-search", "staff", "settings", "theme", "notifications", "refresh"):
                x, y, width, _ = control_node(stage, key, "key")["bounds"]
                assert x + width <= left or y >= top + height, (stage, key)
    for stage in ("active-company", "staff-login"):
        workspace = (output / f"{stage}-tree.json").read_text(encoding="utf-8")
        for name in ("Dashboard", "Search pages", "Notifications", "Refresh", "Help & Shortcuts"):
            assert name in workspace, (stage, name)
        for hidden in ("Analytics", "AI Insights", "Movements"):
            assert hidden not in workspace
        assert ("Tally XML Import" in workspace) == (stage == "active-company")
        controls = {node.get("key") for node in json.loads(workspace)["elements"]}
        assert {"change-password", "logout", "nav-help"} <= controls
        for key in ("settings", "nav-tally-import"):
            assert (key in controls) == (stage == "active-company"), (stage, key)

search = {"type": "key", "name": "k", "cmd": True}
if "help" in groups:
    # Independent books keep North empty for the rest of the replays.
    home_var = "LOCALAPPDATA" if windows else "XDG_DATA_HOME"
    os.environ[home_var] = str(shutil.copytree(fresh, root / "migration"))
    master = root / "items.xml"
    day = root / "day.xml"
    master.write_text('<ENVELOPE><STOCKITEM NAME="Tea"><GUID>T</GUID><HSNCODE>0902</HSNCODE>'
                      '<OPENINGBALANCE>5 pcs</OPENINGBALANCE></STOCKITEM></ENVELOPE>', encoding="utf-8")
    day.write_text('<ENVELOPE><VOUCHER VCHTYPE="Sales"><GUID>S</GUID><DATE>20240102</DATE>'
                   '<VOUCHERNUMBER>S/1</VOUCHERNUMBER><AMOUNT>100</AMOUNT><ALLINVENTORYENTRIES.LIST>'
                   '<STOCKITEMNAME>Tea</STOCKITEMNAME><BILLEDQTY>2 pcs</BILLEDQTY><AMOUNT>100</AMOUNT>'
                   '</ALLINVENTORYENTRIES.LIST></VOUCHER></ENVELOPE>', encoding="utf-8")
    tally = north + [search, enter("/app/tally-import"), "Enter"]
    manual = tally + [dict(type="tap",key="manual-xml")]
    one_file = manual + [enter(str(master))]
    replay("tally-missing", one_file, "Select Master and DayBook XML files.")
    file_footer = dict(type="wheel", x=400, y=410, dy=-1800, precise=True)
    replay("tally-clear", one_file + [file_footer, dict(type="tap", key="clear-files")],
           "No files selected yet.")
    parse_files = [file_footer, dict(type="tap", key="parse")] + ["Left"] * 6
    day_field = dict(type="tap",key="xml-1")
    replay("tally-invalid", one_file + [day_field, enter(str(master))] + parse_files, "Check local XML paths")
    review = one_file + [day_field, enter(str(day))] + parse_files
    replay("tally-review", review, "Stage reviewed records")
    assert "focused" in control_states("tally-review", "Return to files")
    replay("tally-cancel", review + ["Enter"], "Master XML")
    replay("tally-stage", review + ["Tab", "Enter"], "Abort staged import")
    replay("tally-resume", tally, "Resume staged review")
    for stage in motion_cases("import", tally + ["Enter", "Tab", "Enter"],
                              "History imported", "1080x900", delay=550):
        assert "Abort staged import" not in (output / f"{stage}-tree.json").read_text(encoding="utf8")
    replay("tally-commit", tally + ["Enter", "Tab", "Enter"], "History imported", frame_ms=350, video=True)
    replay("stock-report", north + [search, enter("/app/analytics"), "Enter"], "1 below reorder")
    assert "-0.00" not in (output / "stock-report-tree.json").read_text(encoding="utf-8")
    report = north + [search, enter("/app/analytics"), "Enter"]
    from synthetic.motion import sample_motion
    filters = north + ["g", "c"] + [dict(type="tap", key="inventory-filter", hold=.01)] * 3
    filters += ["g", "s", "g", "c"] + report[len(north):]
    filters += [dict(type="tap", key=f"range-{days}", hold=.01) for days in (90, 30, 365)]
    sample_motion(replay, Path(os.environ[home_var]), "filters", filters, "365 days", rapid=3)
    replay("movement-period", report + [dict(type="tap", key="range-90", hold=.01),
                                        dict(type="tap", key="range-365", hold=.01)],
           "365 days", frame_ms=380, rapid=2, size="1366x900", video=True)
    replay("supplier-report", north + [search, enter("/app/analytics"), "Enter", "Enter"], "All deliveries")
    replay("forecast", north + [search, enter("/app/ai-insights"), "Enter"], "low confidence")
    alerts = clerk + ["Tab"] * 3 + ["Enter"]
    replay("stock-alert", alerts, "Low Stock · Tea")
    def alert_tap(key):
        return dict(type="tap", key=key)
    preferences = alerts + [alert_tap("preferences")]
    change = preferences + [alert_tap("pref-1")]
    replay("alert-switch-reverse", change + [alert_tap("pref-1")], "Low Stock Alerts · On",
           frame_ms=240, cadence=.15, video=True)
    replay("alert-cancel", change + ["Escape", alert_tap("notifications")], "Low Stock · Tea")
    replay("alert-stock", alerts + [alert_tap("alert-tab-2")], "Low Stock · Tea")
    replay("alert-orders", alerts + [alert_tap("alert-tab-3")], "No notifications")
    replay("alert-muted", change + [alert_tap("save-alerts"), alert_tap("notifications")], "No notifications")
    replay("alert-saved", preferences, "Low Stock Alerts · Off")
    owner_notifications = north + ["Tab"] * 5 + ["Enter"]
    replay("owner-alert", owner_notifications, "Low Stock · Tea")
    unread_tree = json.loads((output / "owner-alert-tree.json").read_text(encoding="utf8"))
    unread_key = next(e["key"] for e in unread_tree["elements"]
                      if (e.get("key") or "").startswith("alert-dismiss-"))
    for stage in motion_cases("last-alert", owner_notifications + [alert_tap(unread_key)],
                              "No notifications", "1366x900"):
        dismissed = json.loads((output / f"{stage}-tree.json").read_text(encoding="utf8"))
        assert all(e.get("key") != unread_key for e in dismissed["elements"]), stage
    replay("owner-read", owner_notifications + [alert_tap("read-all"), alert_tap("alert-tab-1")],
           "No notifications")
    replay("owner-read-history", owner_notifications, "Low Stock · Tea")
    tree = json.loads((output / "owner-read-history-tree.json").read_text(encoding="utf8"))
    dismiss = next(e["key"] for e in tree["elements"] if (e.get("key") or "").startswith("alert-dismiss-"))
    replay("owner-dismiss", owner_notifications + [alert_tap(dismiss)], "No notifications")
    for size in ("420x680", "1920x990"):
        for scale in (1, 1.25, 1.5):
            for theme in ("light", "dark"):
                suffix = f"{size}-{scale}-{theme}"
                for route, expected in (("analytics", "1 below reorder"), ("ai-insights", "low confidence"),
                                        ("tally-import", "Browse files")):
                    replay(f"{route}-{suffix}", north + [search, enter("/app/" + route), "Enter"],
                           expected, size=size, scale=scale, theme=theme)
                    if size == "420x680" and scale == 1:
                        name = {"analytics": "Show suppliers", "ai-insights": "Urgent only",
                                "tally-import": "Browse files"}[route]
                        x, _, width, _ = control_node(f"{route}-{suffix}", name)["bounds"]
                        assert x + width <= 404, (route, x, width)
                replay(f"notifications-{suffix}", preferences, "Low Stock Alerts · Off",
                       size=size, scale=scale, theme=theme)
    os.environ[home_var] = str(fresh)

# Match the hosted web component captures in logical pixels. Reuse the
# existing 100% workspace replay; all variants use the same North owner.
if "workspace" in groups:
    for width, height in ((420, 680), (1920, 990)):
        size = f"{width}x{height}"
        for theme in ("light", "dark"):
            for scale in (1, 1.25, 1.5):
                suffix = f"{theme}-{width}-{scale}"
                if scale != 1:
                    replay(f"rail-{suffix}", north + ["g", "p"], "Current page: Purchase Orders",
                           size=size, theme=theme, scale=scale)
                stage = f"palette-{suffix}"
                replay(stage, north + ["g", "p", search], "Export Items CSV",
                       size=size, theme=theme, scale=scale)
                with Image.open(output / f"{stage}.png") as image:
                    assert image.size == (round(width * scale), round(height * scale)), stage

if "commands" in groups:
    replay("journey-catalog", north + ["g", "p", search, enter("catalog"), "Enter"],
           "Workspace: Stock Catalog")
    replay("empty-box-failed", clerk + ["g", "c"], "Cannot load items.", frame_ms=140, outcome="catalog=failed")
    assert "No products found." not in (output / "empty-box-failed-tree.json").read_text(encoding="utf-8")
    replay("go-catalog", clerk + ["g", "c"], "Workspace: Stock Catalog")
    for chord, label in [("gd", "Dashboard"), ("gv", "Create Invoice"), ("gb", "Daybook"),
                         ("gs", "Suppliers"), ("gp", "Purchase Orders")]:
        replay(f"go-{chord}", clerk + ["g", "c", *chord], f"Workspace: {label}")
    for chord, label in [("ni", "New Item"), ("nv", "New Tax Invoice"), ("np", "New Purchase Order")]:
        replay(f"create-{chord}", clerk + list(chord), f"Requested: {label}")
    for action in ("New Supplier", "Export Items CSV"):
        replay(action.replace(" ", "-"), clerk + [search, enter(action), "Enter"], f"Requested: {action}")
    assert "focused" in control_states("create-np", "Find supplier")
    assert "focused" in control_states("Export-Items-CSV", "Absolute file path")
    assert "focused" in control_states("create-ni", "Item name")
    assert "focused" in control_states("New-Supplier", "Supplier name")
    supplier = clerk + [search, enter("New Supplier"), "Enter", enter("Mill"), "Tab", enter("123")]
    terms = supplier + ["Tab", enter("00123"), "Tab", enter("m@example.org"), "Tab", enter("North"),
                        "Tab", enter("Gate 2"), "Tab"]
    invalid = terms + [enter("-1")] + ["Tab"] * 4 + ["Enter"]
    for stage in motion_cases("invalid", invalid, "Enter zero or more whole days", "1080x900"):
        assert "focused" in control_node(stage, "record-6", "key")["states"], stage
    replay("supplier-negative", terms + [enter("-1")] + ["Tab"] * 4 + ["Enter"], "Enter zero or more whole days")
    replay("supplier-minimum", terms + ["Tab", "Tab", enter("-0.5"), "Tab", "Tab", "Enter"],
           "Use a nonnegative quantity", theme="dark", size="1024x768", scale=1.25)
    assert control_node("supplier-minimum", "record-8", "key")["value"] == "-0.5"
    replay("supplier-save", terms + [enter("0"), "Tab", enter("Net 30"), "Tab", "Tab", "Tab", "Enter"], "Edit Mill")
    assert control_node("supplier-negative", "Address")["value"] == "North"
    directory = clerk + ["g", "s"]
    replay("supplier-reopen", directory + ["Tab"] * 5 + ["Enter"], "Net 30", theme="light", size="1280x1150")
    assert control_node("supplier-reopen", "Lead time (days)")["value"] == "0"
    assert control_node("supplier-reopen", "Phone")["value"] == "00123"
    assert not control_node("supplier-reopen", "Minimum order quantity").get("value")
    replay("supplier-dismiss", directory + ["Tab"] * 5 + ["Enter", "Escape"], "Edit Mill")
    assert "focused" in control_states("supplier-dismiss", "Edit Mill")
    supplier_csv = root / "suppliers.csv"
    replay("supplier-export", directory + ["Tab", enter("Mill")] + ["Tab"] * 2 +
           [enter(str(supplier_csv)), "Tab", "Enter"], "Supplier CSV saved.")
    import csv
    with supplier_csv.open(encoding="utf-8", newline="") as stream:
        exported = list(csv.DictReader(stream))
    assert len(exported) == 1 and exported[0]["Phone"] == "00123" and exported[0]["Payment terms"] == "Net 30"
    replay("supplier-deactivate", directory + ["Tab"] * 6 + ["Enter"], "Supplier deactivated.")
    assert "Edit Mill" not in (output / "supplier-deactivate-tree.json").read_text(encoding="utf8")
    inactive = directory + ["Tab", "Tab", "Enter"]
    replay("supplier-inactive", inactive, "Reactivate supplier Mill")
    replay("supplier-reactivate", inactive + ["Tab"] * 3 + ["Enter"], "Edit Mill")
    # Create from the actual empty shelf, then exercise the same item's plan.
    # Isolate these mutations from the catalog and billing scripts below.
    with tempfile.TemporaryDirectory() as folder:
        os.environ[data_home] = str(shutil.copytree(fresh, Path(folder) / "shelf"))
        shelf = clerk + ["g", "c", "Enter", enter("NoMatchingPreset"), "Tab", "Enter"]
        linked = shelf + [enter("Shelf Tea")] + ["Tab"] * 21 + ["Enter", enter("Mill"),
                  "Tab", "Tab", "Enter", dict(type="tap", key="save")]
        replay("shelf-first", linked, "Edit Shelf Tea", size="1366x900", frame_ms=500, video=True)
        insights = north + [search, enter("/app/ai-insights"), "Enter"]
        replay("threshold-initial", insights, "Reorder at 10", size="1366x1080")
        tree = json.loads((output / "threshold-initial-tree.json").read_text(encoding="utf8"))
        target = next(e["key"][4:] for e in tree["elements"] if (e.get("key") or "").startswith("set-"))
        def plan_action(action):
            return dict(type="tap", key=f"{action}-{target}", hold=.01)
        replay("threshold-lead", insights + [dict(type="tap", key="lead"), enter("4"), plan_action("set")],
               "Apply point 0", size="1366x1080")
        apply = insights + [plan_action("apply")]
        replay("threshold-reverse", apply + [plan_action("undo")], "Reorder at 10",
               size="1366x1080", frame_ms=360, cadence=.15, video=True)
        replay("threshold-apply", apply, "Undo reorder change", size="1366x1080", frame_ms=150)
        replay("threshold-restart", insights + [plan_action("undo")], "Reorder at 10", size="1366x1080")
        replay("shelf-next", clerk + ["n", "i", enter("Second Tea"), dict(type="tap", key="save")],
               "Edit Second Tea", size="1366x900", frame_ms=420, video=True)
        os.environ[data_home] = str(fresh)
    goods = clerk + ["n", "i", enter("North Leaf")]
    for tabs, target in [(8, "Sale price"), (24, "Save item")]:
        stage = f"inventory-tab-{tabs}"
        replay(stage, goods + ["Tab"] * tabs, target, size="420x680")
        assert "focused" in control_states(stage, target), target
    replay("tracked-save", goods + ["Tab"] * 12 + ["End", "Backspace", enter("12")] + ["Tab"] * 12 + ["Enter"],
           "Edit North Leaf", frame_ms=500, video=True)
    with tempfile.TemporaryDirectory() as folder:
        os.environ[data_home] = str(shutil.copytree(fresh, Path(folder) / "data"))
        replay("empty-box-stock", clerk + ["g", "c"], "Archive item North Leaf", size="1440x990")
        archive = control_node("empty-box-stock", "Archive item North Leaf")["key"]
        replay("empty-box-return", clerk + ["g", "c", dict(type="tap", key=archive, hold=.01)],
               "No products found.", size="1440x990", frame_ms=600, video=True)
        os.environ[data_home] = str(fresh)
    service = clerk + ["n", "i", enter("Dispatch"), "Tab", "Enter", "Enter"]
    replay("service-editor", service, "SAC", size="420x680", theme="dark")
    replay("service-save", service + ["Tab"] * 22 + ["Enter"], "Edit Dispatch", frame_ms=450, video=True)
    replay("inventory-reopen", clerk + ["g", "c"], "Edit North Leaf")
    # Same keys as the web fixture. Keep reads independent of the order of screenshots.
    comparisons = [
        ("directory", clerk + ["g", "s"], "Edit Mill"),
        ("supplier", clerk + [search, enter("New Supplier"), "Enter"], "Supplier name"),
        ("catalog", clerk + ["g", "c"], "Edit North Leaf"),
        ("tracked", clerk + ["n", "i"], "Opening quantity"),
        ("untracked", clerk + ["n", "i", "Tab", "Enter"], "Type: Untracked"),
        ("service", clerk + ["n", "i", "Tab", "Enter", "Enter"], "SAC"),
    ]
    for width, height in [(420, 680), (1920, 990)]:
        for theme in ("light", "dark"):
            for scale in (1, 1.25, 1.5):
                for state, keys, expected in comparisons:
                    stage = f"compare-{state}-{theme}-{width}-{scale}"
                    replay(stage, keys, expected, size=f"{width}x{height}", theme=theme, scale=scale)
                    with Image.open(output / f"{stage}.png") as img:
                        assert img.size == (round(width*scale), round(height*scale)), stage
                        assert img.convert("RGB").getcolors(8) is None, stage
                    control_node(stage, expected)
                    if state in ("directory", "catalog"):
                        tree = json.loads((output / f"{stage}-tree.json").read_text(encoding="utf-8"))
                        captions = [e.get("text", "") for e in tree["elements"] if e.get("role") == "text"]
                        prompt = "Search suppliers" if state == "directory" else "Search stock"
                        if state == "catalog":
                            assert control_node(stage, "inventory-search", "key")["name"] == prompt, stage
                        else:
                            assert prompt in captions, stage
                        add = "Add supplier" if state == "directory" else "Add Item"
                        assert "focused" in control_states(stage, add), stage
                        if state == "catalog":
                            assert any("12  ·  In stock" in t or "12  ·  Low stock" in t for t in captions), stage
                            assert sum("₹0.00" in t for t in captions) >= 2, stage
                            assert not any("·  ·" in t for t in captions), stage
                    if state in ("supplier", "tracked", "service", "untracked"):
                        focus = {"supplier": "Supplier name", "tracked": "Item name",
                                 "service": "Type: Service", "untracked": "Type: Untracked"}[state]
                        assert "focused" in control_states(stage, focus), stage
                        control_node(stage, "Save" if state == "supplier" else "Save item")
                        control_node(stage, "Cancel")
    replay("inventory-invalid", clerk + ["n","i"] + ["Tab"]*24 + ["Enter"], "Enter a name.")
    replay("supplier-long", supplier + [enter("contact " * 20)], "Supplier name")
    assert "focused" in control_states("create-nv", "Find customer")
    assert "focused" in control_states("Export-Items-CSV", "Absolute file path")
    exchange = clerk + [search, enter("Export Items CSV"), "Enter"]
    csv_path = root / "catalog.csv"
    for stage in motion_cases("sort", exchange + ["Tab"] * 3 + ["Enter"],
                              "Name Z–A", "1500x900"):
        assert "focused" in control_node(stage, "sort", "key")["states"], stage
    proof = root / "motion-catalog.csv"
    for stage in motion_cases("export", exchange + [enter(str(proof)), "Tab", "Enter"],
                              "Catalog exported.", "1080x900"):
        assert "North Leaf" in proof.read_text(encoding="utf-8"), stage
        proof.unlink()
    replay("export-invalid", exchange + [enter("relative.csv"), "Tab", "Enter"],
           "Enter a local absolute path", size="1080x900", frame_ms=120)
    assert "Catalog exported." not in (output / "export-invalid-tree.json").read_text(encoding="utf8")
    replay("csv-export", exchange + [enter(str(csv_path)), "Tab", "Enter"], "Catalog exported.")
    assert "North Leaf" in csv_path.read_text(encoding="utf-8")
    replay("csv-import", exchange + [enter(str(csv_path)), "Tab", "Tab", "Enter"], "Saved North Leaf")
    # From the file path through Export, Import, Sort, the three catalog filters and four service actions.
    stock = exchange + ["Tab"] * 11
    movements = stock + ["Enter", "Tab", "Enter", dict(type="tap", key="show-adjust")]
    for mode in ("1", "2", "3", "4", "off", "reduced"):
        with tempfile.TemporaryDirectory() as folder:
            copy = shutil.copytree(fresh, Path(folder) / "stock")
            os.environ[data_home] = str(copy)
            if mode.isdigit():
                (copy / "Shoppi/motion-speed").write_text(mode)
            elif mode == "off":
                (copy / "Shoppi/motion-off").write_bytes(b"off")
            stage = f"depletion-{mode}"
            replay(stage, movements + [enter("-12"), "Tab", "Enter"], "On hand 0",
                   size="900x900", frame_ms=450, video=True, reduced=mode == "reduced")
            assert "Previous stock 12" in (output / f"{stage}-tree.json").read_text(encoding="utf8")
            replay(f"restored-{mode}", movements + [enter("4"), "Tab", "Enter"], "On hand 4",
                   size="900x900", frame_ms=460, video=mode in ("1", "4"), reduced=mode == "reduced")
            if mode == "1":
                replay("stock-reduce", movements + [enter("-1"), "Tab", "Enter"], "On hand 3",
                       size="900x900", frame_ms=360, video=True)
                replay("stock-marker", movements + [enter("5"), "Tab", "Tab", enter("Count"), "Tab", "Enter"],
                       "Next stock 8", size="900x900", frame_ms=360, video=True)
            os.environ[data_home] = str(fresh)
    from synthetic.motion import sample_motion
    sample_motion(replay, fresh, "stock", movements + [enter("3"), "Tab", "Enter"], "On hand 15")
    replay("stock-quick", movements + [enter("3"), "Tab", "Enter"], "On hand 15", frame_ms=420, video=True)
    selected = stock + ["Tab", "Enter"]
    preview = selected + [enter("11.20"), "Tab", "Enter"]
    replay("bulk-preview", preview, "Apply selected prices")
    replay("bulk-apply", preview + ["Tab", "Enter"], "Saved · North Leaf")
    label_path = root / "labels.html"
    replay("print-labels", selected + ["Tab", "Tab", enter(str(label_path)), "Tab", "Tab", "Tab", "Enter"],
           "Open the saved HTML", frame_ms=410, video=True)
    for stage in ("csv-export", "csv-import", "print-labels", "bulk-apply"):
        anchor = control_node(stage, "Show: Active")
        _, y, _, height = anchor["bounds"]
        assert "focused" in anchor["states"] and 72 <= y and y + height <= 600, stage
    import re
    import zxingcpp
    from PIL import ImageDraw
    label = label_path.read_text(encoding="utf-8")
    width = int(re.search(r"viewBox='0 0 (\d+) 60'", label).group(1))
    raster = Image.new("L", (width * 3, 180), "white")
    draw = ImageDraw.Draw(raster)
    for x in re.findall(r"<rect x='(\d+)'", label):
        draw.rectangle((int(x) * 3, 0, int(x) * 3 + 2, 179), fill="black")
    barcode = zxingcpp.read_barcode(raster)
    assert barcode and f"</svg>{barcode.text}</article>" in label
    with tempfile.TemporaryDirectory() as folder:
        home = "LOCALAPPDATA" if windows else "XDG_DATA_HOME"
        os.environ[home] = str(shutil.copytree(fresh, Path(folder) / "data"))
        purchase = clerk + ["n", "p", enter("Mill"), "Tab", "Enter", enter(barcode.text), "Enter"]
        replay("order-scan", purchase, "Quantity for North Leaf", size="900x900", frame_ms=300, video=True)
        assert "focused" in control_states("order-scan", "Search or scan item")
        date_picker = purchase + [dict(type="tap", key="po-date"), enter("2028-02-01"),
                                  dict(type="tap", key="calendar-2")]
        replay("order-calendar", date_picker + [dict(type="tap", key="day-29")], "Expected date", size="900x1100", frame_ms=360, video=True)
        assert control_node("order-calendar", "po-date", "key")["value"] == "29-02-2028"
        replay("order-invalid", purchase + [dict(type="tap", key="qty-0"), "End", "Backspace", enter("0"),
               dict(type="tap", key="submit-order")], "Quantity must be a positive whole number.", size="900x1100")
        assert "focused" in control_states("order-invalid", "Quantity for North Leaf")
        replay("order-cancel", purchase + ["Escape"], "No purchase orders created")
        submit = purchase + [enter(barcode.text), "Enter", dict(type="tap",key="po-notes"), enter("Dock 3"), dict(type="tap",key="submit-order")]
        changed = purchase + [{"type": "tap", "key": "po-date"}, enter("2027-02-01"),
                              {"type": "tap", "key": "change-party"}, enter("Second mill"),
                              {"type": "tap", "key": "po-new-supplier"}]
        replay("order-inline-cancel", changed + ["Escape"], "Find supplier", size="900x1100")
        assert "focused" in control_states("order-inline-cancel", "Find supplier")
        replay("order-inline-save", changed + ["Tab"] * 9 + ["Enter"], "Quantity for North Leaf", size="900x1100")
        assert control_node("order-inline-save", "po-date", "key")["value"] == "2027-02-01"
        assert "focused" in control_states("order-inline-save", "Search or scan item")
        new_item = purchase + [dict(type="tap",key="po-item")]
        replay("order-inline-item", new_item + [enter("Green tea")] + ["Tab"] * 24 + ["Enter"],
               "Quantity for Green tea", size="900x1200")
        assert "Quantity for North Leaf" in (output / "order-inline-item-tree.json").read_text(encoding="utf8")
        replay("order-submit", submit, "North Leaf · 2 ×", size="900x900", frame_ms=420, video=True)
        order_list = clerk + ["n", "p", "Escape"]
        open_order = dict(type="tap", key="open-PO/1")
        detail_po = order_list + [open_order]
        with tempfile.TemporaryDirectory() as cancel_copy:
            original = os.environ[home]
            os.environ[home] = str(shutil.copytree(original, Path(cancel_copy) / "orders"))
            cancel = detail_po + [dict(type="tap", key="cancel-order")]
            replay("order-dismiss-cancel", cancel + ["Escape"], "Mill · Submitted", size="900x900")
            replay("order-confirm-cancel", cancel + [dict(type="tap", key="confirm-cancel")],
                   "Mill · Cancelled", size="900x900", frame_ms=300, video=True)
            replay("order-cancel-persisted", detail_po, "Mill · Cancelled", size="900x900")
            os.environ[home] = original
        filtered = order_list + [dict(type="tap", key="po-search"), enter("PO/1"),
                                 dict(type="tap", key="po-status-0"),
                                 dict(type="tap", key="filter-party"), "Tab", "Tab", "Enter"]
        status_tap = dict(type="tap", key="po-status-0", hold=.01)
        controls = order_list + [status_tap, status_tap, dict(type="tap", key="filter-party"), "Escape"]
        for stage in motion_cases("order-controls", controls, "PO/1", "900x1100"):
            assert "focused" in control_node(stage, "filter-party", "key")["states"], stage
            assert "unselected" in control_node(stage, "po-status-0", "key")["name"], stage
        replay("order-filter-return", filtered + [open_order, "Enter"], "Supplier · Mill", size="900x1100")
        assert control_node("order-filter-return", "po-search", "key")["value"] == "PO/1"
        no_matches = filtered + [dict(type="tap", key="po-status-0"), dict(type="tap", key="po-status-1")]
        replay("order-empty", no_matches, "No purchase orders match these filters", size="900x1100")
        replay("order-clear", no_matches + [dict(type="tap", key="clear-orders")], "PO/1 · Mill", size="900x1100")
        replay("order-preview", detail_po + ["Tab", "Enter"], "Purchase order · PO/1", size="900x900")
        from synthetic.delivery import deliver
        deliver(replay, "order-pdf", detail_po + ["Tab", "Enter"], ["PO/1", "Mill"])
        assert "Dock 3" in (output / "order-submit-tree.json").read_text(encoding="utf8")
        edit = detail_po + ["Tab"] * 3 + ["Enter", dict(type="tap", key="po-date"),
                                          enter("2020-01-01"), dict(type="tap", key="qty-0"), "End",
                                          "Backspace", enter("5"), "Tab", "End"] + ["Backspace"] * 4
        replay("order-edit", edit + [enter("80"), dict(type="tap", key="submit-order")], "5 × ₹80.00", size="900x900")
        replay("dashboard-overdue", clerk + [{"type": "tap", "key": "late-PO/1"}], "Expected 2020-01-01", size="1440x990")
        receive = detail_po + ["Tab", "Tab", "Enter"]
        replay("admin-order", north + detail_po[len(clerk):], "Receive delivery", size="900x1100")
        replay("order-receive", receive, "Record delivery", size="900x900")
        sample_motion(replay, Path(os.environ[home]), "delivery", receive + ["Tab", "Tab", "Enter"],
                      "Mill · Received")
        replay("order-partial", receive + ["End", "Backspace", enter("2"), "Tab", "Tab", "Enter"],
               "₹160.00", size="900x900", frame_ms=600, video=True)
        replay("order-complete", receive + ["Tab", "Tab", "Enter"], "Mill · Received", size="900x900", frame_ms=600, video=True)
        compact_order = order_list + [dict(type="wheel", x=220, y=420, dy=-1200, precise=True), open_order]
        replay("order-reopen", compact_order, "Received 5", size="420x680", theme="dark")
        replay("supplier-deliveries", directory + ["Tab"] * 7 + ["Enter"], "Purchases ₹400.00", size="900x1100")
        assert "PO/1/R2" in (output / "supplier-deliveries-tree.json").read_text(encoding="utf8")
        replay("dashboard-delivery", clerk, "PO/1/R2", size="900x900")
        replay("dashboard-order", clerk + [{"type": "tap", "key": "activity-0"}], "Received 5", size="1440x990")
        replay("dashboard-add-return", clerk + [{"type": "tap", "key": "quick-add"}, "Escape"],
               "Workspace: Dashboard", size="1440x1500")
        assert "focused" in control_states("dashboard-add-return", "New item")
        replay("dashboard-stock", clerk + [{"type": "tap", "key": "metric-1"}],
               "North Leaf · On hand 20", size="1440x990")
        replay("dashboard-tour", clerk + [{"type": "tap", "key": "dashboard-tour"}],
               "Skip tour", size="1440x1500")
        os.environ[home] = str(fresh)
    with tempfile.TemporaryDirectory() as catalog_copy:
        os.environ[home] = str(shutil.copytree(fresh, Path(catalog_copy) / "data"))
        pick_tv = clerk + ["g", "c", "Enter", enter("Television"), "Tab", "Enter"]
        tv = pick_tv + [enter("North TV"), "Tab", enter("TEST-TV-42")]
        invalid = tv + [dict(type="tap", key="save")]
        replay("tv-invalid", invalid, "Enter a model", size="1366x768")
        assert control_node("tv-invalid", "Item name")["value"] == "North TV"
        assert "focused" in control_states("tv-invalid", "Model")
        save_tv = invalid + [enter("Leaf42"), "Tab", "Tab", enter("42"),
                             "Tab", "Enter", "Tab", "Tab", "Enter",
                             "Tab", "Enter", "Tab", "Tab", "Enter", dict(type="tap", key="save")]
        replay("tv-saved", save_tv, "Saved to local books.", size="1366x768")
        find_tv = clerk + ["g", "c", "Tab", enter("TEST-TV-42")]
        replay("tv-reopen", find_tv + ["Tab"]*9 + ["Enter"], "Resolution: 4K", size="1366x768")
        tv_tree = (output / "tv-reopen-tree.json").read_text(encoding="utf-8")
        assert all(v in tv_tree for v in ("8528", "Size (in): 42", "Display: OLED", "Leaf42"))
        os.environ[home] = str(fresh)
    previous = dict(type="key", name="Tab", shift=True)
    invoice = clerk + ["n", "v", dict(type="tap", key="bill-0")]
    customer = invoice + [enter("Mira"), "Tab", "Enter", "Tab", enter("001"), "Tab", enter("Hill")]
    replay("buyer-inline", customer + ["Tab", "Tab", "Enter"], "Product, model or barcode")
    assert "focused" in control_states("buyer-inline", "Product, model or barcode")
    replay("draft-offer", clerk, "Unfinished invoice")
    assert "focused" in control_states("draft-offer", "Resume")
    assert "Mira" not in (output / "draft-offer-tree.json").read_text(encoding="utf-8")
    replay("draft-discard", clerk + ["Tab", "Enter"], "Workspace: Dashboard")
    replay("buyer-search", clerk + [search, enter("customers"), "Enter", enter("mra")], "Edit Mira")
    profile = clerk + [search, enter("customers"), "Enter", enter("mra"), "Tab", "Tab", "Enter"]
    replay("profile-invalid", profile + ["Tab"] * 3 + [enter("bad")] + ["Tab"] * 5 + ["Enter"],
           "Enter an email", size="900x1200")
    assert control_node("profile-invalid", "Village or city")["value"] == "Hill"
    goods_line = invoice + ["Tab"] * 13 + [enter("North Leaf")]
    nested = goods_line + [previous, "Enter", enter("Unfinished")] + ["Tab"] * 20 + ["Enter"]
    replay("nested-lookup", nested + ["Escape"], "Unfinished")
    assert "focused" in control_states("nested-lookup", "Look up HSN / SAC")
    replay("lookup-discard", clerk + ["Tab", "Enter"], "Workspace: Dashboard")
    replay("nested-item", nested + ["Escape", "Escape"], "North Leaf")
    for stage in ("nested-item", "buyer-inline"):
        product = control_node(stage, "Product, model or barcode")
        _, y, _, height = product["bounds"]
        assert "focused" in product["states"] and 72 <= y and y + height <= 600, (stage, product)
    replay("item-discard", clerk + ["Tab", "Enter"], "Workspace: Dashboard")
    discounted = goods_line + [dict(type="tap", key="bill-5"), enter("10"),
                               dict(type="tap", key="add-line")]
    for stage in motion_cases("discount", discounted, "Discount 10.00%", "1440x1100"):
        assert "focused" in control_states(stage, "Product, model or barcode"), stage
        data = (output / f"{stage}-tree.json").read_text(encoding="utf-8")
        assert "1. North Leaf" in data and "Taxable ₹10.08" in data, stage
    with tempfile.TemporaryDirectory() as folder:
        source = os.environ[data_home]
        try:
            os.environ[data_home] = str(shutil.copytree(source, Path(folder) / "bill"))
            replay("discount-mid", discounted, "Taxable ₹10.08", size="1440x1100", frame_ms=90)
            assert "focused" in control_states("discount-mid", "Product, model or barcode")
        finally:
            os.environ[data_home] = source
    mixed = goods_line + ["Enter", enter("Dispatch")] + ["Tab"] * 4
    cases = [
        ("bulk", preview, "Apply selected prices"),
        ("stock", movements + [enter("3")], "Quick Entry"),
        ("exchange", exchange, "Absolute file path"),
        ("buyer", clerk + [search, enter("customers"), "Enter", enter("mra")], "Edit Mira"),
        ("invoice", invoice, "Find customer"),
        ("lines", mixed + [enter("Setup"), "Enter"], "2. Dispatch"),
    ]
    for state, keys, expected in cases:
        for width, height in [(420, 680), (1920, 990)]:
            for theme in ("light", "dark"):
                for scale in (1, 1.25, 1.5):
                    stage = f"review-{state}-{theme}-{width}-{scale}"
                    with tempfile.TemporaryDirectory() as folder:
                        os.environ[data_home] = str(shutil.copytree(fresh, Path(folder) / "data"))
                        replay(stage, keys, expected, size=f"{width}x{height}", theme=theme, scale=scale)
                        os.environ[data_home] = str(fresh)
    replay("mixed-draft", mixed + [enter("Setup"), "Enter"], "2. Dispatch", size="1920x990")
    assert "1. North Leaf" in (output / "mixed-draft-tree.json").read_text(encoding="utf-8")
    replay("draft-resume", clerk + ["Enter"], "2. Dispatch", size="1920x990")
    resumed = (output / "draft-resume-tree.json").read_text(encoding="utf-8")
    assert all(label in resumed for label in ("1. North Leaf", "Setup", "Taxable", "CGST", "Place of supply", "Post invoice"))
    assert "focused" in control_states("draft-resume", "Product, model or barcode")
    review_paid = clerk + ["Enter"] + ["Tab"] * 13
    replay("review-paid", review_paid, "Total ₹11.00 · Paid", size="900x900")
    assert "focused" in control_states("review-paid", "Post invoice")
    with tempfile.TemporaryDirectory() as folder:
        os.environ[data_home] = str(shutil.copytree(fresh, Path(folder) / "data"))
        replay("post-print", review_paid + [previous, "Enter"], "Received ₹11.00",
               size="900x900", frame_ms=175, video=True)
        replay("post-print-history", clerk + ["g", "v", "Tab"], "North Leaf")
        os.environ[data_home] = str(fresh)
    for mode in ("normal", "off", "reduced"):
        for ms in (180, 520):
            with tempfile.TemporaryDirectory() as folder:
                copy = Path(shutil.copytree(fresh, Path(folder) / "data"))
                os.environ[data_home] = str(copy)
                if mode == "off":
                    (copy / "Shoppi/motion-off").write_bytes(b"off")
                stage = f"saved-{mode}-{ms}"
                replay(stage, review_paid + ["Enter"], "Posted INV/", frame_ms=ms,
                       reduced=mode == "reduced", video=ms == 520, size="900x900")
                assert "focused" in control_states(stage, "Start New Invoice")
                os.environ[data_home] = str(fresh)
    with tempfile.TemporaryDirectory() as folder:
        os.environ[data_home] = str(shutil.copytree(fresh, Path(folder) / "data"))
        replay("saved-failed", review_paid + ["Enter"], "Save failed. Retry after checking storage.",
               size="900x900", frame_ms=180, outcome="save=failed")
        assert "Posted INV/" not in (output / "saved-failed-tree.json").read_text(encoding="utf-8")
        replay("saved-rapid", review_paid + ["Enter", "Enter"], "Signed in to local books",
               rapid=2, frame_ms=550, size="900x900", video=True)
        assert "focused" in control_states("saved-rapid", "Scan or enter barcode / model / SKU")
        assert "Posted INV/" not in (output / "saved-rapid-tree.json").read_text(encoding="utf-8")
        replay("saved-count", clerk + ["g", "v"], "of 1 invoices", size="900x900")
        os.environ[data_home] = str(fresh)
    replay("post-paid", review_paid + ["Enter"], "Posted INV/")
    replay("posted-reopen", clerk, "Workspace: Dashboard")
    recent_sale = clerk + [{"type": "tap", "key": "activity-0"}]
    replay("dashboard-sale", recent_sale, "Saved invoice INV/", size="1440x990")
    replay("dashboard-sale-back", recent_sale + ["g", "d"], "Workspace: Dashboard", size="1440x990")
    history = clerk + ["g", "v", "Tab"]
    replay("invoice-history", history, "North Leaf", size="900x900")
    assert "focused" in control_states("invoice-history", "Search invoices")
    detail = history + [enter("North Leaf"), "Tab", "Tab", "Tab", "Enter"]
    replay("later-line", history + [enter("Dispatch")], "of 1 invoices", size="900x900")
    replay("invoice-detail", detail, "2. Dispatch", size="900x900")
    saved = (output / "invoice-detail-tree.json").read_text(encoding="utf-8")
    assert "Setup" in saved and "Post invoice" not in saved and "Delete invoice" not in saved
    assert "focused" in control_states("invoice-detail", "Back to history")
    copy_number = dict(type="tap", key="copy-invoice", hold=.01)
    def copy_replay(stage, ms, accepted=True, video=False):
        replay(stage, detail + [copy_number],
               "Invoice number copied." if accepted else "Could not copy invoice number.",
               outcome="copy=accepted" if accepted else "copy=denied",
               size="1080x900", frame_ms=ms, video=video)

    copy_replay("copy-success", 340, video=True)
    copy_replay("copy-mid", 130)
    copy_replay("copy-denied", 130, accepted=False)
    replay("copy-key", detail + ["Tab", "Tab", "Enter"], "Invoice number copied.",
           size="900x900", frame_ms=130, reduced=True, theme="dark", video=True, outcome="copy=accepted")
    with tempfile.TemporaryDirectory() as folder:
        copy = Path(shutil.copytree(fresh, Path(folder) / "data"))
        os.environ[data_home] = str(copy)
        (copy / "Shoppi/motion-off").write_bytes(b"off")
        copy_replay("copy-off", 130, video=True)
        os.environ[data_home] = str(fresh)
    from synthetic.motion import button_ink, glyph_changed
    settled = button_ink(output, "copy-success", "copy-invoice", 20)
    for stage in ("copy-mid", "copy-denied", "copy-off"):
        frame = button_ink(output, stage, "copy-invoice", 20)
        assert glyph_changed(frame, settled) == (stage == "copy-mid"), stage
    preview = detail + ["Tab", "Enter"]
    replay("invoice-preview", preview, "Amount in words", size="900x900")
    assert "focused" in control_states("invoice-preview", "Close preview")
    replay("invoice-roll", preview + ["Tab"] * 3 + ["Enter"], "Received ₹11.00", size="900x900")
    replay("invoice-roll-reopen", preview, "55 mm · selected", size="900x900")
    queue = preview + ["Tab"] * 8 + [enter("Virtual Roll"), "Tab", "Enter"]
    replay("thermal-configure", queue, "Printer saved on this PC.", size="900x900")
    replay("thermal-reopen", preview, "Print directly · Virtual Roll · 55 mm", size="900x900")
    from synthetic.delivery import close_busy, deliver
    invoice_number = re.search(r"INV/[\w/-]+", saved).group()
    for kind in ("pdf", "roll"):
        close_busy(replay, output, control_node, preview, kind)
        deliver(replay, "invoice-" + kind + "-delivered", preview,
                [invoice_number, "North Leaf", "Dispatch", "Setup", "Received 11.00"], kind)
    replay("invoice-print-cancel", preview + ["Escape"], "Saved invoice INV/", size="900x900")
    scan = invoice + ["Tab"] * 11 + [enter(barcode.text), "Enter", "Tab", "Tab", "Enter"]
    with tempfile.TemporaryDirectory() as folder:
        os.environ[data_home] = str(shutil.copytree(fresh, Path(folder) / "data"))
        replay("saved-rejected", invoice + [
            dict(type="wheel", x=500, y=500, dy=-16000, precise=True),
            dict(type="tap", key="post-sale")],
               "Add a line first.", size="1080x900", frame_ms=180)
        assert "Posted INV/" not in (output / "saved-rejected-tree.json").read_text(encoding="utf-8")
        os.environ[data_home] = str(fresh)
    for mode in ("normal", "off", "reduced"):
        for ms in (65, 350):
            with tempfile.TemporaryDirectory() as folder:
                copy = Path(shutil.copytree(fresh, Path(folder) / "data"))
                os.environ[data_home] = str(copy)
                if mode == "off":
                    (copy / "Shoppi/motion-off").write_bytes(b"off")
                stage = f"quantity-{mode}-{ms}"
                scans = invoice + ["Tab"] * 11 + [enter(barcode.text), "Enter"] * 3
                replay(stage, scans, "2. North Leaf", size="1080x900", frame_ms=ms,
                       rapid=4, reduced=mode == "reduced", video=ms == 350)
                assert "focused" in control_states(stage, "Scan or enter barcode / model / SKU")
                assert control_node(stage, "Item quantity 3")
                os.environ[data_home] = str(fresh)
        # Use the settled bounds for both images. A transformed accessibility
        # rectangle alone doesn't establish that the renderer moved the digit.
        settled = f"quantity-{mode}-350"
        x, y, w, h = control_node(settled, "Item quantity 3")["bounds"]
        bounds = tuple(round(v) for v in (x, y, x + w, y + h))
        with Image.open(output / f"quantity-{mode}-65.png") as early, \
             Image.open(output / f"{settled}.png") as final:
            assert glyph_changed(early.crop(bounds), final.crop(bounds)) == (mode == "normal"), mode
    dense = invoice + ["Tab"] * 11 + [enter(barcode.text), "Enter"] * 31
    dense += [dict(type="wheel", x=540, y=530, dy=dy, precise=True) for dy in (2400, -1200, -1200)]
    sample_motion(replay, fresh, "dense", dense, "30. North Leaf", rapid=65)
    replay("scan-label", scan, "1. North Leaf", size="900x900")
    assert "focused" in control_states("scan-label", "Product, model or barcode")
    replay("scan-discard", clerk + ["Tab", "Enter"], "Workspace: Dashboard")
    serial = goods_line + ["Tab", "Enter", "End", "Backspace", enter("2")] + [previous] * 3
    for result, expected in (("accepted", "USB-001"), ("denied", "Camera unavailable"),
                             ("cancelled", "Selection cancelled")):
        with tempfile.TemporaryDirectory() as folder:
            os.environ[data_home] = str(shutil.copytree(fresh, Path(folder) / "camera"))
            camera = serial + [dict(type="tap", key="serial-options"), dict(type="tap", key="camera-serial")]
            stage = f"serial-camera-{result}"
            replay(stage, camera, expected, size="1080x1500", frame_ms=300,
                   outcome=f"camera={result}", video=result == "accepted")
            assert bool(control_node(stage, "bill-10", "key").get("value")) == (result == "accepted")
            os.environ[data_home] = str(fresh)
    serial += [enter("USB-001"), "Enter"]
    with tempfile.TemporaryDirectory() as folder:
        os.environ[data_home] = str(shutil.copytree(fresh, Path(folder) / "data"))
        replay("next-serial", serial, "USB-001,", size="900x900")
        assert "focused" in control_states("next-serial", "Serial numbers for next line (comma separated)")
        os.environ[data_home] = str(fresh)
    serial += [enter("USB-002"), "Enter"]
    replay("scan-serial", serial, "Serials: USB-001, USB-002", size="900x900")
    assert "focused" in control_states("scan-serial", "Product, model or barcode")
    replay("serial-discard", clerk + ["Tab", "Enter"], "Workspace: Dashboard")
    with tempfile.TemporaryDirectory() as folder:
        os.environ[data_home] = str(shutil.copytree(fresh, Path(folder) / "data"))
        account = [search, enter("customers"), "Enter", enter("mra")] + ["Tab"] * 3 + ["Enter"]
        replay("opening-editor", north + account, "Save opening debt", size="900x900")
        assert "focused" in control_states("opening-editor", "Payment amount (₹)")
        replay("opening-saved", north + account + ["Tab"] * 7 + [enter("100"), "Tab", "Tab", enter("Prior year"), "Tab", "Enter"],
               "Opening due ₹100.00", size="900x900")
        with tempfile.TemporaryDirectory() as receipts:
            os.environ[data_home] = str(shutil.copytree(Path(folder) / "data", Path(receipts) / "copy"))
            mode = invoice + [dict(type="tap", key="mode-receipt")]
            replay("receipt-empty", mode, "Record Customer Receipt", size="1366x768")
            assert "disabled" in control_states("receipt-empty", "Record payment")
            lookup = mode + [enter("Mira"), "Tab", "Enter"]
            replay("receipt-invalid", lookup + [enter("101")], "outstanding balance", size="1366x768")
            assert "disabled" in control_states("receipt-invalid", "Preview payment")
            valid = lookup + [enter("50")] + ["Tab"]*6 + ["Enter", "Tab", "Enter"]
            with tempfile.TemporaryDirectory() as roll_copy:
                original = os.environ[data_home]
                os.environ[data_home] = str(shutil.copytree(original, Path(roll_copy) / "data"))
                confirm = ["Tab"] * 6 + ["Enter", "Tab", "Enter"]
                replay("receipt-reformat", lookup + [enter("10")] + confirm, "Remaining due ₹90.00",
                       size="1366x768", frame_ms=130)
                replay("receipt-roll", lookup + [enter("40")] + confirm, "Remaining due ₹50.00",
                       size="1366x768", frame_ms=430, video=True)
                replay("receipt-roll-reopen", clerk + account, "Due ₹50.00")
                os.environ[data_home] = original
            replay("receipt-once", valid, "Saved RCPT/", size="1366x768", frame_ms=420, video=True)
            replay("receipt-in-customers", clerk + account, "Due ₹50.00")
            dedicated = clerk + [search, enter("/app/ledgers"), "Enter", enter("Mira"),
                                 "Tab", "Enter", "Tab", "Tab", "Enter"]
            replay("receipt-in-ledgers", dedicated, "TOTAL DEBT     ₹50.00")
            replay("receipt-settled", valid, "Remaining due ₹0.00", size="1366x768", frame_ms=420, video=True)
            replay("receipt-settled-reopen", clerk + account, "Due ₹0.00")
            os.environ[data_home] = str(Path(folder) / "data")
        payment = clerk + account + [enter("50"), "Tab", "Tab", enter("Deposit")]
        replay("inventor-payment", payment, "Preview payment", size="900x900")
        assert "Save opening debt" not in (output / "inventor-payment-tree.json").read_text(encoding="utf-8")
        preview_payment = payment + ["Tab"] * 4 + ["Enter"]
        replay("payment-preview", preview_payment, "Opening debt · Apply ₹50.00", size="900x900")
        assert "focused" in control_states("payment-preview", "Edit payment")
        with tempfile.TemporaryDirectory() as copy:
            os.environ[data_home] = str(shutil.copytree(Path(folder) / "data", Path(copy) / "data"))
            replay("payment-save-print", preview_payment + ["Tab", "Tab", "Enter"], "Received ₹50.00", size="900x900")
            os.environ[data_home] = str(shutil.copytree(Path(folder) / "data", Path(copy) / "receipt-pdf"))
            deliver(replay, "payment-receipt-pdf", preview_payment + ["Tab", "Tab", "Enter"],
                    ["RCPT/", "Deposit", "Received 50.00"])
            replay("statement-after-payment", clerk + account, "Due ₹50.00", size="900x900")
            os.environ[data_home] = str(shutil.copytree(Path(folder) / "data", Path(copy) / "statement"))
            replay("payment-save-statement", preview_payment + ["Tab"] * 3 + ["Enter"], "Total due ₹50.00", size="900x900")
            os.environ[data_home] = str(shutil.copytree(Path(folder) / "data", Path(copy) / "statement-pdf"))
            deliver(replay, "payment-statement-pdf", preview_payment + ["Tab"] * 3 + ["Enter"],
                    ["Opening debt", "100.00", "50.00", "Total due 50.00"], "statement")
            os.environ[data_home] = str(Path(folder) / "data")
        sample_motion(replay, Path(folder) / "data", "receipt", preview_payment + ["Tab", "Enter"],
                      "Saved RCPT/")
        replay("payment-saved", preview_payment + ["Tab", "Enter"], "Saved RCPT/", size="900x900")
        replay("payment-reopen", clerk + account, "Due ₹50.00", size="900x900")
        ledger = [search, enter("customers"), "Enter", enter("mra")] + ["Tab"] * 4 + ["Enter"]
        replay("ledger-clerk", clerk + ledger, "Opening debt · ₹50.00", size="900x900")
        assert "Reverse RCPT" not in (output / "ledger-clerk-tree.json").read_text(encoding="utf-8")
        daybook = clerk + [search, enter("daybook"), "Enter", enter("Deposit")]
        replay("daybook-search", daybook, "Credit ₹50.00", size="900x900")
        assert "focused" in control_states("daybook-search", "Search Daybook")
        for tabs, label in [(2, "This month"), (4, "All dates"), (8, "Receipt")]:
            stage = "daybook-" + label.replace(" ", "-")
            replay(stage, daybook + ["Tab"] * tabs + ["Enter"], "Credit ₹50.00", size="900x900")
            control_node(stage, label + " ✓")
        custom = daybook + ["Tab"] * 3 + ["Enter", enter("2020-01-01"), "Tab"]
        replay("daybook-custom", custom + [enter("2099-12-31")], "Credit ₹50.00", size="900x900")
        replay("daybook-invalid", custom + [enter("2019-01-01")], "Check both dates", size="900x900")
        export = daybook + ["Tab"] * 12 + ["Enter"]
        replay("daybook-preview", export, "Vouchers · 1", size="900x900")
        deliver(replay, "daybook-pdf", export, ["Vouchers", "Deposit", "Credit 50.00"], "daybook")
        csv_path = Path(folder) / "filtered.csv"
        replay("daybook-cancel", export + ["Escape"], "Credit ₹50.00", size="900x900")
        assert not csv_path.exists()
        replay("daybook-csv", export + ["Tab", "Tab", enter(str(csv_path)), "Tab", "Tab", "Enter"],
               "Daybook CSV saved.", size="900x900")
        import csv
        with csv_path.open(encoding="utf-8", newline="") as stream:
            report = list(csv.reader(stream))
        assert len(report) == 2 and report[1][4:7] == ["Deposit", "0.00", "50.00"]
        receipt = clerk + ledger + ["Tab", "Enter"]
        replay("receipt-output", receipt, "A5 · selected", size="900x900")
        deliver(replay, "receipt-pdf", receipt, ["RCPT/", "Deposit", "Opening debt", "Received 50.00"])
        for stage in ("payment-save-print", "receipt-output"):
            tree = (output / f"{stage}-tree.json").read_text(encoding="utf-8")
            for receipt_field in ("RCPT/", "Deposit", "Cash", "Opening debt", "Received ₹50.00"):
                assert receipt_field in tree, (stage, receipt_field)
        statement = clerk + ledger + ["Tab", "Tab", "Enter"]
        categories = clerk + [search, enter("/app/ledgers"), "Enter"]
        categories += [dict(type="tap", key=f"activity-filter-{n}", hold=.01) for n in (1, 2, 0)]
        for stage in motion_cases("categories", categories, "Receipt only", "1500x900", rapid=3):
            assert "focused" in control_node(stage, "bill-0", "key")["states"], stage
        for stage in motion_cases("statement", statement, "Total due", "900x900"):
            assert "focused" in control_node(stage, "close-preview", "key")["states"], stage
        scroll_statement = dict(type="wheel", x=450, y=340, dy=-1200, precise=True)
        replay("statement-scroll", statement + [scroll_statement], "Total due", size="900x480",
               frame_ms=80, video=True)
        assert "focused" in control_node("statement-scroll", "close-preview", "key")["states"]
        assert control_node("statement-scroll", "billing-body", "key")["scroll"][1] > 0
        switch_preview = statement + ["Escape", previous, "Enter"]
        replay("statement-to-receipt", switch_preview,
               "Received ₹50.00", size="900x900", rapid=4, frame_ms=160)
        assert "focused" in control_node("statement-to-receipt", "close-preview", "key")["states"]
        # Rune can retain inert exit layers until the implicit dialog transition finishes.
        mid = json.loads((output / "statement-to-receipt-tree.json").read_text(encoding="utf8"))
        assert "statement-size" not in json.dumps(mid["accessibility"])
        assert all(e.get("exiting") and e["inert"] for e in mid["elements"]
                   if e.get("key") == "statement-size")
        replay("receipt-after-statement", switch_preview, "A5 · selected",
               size="900x900", rapid=4, frame_ms=550)
        assert "statement-size" not in (output / "receipt-after-statement-tree.json").read_text(encoding="utf8")
        replay("statement-output", statement, "Total due ₹50.00", size="900x900")
        deliver(replay, "statement-pdf", statement,
                ["Mira", "Opening debt 100.00 50.00 50.00", "Total due 50.00", "Fifty Rupees Only"],
                "statement")
        for stage, keys, expected in [
            ("ledger", clerk + ledger, "Opening debt · ₹50.00"),
            ("daybook", daybook, "Credit ₹50.00"),
            ("invoice", preview, "Amount in words"),
            ("receipt", receipt, "Received ₹50.00"),
            ("statement", statement, "Total due ₹50.00"),
        ]:
            for width, height in [(420, 680), (1920, 990)]:
                for theme in ("light", "dark"):
                    for scale in (1, 1.25, 1.5):
                        name = f"accounts-{stage}-{theme}-{width}-{scale}"
                        replay(name, keys, expected, size=f"{width}x{height}", theme=theme, scale=scale)
                        with Image.open(output / f"{name}.png") as image:
                            assert image.size == (round(width * scale), round(height * scale))
        replay("reverse-confirm", north + ledger + ["Tab", "Enter"], "Confirm reversal", size="900x900")
        assert "focused" in control_states("reverse-confirm", "Cancel reversal")
        replay("reverse-done", north + ledger + ["Tab", "Enter", "Tab", "Enter"], "Opening due ₹100.00", size="900x900")
        replay("reverse-reopen", clerk + account, "Due ₹100.00", size="900x900")
        replay("scan-options", invoice + ["Tab"] * 17 + ["Enter"] + ["Tab"] * 3, "Pair phone on Wi-Fi", size="900x900")
        assert "focused" in control_states("scan-options", "Pair phone on Wi-Fi")
        control_node("scan-options", "Choose serial photo")
        assert "Capture serial with camera" in (output / "scan-options-tree.json").read_text(encoding="utf-8")
        os.environ[data_home] = str(fresh)
    with tempfile.TemporaryDirectory() as folder:
        os.environ[data_home] = str(shutil.copytree(fresh, Path(folder) / "data"))
        admin_detail = north + detail[len(clerk):]
        replay("admin-print-focus", admin_detail + ["Tab"], "Preview, PDF & print", size="900x900")
        assert "focused" in control_states("admin-print-focus", "Preview, PDF & print")
        confirm = admin_detail + ["Tab"] * 3 + ["Enter"]
        replay("delete-sale", confirm, "Confirm deletion", size="900x900")
        assert "focused" in control_states("delete-sale", "Cancel deletion")
        replay("deleted-sale", confirm + ["Tab", "Enter"], "No invoices found.", size="900x900")
        os.environ[data_home] = str(fresh)
    replay("palette", clerk + [search], "Export Items CSV")
    palette = (output / "palette-tree.json").read_text(encoding="utf-8")
    for heading in ('"Pages"', '"Actions"', '"Selected: Dashboard"'):
        assert heading in palette, heading
    assert "Tally XML Import" not in palette
    replay("palette-next", clerk + [search, "Down", "Enter"], "Workspace: Stock Catalog")
    replay("palette-invoice", clerk + [search, enter("Create Invoice"), "Enter"], "Workspace: Create Invoice")
    replay("palette-rapid", clerk + [search, "Escape", search, "Down", enter("catalog"), "Enter"],
           "Workspace: Stock Catalog", rapid=6)
    assert "focused" in control_node("palette-rapid", "new-record", "key")["states"]
    replace_query = clerk + [search, enter("zzz")] + ["Backspace"] * 3 + [enter("catalog")]
    for stage in motion_cases("query-replaced", replace_query, "Stock Catalog", "900x900", rapid=5):
        field = control_node(stage, "page-search", "key")
        assert field["value"] == "catalog" and "focused" in field["states"], stage
        assert "No matches" not in (output / f"{stage}-tree.json").read_text(encoding="utf8")
    badge = clerk + [search, enter("low stock show")]
    replay("badge-added", badge, "status: low_stock", size="900x900", frame_ms=250)
    replay("badge-removed", badge + ["Backspace"], "low stock sho", size="900x900", frame_ms=250)
    assert "status: low_stock" not in (output / "badge-removed-tree.json").read_text(encoding="utf8")
    replay("palette-switch", clerk + [search, enter("private-query"), "Escape", "Enter"],
           "Choose a company", rapid=4, frame_ms=50)
    for value in ("private-query", "Workspace:", "Export Items CSV"):
        assert value not in (output / "palette-switch-tree.json").read_text(encoding="utf-8")

    for name, keys, expected in (
        ("search", [search], "Export Items CSV"),
        ("help", ["?"], "N V"),
        ("dismiss", ["?", "Escape"], "Workspace: Dashboard"),
        ("page", ["g", "c"], "Workspace: Stock Catalog"),
    ):
        for reduced in (False, True):
            frames = []
            for ms in (33, 250):
                stage = f"motion-{name}-{'reduced' if reduced else 'normal'}-{ms}"
                replay(stage, clerk + keys, expected, frame_ms=ms, reduced=reduced, size="900x680")
                with Image.open(output / f"{stage}.png") as image:
                    frames.append(image.convert("RGB").crop((210, 110, 690, 530)))
            # Ignore caret blinking and clock text; a whole panel/page must visibly change.
            changed = sum(a != b for a, b in zip(frames[0].getdata(), frames[1].getdata()))
            assert (changed < 500 if reduced else changed > 500), (stage, changed)
    replay("typing", clerk + [search, "g", "c", "?"], "No matches")
    replay("shortcut-help", clerk + ["?"], "N V")
if "help" in groups:
    help_page = clerk + [search, enter("/app/help"), "Enter"]
    replay("help-center", help_page, "Search questions")
    tour = help_page + ["Tab", "Enter"]
    replay("tour-start", tour, "Welcome to Shoppi!")
    replay("tour-inventor", tour + ["Enter"], "Open Daybook")
    assert "Open Settings" not in (output / "tour-inventor-tree.json").read_text(encoding="utf-8")
    admin_tour = north + [search, enter("/app/help"), "Enter", "Tab", "Enter", "Enter"]
    replay("tour-admin", admin_tour, "Open Settings")
    replay("tour-open", tour + ["Enter", "Tab", "Tab", "Enter"], "Workspace: Daybook")
    replay("tour-back", tour + ["Enter", "Tab", "Enter"], "Step 1 of 5")
    replay("tour-skip", tour + ["Escape"], "Search questions")
    assert "focused" in control_states("tour-skip", "Start guided tour")
    replay("tour-finish", tour + ["Enter"] * 5, "Search questions")
    assert "focused" in control_states("tour-finish", "Start guided tour")
    replay("tour-stock", tour + ["Enter"] * 2, "Stock health", size="420x680")
    replay("faq-answer", help_page + [enter("THRESHOLD"), "Tab", "Tab", "Tab", "Enter"],
           "Collapse What is a reorder point?")
    question = help_page + [enter("THRESHOLD"), "Tab", "Tab", "Tab", "Enter"]
    for stage in motion_cases("answer", question + ["Enter", "Enter"],
                              "Collapse What is a reorder point?", "1080x900", rapid=3):
        assert "focused" in control_states(stage, "Collapse What is a reorder point?"), stage
    for stage in motion_cases("finish", tour + ["Enter"] * 5, "Search questions", "1080x900"):
        assert "focused" in control_states(stage, "Start guided tour"), stage
    for stage in motion_cases("empty", clerk + [search, enter("zzznomatch")],
                              "No matches", "900x900", delay=850):
        assert control_node(stage, "page-search", "key")["value"] == "zzznomatch", stage
    from synthetic.motion import sample_motion
    sample_motion(replay, Path(os.environ[data_home]), "disclosure", question + ["Enter"] * 4,
                  "Collapse What is a reorder point?", rapid=5)
    replay("faq-empty", help_page + [enter("xyzzy")], "No matching questions")
    replay("help-reference", help_page + ["Tab", "Tab", "Enter"], "N V")
    replay("return-focus", clerk + ["Tab", "?", "Escape", search, "Escape", "Enter"], "Current password")
    for role, keys in (("admin", north), ("inventor", clerk)):
        replay(f"{role}-help", keys + [search, enter("help"), "Enter"], "Tab: move focus")
        replay(f"{role}-analytics", keys + [search, enter("/app/analytics"), "Enter"],
               "Analytics" if role == "admin" else "Page unavailable or access denied.")
    for slug, label in (("ai-insights", "Lead time in days"), ("tally-import", "Browse files")):
        replay("admin-" + slug, north + [search, enter("/app/" + slug), "Enter"], label)
        replay("clerk-" + slug, clerk + [search, enter("/app/" + slug), "Enter"], "Page unavailable or access denied.")
    replay("legacy-parties", clerk + [search, enter("/app/parties"), "Enter"], "Workspace: Customers")
    header = clerk + ["Tab", "Tab"]
    replay("refresh", header + ["Tab", "Tab", "Enter"], "Local books refreshed.")
    # Commands posts one sale before this check when both groups share a fixture.
    expected_invoices = int("commands" in groups)
    assert f"Invoices: {expected_invoices}" in (output / "refresh-tree.json").read_text(encoding="utf-8")
    replay("notifications", header + ["Tab", "Enter"], "Notification Preferences")
    expanded = header + ["Tab"] * 4 + ["Enter"]
    replay("collapse", expanded + ["Tab", "Enter"], "Expand Overview")
    replay("rail-focus", expanded + ["Enter", "Tab"], "Current page: Dashboard")
    for event in ("move", "down"):
        replay(f"rail-{event}", clerk + [{"type": event, "key": "nav-invoices"}],
               "Create Invoice", size="1920x990")
    replay("resize", expanded + ["Tab", "Tab", "Tab", "Tab",
           {"type": "resize", "dw": -480, "dur": 0.1}, "Enter"],
           "Workspace: Create Invoice", size="900x680")
    for slug, label in (("dashboard", "Dashboard"), ("invoices", "Create Invoice"),
                        ("suppliers", "Suppliers"), ("tally-import", "Tally XML Import")):
        replay(f"wide-{slug}", north + [{"type": "tap", "key": f"nav-{slug}"}],
               f"Current page: {label}", size="1920x990", theme="light")
    truck = dict(type="tap", key="nav-suppliers", hold=.01)
    for step in (.1, .21, .32):
        replay(f"truck-return-{round(step*1000)}", north + [truck, truck], "Current page: Suppliers",
               size="1366x900", cadence=step, frame_ms=75)
    replay("truck-repeat", north + [truck, truck], "Current page: Suppliers",
           size="1920x990", rapid=2, frame_ms=220, video=True)
    replay("narrow-menu", expanded, "Help & Shortcuts", size="420x680")
    replay("narrow-help", clerk + [search, enter("help"), "Enter"], "Workspace: Help", size="420x680")
if "workspace" in groups:
    handoff = team + [enter("private-query"), "Tab", enter("private-pass"),
                      "Tab", "Tab", "Tab", "Enter", "Enter", "Enter"]
    replay("staff-handoff", handoff, "Sign in to North")
    replay("staff-switched", handoff + clerk[2:], "Signed in to local books: North")
    for stage in ("staff-handoff", "staff-switched"):
        tree_text = (output / f"{stage}-tree.json").read_text(encoding="utf-8")
        assert all(value not in tree_text for value in
                   ("private-query", "private-pass", "owner", "Manage staff", "Staff username"))
    assert "Manage staff" not in (output / "staff-login-tree.json").read_text(encoding="utf-8")
    replay("staff-boundary", other + clerk[2:], "Unable to sign in")
# Account settings use the common North and South accounts. Keep preset
# chooser checks on the commands runner with its populated catalog.
if "help" in groups or "commands" in groups:
    def tap(key):
        return dict(type="tap", key=key)

    profile = north + [tap("settings")]
    settings = profile + ["Left", "Left"]
    bottom = dict(type="wheel", x=300, y=400, dy=-16000, precise=True)
if "help" in groups:
    replay("timeout-default", settings, "Current: 15 minutes")
    replay("cache-cancel", settings + [tap("clear-cache"), tap("cancel-cache")], "Clear cached data")
    replay("clear-cache", settings + [tap("clear-cache"), tap("confirm-cache")], "Local cache cleared.")
    motion = settings + [bottom]
    replay("motion-default", motion, "Interactive animations · On")
    speed = motion + [tap("animation-speed")]
    speed_file = fresh / "Shoppi/motion-speed"

    def speed_check(stage, keys, rate, focus="animation-speed", **options):
        label = f"Animation speed · {rate} " + ("time" if rate == 1 else "times")
        replay(stage, keys, label, **options)
        tree = json.loads((output / f"{stage}-tree.json").read_text(encoding="utf-8"))
        controls = {e["key"]: e for e in tree["elements"] if e.get("key")}
        assert controls["animation-speed"]["label"] == label, stage
        assert controls[focus]["focused"], (stage, focus)
        assert f"Animation speed · {rate}× ▾" in [e.get("text") for e in tree["elements"]], stage
        editing = focus == "speed-slider"
        if editing:
            assert controls[focus]["label"] == label, stage
        else:
            # Mid-transition snapshots can retain an inert Rune exit layer.
            assert all(not options.get("reduced") and e.get("exiting") and e["inert"] and not e["focusable"]
                       for e in tree["elements"] if e.get("key") == "speed-slider"), stage
        nodes = [tree["accessibility"]]
        focused = []
        sliders = []
        while nodes:
            node = nodes.pop()
            nodes.extend(node.get("children", []))
            if "focused" in node.get("states", []):
                focused.append(node.get("name"))
            if node.get("role", "").lower() == "slider":
                sliders.append(node.get("name"))
        assert focused == [controls[focus]["label"]], (stage, focused)
        assert sliders == ([label] if editing else []), (stage, sliders)

    speed_check("speed-default", speed + ["Left", "Down"], 1, "speed-slider")
    speed_file.write_bytes(b"3.5")
    speed_check("speed-invalid", speed + ["Enter"], 1)
    assert speed_file.read_bytes() == b"3.5"
    speed_file.unlink()
    # A directory cannot be replaced by the preference file on either host.
    speed_file.mkdir()
    speed_check("speed-error", speed + ["End", "Tab"], 1, "idle-5", size="900x600")
    error = control_node("speed-error", "Unable to save animation speed.")
    x, y, w, h = error["bounds"]
    assert error["role"] == "status" and 0 <= x < x + w <= 900 and 72 <= y < y + h <= 600, error
    speed_file.rmdir()
    speed_check("speed-drag", speed + [dict(type="drag", key="speed-slider", dx=132, dy=0, dur=.15)],
                4, frame_ms=400, video=True)
    speed_check("speed-drag-restart", speed + ["Right", "Up"], 4, "speed-slider")
    speed_check("speed-home", speed + ["Home", "Enter"], 1)
    speed_check("speed-cancel", speed + ["End", "Escape"], 1)
    mixed = speed + ["Right", dict(type="down", key="speed-slider"), dict(type="move", x=1, y=400)]
    replay("speed-drag-preview", mixed, "Animation speed · 1× ▾", frame_ms=100)
    assert control_node("speed-drag-preview", "slider", "role")["name"] == "Animation speed · 1 time"
    rollback = mixed + ["Escape", dict(type="up", x=1, y=400)]
    speed_check("speed-rollback", rollback, 2, "speed-slider")
    speed_check("speed-discard", rollback + ["Escape"], 1)
    speed_check("speed-commit-restored", rollback + ["Enter"], 2)
    speed_check("speed-trigger", speed + ["End", tap("animation-speed")], 4)
    speed_check("speed-save", speed + ["Home", "Right", "Right", "Enter"],
                3, size="1080x920", frame_ms=400, video=True)
    speed_check("speed-restart", speed, 3, "speed-slider", theme="dark")
    speed_check("speed-leave", speed + ["End", "g", "c", tap("settings"), "Left", "Left",
                                      bottom, tap("animation-speed")], 3, "speed-slider")
    replay("motion-off", speed + ["End", tap("interactive-animations")], "Interactive animations · Off")
    replay("motion-restart", motion, "Interactive animations · Off")
    replay("motion-keyboard", motion + [tap("interactive-animations"), "Enter"],
           "Interactive animations · Off")
    replay("motion-company", other + login("south-pass")[2:] + [tap("settings"), "Left", "Left", bottom],
           "Interactive animations · Off", reduced=True)
    for action, keys, expected in (("search", [search], "Export Items CSV"), ("help", ["?"], "N V"), ("dismiss", ["?", "Escape"], "Workspace: Dashboard"),
                                   ("page", ["g", "c"], "Workspace: Stock Catalog")):
        frames = []
        for ms in (33, 250):
            stage = f"motion-{action}-disabled-{ms}"
            replay(stage, clerk + keys, expected, frame_ms=ms, size="900x680")
            with Image.open(output / f"{stage}.png") as image:
                frames.append(image.convert("RGB").crop((210, 110, 690, 530)))
        assert sum(x != y for x, y in zip(frames[0].getdata(), frames[1].getdata())) < 500, stage
    replay("motion-on", motion + [tap("interactive-animations")], "Interactive animations · On")
    speed_check("speed-retained", speed, 3, "speed-slider")
    frames = []
    for stage, ms in [("speed-system-early", 100), ("speed-system", 400)]:
        speed_file.write_bytes(b"3")
        speed_check(stage, speed + ["End", "Enter"], 4, reduced=True, frame_ms=ms)
        with Image.open(output / f"{stage}.png") as image:
            frames.append(image.convert("RGB").crop((180, 150, image.width - 40, image.height - 60)))
    assert frames[0].tobytes() == frames[1].tobytes(), "Motion during system suppression"
    control_node("speed-system", "System settings suppress motion. Your preferences are saved.")
    speed_check("speed-company", other + login("south-pass")[2:] +
                [tap("settings"), "Left", "Left", bottom, tap("animation-speed")], 4, "speed-slider")
    speed_check("speed-tab", speed + ["Home", "Right", "Tab"], 2, "idle-5")
    speed_check("speed-tab-restart", speed, 2, "speed-slider")
    speed_check("speed-backtab", speed + ["Up", dict(type="key", name="Tab", shift=True)], 3)
    speed_check("speed-backtab-restart", speed, 3, "speed-slider")
    speed_check("speed-restore", speed + ["Home", "Enter"], 1)
if "commands" in groups:
    presets = profile + ["Left"]
    library = presets + [bottom, tap("classifications")]
    commercial = library + ["Tab"] * 3 + ["Enter"]
    replay("group-enable", commercial, "Disable General & Commercial (3/3)")
    assert "focused" in control_states("group-enable", "Disable General & Commercial (3/3)")
    for width, height in ((420, 680), (1920, 990)):
        for theme in ("light", "dark"):
            for scale in (1, 1.25, 1.5):
                stage = f"group-restart-{theme}-{width}-{scale}"
                replay(stage, library, "Disable General & Commercial (3/3)",
                       size=f"{width}x{height}", theme=theme, scale=scale)
                with Image.open(output / f"{stage}.png") as image:
                    assert image.size == (round(width * scale), round(height * scale)), stage
    replay("staff-presets", clerk + ["g", "c"], "Commercial Equipment")
    replay("group-disable", commercial, "Enable General & Commercial (0/3)")
    filtered_presets = presets + [tap("preset-library"), enter("Commercial Equipment")]
    replay("library-search", filtered_presets, "AVAILABLE TO ADD", size="1366x900")
    replay("library-add", filtered_presets + [tap("enable-commercial_equipment")],
           "ENABLED FOR YOUR STORE", size="1366x900")
    replay("library-reopen", presets, "Commercial Equipment · On")
    replay("library-item", clerk + ["g", "c", "Enter", enter("Commercial Equipment")],
           "Commercial Equipment", size="1366x900")
    categories = profile + [tap("settings-tab-1")]
    add_category = categories + [tap("add-category")]
    replay("category-added", add_category + [enter("Solar parts"), tap("confirm-category")],
           "Categories updated")
    replay("category-duplicate", add_category + [enter("solar parts"), tap("confirm-category")],
           "Choose a unique category name.")
    edit_category = control_node("category-added", "Edit Solar parts")["key"]
    replay("category-edited", categories + [bottom, tap(edit_category), "End", enter(" kit"), bottom,
           tap("confirm-category")], "Edit Solar parts kit")
    delete_category = control_node("category-edited", "Delete Solar parts kit")["key"]
    remove = categories + [bottom, tap(delete_category), bottom]
    replay("category-keep", remove + [tap("cancel-category")], "Edit Solar parts kit")
    replay("category-delete", remove + [tap("confirm-category")], "Categories updated")
    protected = control_node("category-added", "Delete Commercial Equipment")["key"]
    replay("category-protected", categories + [bottom, tap(protected), tap("confirm-category")],
           "Cannot delete a category used by items or presets.", size="1366x1900")
    replay("category-list", library + ["Tab"] * 7 + ["Enter"],
           "Televisions", size="420x680")
    replay("preset-list", library + ["Tab"] * 8 + ["Enter"],
           "Refrigerator")
    custom = library + ["Tab"] * 9 + ["Enter"]
    new = custom + ["Enter"]
    replay("custom-new", new, "Required fields", size="420x680")
    assert "focused" in control_states("custom-new", "Preset name")
    replay("custom-save", new + [enter("Blend"), "Tab", enter("chai"), "Tab",
           enter("Origin"), "Tab", enter("Grade"), "Tab", "Enter"], "Disable Blend")
    edit = custom + ["Tab", "Enter"]
    for width, height in ((420, 680), (1920, 990)):
        for theme in ("light", "dark"):
            for scale in (1, 1.25, 1.5):
                stage = f"custom-edit-{theme}-{width}-{scale}"
                replay(stage, edit, "Origin", theme=theme, size=f"{width}x{height}", scale=scale)
                assert control_node(stage, "Aliases")["value"] == "chai"
                assert "focused" in control_states(stage, "Preset name")
    replay("custom-update", edit + ["End", enter("s")] + ["Tab"] * 4 + ["Enter"], "Edit Blends")
    toggle = custom + ["Tab", "Tab", "Enter"]
    replay("custom-disable", toggle, "Enable Blends")
    replay("custom-restore", toggle, "Disable Blends")
    replay("custom-staff", clerk + ["g", "c"], "Blends")
    assert "Settings" not in (output / "staff-login-tree.json").read_text(encoding="utf-8")
    # Typed templates and legacy aliases share the same chooser and permission boundary.
    create = presets + [tap("create-template")]
    replay("typed-invalid", create + [tap("save-template")], "Enter a label", size="1366x900")
    replay("typed-remove", create + [tap("add-field"), tap("remove-field-0")], "0/12 fields", size="1366x900")
    replay("typed-cancel", create + [enter("Solar kit"), "Escape"], "What you sell", size="1366x900")
    typed = create + [enter("Solar kit"), tap("template-category"), tap("template-category-0"),
                      tap("add-field"), tap("field-label-0"), enter("Wattage"), tap("type-0"),
                      tap("field-type-0-1"), tap("field-detail-0"), enter("W")]
    replay("typed-save", typed + [tap("save-template")], "Preset saved.", size="1366x1080")
    replay("typed-chooser", clerk + ["g", "c", "Enter", enter("Solar kit")], "Solar kit", size="1366x900")
    replay("typed-restart", presets, "Solar kit")
    tree = json.loads((output / "typed-restart-tree.json").read_text(encoding="utf8"))
    edit_key = [e["key"] for e in tree["elements"] if (e.get("key") or "").startswith("edit-custom:")][-1]
    replay("typed-reopen", presets + [bottom, tap(edit_key)], "Edit custom preset", size="1366x1080")
    assert control_node("typed-reopen", "field-key-0", "key")["value"] == "wattage"
    assert control_node("typed-reopen", "field-detail-0", "key")["value"] == "W"
if "help" in groups:
    replay("timeout-save", settings + [bottom, tap("idle-5")], "Current: 5 minutes")
    replay("timeout-restart", settings, "Current: 5 minutes")
    shop = profile + [tap("setting-0")]
    replay("shop-details", shop, "North Market", size="420x680")
    assert "focused" in control_states("shop-details", "Store name")
    save = [bottom, tap("save-profile")]
    replay("shop-invalid", shop + [tap("setting-1"), enter("invalid")] + save, "15-character GSTIN")
    assert "focused" in control_states("shop-invalid", "GSTIN")
    replay("shop-save", shop + [tap("setting-1"), enter("07ABCDE1234F1Z5"), dict(type="wheel", x=300, y=400, dy=-420, precise=True), tap("setting-3"), "End",
           "Backspace", "Backspace", "Backspace", enter("nw")] + save, "Shop details saved")
    assert "focused" in control_states("shop-save", "Shop Owner Info · selected")
    replay("shop-restart", shop, "07ABCDE1234F1Z5", theme="dark", size="1920x990")
    assert control_node("shop-restart", "Invoice prefix")["value"] == "NW"
    contact = profile + [dict(type="wheel", x=300, y=400, dy=-210, precise=True), tap("setting-4")]
    replay("contact-save", contact + [tap("setting-6"),
           enter("Test Lane"), dict(type="wheel", x=300, y=400, dy=-225, precise=True),
           tap("setting-8"), enter("Delhi"), tap("setting-9"), enter("110001"), tap("setting-5"), enter("north@example.test")]
           + save, "Shop details saved", theme="light")
    replay("contact-restart", profile + [dict(type="wheel", x=225, y=400, dy=-330, precise=True), tap("setting-4")], "north@example.test", theme="light", size="420x680", scale=1.25)
    assert control_node("contact-restart", "Pincode")["value"] == "110001"
    assert not control_node("contact-restart", "Address line 2").get("value")
    banking = profile + [dict(type="wheel", x=300, y=400, dy=-2200, precise=True), tap("setting-10")]
    replay("bank-save", banking + [enter("North Market"), "Tab", enter("Test Bank"),
           "Tab", enter("001234"), "Tab", enter("Test Branch")] + save, "Shop details saved")
    replay("bank-restart", banking, "001234")
    replay("bank-lock", banking, "Sign in to North", idle=301)
    assert "001234" not in (output / "bank-lock-tree.json").read_text(encoding="utf-8")
    reorder = profile + [tap("settings-tab-2")]
    zero = ["End", "Backspace", "Backspace", enter("0")]
    replay("reorder-save", reorder + [tap("setting-0")] + zero + [tap("setting-1")] + zero + save,
           "Reorder defaults saved")
    replay("reorder-restart", reorder, "Safety multiplier")
    for field in ("Reorder point", "Order quantity"):
        assert control_node("reorder-restart", field)["value"] == "0"
    south_settings = other + login("south-pass")[2:] + [tap("settings")]
    replay("reorder-south", south_settings + [tap("settings-tab-2")], "Safety multiplier",
           theme="light", size="1920x990", scale=1.5)
    assert control_node("reorder-south", "Reorder point")["value"] == "10"
    assert control_node("reorder-south", "Order quantity")["value"] == "25"
    replay("shop-timeout", settings, "Current: 5 minutes")
    replay("palette-idle", north + [search, enter("private-query")], "Sign in to North", idle=301)
    assert "private-query" not in (output / "palette-idle-tree.json").read_text(encoding="utf-8")
    replay("timeout-south", south_settings + ["Left", "Left"],
           "Current: 15 minutes")
    replay("timeout-lock", team + [enter("private-query"), "Tab", enter("private-pass")],
           "Sign in to North", idle=301)
    locked = (output / "timeout-lock-tree.json").read_text(encoding="utf-8")
    assert all(value not in locked for value in ("private-query", "private-pass", "Manage staff", "owner"))
    replay("timeout-never", settings + [bottom, tap("idle-0")], "Current: Never", idle=3601)
    replay("timeout-logout", north + ["Enter"], "Choose a company")
    toggle = clerk + ["Tab"] * 5 + ["Enter"]
    replay("theme-dark", toggle, "Switch to light mode", theme="light")
    replay("theme-login", clerk + ["Enter", "Enter"], "Sign in to North", theme="dark")
    with Image.open(output / "theme-login.png") as image:
        assert min(image.convert("RGB").getpixel((image.width - 5, image.height - 5))) > 235
    replay("theme-return", north, "Switch to light mode", theme="light")
    replay("theme-light", toggle, "Switch to dark mode", theme="dark")
if "workspace" in groups:
    replay("staff-disable", team + [enter("clerk")] + ["Tab"] * 5 + ["Enter"], "clerk · Inventor · Disabled")
    replay("staff-revoked", clerk, "Unable to sign in")
check_login_branding()
fixture.cleanup()
(output / "completed-groups.json").write_text(json.dumps(sorted(groups)), encoding="utf-8")
