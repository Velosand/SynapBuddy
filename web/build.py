"""Build the static browser client. Run with --serve for local development."""
import argparse
import functools
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "web" / "dist"
TARGET = "wasm32-unknown-unknown"


def build():
    bindgen = shutil.which("wasm-bindgen") or shutil.which(
        "wasm-bindgen", path=str(ROOT / "target" / "tools")
    )
    if not bindgen:
        raise SystemExit("Install wasm-bindgen-cli as described in README.md")
    subprocess.run(
        ["cargo", "build", "--locked", "-p", "synapbuddy", "--profile", "web",
         "--target", TARGET, "--target-dir", ROOT / "target"],
        cwd=ROOT, check=True,
    )
    wasm = ROOT / "target" / TARGET / "web" / "synapbuddy.wasm"
    subprocess.run(
        [bindgen, wasm, "--target", "web", "--no-typescript", "--out-dir", DIST],
        check=True,
    )
    shutil.copyfile(ROOT / "web" / "index.html", DIST / "index.html")
    shutil.copyfile(ROOT / "assets" / "fonts" / "license.txt", DIST / "font-license.txt")
    shutil.copyfile(ROOT / "LICENSE", DIST / "license.txt")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--serve", action="store_true")
    args = parser.parse_args()
    build()
    if args.serve:
        handler = functools.partial(SimpleHTTPRequestHandler, directory=str(DIST))
        with ThreadingHTTPServer(("127.0.0.1", 8080), handler) as server:
            print("SynapBuddy at http://127.0.0.1:8080")
            server.serve_forever()
