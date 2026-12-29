#!/usr/bin/env python3
"""Finalize wasm-pack's bundler output as the publishable `@quantwave/wasm` npm package.

Updates `package.json` with scoped name, exports map, sideEffects, repository,
license, and files list; copies `README.md` and `LICENSE` into the package dir.
"""

from __future__ import annotations

import json
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CARGO_TOML = ROOT / "quantwave-wasm" / "Cargo.toml"
WASM_README = ROOT / "quantwave-wasm" / "README.md"
ROOT_LICENSE = ROOT / "LICENSE"


def read_wasm_version() -> str:
    text = CARGO_TOML.read_text(encoding="utf-8")
    m = re.search(r'^version\s*=\s*"([^"]+)"', text, re.M)
    if not m:
        raise RuntimeError(f"Could not find version in {CARGO_TOML}")
    return m.group(1)


def main() -> int:
    pkg_dir = Path(sys.argv[1] if len(sys.argv) > 1 else "target/wasm-pkg").resolve()
    pkg_json_path = pkg_dir / "package.json"
    if not pkg_json_path.exists():
        print(f"ERROR: missing {pkg_json_path}", file=sys.stderr)
        return 1

    version = read_wasm_version()
    pkg = json.loads(pkg_json_path.read_text(encoding="utf-8"))
    pkg.update(
        {
            "name": "@quantwave/wasm",
            "version": version,
            "description": "Bit-identical Rust/WASM streaming & batch technical analysis indicators (201 bound indicators + 242 metadata entries).",
            "license": "MIT",
            "repository": {
                "type": "git",
                "url": "https://github.com/lavs9/quantwave.git",
                "directory": "quantwave-wasm",
            },
            "homepage": "https://lavs9.github.io/quantwave/",
            "bugs": {"url": "https://github.com/lavs9/quantwave/issues"},
            "sideEffects": False,
            "main": "./quantwave_wasm.js",
            "module": "./quantwave_wasm.js",
            "types": "./quantwave_wasm.d.ts",
            "exports": {
                ".": {
                    "types": "./quantwave_wasm.d.ts",
                    "import": "./quantwave_wasm.js",
                },
                "./quantwave_wasm_bg.wasm": "./quantwave_wasm_bg.wasm",
                "./package.json": "./package.json",
            },
            "files": [
                "quantwave_wasm_bg.wasm",
                "quantwave_wasm.js",
                "quantwave_wasm_bg.js",
                "quantwave_wasm.d.ts",
                "quantwave_wasm_bg.wasm.d.ts",
                "README.md",
                "LICENSE",
            ],
            "keywords": [
                "trading",
                "technical-analysis",
                "indicators",
                "wasm",
                "webassembly",
                "charts",
                "finance",
                "quantwave",
            ],
        }
    )
    pkg_json_path.write_text(json.dumps(pkg, indent=2) + "\n", encoding="utf-8")

    if WASM_README.exists():
        shutil.copy2(WASM_README, pkg_dir / "README.md")
    if ROOT_LICENSE.exists():
        shutil.copy2(ROOT_LICENSE, pkg_dir / "LICENSE")

    print(f"Prepared @quantwave/wasm@{version} in {pkg_dir}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
