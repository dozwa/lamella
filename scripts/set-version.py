#!/usr/bin/env python3
"""Setzt die Version der App in jeder Datei, die sie nennt, oder prüft, dass alle übereinstimmen.

    python3 scripts/set-version.py 0.4.0-dev        # Branch dev: die Dev-App
    python3 scripts/set-version.py 0.4.0            # der Commit, der als v0.4.0 getaggt wird
    python3 scripts/set-version.py --check          # alle Dateien nennen dieselbe Version
    python3 scripts/set-version.py --check v0.4.0   # … und es ist die dieses Tags, keine Dev-Version

Eine Version ist MAJOR.MINOR.PATCH, auf dem Branch dev mit „-dev“ dahinter.
"""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VERSION = re.compile(r"^\d+\.\d+\.\d+(-dev)?$")
# die eigenen Pakete des Workspace in Cargo.lock
PACKAGES = ["open-review-tool", "ort-core", "ort-verify"]
NPM = "open-review-tool"


def held():
    """Wo die Version steht: Datei -> Version."""
    cargo = re.search(r'\[workspace\.package\]\nversion = "([^"]+)"', (ROOT / "Cargo.toml").read_text())
    lock = (ROOT / "Cargo.lock").read_text()
    found = {
        "Cargo.toml": cargo.group(1) if cargo else None,
        "app/src-tauri/tauri.conf.json": json.loads((ROOT / "app/src-tauri/tauri.conf.json").read_text())["version"],
        "app/package.json": json.loads((ROOT / "app/package.json").read_text())["version"],
        "app/package-lock.json": json.loads((ROOT / "app/package-lock.json").read_text())["packages"][""]["version"],
    }
    for name in PACKAGES:
        entry = re.search(rf'name = "{name}"\nversion = "([^"]+)"', lock)
        found[f"Cargo.lock ({name})"] = entry.group(1) if entry else None
    return found


def replace(path, pattern, replacement, count=1):
    text = (ROOT / path).read_text()
    changed, n = re.subn(pattern, replacement, text, count=count, flags=re.M)
    if n != count:
        sys.exit(f"{path}: {count} Stelle(n) für die Version erwartet, {n} gefunden")
    (ROOT / path).write_text(changed)


def main():
    args = sys.argv[1:]
    if args[:1] == ["--check"]:
        found = held()
        versions = set(found.values())
        if len(versions) != 1 or None in versions:
            sys.exit("Die Dateien nennen nicht dieselbe Version:\n" + "\n".join(f"  {where}: {version}" for where, version in found.items()))
        version = versions.pop()
        if not VERSION.match(version):
            sys.exit(f"{version} ist nicht MAJOR.MINOR.PATCH, mit oder ohne -dev dahinter")
        if len(args) > 1:
            if args[1] != f"v{version}":
                sys.exit(f"Das Tag ist {args[1]}, die Dateien nennen {version}: Eine Version wird als v{version} getaggt")
            if version.endswith("-dev"):
                sys.exit(f"{version} ist eine Dev-Version und wird nicht veröffentlicht.")
        print(version)
        return
    if len(args) != 1 or not VERSION.match(args[0]):
        sys.exit(__doc__)
    version = args[0]
    replace("Cargo.toml", r'(\[workspace\.package\]\nversion = )"[^"]+"', rf'\1"{version}"')
    replace("app/src-tauri/tauri.conf.json", r'^(  "version": )"[^"]+"', rf'\1"{version}"')
    replace("app/package.json", r'^(  "version": )"[^"]+"', rf'\1"{version}"')
    replace("app/package-lock.json", rf'\A(\{{\n  "name": "{NPM}",\n  "version": )"[^"]+"', rf'\1"{version}"')
    replace("app/package-lock.json", rf'(    "": \{{\n      "name": "{NPM}",\n      "version": )"[^"]+"', rf'\1"{version}"')
    for name in PACKAGES:
        replace("Cargo.lock", rf'(name = "{name}"\nversion = )"[^"]+"', rf'\1"{version}"')
    print(f"Die Version ist {version} in: " + ", ".join(held()))


main()
