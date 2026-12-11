# Versioning

`VERSION` (repo root) is the single source of truth. It always contains
exactly one line, e.g. `0.01v`. The game displays it in the main menu
and the pause menu.

## Increments

| Change type                                  | Increment | Example            |
|----------------------------------------------|-----------|--------------------|
| Bug fix (completed, tested)                  | `+0.01`   | `0.01v` → `0.02v`  |
| Minor update (small feature, balance, UI)    | `+0.01`   | `0.02v` → `0.03v`  |
| Major update (new system / substantial content) | `+0.1` | `0.09v` → `0.19v` → `0.29v` |

Arithmetic is on the numeric value, formatted to two decimals + `v`.
Note: `0.99v` + major = `1.09v` (normal numeric addition, no rollover special-casing).

## Release procedure (when a change is completed AND tested)

```bash
./tools/bump_version.sh bugfix "Fixed server placement collision"
./tools/bump_version.sh minor  "Added server rack lighting toggle"
./tools/bump_version.sh major  "Added complete cooling simulation"

# Add --commit to also commit "Release X.XXv" (VERSION + CHANGELOG only):
./tools/bump_version.sh bugfix "Fixed electricity calculation" --commit

# Then push when authenticated:
git push
```

Each bump:
1. Reads `VERSION`, validates the format, applies the increment.
2. Refuses to decrease, skip, or reuse a version already in `CHANGELOG.md`.
3. Writes the new `VERSION` and prepends a dated entry to `CHANGELOG.md`.
4. Optionally commits. Milestone/release commits are titled `Release X.XXv`.

## Rules

- Never skip, decrease, or overwrite a version.
- Never bump per file-save — only for a completed, tested change.
- Never publish a version that has not passed testing.
- Keep Git history and `CHANGELOG.md` synchronized; include the version
  in GitHub release notes and milestone commits.
- The displayed version is read at runtime from `VERSION` — do not hardcode
  it anywhere in game code (the loaders in `src/` do this correctly).
