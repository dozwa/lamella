#!/usr/bin/env python3
"""Die Datei, aus der eine installierte App von einer Version erfährt, und ob Versionen für Updates gebaut werden.

    python3 scripts/latest-json.py key
        Sagt, ob `app/src-tauri/tauri.updater.conf.json` den öffentlichen Schlüssel für Updates
        trägt („yes“ oder „no“). Ohne ihn wird eine Version wie bisher gebaut und kann sich nicht
        selbst aktualisieren.

    python3 scripts/latest-json.py write --tag v0.4.0 --signatures ORDNER --notes DATEI [--compatibility DATEI] [--out latest.json]
        Schreibt latest.json für die Version `--tag`, in der Form, die Tauris Updater liest: die
        Version, was sich geändert hat, der Tag, und je System die Datei und ihre Signatur. ORDNER
        enthält die `.sig`-Dateien der Version unter den Namen, die sie auf GitHub haben; jede
        steht für die Datei gleichen Namens ohne `.sig`. Die Dateien werden dort genannt, wo sie
        nach dem Veröffentlichen liegen:
        https://github.com/<Repository>/releases/download/<Tag>/<Name>.
        Mit `--no-files` statt `--signatures` nennt sie keine Dateien: Eine Version ohne Schlüssel
        für Updates wird der App trotzdem als neuer gezeigt und von Hand installiert.
        Mit `--compatibility DATEI` kommt die Ausgabe von `ort-verify --compatibility` dazu:
        Die App warnt, wenn die neue Version etwas schreibt, das ältere nicht mehr lesen.

    python3 scripts/latest-json.py newer --tag v0.4.0 --new DATEI [--old DATEI]
        Sagt, ob DATEI, das latest.json der Version `--tag`, die Datei ersetzen soll, die Apps
        jetzt lesen („yes“ oder „no“): nur eine neuere Version. Bricht mit Fehler ab, wenn DATEI
        nicht zu dieser Version gehört: andere Version oder Dateien von einem anderen Ort.

Apps lesen diese Datei vom Branch `updates` (siehe `app/src-tauri/src/update.rs` und
`.github/workflows/updates.yml`).
"""

import argparse
import datetime
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPOSITORY = "dozwa/lamella"

# Wofür eine Datei ist, nach dem Ende ihres Namens: das System, wie der Updater es nennt.
KINDS = [(".app.tar.gz", "darwin"), ("-setup.exe", "windows"), (".AppImage", "linux")]
ARCHITECTURES = [(r"aarch64|arm64", "aarch64"), (r"x86_64|amd64|x64", "x86_64")]


def has_key():
    config = json.loads((ROOT / "app/src-tauri/tauri.updater.conf.json").read_text(encoding="utf-8"))
    return bool(config["plugins"]["updater"]["pubkey"].strip())


def platform(name):
    """Der Name des Updaters für das, wofür eine Datei ist („darwin-aarch64“, „windows-x86_64“), oder None."""
    for ending, system in KINDS:
        if name.endswith(ending):
            found = [arch for pattern, arch in ARCHITECTURES if re.search(rf"(?<![A-Za-z0-9])({pattern})(?![A-Za-z0-9])", name)]
            if not found:
                sys.exit(f"{name}: der Name nennt keine Architektur (aarch64 oder x64)")
            return f"{system}-{found[0]}"
    return None


def order(version):
    """Eine Version als etwas zum Vergleichen: 0.4.0-dev liegt vor 0.4.0 und vor 0.4.1."""
    found = re.fullmatch(r"v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+.*)?", version.strip())
    if not found:
        sys.exit(f"keine Version: {version!r}")
    parts = [(0, int(part), "") if part.isdigit() else (1, 0, part) for part in found[4].split(".")] if found[4] else []
    return (int(found[1]), int(found[2]), int(found[3]), 0 if parts else 1, parts)


def is_newer(tag, new, old):
    version = tag.removeprefix("v")
    if new.get("version") != version:
        sys.exit(f"die Datei ist für {new.get('version')!r}, nicht für {version}")
    files = f"https://github.com/{REPOSITORY}/releases/download/{tag}/"
    for name, file in (new.get("platforms") or {}).items():
        if not str(file.get("url", "")).startswith(files) or not file.get("signature"):
            sys.exit(f"{name}: keine signierte Datei der Version {tag}")
    return old is None or order(version) > order(str(old.get("version", "")))


def latest(tag, signatures, notes, compatibility, now):
    platforms = {}
    for file in sorted(Path(signatures).glob("*.sig")) if signatures else []:
        name = file.name.removesuffix(".sig")
        key = platform(name)
        if key is None:
            continue
        if key in platforms:
            sys.exit(f"zwei Dateien für {key}: {name} und {platforms[key]['url'].rsplit('/', 1)[1]}")
        platforms[key] = {"signature": file.read_text(encoding="utf-8").strip(), "url": f"https://github.com/{REPOSITORY}/releases/download/{tag}/{name}"}
    if not platforms and signatures:
        sys.exit(f"keine Signatur einer App in {signatures}")
    return {"version": tag.removeprefix("v"), "notes": notes.strip(), "pub_date": now.strftime("%Y-%m-%dT%H:%M:%SZ"), "compatibility": compatibility, "platforms": platforms}


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("key")
    write = commands.add_parser("write")
    write.add_argument("--tag", required=True)
    files = write.add_mutually_exclusive_group(required=True)
    files.add_argument("--signatures")
    files.add_argument("--no-files", action="store_true")
    write.add_argument("--notes", required=True)
    write.add_argument("--compatibility")
    write.add_argument("--out", default="latest.json")
    newer = commands.add_parser("newer")
    newer.add_argument("--tag", required=True)
    newer.add_argument("--new", required=True)
    newer.add_argument("--old")
    args = parser.parse_args()
    if args.command == "key":
        print("yes" if has_key() else "no")
        return
    if args.command == "newer":
        read = lambda file: json.loads(Path(file).read_text(encoding="utf-8"))
        old = read(args.old) if args.old and Path(args.old).is_file() else None
        print("yes" if is_newer(args.tag, read(args.new), old) else "no")
        return
    compatibility = json.loads(Path(args.compatibility).read_text(encoding="utf-8")) if args.compatibility else {}
    made = latest(args.tag, args.signatures, Path(args.notes).read_text(encoding="utf-8"), compatibility, datetime.datetime.now(datetime.timezone.utc))
    Path(args.out).write_text(json.dumps(made, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"{args.out}: {made['version']} für {', '.join(made['platforms']) or 'keine Dateien (von Hand zu installieren)'}")


if __name__ == "__main__":
    main()
