// Browser/web version: fetch the root VERSION file (served alongside the game).
// Never hardcode the version in game code — always use getVersion() so the
// main menu and pause menu stay in sync with VERSION / CHANGELOG.md.

let _cached = null;

/** @returns {Promise<string>} e.g. "0.01v" (falls back to "unknown" offline) */
export async function getVersion() {
  if (_cached === null) {
    try {
      const res = await fetch("VERSION");
      _cached = res.ok ? (await res.text()).trim() || "unknown" : "unknown";
    } catch {
      _cached = "unknown";
    }
  }
  return _cached;
}

/** Display string for menus, e.g. "Version 0.01v". */
export async function versionLabel() {
  return `Version ${await getVersion()}`;
}

/** Fill every `[data-version]` element — use in both main and pause menus:
 *    <span data-version></span>  inside each menu's HTML. */
export async function applyVersionLabels(root = document) {
  const label = await versionLabel();
  root.querySelectorAll("[data-version]").forEach((el) => { el.textContent = label; });
  return label;
}
