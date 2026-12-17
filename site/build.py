#!/usr/bin/env python3
"""Baut die Landingpage nach `site/dist`.

    python3 site/build.py                    # Version aus `latest.json` des Branches `updates`
    python3 site/build.py --version 0.6.1 --date 2026-12-12
    python3 site/build.py --fertig           # bricht ab, solange ein Platzhalter `[[…]]` offen ist

Die Texte stehen in `texte.json` (Deutsch und Englisch), die Rechtstexte in `recht/`. Die Seite lädt
nichts von fremden Servern; das Skript braucht nur die Standardbibliothek.
"""
import argparse
import json
import pathlib
import re
import shutil
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
ADDRESS = "https://lamella.dorianzwanzig.de"
REPOSITORY = "https://github.com/dozwa/lamella"
COFFEE = "https://buymeacoffee.com/dzwanzig"
MONTHS = {
    "de": "Januar Februar März April Mai Juni Juli August September Oktober November Dezember".split(),
    "en": "January February March April May June July August September October November December".split(),
}
# Seiten je Sprache: Ordner (von der Wurzel aus), Namen der beiden Rechtsseiten.
PAGES = {
    "de": {"dir": "", "imprint_page": "impressum.html", "privacy_page": "datenschutz.html", "name": "Deutsch"},
    "en": {"dir": "en/", "imprint_page": "imprint.html", "privacy_page": "privacy.html", "name": "English"},
}


def released():
    """Version und Datum der veröffentlichten App, aus `latest.json` auf dem Branch `updates`."""
    text = subprocess.run(
        ["git", "-C", str(HERE), "show", "origin/updates:latest.json"], capture_output=True, text=True, check=True
    ).stdout
    latest = json.loads(text)
    return latest["version"], latest["pub_date"][:10]


def long_date(day, lang):
    year, month, date = (int(part) for part in day.split("-"))
    name = MONTHS[lang][month - 1]
    return f"{date}. {name} {year}" if lang == "de" else f"{date} {name} {year}"


def lamellae(alt):
    """Die Reihe der Lamellen als SVG: viele graue Striche, wenige fallen korallrot hindurch."""
    through = {7, 19, 26, 41, 48, 63, 77, 84}
    bars, order = [], 0
    for index in range(96):
        x = 4 + index * 10
        if index in through:
            bars.append(f'<rect class="through" style="--i:{order}" x="{x}" y="92" width="3" height="46" rx="1.5"/>')
            order += 1
        else:
            height = 58 + (index * 7) % 11
            bars.append(f'<rect class="bar" x="{x}" y="{70 - height}" width="3" height="{height}" rx="1.5"/>')
    return f'<svg viewBox="0 0 964 140" role="img" aria-label="{alt}">' + "".join(bars) + "</svg>"


def fill(template, values):
    """Setzt `{{name}}` ein, auch in eingesetzten Texten; ein unbekannter Name ist ein Fehler."""
    for _ in range(3):
        template = re.sub(r"\{\{(\w+)\}\}", lambda found: str(values[found.group(1)]), template)
    return template


def main():
    parser = argparse.ArgumentParser(description="Baut die Landingpage nach site/dist.")
    parser.add_argument("--version")
    parser.add_argument("--date", help="Tag der Version, JJJJ-MM-TT")
    parser.add_argument("--fertig", action="store_true", help="abbrechen, solange Platzhalter [[…]] offen sind")
    args = parser.parse_args()
    version, day = (args.version, args.date) if args.version and args.date else released()

    texts = json.loads((HERE / "texte.json").read_text(encoding="utf-8"))
    page = (HERE / "seite.html").read_text(encoding="utf-8")
    legal = (HERE / "recht.html").read_text(encoding="utf-8")
    out = HERE / "dist"
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir()
    for name in ("style.css", "img", "schrift"):
        source = HERE / name
        shutil.copytree(source, out / name) if source.is_dir() else shutil.copy(source, out / name)

    files = f"{REPOSITORY}/releases/download/v{version}"
    open_marks = []
    for lang, where in PAGES.items():
        other = "en" if lang == "de" else "de"
        root = "../" if where["dir"] else ""
        values = {
            **texts[lang],
            "lang": lang,
            "root": root,
            "home": "./",
            "address": ADDRESS,
            "path": "/" + where["dir"],
            "other_lang": other,
            "other_name": PAGES[other]["name"],
            "other_home": "en/" if lang == "de" else "../",
            "repository": REPOSITORY,
            "guide": f"{REPOSITORY}/wiki",
            "coffee": COFFEE,
            "version": version,
            "date": long_date(day, lang),
            "url_mac": f"{files}/Lamella_{version}_aarch64.dmg",
            "url_windows": f"{files}/Lamella_{version}_x64-setup.exe",
            "url_linux": f"{files}/Lamella_{version}_x64.AppImage",
            "url_deb": f"{files}/lamella_{version}_amd64.deb",
            "imprint_page": where["imprint_page"],
            "privacy_page": where["privacy_page"],
            "lamellae": lamellae(texts[lang]["lamellae_alt"]),
        }
        folder = out / where["dir"]
        folder.mkdir(exist_ok=True)
        written = {"index.html": fill(page, values)}
        for source, target, key in (("impressum", "imprint_page", "imprint"), ("datenschutz", "privacy_page", "privacy")):
            body = (HERE / "recht" / f"{source}.{lang}.html").read_text(encoding="utf-8")
            written[where[target]] = fill(legal, {**values, "legal_title": values[key], "legal_body": body})
        for name, text in written.items():
            (folder / name).write_text(text, encoding="utf-8")
            if "[[" in text:
                open_marks.append(where["dir"] + name)

    print(f"Landingpage für Version {version} ({day}) in {out}")
    if open_marks:
        print("Offene Platzhalter [[…]] in: " + ", ".join(open_marks))
        if args.fertig:
            sys.exit(1)


if __name__ == "__main__":
    main()
