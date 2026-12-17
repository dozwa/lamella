#!/usr/bin/env python3
"""Was der Release-Workflow am Repository tut, wenn `dev` nach `main` gemergt wurde.

    python3 scripts/release.py version  # auf main: aus der Dev-Version wird die Version, das Changelog
                                        # bekommt ihre Überschrift, ein Commit und das Tag entstehen
    python3 scripts/release.py dev      # auf dev: holt main zurück und geht unter der nächsten Nummer weiter

Keines von beiden pusht; das tut der Workflow. `version` schreibt `tag`, `version` und `is_new` nach
$GITHUB_OUTPUT und den Text des Release nach release-notes.md. Von Hand in einem Klon zeigen beide,
was ein Merge täte.
"""

import datetime
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
UNRELEASED = "## Auf `dev`, in keiner Version"
RELEASES = "## Versionen"
NOTHING = "Noch nichts."


def git(*args, check=True):
    done = subprocess.run(["git", *args], cwd=ROOT, text=True, capture_output=True)
    if check and done.returncode != 0:
        sys.exit(f"git {' '.join(args)}:\n{done.stdout}{done.stderr}")
    return done


def version(*args):
    done = subprocess.run([sys.executable, str(ROOT / "scripts/set-version.py"), *args], cwd=ROOT, text=True, capture_output=True)
    if done.returncode != 0:
        sys.exit(done.stdout + done.stderr)
    return done.stdout.strip()


def out(**values):
    for name, value in values.items():
        print(f"{name}={value}")
    if os.environ.get("GITHUB_OUTPUT"):
        with open(os.environ["GITHUB_OUTPUT"], "a") as file:
            file.writelines(f"{name}={value}\n" for name, value in values.items())


def move_changelog(released, today):
    """Hängt um, was unter der Dev-Überschrift steht, unter eine Überschrift der Version. Gibt das Umgehängte zurück."""
    path = ROOT / "CHANGELOG.md"
    text = path.read_text()
    if UNRELEASED not in text or RELEASES not in text:
        sys.exit(f"CHANGELOG.md braucht die Überschriften {UNRELEASED!r} und {RELEASES!r}")
    before, rest = text.split(UNRELEASED, 1)
    body, after = rest.split(RELEASES, 1)
    # der Platzhalter kann noch über den ersten Einträgen stehen
    body = body.strip().removeprefix(NOTHING).strip()
    if not body:
        return ""
    # eine Ebene tiefer: „### Neu“ steht unter der „###“-Überschrift der Version
    lower = re.sub(r"^(#{3,5}) ", r"#\1 ", body, flags=re.M)
    path.write_text(f"{before}{UNRELEASED}\n\n{NOTHING}\n\n{RELEASES}\n\n### {released} ({today})\n\n{lower}\n\n{after.lstrip()}")
    return body


def release():
    held = version("--check")
    released = held.removesuffix("-dev")
    tag = f"v{released}"
    if git("rev-parse", "-q", "--verify", f"refs/tags/{tag}", check=False).returncode == 0:
        if released != held:
            # main trägt wieder eine Dev-Version, deren Nummer schon veröffentlicht ist: dev hat main nach dem
            # letzten Release nicht zurückgeholt (Job „dev holt main zurück“). Still nichts zu tun hieße, dass
            # diese Änderungen nie in einer Version landen.
            sys.exit(
                f"{tag} gibt es schon, aber main trägt {held}. dev hat nach dem letzten Release die nächste "
                "Dev-Version nicht bekommen: `scripts/release.py dev` auf dev nachholen, dann neu mergen."
            )
        print(f"{tag} gibt es schon: nichts zu veröffentlichen.")
        out(tag=tag, version=released, is_new="false")
        return
    notes = ""
    if released != held:
        # Die Dev-Version kam mit einem Merge von dev. Nur ein Merge-Commit (oder ein Fast-Forward) hält die Commits
        # von dev in main; nach Squash oder Rebase wissen die Branches nicht mehr, was sie teilen, und main zurück
        # nach dev zu holen brächte jeden Eintrag des Changelogs doppelt.
        parents = len(git("rev-list", "--parents", "-n", "1", "HEAD").stdout.split()) - 1
        is_forward = git("merge-base", "--is-ancestor", "HEAD", "origin/dev", check=False).returncode == 0
        if parents < 2 and not is_forward:
            sys.exit("dev wurde nicht mit einem Merge-Commit nach main gebracht (Squash oder Rebase?). Nichts wurde veröffentlicht. dev noch einmal mit „Create a merge commit“ mergen.")
        version(released)
        notes = move_changelog(released, datetime.date.today().isoformat())
        git("commit", "-am", f"Version {released}")
    (ROOT / "release-notes.md").write_text((notes or "Siehe CHANGELOG.md.") + "\n")
    git("tag", tag)
    out(tag=tag, version=released, is_new="true")


def next_dev(released):
    major, minor, patch = (int(part) for part in released.split("-")[0].split("."))
    return f"{major}.{minor}.{patch + 1}-dev"


def dev():
    """`dev` nimmt `origin/main` und bekommt die Dev-Version nach der, die main trägt."""
    released = subprocess.run(["git", "show", "origin/main:Cargo.toml"], cwd=ROOT, text=True, capture_output=True, check=True).stdout
    released = re.search(r'\[workspace\.package\]\nversion = "([^"]+)"', released).group(1)
    if released.endswith("-dev"):
        sys.exit(f"main trägt {released}, eine Dev-Version: Es gibt nichts zurückzuholen")
    merge = git("merge", "--no-edit", "origin/main", check=False)
    if merge.returncode != 0:
        # beide Branches haben die Version geändert, seit sie sich zuletzt trafen (eine auf main reparierte Version):
        # dev nimmt erst die von main
        git("merge", "--abort")
        version(released)
        git("commit", "-am", "dev nimmt für den Merge die Version von main")
        merge = git("merge", "--no-edit", "origin/main", check=False)
        if merge.returncode != 0:
            git("merge", "--abort")
            sys.exit(f"dev und main lassen sich nicht ohne Hand mergen:\n{merge.stdout}{merge.stderr}\nmain selbst nach dev mergen und die Version auf {next_dev(released)} setzen.")
    following = next_dev(released)
    if version("--check") != following:
        version(following)
        git("commit", "-am", f"dev ist {following}")
    out(version=following)


if __name__ == "__main__":
    {"version": release, "dev": dev}.get(sys.argv[1] if len(sys.argv) == 2 else "", lambda: sys.exit(__doc__))()
