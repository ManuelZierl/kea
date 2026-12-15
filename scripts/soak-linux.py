"""Opt-in Kea endurance workload. Launch the desktop only inside fresh Xvfb."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import signal
import select
import subprocess as sp
import sys
import tempfile
import time
import tty

SCRIPT = Path(__file__).resolve()


def workload(seconds, interval):
    tty.setraw(0)
    start = time.monotonic()
    count = 0
    while time.monotonic() - start < seconds + 90:
        payload = "".join(f"sample {count + i:09d} kea soak\r\n" for i in range(1000))
        sys.stdout.write(payload)
        sys.stdout.flush()
        count += 1000
        Path("lines-written").write_text(str(count))
        if select.select([sys.stdin], [], [], interval)[0]:
            # The driver only edits drafts. Any input to this child is a failure.
            Path("unexpected-input").touch()
            return


def child_pids(proc):
    children = set()
    for path in proc.glob("task/*/children"):
        try:
            children.update(path.read_text().split())
        except FileNotFoundError:
            continue  # A worker thread exited during enumeration.
    return children


def sample(pid, root, expected):
    proc = Path("/proc") / str(pid)
    fields = (proc / "stat").read_text().rsplit(")", 1)[1].split()
    children = child_pids(proc)
    if children != expected or len(children) != 10:
        raise RuntimeError("terminal child exited or changed")
    return dict(rss_bytes=int(fields[21]) * os.sysconf("SC_PAGE_SIZE"),
                cpu_seconds=(int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK"),
                children=len(children), descriptors=len(list((proc / "fd").iterdir())),
                disk_bytes=sum(p.stat().st_size for p in root.rglob("*") if p.is_file()))


def drive(binary, duration, interval):
    def x(*args):
        return sp.check_output(
            ["xdotool", *args],
            text=True,
            timeout=.5 if args[0] == "search" else 5,
        ).strip()

    def key(*chords):
        for chord in chords:
            if x("getwindowfocus") != window:
                raise RuntimeError("lost focus")
            x("key", "--clearmodifiers", "--delay", "50", chord)
            time.sleep(.2)

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        os.chdir(root)
        (root / "settings").write_text("check_for_updates = false\n")
        (root / "keys").touch()
        env = dict(HOME=tmp, SHELL="/bin/bash", PATH="/usr/bin:/bin",
                   DISPLAY=os.environ["DISPLAY"], XAUTHORITY=os.environ["XAUTHORITY"],
                   XDG_RUNTIME_DIR=tmp, KEA_SETTINGS=str(root / "settings"),
                   KEA_KEYBINDINGS=str(root / "keys"), KEA_MEMORY_DIR=str(root / "memory"),
                   LANG="C.UTF-8", MESA_VK_WSI_FORCE_SW="1", LIBGL_ALWAYS_SOFTWARE="1")
        for name in ("VK_ICD_FILENAMES", "VK_DRIVER_FILES"):
            if name in os.environ:
                env[name] = os.environ[name]
        app_log = (root / "kea.log").open("w")
        app = sp.Popen(
            [
                binary,
                "--direct",
                "--",
                sys.executable,
                str(SCRIPT),
                "--fixture",
                "--seconds",
                str(duration),
                "--interval",
                str(interval),
            ],
            env=env,
            stdin=sp.DEVNULL,
            stdout=sp.DEVNULL,
            stderr=app_log,
            start_new_session=True,
        )
        try:
            deadline = time.monotonic() + 10
            window = ""
            while not window and time.monotonic() < deadline:
                if app.poll() is not None:
                    app_log.flush()
                    raise RuntimeError(
                        f"Kea exited during startup: {(root / 'kea.log').read_text()}"
                    )
                try:
                    window = x("search", "--onlyvisible", "--name", "^Kea$")
                except (sp.CalledProcessError, sp.TimeoutExpired):
                    pass
                if not window:
                    time.sleep(.2)
            if not window:
                app_log.flush()
                diagnostic = (root / "kea.log").read_text()
                raise RuntimeError(
                    f"Kea window did not appear; stderr:\n{diagnostic or '(empty)'}"
                )
            window = window.splitlines()[0]
            x("windowfocus", "--sync", window)
            time.sleep(1)
            key("ctrl+l")
            for index in range(10):
                if index:
                    key("ctrl+shift+t")
                    time.sleep(.6)
                key("ctrl+a")
                x("type", "--clearmodifiers", f"draft-{index}")
            start = time.monotonic()
            children = child_pids(Path("/proc") / str(app.pid))
            previous = sample(app.pid, root, children)
            last = start
            cycle = 0
            while time.monotonic() - start < duration:
                if app.poll() is not None or (root / "unexpected-input").exists():
                    raise RuntimeError("Kea exited or input reached the load fixture")
                expected = f"draft-{(cycle + 9) % 10}"
                before = time.monotonic()
                key("ctrl+a", "ctrl+c")
                actual = sp.check_output(["xclip", "-selection", "clipboard", "-o"],
                                         timeout=3, text=True)
                if expected != actual:
                    raise RuntimeError(f"draft identity mismatch at cycle {cycle}")
                latency = time.monotonic() - before
                key("End", "F6", "75", "ctrl+Tab")
                now = time.monotonic()
                current = sample(app.pid, root, children)
                cpu = (current["cpu_seconds"] - previous["cpu_seconds"]) / (now - last)
                print(json.dumps(dict(current, elapsed=now-start, cpu_cores=cpu,
                                      copy_roundtrip_s=latency, cycle=cycle)), flush=True)
                previous, last = current, now
                cycle += 1
                time.sleep(min(interval, max(0, duration - (now - start))))
            sample(app.pid, root, children)
            if app.poll() is not None or (root / "unexpected-input").exists():
                raise RuntimeError("Kea exited or input reached the load fixture")
        finally:
            try:
                try:
                    os.killpg(app.pid, signal.SIGTERM)
                except ProcessLookupError:
                    pass
                try:
                    app.wait(timeout=10)
                except sp.TimeoutExpired:
                    try:
                        os.killpg(app.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
                    app.wait()
                    raise
            finally:
                app_log.close()
        deadline = time.monotonic() + 10
        while any(Path("/proc", pid).exists() for pid in children):
            if time.monotonic() >= deadline:
                raise RuntimeError("terminal processes remained after teardown")
            time.sleep(.1)
        print(json.dumps(dict(completed=True, cycles=cycle,
                              lines_written=int((root / "lines-written").read_text()),
                              surviving_children=0)), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--seconds", type=int, default=86400)
    parser.add_argument("--interval", type=float, default=30)
    parser.add_argument("--binary", type=Path, default=Path("target/release/kea"))
    parser.add_argument("--fixture", action="store_true")
    parser.add_argument("--isolated", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument(
        "--report",
        type=Path,
        help="write the run header and JSONL samples to this file",
    )
    args = parser.parse_args()
    if args.seconds <= 0 or args.interval <= 0:
        parser.error("duration and interval must be positive")
    if args.fixture:
        workload(args.seconds, args.interval)
    elif args.isolated:
        drive(args.binary.resolve(), args.seconds, args.interval)
    else:
        digest = hashlib.sha256()
        with args.binary.open("rb") as binary:
            for block in iter(lambda: binary.read(1 << 20), b""):
                digest.update(block)
        header = dict(
            sha256=digest.hexdigest(),
            commit=sp.check_output(["git", "rev-parse", "HEAD"], text=True).strip(),
            os=platform.platform(),
            cpus=os.cpu_count(),
            seconds=args.seconds,
            burst_interval=args.interval,
            binary=str(args.binary.resolve()),
        )
        report = args.report.open("w") if args.report else sys.stdout
        try:
            print(json.dumps(header), file=report, flush=True)
            child_args = [
                sys.executable,
                str(SCRIPT),
                "--isolated",
                "--binary",
                str(args.binary),
                "--seconds",
                str(args.seconds),
                "--interval",
                str(args.interval),
            ]
            sp.run(["xvfb-run", "-a", "-s", "-screen 0 1280x900x24 +extension DRI3",
                    *child_args], check=True, stdout=report)
        finally:
            if args.report:
                report.close()
