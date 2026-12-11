"""Read the current game version from the root VERSION file.

Never hardcode the version in game code — always call get_version() so the
main menu and pause menu stay in sync with VERSION / CHANGELOG.md.
"""
from pathlib import Path

# VERSION lives at the repo root, one level above src/
_VERSION_FILE = Path(__file__).resolve().parent.parent / "VERSION"
_cache: str | None = None


def get_version() -> str:
    """Return e.g. '0.01v'. Falls back to 'unknown' if VERSION is missing/unreadable"""
    global _cache
    if _cache is None:
        try:
            _cache = _VERSION_FILE.read_text().strip() or "unknown"
        except OSError:
            _cache = "unknown"
    return _cache


def version_label() -> str:
    """Display string for menus, e.g. 'Version 0.01v'."""
    return f"Version {get_version()}"


def draw_version(surface_or_draw, x: int, y: int, font=None, color=(255, 255, 255)):
    """Draw the version on a pygame surface (or any object with .blit like pygame's)."""
    text = version_label()
    if font is not None and hasattr(surface_or_draw, "blit"):
        surface_or_draw.blit(font.render(text, True, color), (x, y))
    return text


if __name__ == "__main__":
    print(version_label())  # main menu hook: print once at startup if useful
