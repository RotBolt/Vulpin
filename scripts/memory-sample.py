"""Read macOS process-tree RSS for two explicitly selected application PIDs."""

import argparse
import csv
import statistics
import subprocess
import time
from pathlib import Path


def snapshot():
    rows = subprocess.check_output(
        ["ps", "-axo", "pid=,ppid=,rss="], text=True
    )
    return {int(pid): (int(parent), int(rss)) for pid, parent, rss in
            (line.split() for line in rows.splitlines())}


def usage(processes, root):
    if root not in processes:
        raise SystemExit(f"Process {root} exited")
    selected = {root}
    while True:
        children = {pid for pid, (parent, _) in processes.items()
                    if parent in selected}
        if children <= selected:
            break
        selected.update(children)
    return processes[root][1] / 1024, sum(processes[p][1] for p in selected) / 1024, len(selected)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", action="append", required=True, metavar="NAME=PID")
    parser.add_argument("--samples", type=int, default=15)
    parser.add_argument("--interval", type=float, default=1)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if not 1 <= args.samples <= 120 or not 0.1 <= args.interval <= 10:
        parser.error("Use 1–120 samples and an interval of 0.1–10 seconds")
    apps = []
    for item in args.app:
        name, pid = item.rsplit("=", 1)
        if int(pid) <= 0:
            parser.error("Expected a positive PID")
        apps.append((name, int(pid)))
    samples = []
    print("Actual process RSS on this Mac. MiB = 1,048,576 bytes.", flush=True)
    print("No builds or emulator should be running during an idle comparison.", flush=True)
    for index in range(args.samples):
        processes = snapshot()
        stamp = time.time()
        for name, pid in apps:
            root, tree, count = usage(processes, pid)
            samples.append((index + 1, stamp, name, pid, root, tree, count))
        if index + 1 < args.samples:
            time.sleep(args.interval)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    with args.out.open("w", newline="") as file:
        writer = csv.writer(file)
        writer.writerow(["sample", "unix_time", "app", "pid", "root_rss_mib", "tree_rss_mib", "processes"])
        writer.writerows(samples)
    print(f"\nMedian of {args.samples} samples, {args.interval:g} s apart")
    print(f"{'Application':<24} {'PID':>7} {'App RSS MiB':>13} {'Tree RSS MiB':>14} {'Processes':>10}")
    for name, pid in apps:
        rows = [row for row in samples if row[2] == name and row[3] == pid]
        print(f"{name:<24} {pid:>7} {statistics.median(r[4] for r in rows):>13.1f} "
              f"{statistics.median(r[5] for r in rows):>14.1f} "
              f"{statistics.median(r[6] for r in rows):>10g}")
    print("\nTree RSS includes descendants and may count shared pages twice.")
    print("Separate existing Gradle daemons and ADB servers are outside this tree.")
    print(f"Raw samples saved to {args.out}")


if __name__ == "__main__":
    main()
