#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p target
temp=$(mktemp -d "$PWD/target/workspace-bench.XXXXXXXX")
trap 'rm -rf "$temp"' EXIT
mkdir "$temp/fixture"
rustc --edition 2024 -O --crate-type lib --crate-name strand src/lib.rs -o "$temp/libstrand.rlib"
rustc --edition 2024 -O scripts/workspace-bench.rs --extern "strand=$temp/libstrand.rlib" -o "$temp/bench"
python3 - "$temp" <<'PY'
import resource
import subprocess
import sys

root = sys.argv[1]
subprocess.run([root + "/bench", root + "/fixture"], check=True)
if sys.platform == "darwin":
    peak = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
    print(f"Workspace benchmark process peak RSS: {peak / (1024**2):.2f} MiB")
PY
