# rookcc

rookcc is the compiler for RookLang, the language a playbook's procedure is written in. It checks a program, reporting every fault with a stable code, and compiles it to rookbin, the versioned control-flow graph that rookrt runs and rook-gdb debugs. It is for roost, the RollRook app, editors and anyone writing playbooks.

## Usage

    cargo build --release
    target/release/rookcc check release.rook
    target/release/rookcc build release.rook -o release.rookbin
    target/release/rookcc check release.rook --format json

The input is the bare program a playbook keeps as its `source`. `check` exits 0 when nothing refuses the program and 1 when something does.

`rookcc outline release.rook` prints the program's outline with its diagnostics as JSON, the contract a UI draws charts from. Native hosts link `crates/rookcc-ffi` (`include/rookcc.h`, with `rookcc_check`, `rookcc_build` and `rookcc_outline`); the site and VS Code load the WebAssembly module, built with `cargo build -p rookcc-wasm --target wasm32-unknown-unknown --release` and driven by `crates/rookcc-wasm/js/rookcc.mjs`.

`cargo test` runs the tests. To check that the fixtures under `crates/rookcc/tests/fixtures/site` still match the site's RookLang pages, point it at a rollrook-site checkout:

    ROOKCC_SITE_DIR=../rollrook-site cargo test -p rookcc --test site_examples

To check that rookcc accepts and refuses what roost's `cawlang.py` does, but for the differences `crates/rookcc/tests/fixtures/parity/differences.txt` lists, point it at the directory holding `roost/` (python3 must be installed):

    ROOKCC_CAWLANG_DIR=../MuxShots/server cargo test -p rookcc --test parity

See [docs/rookbin.md](docs/rookbin.md) for the format, [docs/outline.md](docs/outline.md) for the outline, [docs/diagnostics.md](docs/diagnostics.md) for the codes, and [docs/language-notes.md](docs/language-notes.md) for what the compiler decides where the language docs are silent.

Pushing a tag `vX.Y.Z` builds `rookcc-<target>.tar.gz` for macOS and Linux, arm64 and x86-64, into a GitHub release (`.github/workflows/release.yml`), which roost's setup installs.
