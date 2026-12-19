# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""Shared helpers for the repository checks.

These tests look at the files in the root of the repository (versions, configuration,
packaging, Docker, documentation). They use only the Python standard library and never
build or run the node. Run them from the repository root:

    python3 -m unittest discover -s tests/src/repo -t . -v
"""

import re
from pathlib import Path

try:  # Python 3.11 and newer
    import tomllib
except ImportError:  # pragma: no cover
    tomllib = None

try:
    import yaml
except ImportError:  # PyYAML is optional
    yaml = None

ROOT = Path(__file__).resolve().parents[3]

# Folders that hold build output or third-party data.
SKIP_DIRS = {"target", ".git", "node_modules", "corpus", "artifacts", "coverage"}

# Third-party source that is copied into the repository unchanged (see db/README.md).
SKIP_PREFIXES = ("db/src/", "vendor/", "crypto/src/ed25519-dalek/", "crypto/src/curve25519-dalek/",
                 "crypto/src/curve25519-derive/")

BIN_NAMES = ["xepay", "xepayd", "xepay-miner", "xepay-genesis"]

RELEASE_ARCHIVES = [
    "xepay-linux-x64.tar.gz",
    "xepay-linux-arm64.tar.gz",
    "xepay-macos-x64.tar.gz",
    "xepay-macos-arm64.tar.gz",
    "xepay-windows-x64.zip",
]


def read(rel):
    """Text of a file of the repository (UTF-8)."""
    return (ROOT / rel).read_text(encoding="utf-8")


def read_rpc():
    """The RPC source: the server (`rpc/src/rpc.rs`) and the command files (`rpc/src/handlers/*.rs`)."""
    parts = [read("rpc/src/rpc.rs")]
    parts += [p.read_text(encoding="utf-8") for p in sorted((ROOT / "rpc" / "src" / "handlers").glob("*.rs"))]
    return "\n".join(parts)


def exists(rel):
    return (ROOT / rel).exists()


def walk(suffixes=None, names=None):
    """All repository files with one of the suffixes or names, without build output."""
    found = []
    for path in sorted(ROOT.rglob("*")):
        if not path.is_file():
            continue
        parts = set(path.relative_to(ROOT).parts)
        if parts & SKIP_DIRS:
            continue
        if rel(path).startswith(SKIP_PREFIXES):
            continue
        if suffixes and path.suffix in suffixes:
            found.append(path)
        elif names and path.name in names:
            found.append(path)
    return found


def rel(path):
    return str(path.relative_to(ROOT))


def cargo_version():
    return tomllib.loads(read("Cargo.toml"))["package"]["version"]


def const_u16(name):
    """Value of `pub const NAME: u16 = N;` in consensus/src/spec.rs."""
    match = re.search(r"pub const %s: u16 = (\d+);" % re.escape(name), read("consensus/src/spec.rs"))
    if not match:
        raise AssertionError("constant %s not found in spec.rs" % name)
    return int(match.group(1))
