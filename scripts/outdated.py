#!/usr/bin/env python3
"""List the software Kansha is built from that has a newer stable release:
npm packages, the crates named in our Cargo.toml files, and Rust itself.
Changes nothing. Exit status 1 if anything is listed.

"In range" can be taken with `npm update` / `cargo update`. "Held" needs
a Cargo.toml, package.json or rust-toolchain.toml edit: a pin or a new
major version, which Stan decides.
"""
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def run(*cmd, ok=(0,)):
    r = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
    if r.returncode not in ok:
        sys.exit(f"{' '.join(cmd)} failed:\n{r.stderr}")
    return r


rows = []

# npm outdated exits 1 when it lists something.
out = json.loads(run("npm", "outdated", "--json", ok=(0, 1)).stdout or "{}")
if "error" in out:
    sys.exit(f"npm outdated failed: {out['error']}")
for name, v in out.items():
    now = v.get("current", "not installed")
    if v["wanted"] != now:
        rows.append(("npm", name, now, v["wanted"], "in range"))
    if v["latest"] != v["wanted"]:
        rows.append(("npm", name, now, v["latest"], "held"))

meta = json.loads(run("cargo", "metadata", "--no-deps", "--format-version", "1").stdout)
direct = {d["name"] for p in meta["packages"] for d in p["dependencies"]}
others = 0
for line in run("cargo", "update", "--dry-run", "--verbose").stderr.splitlines():
    m = re.match(r"\s*(Updating|Unchanged) (\S+) v(\S+)(?: -> v(\S+))?(?: \(available: v([^\s,)]+))?", line)
    if not m:
        continue
    _, name, now, new, available = m.groups()
    if name not in direct:
        others += bool(new)
        continue
    if new:
        rows.append(("crate", name, now, new, "in range"))
    if available:
        rows.append(("crate", name, now, available, "held"))

pinned = re.search(r'channel = "([^"]+)"', (ROOT / "rust-toolchain.toml").read_text()).group(1)
# rustup check exits 100 when an update is available.
m = re.search(r"^stable\S* .*?(\d+\.\d+\.\d+)(?: \([^)]*\))?(?: -> (\d+\.\d+\.\d+))?", run("rustup", "check", ok=(0, 100)).stdout, re.M)
if not m:
    sys.exit("rustup check does not list the stable toolchain")
stable = m.group(2) or m.group(1)
if stable != pinned:
    rows.append(("rust", "toolchain", pinned, stable, "held"))

for row in rows:
    print("{:<6} {:<30} {:<16} -> {:<16} {}".format(*row))
if others:
    print(f"crate  {others} indirect crates have updates in range (cargo update)")
if not rows and not others:
    print("Everything is at its latest stable release.")
sys.exit(1 if rows or others else 0)
