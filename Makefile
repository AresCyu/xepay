# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

SHELL := /bin/bash
CARGO ?= cargo
# Compilers that run at once: every CPU by default (`make build JOBS=4` to change it). RocksDB takes
# about 1 GB of RAM per compiler, so lower it on a machine with little memory.
JOBS ?= $(shell nproc 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo 2)
TARGET ?=

.DEFAULT_GOAL := all
.PHONY: all build test repo-check fmt fmt-check clippy check audit clean help vectors vectors-check bump release man-check

ifneq ($(TARGET),)
CARGO_TARGET := --target $(TARGET)
BIN_DIR := target/$(TARGET)/release
else
CARGO_TARGET :=
BIN_DIR := target/release
endif

BINARIES := xepay xepayd xepay-miner xepay-genesis

all: build

check-cargo:
	@command -v $(CARGO) >/dev/null 2>&1 || { \
		echo "cargo not found. Install Rust from https://rustup.rs/"; \
		exit 1; \
	}

# The first build compiles RocksDB, and cargo shows nothing meanwhile: scripts/src/build-progress.sh
# prints its percentage, the time spent and a guess of the time left, from the log of build.rs.
build: check-cargo
	@log="$(BIN_DIR)/rocksdb-build.log"; rm -f "$$log"; \
	bash scripts/src/build-progress.sh "$$log" & progress=$$!; \
	XEPAY_ROCKSDB_JOBS=$(JOBS) $(CARGO) build --release --locked --bins -j $(JOBS) $(CARGO_TARGET); \
	status=$$?; kill $$progress 2>/dev/null; wait $$progress 2>/dev/null; exit $$status
	@for bin in $(BINARIES); do \
		cp "$(BIN_DIR)/$$bin" "./$$bin"; \
	done
	@echo "Binaries ready: $(BINARIES)"

test: check-cargo
	$(CARGO) test --workspace --all-targets --locked
	$(CARGO) test --workspace --doc --locked

fmt: check-cargo
	$(CARGO) fmt --all

fmt-check: check-cargo
	$(CARGO) fmt --all -- --check

clippy: check-cargo
	$(CARGO) clippy --workspace --all-targets --locked -- -D warnings

check: check-cargo
	$(CARGO) check --workspace --all-targets --locked

audit: check-cargo
	$(CARGO) audit

# Checks of the files in the repository root (versions, configuration, Docker, packaging, documents).
# Python 3.11 or newer is needed; the node is neither built nor run.
repo-check:
	python3 -m unittest discover -s tests/src/repo -t . -v

# Test vectors (test-vectors/src/*.json) are written by a pure Python program; nothing is compiled.
vectors:
	python3 test-vectors/src/generate.py

vectors-check:
	python3 test-vectors/src/generate.py --check

# Change the version everywhere:  make bump VERSION=0.3.0   (see scripts/src/bump-version.py --help)
bump:
	@test -n "$(VERSION)" || { echo "usage: make bump VERSION=X.Y.Z"; exit 2; }
	python3 scripts/src/bump-version.py $(VERSION)

# Make the release archive of one platform from built binaries:
#   make release PLATFORM=linux-x64      (see scripts/src/release.sh)
release:
	@test -n "$(PLATFORM)" || { echo "usage: make release PLATFORM=linux-x64|linux-arm64|macos-x64|macos-arm64|windows-x64"; exit 2; }
	scripts/src/release.sh $(PLATFORM) --bin-dir $(BIN_DIR) --out dist

# Read a manual page without installing it:  make man-check PAGE=man/src/xepay.1
man-check:
	@test -n "$(PAGE)" || { echo "usage: make man-check PAGE=man/src/xepay.1"; exit 2; }
	man -l $(PAGE)

ci: fmt-check clippy test repo-check vectors-check

clean:
	$(CARGO) clean
	@rm -f $(BINARIES)

help:
	@echo "Available targets:"
	@echo "  all        - build all binaries (default)"
	@echo "  build      - build release binaries on every CPU (JOBS=N to change) and copy them to the repository root"
	@echo "  test       - run all tests, including documentation tests"
	@echo "  fmt        - format the source code"
	@echo "  fmt-check  - check formatting without modifying files"
	@echo "  clippy     - run clippy with warnings treated as errors"
	@echo "  check      - run cargo check on all targets"
	@echo "  audit      - run cargo audit"
	@echo "  repo-check - check versions, configuration, Docker, packaging and documents (Python 3.11+)"
	@echo "  vectors    - write the test vectors again (test-vectors/src/generate.py)"
	@echo "  vectors-check - check that the test vectors are up to date"
	@echo "  bump       - change the version everywhere: make bump VERSION=X.Y.Z"
	@echo "  release    - make a release archive: make release PLATFORM=linux-x64"
	@echo "  man-check  - show a manual page: make man-check PAGE=man/src/xepay.1"
	@echo "  ci         - run fmt-check, clippy, test, repo-check and vectors-check"
	@echo "  clean      - remove the target directory and the copied binaries"
