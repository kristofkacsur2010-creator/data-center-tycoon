# Changelog

All notable changes to the game are recorded here.
Versions follow the scheme in [VERSIONING.md](VERSIONING.md):
bug fixes and minor updates add `0.01`, major updates add `0.1`.
Versions are never skipped, decreased, or overwritten.

## Version 0.02v — 2026-12-11
- **Category:** Bug fix
- **Changes:** Clean rebuild: fixed native winit platform error, Bevy B0001 query-conflict panics (player/ghost/rack transforms), HUD/menu despawn; verified end-to-end in browser (?autotest: rack->blade->power->income $3/s elec $0.12/s)

## Version 0.01v — 2026-12-11
- **Category:** Initial release
- **New features:**
  - Permanent automatic versioning system established (`VERSION` file, this changelog, bump tooling).
  - Version displayed in the main menu and pause menu (loaders in `src/version_display.py` / `src/version_display.js`).
- **Bug fixes:** None.
- **Improvements:** None yet — subsequent completed, tested changes will be recorded here one version at a time.

<!--
Entries are PREPENDED below this comment for each new version, newest first.
Use: ./tools/bump_version.sh <bugfix|minor|major> "summary of change"
That script updates VERSION, prepends the entry here, and (with --commit) commits with "Release X.XXv".
-->
