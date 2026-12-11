#!/usr/bin/env python3
"""Bump the game version in VERSION + CHANGELOG.md.

Usage:
    bump_version.py <bugfix|minor|major> "summary" [--commit] [--date YYYY-MM-DD]
    bump_version.py --check          # print current version, validate, exit 0/1

Rules enforced: valid format, never decrease, never skip, never reuse a
version already in CHANGELOG.md. This is the ONLY place version arithmetic
lives (display code just reads VERSION).
"""
import re, subprocess, sys
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VERSION_FILE = ROOT / "VERSION"
CHANGELOG = ROOT / "CHANGELOG.md"
PATTERN = re.compile(r"^(\d+)\.(\d{2})v$")
INCREMENTS = {"bugfix": 1, "minor": 1, "major": 10}  # in hundredths: +0.01 / +0.1
LABELS = {"bugfix": "Bug fix", "minor": "Minor update", "major": "Major update"}
ENTRY_RE = re.compile(r"^## Version (\S+)", re.M)


def read_version():
    text = VERSION_FILE.read_text().strip()
    m = PATTERN.match(text)
    if not m:
        sys.exit(f"error: VERSION contains invalid version {text!r} (expected e.g. 0.01v)")
    return int(m.group(1)) * 100 + int(m.group(2)), text


def format_version(hundredths):
    return f"{hundredths // 100}.{hundredths % 100:02d}v"


def logged_versions():
    return set(ENTRY_RE.findall(CHANGELOG.read_text())) if CHANGELOG.exists() else set()


def prepend_changelog(new_version, label, summary, when):
    text = CHANGELOG.read_text()
    entry = (f"## Version {new_version} — {when}\n"
             f"- **Category:** {label}\n"
             f"- **Changes:** {summary}\n\n")
    # Newest first: insert before the first existing "## Version" entry.
    m = ENTRY_RE.search(text)
    idx = m.start() if m else len(text)
    CHANGELOG.write_text(text[:idx] + entry + text[idx:])


def main(argv):
    if "--check" in argv:
        n, text = read_version()
        problems = []
        if text not in logged_versions():
            problems.append(f"VERSION {text} has no CHANGELOG entry")
        if problems:
            sys.exit("INVALID: " + "; ".join(problems))
        print(text)
        return 0

    args = [a for a in argv if not a.startswith("--")]
    commit = "--commit" in argv
    when = date.today().isoformat()
    for a in argv:
        if a.startswith("--date="):
            when = a.split("=", 1)[1]

    if len(args) < 2 or args[0] not in INCREMENTS:
        sys.exit('usage: bump_version.py <bugfix|minor|major> "summary" [--commit] [--date=YYYY-MM-DD]')
    kind, summary = args[0], " ".join(args[1:]).strip()
    if not summary:
        sys.exit("error: a one-line summary of the change is required")

    current, current_text = read_version()
    new_version = format_version(current + INCREMENTS[kind])
    if current + INCREMENTS[kind] <= current:  # belt-and-braces: never decrease
        sys.exit("error: refusing to decrease version")
    if new_version in logged_versions() or new_version == current_text:
        sys.exit(f"error: version {new_version} already released — refusing to overwrite/skip")

    VERSION_FILE.write_text(new_version + "\n")
    prepend_changelog(new_version, LABELS[kind], summary, when)

    if commit:
        def run(*cmd):
            r = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
            if r.returncode != 0:
                sys.exit(f"error: {' '.join(cmd)} failed:\n{r.stderr}{r.stdout}")
        run("git", "add", "VERSION", "CHANGELOG.md")
        run("git", "commit", "-m", f"Release {new_version} ({LABELS[kind].lower()}): {summary}")

    print(new_version)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
