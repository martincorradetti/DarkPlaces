"""Runs the client of the smoke test with and without threads, and tells what its screenshots
show and when it wrote them."""
import re, shutil, subprocess, sys, tempfile, threading, time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import smoke

original = subprocess.Popen
threads = "0"


def popen(command, *args, **kwargs):
    command = list(command)
    if "+taskqueue_minthreads" in command:
        command[command.index("+taskqueue_minthreads") + 1] = threads
    return original(command, *args, **kwargs)


subprocess.Popen = popen
data = Path(sys.argv[1])
marks = "SMOKE end", "screenshots/smoke.tga", "screenshots/portals.tga", "screenshot"


def watch(log, stop, seen):
    start = time.monotonic()
    known = 0
    while not stop.is_set():
        if log.exists():
            lines = log.read_text(errors="replace").splitlines()
            for line in lines[known:]:
                if "tga" in line or "dawn" in line or "taskqueue" in line or "ERROR" in line:
                    seen.append(f"    {time.monotonic() - start:6.2f} {line[:150]}")
            known = len(lines)
        time.sleep(0.01)


for attempt in range(2):
    for threads in "0", "1", "4":
        for binary in sys.argv[2:]:
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp) / "game"
                shutil.copytree(data, root)
                stop, seen = threading.Event(), []
                watcher = threading.Thread(target=watch, args=(root / "smoke.log", stop, seen))
                watcher.start()
                start = time.monotonic()
                try:
                    smoke.run(binary, root, True)
                    colours = [len(set(smoke.read_screenshot(root, name)[2])) for name in smoke.SCREENSHOTS[:2]]
                except SystemExit as error:
                    colours = str(error)[-1500:]
                stop.set()
                watcher.join()
                print(f"{binary}, {threads} threads: {colours}, {time.monotonic() - start:.1f} s", flush=True)
                print("\n".join(seen[:40]), flush=True)
