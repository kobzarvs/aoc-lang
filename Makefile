# Build and installation workflow for aoc-lang (macOS & Linux).
# Compatible with macOS system GNU Make 3.81 and GNU Make 4.x.

SHELL := /bin/bash
UNAME_S := $(shell uname -s)

CARGO ?= cargo
NPM ?= npm
NODE ?= node
PYTHON ?= python3
WASM_PACK ?= wasm-pack

BIN_DIR ?= $(HOME)/.cargo/bin
SDK_DIR ?= $(HOME)/.local/share/aoclang/sdk
AGY_PLUGIN_DIR ?= $(HOME)/.gemini/config/plugins/aoclang

ifeq ($(UNAME_S),Darwin)
CHROME_EXT_DIR ?= $(HOME)/Library/Application Support/aoclang/chrome-extension
else
CHROME_EXT_DIR ?= $(HOME)/.local/share/aoclang/chrome-extension
endif

RUST_BINS := aoc aoclangc aoclang-lsp aoclang-rustmeta
SDK_CRATES := aoclang aoclang-aoc aoclang-rt-core aoclang-rt-alloc aoclang-rt-std aoclang-macros aoclang-core

.PHONY: all help build build-rust build-wasm build-wasm-bundle build-chrome build-agy-plugin \
	install install-bins install-sdk install-agy-plugin install-vscode \
	install-helix install-chrome open-chrome-ext test ci uninstall clean

all: build

help:
	@printf '%s\n' \
		'aoc-lang Makefile' \
		'' \
		'Build targets:' \
		'  make / make build        Build Rust release binaries, WASM, Chrome extension, Antigravity plugin' \
		'  make build-rust          Build release binaries (aoc, aoclangc, aoclang-lsp, aoclang-rustmeta)' \
		'  make build-wasm          Build aoclang-wasm (wasm-pack) and sync docs/devtools bindings' \
		'  make build-chrome        Build Chrome MV3 DevTools Studio extension (devtools/.output/chrome-mv3)' \
		'  make build-agy-plugin    Build Antigravity Studio MCP App server & UI' \
		'' \
		'Install targets:' \
		'  make install             Build & install binaries, SDK, Antigravity plugin, VS Code VSIX, Chrome ext' \
		'  make install-bins        Install release binaries into $(BIN_DIR) (+ ad-hoc codesign on macOS)' \
		'  make install-sdk         Install runtime SDK crates into $(SDK_DIR)' \
		'  make install-agy-plugin  Install Antigravity Studio MCP plugin into $(AGY_PLUGIN_DIR)' \
		'  make install-vscode      Package & install VS Code / Antigravity IDE .vsix extension' \
		'  make install-helix       Compile & install Helix tree-sitter grammar + queries' \
		'  make install-chrome      Copy built Chrome MV3 extension into $(CHROME_EXT_DIR)' \
		'  make open-chrome-ext     Open $(CHROME_EXT_DIR) in Finder / file manager for Load unpacked' \
		'' \
		'Verification & cleanup:' \
		'  make test                Run workspace and aoclang-wasm Rust test suites' \
		'  make ci                  Run the full CI gate locally (fmt, clippy, tests, kb, vsix, wasm, devtools, docs)' \
		'  make uninstall           Remove installed binaries, SDK, Antigravity plugin, and Chrome ext dir' \
		'  make clean               Remove Cargo targets, UI/docs/WASM outputs, and example .aocbuild dirs' \
		'' \
		'Overridable variables:' \
		'  BIN_DIR        = $(BIN_DIR)' \
		'  SDK_DIR        = $(SDK_DIR)' \
		'  AGY_PLUGIN_DIR = $(AGY_PLUGIN_DIR)' \
		'  CHROME_EXT_DIR = $(CHROME_EXT_DIR)'

build: build-rust build-wasm build-chrome build-agy-plugin

build-rust:
	$(CARGO) build --release --locked -p aoclang-cli -p aoclang-lsp -p aoclang-rustmeta --bins

build-wasm-bundle:
	@command -v "$(WASM_PACK)" >/dev/null 2>&1 || { \
		printf 'error: %s not found; install with: cargo install wasm-pack\n' "$(WASM_PACK)" >&2; \
		exit 1; \
	}
	bash aoclang-wasm/build-web.sh "$(WASM_PACK)"

build-wasm: build-wasm-bundle
	$(NPM) --prefix devtools run sync:wasm

build-chrome: build-wasm
	@if [ ! -d devtools/node_modules ]; then $(NPM) --prefix devtools ci; fi
	$(NPM) --prefix devtools run build

build-agy-plugin: build-wasm
	@if [ ! -d editors/antigravity-plugin/server/node_modules ]; then \
		$(NPM) --prefix editors/antigravity-plugin/server ci --omit=dev; \
	fi
	@if [ ! -d editors/antigravity-plugin/ui/node_modules ]; then \
		$(NPM) --prefix editors/antigravity-plugin/ui ci; \
	fi
	$(NPM) --prefix editors/antigravity-plugin/ui run build

install: install-bins install-sdk install-agy-plugin install-vscode install-chrome
	@if command -v hx >/dev/null 2>&1 || [ -d "$(HOME)/.config/helix" ]; then \
		$(PYTHON) editors/helix/install.py; \
	fi
	@printf '\n%s\n' \
		'aoc-lang installation complete:' \
		'  Binaries:           $(BIN_DIR) ($(RUST_BINS))' \
		'  Runtime SDK:        $(SDK_DIR)' \
		'  Antigravity plugin: $(AGY_PLUGIN_DIR)' \
		'  Chrome extension:   $(CHROME_EXT_DIR)' \
		'' \
		'Chrome MV3 note: open chrome://extensions, enable Developer mode,' \
		'click "Load unpacked" and choose: $(CHROME_EXT_DIR)' \
		'(or run `make open-chrome-ext`). Reload the extension after future rebuilds.'

install-bins: build-rust
	mkdir -p "$(BIN_DIR)"
	@for bin in $(RUST_BINS); do \
		install -m 755 "target/release/$$bin" "$(BIN_DIR)/$$bin"; \
		if [ "$(UNAME_S)" = "Darwin" ] && command -v codesign >/dev/null 2>&1; then \
			codesign -f -s - "$(BIN_DIR)/$$bin" >/dev/null 2>&1 || true; \
		fi; \
		printf 'installed %s -> %s/%s\n' "target/release/$$bin" "$(BIN_DIR)" "$$bin"; \
	done

install-sdk:
	mkdir -p "$(SDK_DIR)"
	@for crate in $(SDK_CRATES); do \
		rsync -a --delete --exclude target "$$crate/" "$(SDK_DIR)/$$crate/"; \
	done
	@printf '%s\n' \
		'[workspace]' \
		'resolver = "3"' \
		'members = [' \
		'    "aoclang",' \
		'    "aoclang-aoc",' \
		'    "aoclang-core",' \
		'    "aoclang-macros",' \
		'    "aoclang-rt-alloc",' \
		'    "aoclang-rt-core",' \
		'    "aoclang-rt-std",' \
		']' > "$(SDK_DIR)/Cargo.toml"
	@printf 'installed runtime SDK -> %s\n' "$(SDK_DIR)"

install-agy-plugin: build-agy-plugin
	$(NODE) editors/antigravity-plugin/install.mjs --dest "$(AGY_PLUGIN_DIR)"

install-vscode:
	$(PYTHON) editors/vscode/install.py

install-helix:
	$(PYTHON) editors/helix/install.py

install-chrome: build-chrome
	mkdir -p "$(CHROME_EXT_DIR)"
	rsync -a --delete devtools/.output/chrome-mv3/ "$(CHROME_EXT_DIR)/"
	@printf 'installed Chrome MV3 extension -> %s\n' "$(CHROME_EXT_DIR)"

open-chrome-ext:
	@if [ ! -d "$(CHROME_EXT_DIR)" ]; then \
		printf 'error: %s does not exist; run `make install-chrome` first\n' "$(CHROME_EXT_DIR)" >&2; \
		exit 1; \
	fi
	@if [ "$(UNAME_S)" = "Darwin" ]; then \
		open "$(CHROME_EXT_DIR)"; \
	else \
		xdg-open "$(CHROME_EXT_DIR)"; \
	fi

test:
	$(CARGO) test --locked --workspace
	$(CARGO) test --locked --manifest-path aoclang-wasm/Cargo.toml

ci:
	$(CARGO) fmt --all -- --check
	$(CARGO) fmt --manifest-path aoclang-wasm/Cargo.toml --all -- --check
	$(CARGO) clippy --locked --workspace --all-targets -- -D warnings
	$(CARGO) clippy --locked --manifest-path aoclang-wasm/Cargo.toml --all-targets -- -D warnings
	$(CARGO) test --locked --workspace
	$(CARGO) test --locked --manifest-path aoclang-wasm/Cargo.toml
	$(PYTHON) -I kb/tools/lint.py
	$(PYTHON) editors/vscode/install.py --verify-only
	$(MAKE) build-wasm-bundle
	$(NPM) --prefix devtools run verify:wasm
	$(NODE) devtools/scripts/test-wasm.mjs --built
	$(NODE) devtools/scripts/test-wasm.mjs
	$(NODE) editors/vscode/test-run.cjs
	$(PYTHON) -m unittest discover -s editors/helix
	@if [ ! -d editors/antigravity-plugin/server/node_modules ]; then \
		$(NPM) --prefix editors/antigravity-plugin/server ci --omit=dev; \
	fi
	@if [ ! -d editors/antigravity-plugin/ui/node_modules ]; then \
		$(NPM) --prefix editors/antigravity-plugin/ui ci; \
	fi
	$(NPM) --prefix editors/antigravity-plugin/ui run typecheck
	$(NPM) --prefix editors/antigravity-plugin/ui run build
	$(NODE) editors/antigravity-plugin/test/revisions.mjs
	@tmp_agy_dir=$$(mktemp -d); \
	rc=0; \
	$(NODE) editors/antigravity-plugin/install.mjs --dest "$$tmp_agy_dir" && \
	$(NODE) editors/antigravity-plugin/test/e2e.mjs --plugin-dir "$$tmp_agy_dir" || rc=$$?; \
	rm -rf "$$tmp_agy_dir"; \
	exit $$rc
	@if [ ! -d docs/node_modules ]; then $(NPM) --prefix docs ci; fi
	@if [ ! -d devtools/node_modules ]; then $(NPM) --prefix devtools ci; fi
	$(NPM) --prefix devtools run typecheck
	$(NPM) --prefix devtools run test
	$(NPM) --prefix devtools run build
	$(NPM) --prefix docs run check
	$(NPM) --prefix docs run build:pages

uninstall:
	@for bin in $(RUST_BINS); do \
		rm -f "$(BIN_DIR)/$$bin"; \
	done
	rm -rf "$(SDK_DIR)" "$(AGY_PLUGIN_DIR)" "$(CHROME_EXT_DIR)"
	@printf 'uninstalled aoc-lang binaries, SDK, Antigravity plugin, and Chrome extension copy\n'

clean:
	$(CARGO) clean
	$(CARGO) clean --manifest-path aoclang-wasm/Cargo.toml
	rm -rf docs/dist docs/.astro docs/public/wasm \
		devtools/.output devtools/dist-harness devtools/test-results devtools/playwright-report \
		editors/antigravity-plugin/ui/dist \
		.aocbuild examples/*/.aocbuild
