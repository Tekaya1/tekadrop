#!/bin/sh
# Writes THIRD_PARTY.md: every library in the Windows app, with its licence.
set -e
cd "$(dirname "$0")/.."
export CARGO=${CARGO:-cargo}
python3 - <<'PY'
import json, os, subprocess
from pathlib import Path

meta = json.loads(subprocess.check_output(
    [os.environ["CARGO"], "metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-msvc"]))
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
todo, seen = list(meta["workspace_members"]), set()
while todo:
    here = todo.pop()
    if here in seen:
        continue
    seen.add(here)
    # Only what ends up in the program, not tools used while building it.
    todo += [d["pkg"] for d in nodes[here]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
rust = sorted({(p["name"], p["version"], p["license"] or "see its files") for i in seen
               for p in [packages[i]] if i not in meta["workspace_members"]})

npm = []
lock = json.loads(Path("package-lock.json").read_text())
for path, p in lock["packages"].items():
    if path and not p.get("dev") and not p.get("optional"):
        npm.append((path.split("node_modules/")[-1], p["version"], p.get("license", "see its files")))
npm.sort()

out = ["# Libraries used by TekaDrop", "",
       "Made by `scripts/third-party.sh`. Their licence texts are in the sources of each library.", ""]
for title, rows in (("Rust", rust), ("Interface", npm)):
    out += [f"## {title} ({len(rows)})", "", "| Name | Version | Licence |", "|---|---|---|"]
    out += [f"| {n} | {v} | {l} |" for n, v, l in rows] + [""]
Path("THIRD_PARTY.md").write_text("\n".join(out))
strict = [(n, l) for n, _, l in rust + npm if any(x in l for x in ("GPL", "MPL", "EUPL", "CDDL", "see its"))]
print(f"{len(rust)} Rust and {len(npm)} interface libraries. To read closely: {strict or 'none'}")
PY
