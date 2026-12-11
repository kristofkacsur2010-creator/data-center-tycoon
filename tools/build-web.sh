#!/usr/bin/env bash
# Build the web bundle into dist/ without Trunk (uses wasm-bindgen directly).
# Requires: rustup target wasm32-unknown-unknown, wasm-bindgen CLI.
#   cargo install wasm-bindgen-cli --locked
#   ./tools/build-web.sh
set -euo pipefail
cd "$(dirname "$0")/.."
export TMPDIR="${TMPDIR:-$PWD/.cargo-tmp}"
mkdir -p "$TMPDIR" dist

cargo build --target wasm32-unknown-unknown --release
wasm-bindgen --target web --out-dir dist --out-name datacenter-tycoon \
  target/wasm32-unknown-unknown/release/datacenter-tycoon.wasm

cp VERSION dist/VERSION

# dist/index.html: same shell as index.html, but loads the bindgen output
# explicitly instead of Trunk's data-trunk tags.
python3 - <<'PY'
import re, pathlib
html = pathlib.Path("index.html").read_text()
html = re.sub(r'<link data-trunk[^>]*>\n?', '', html)
html = html.replace(
    "</body>",
    """<script type="module">
  import init from "./datacenter-tycoon.js";
  init().then(() => { document.getElementById("loading")?.remove(); });
</script>
</body>""",
)
pathlib.Path("dist/index.html").write_text(html)
print("Wrote dist/index.html")
PY

echo "Web build ready in dist/ — serve it with:  python3 -m http.server 8000 --directory dist"
