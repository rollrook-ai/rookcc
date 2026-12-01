# runa-cc

runa-cc is the compiler for Runa, the language a cookbook's procedure is written in: a subset of Python in which only the agent is non-deterministic. It checks a program, types and all, reporting every fault with a stable code, and compiles it to runa-bin, the versioned control-flow graph that runa-rt runs and runa-gdb debugs. It is for roost, the RollRook app, editors and anyone writing cookbooks.

runa-cc was called rookcc before.

## Usage

    cargo build --release
    target/release/runa-cc check my-cookbook
    target/release/runa-cc build my-cookbook -o my-cookbook.runabin
    target/release/runa-cc check release.runa --format json

A directory is a cookbook, its `cookbook.toml` naming it and its entry module, its `.runa` files modules that import one another; a file is a lone module, whose directory holds what it imports. `--dep <name>=<dir>` hands over a dependency already fetched, which is otherwise looked for in `.cookbooks/<name>` and `~/.cookbooks/<name>`. `check` checks every module of a cookbook and exits 0 when nothing refuses it and 1 when something does; `build` compiles the program, the entry and what it imports.

`runa-cc outline my-cookbook` prints the outline of each file with the diagnostics as JSON, the contract a UI draws charts from. Native hosts link `crates/runa-cc-ffi` (`include/runa_cc.h`, with `runa_cc_check`, `runa_cc_build` and `runa_cc_outline` for one source, and `runa_cc_check_cookbook`, `runa_cc_build_cookbook` and `runa_cc_outline_cookbook` for a cookbook as JSON); the site and VS Code load the WebAssembly module, built with `cargo build -p runa-cc-wasm --target wasm32-unknown-unknown --release` and driven by `crates/runa-cc-wasm/js/runa-cc.mjs`.

`cargo test` runs the tests. `crates/runa-cc/tests/fixtures/bye-world` is a whole cookbook in the language, which compiles clean. `crates/runa-eval` is the deterministic evaluator runa-cc computes globals with and runa-rt runs expressions with.

To check that the fixtures under `crates/runa-cc/tests/fixtures/site` still match the examples of the site's Runa pages, point it at a rollrook-site checkout:

    RUNA_CC_SITE_DIR=../rollrook-site cargo test -p runa-cc --test site_examples

See [docs/python-syntax.md](docs/python-syntax.md) for the language, [docs/grammar.md](docs/grammar.md) for its grammar, [docs/modules.md](docs/modules.md) for cookbooks and imports, [docs/runa-bin.md](docs/runa-bin.md) for the format, [docs/outline.md](docs/outline.md) for the outline, [docs/diagnostics.md](docs/diagnostics.md) for the codes, and [docs/language-notes.md](docs/language-notes.md) for what the compiler decides where the language's design is silent.
