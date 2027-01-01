#!/bin/bash
# Measure the first captured editor glyphs and leave a disposable window for typing.
set -euo pipefail
cd "$(dirname "$0")/.."
fresh=0
if [[ ${1:-} == --fresh-bundle ]]; then
    fresh=1
    shift
fi
runs=${1:-8}
if [[ $# -gt 1 || ! "$runs" =~ ^([0-9]|1[0-9]|20)$ ]]; then
    echo "Usage: bash scripts/trails-pixels.sh [--fresh-bundle] [0-20 launch trials]" >&2
    exit 2
fi
codesign --verify --strict target/Vulpin.app
temp=$(mktemp -d "$PWD/target/trails-pixels.XXXXXXXX")
app="$temp/Vulpin Frame Test.app"
mkdir "$temp/Trails" "$temp/config" "$temp/results"
git archive HEAD examples/trails | tar -x --strip-components=2 -C "$temp/Trails"
printf '{"appearance":"dark","scheme":"graphite"}\n' > "$temp/config/preferences.json"
ditto target/Vulpin.app "$app"
/usr/libexec/PlistBuddy -c 'Set CFBundleIdentifier dev.vulpin.frametest' "$app/Contents/Info.plist"
codesign --force --sign - "$app"
cat > "$temp/load-probe.c" <<'C'
#include <dispatch/dispatch.h>

extern void startVulpinProbe(void);

__attribute__((constructor))
static void load_probe(void) {
    dispatch_async(dispatch_get_main_queue(), ^{
        startVulpinProbe();
    });
}
C
xcrun clang -O2 -fblocks -c "$temp/load-probe.c" -o "$temp/load-probe.o"
xcrun swiftc -O -emit-library scripts/trails-pixels.swift "$temp/load-probe.o" -o "$temp/frames.dylib"
printf 'Benchmark output: %s/results\n' "$temp"
python3 - "$temp" "$runs" "$fresh" <<'PY'
import csv
import os
from pathlib import Path
import signal
import subprocess
import sys
import time

root = Path(sys.argv[1])
default_app = root / "Vulpin Frame Test.app"
output = root / "results"
source = "shared/src/commonMain/kotlin/trails/Trail.kt"

def launch(app, trial, mode, log):
    log.touch(exist_ok=False)
    settings = {
        "DYLD_INSERT_LIBRARIES": str(root / "frames.dylib"),
        "VULPIN_PIXELS_DIR": str(output),
        "VULPIN_PIXELS_TRIAL": trial,
        "VULPIN_PIXELS_MODE": mode,
        "VULPIN_CONFIG_DIR": str(root / "config"),
    }
    command = ["/usr/bin/open", "-n", "--stderr", str(log)]
    for key, value in settings.items():
        command += ["--env", f"{key}={value}"]
    command += [str(app), "--args", str(root / "Trails"), source]
    begin = time.monotonic_ns() / 1e9
    subprocess.run(command, check=True)
    return begin

def close_fixture(app):
    executable_path = str(app / "Contents/MacOS/vulpin")
    processes = subprocess.check_output(["ps", "-axo", "pid=,comm="], text=True)
    for line in processes.splitlines():
        fields = line.split(maxsplit=1)
        if len(fields) == 2 and fields[1] == executable_path:
            try:
                os.kill(int(fields[0]), signal.SIGTERM)
            except ProcessLookupError:
                pass

with (output / "launch.csv").open("w", newline="") as stream:
    writer = csv.writer(stream)
    writer.writerow(("trial", "launch_request_host_s"))
    for trial in range(1, int(sys.argv[2]) + 1):
        app = default_app
        if sys.argv[3] == "1":
            # APFS creates new inodes without a userspace read of the executable.
            app = root / f"First Launch {trial}.app"
            subprocess.run(["/bin/cp", "-cRp", str(default_app), str(app)], check=True)
            if (app / "Contents/MacOS/vulpin").stat().st_ino == (default_app / "Contents/MacOS/vulpin").stat().st_ino:
                raise RuntimeError("First launch must use a distinct executable inode")
        log = output / f"launch-{trial}.log"
        begin = launch(app, str(trial), "launch", log)
        writer.writerow((trial, f"{begin:.9f}"))
        stream.flush()
        deadline = begin + 4
        while time.monotonic() < deadline and "\npaint," not in log.read_text():
            time.sleep(0.04)
        close_fixture(app)
        time.sleep(0.65)

launch(default_app, "typing", "typing", output / "typing.log")
print("In the benchmark window, click the blank line at the end of Trail.kt and press x fifteen times.")
PY
