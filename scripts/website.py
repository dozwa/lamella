#!/usr/bin/env python3
"""Bringt Versionsnummer, Datum und Downloads der Landingpage (site/html) auf den Stand eines Release.

    python3 scripts/website.py check          # die Stellen sind da und nennen überall dieselbe Version (CI)
    python3 scripts/website.py set <datei>    # trägt das Release ein; <datei> ist die Ausgabe von
                                              # gh release view --json tagName,publishedAt,isDraft,assets

`set` ändert nichts, wenn das Release ein Entwurf ist oder eine Datei fehlt, auf die die Seite verweist.
Der Workflow website.yml ruft es auf, sobald ein Release veröffentlicht ist.
"""

import datetime
import json
import re
import sys
from pathlib import Path
from zoneinfo import ZoneInfo

HTML = Path(__file__).resolve().parent.parent / "site/html"
MONTHS = {
    "de": "Januar Februar März April Mai Juni Juli August September Oktober November Dezember".split(),
    "en": "January February March April May June July August September October November December".split(),
}
PAGES = {
    "index.html": (re.compile(r"Version (\d+\.\d+\.\d+) vom \d+\. \S+ \d{4}"), "de", "Version {version} vom {day}. {month} {year}"),
    "en/index.html": (re.compile(r"Version (\d+\.\d+\.\d+) of \d+ \S+ \d{4}"), "en", "Version {version} of {day} {month} {year}"),
}
# jede Datei, die die Seite anbieten muss; {} ist die Version
FILES = ["Lamella_{}_aarch64.dmg", "Lamella_{}_x64-setup.exe", "Lamella_{}_x64.AppImage", "lamella_{}_amd64.deb"]
LINK = re.compile(r'(https://github\.com/dozwa/lamella/releases/download/)v([^/"]+)/([^"]+)"')


def check(name, text):
    """Die Version, die eine Seite nennt. Bricht ab, wenn Text und Links nicht zusammenpassen."""
    line = PAGES[name][0].findall(text)
    if len(line) != 1:
        sys.exit(f"site/html/{name}: eine Zeile mit Version und Datum erwartet, {len(line)} gefunden")
    version = line[0]
    links = LINK.findall(text)
    if {tag for _, tag, _ in links} != {version} or {file for _, _, file in links} != {file.format(version) for file in FILES}:
        sys.exit(f"site/html/{name}: Die Downloads passen nicht zu Version {version}: {sorted({f'v{tag}/{file}' for _, tag, file in links})}")
    if text.count("/releases/download/") != len(links):
        sys.exit(f"site/html/{name}: Ein Download hat eine unerwartete Form")
    return version


def change(name, text, version, day):
    pattern, language, wording = PAGES[name]
    old = check(name, text)
    text = pattern.sub(wording.format(version=version, day=day.day, month=MONTHS[language][day.month - 1], year=day.year), text)
    text = LINK.sub(lambda link: f'{link[1]}v{version}/{link[3].replace(old, version)}"', text)
    if check(name, text) != version:
        sys.exit(f"site/html/{name}: Die Version ließ sich nicht setzen")
    return text


def main():
    args = sys.argv[1:]
    texts = {name: (HTML / name).read_text(encoding="utf-8") for name in PAGES}
    if args == ["check"]:
        versions = {name: check(name, text) for name, text in texts.items()}
        if len(set(versions.values())) != 1:
            sys.exit(f"Die Seiten nennen verschiedene Versionen: {versions}")
        print(versions["index.html"])
    elif len(args) == 2 and args[0] == "set":
        release = json.loads(Path(args[1]).read_text(encoding="utf-8"))
        tag = release["tagName"]
        if release["isDraft"] or not re.fullmatch(r"v\d+\.\d+\.\d+", tag):
            sys.exit(f"{tag} ist keine veröffentlichte Version")
        version = tag[1:]
        missing = {file.format(version) for file in FILES} - {asset["name"] for asset in release["assets"]}
        if missing:
            sys.exit(f"{tag} fehlen Dateien, auf die die Landingpage verweist: {', '.join(sorted(missing))}")
        day = datetime.datetime.fromisoformat(release["publishedAt"].replace("Z", "+00:00")).astimezone(ZoneInfo("Europe/Berlin"))
        # erst alles prüfen, dann schreiben
        changed = {name: change(name, text, version, day) for name, text in texts.items()}
        for name, text in changed.items():
            (HTML / name).write_text(text, encoding="utf-8")
        print(version)
    else:
        sys.exit(__doc__)


main()
