"""Measure the signed macOS retention workload. See docs/performance.md."""

import argparse
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile
import time


def tree_rss(pid):
    usage = {}
    children = {}
    rows = subprocess.check_output(["ps", "-axo", "pid=,ppid=,rss="], text=True)
    for line in rows.splitlines():
        child, parent, rss = map(int, line.split())
        usage[child] = rss
        children.setdefault(parent, []).append(child)
    tree = [pid]
    for child in tree:
        tree.extend(children.get(child, []))
    return len(tree), sum(usage[p] for p in tree) / 1024


def sample(pid, cycle, ax):
    count, rss = tree_rss(pid)
    summary = subprocess.check_output(["vmmap", "-summary", str(pid)], text=True)
    footprint = summary.split("Physical footprint:")[1].split()[0]
    zones = summary.split("MALLOC ZONE")[-1].strip().splitlines()
    row = next(line for line in reversed(zones) if line.startswith(("TOTAL ", "DefaultMallocZone")))
    live = row.split()[-4]
    print(f"{cycle},{ax},{count},{rss:.3f},{footprint},{live}", flush=True)


def run(binary, ax):
    out = Path(tempfile.mkdtemp(dir="target", prefix="retention-")).resolve()
    identifier = "dev.vulpin." + out.name.lower().replace("_", "-")
    app = out / "Retention.app"
    executable = app / "Contents/MacOS/vulpin"
    executable.parent.mkdir(parents=True)
    shutil.copy2(binary, executable)
    (app / "Contents/Info.plist").write_bytes(plistlib.dumps({
        "CFBundleExecutable": "vulpin",
        "CFBundleIdentifier": identifier,
        "CFBundleName": "Vulpin Retention",
        "CFBundlePackageType": "APPL",
        "CFBundleVersion": "1",
        "NSHighResolutionCapable": True,
    }))
    subprocess.run(["codesign", "--force", "--sign", "-", app], check=True)
    subprocess.run(["codesign", "--verify", "--strict", app], check=True)
    root = out / "RetentionLab"
    root.mkdir()
    shutil.copyfile("examples/learning/src/Partition.kt", root / "Partition.kt")
    with (root / "Large.kt").open("w") as f:
        f.write("package practice\n\n")
        for i in range(24000):
            f.write(f"fun score{i:05d}(n: Int): Int = n + {i}\n")

    log = out / "app.log"
    log.touch()
    launch = ["open", "-n", "--stderr", log, "--env", f"STRAND_RETENTION_FIXTURE={root}"]
    if ax:
        launch.extend(["--env", "STRAND_RETENTION_AX=1"])
    subprocess.run([*launch, app, "--args", root, "Partition.kt"], check=True)
    print(f"Bundle {identifier} at {app}", file=sys.stderr, flush=True)
    print("cycle,ax,processes,tree_rss_mib,root_footprint,root_malloc_live", flush=True)
    deadline = time.monotonic() + 15
    expected = 0
    with log.open() as stream:
        while time.monotonic() < deadline:
            line = stream.readline()
            if not line:
                time.sleep(0.05)
                continue
            if not line.startswith("retention: "):
                continue
            fields = line.split()
            if fields[1] == "pid":
                pid = int(fields[2])
                deadline = time.monotonic() + (200 if ax else 15)
            elif fields[1] == "sample" and int(fields[2]) == expected:
                sample(pid, expected, fields[3])
                (out / f"measured-{expected}").touch()
                expected += 1
                deadline = time.monotonic() + 15
            elif fields[1] == "done" and expected == 17:
                return
            else:
                sys.exit(line.strip())
    sys.exit(f"Timed out. Check {log} and the retention-bench feature.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ax", action="store_true", help="wait for an accessibility client")
    parser.add_argument("--binary", type=Path, default=Path("target/release/vulpin"))
    args = parser.parse_args()
    run(args.binary, args.ax)
