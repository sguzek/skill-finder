# Repository Guidelines

## Project Structure & Module Organization

This repository currently contains specifications and plans, not implemented Rust crates. Start at `skill-finder-specification/skill-indexer-specification-index.md`, then read the relevant utility and module spokes and shared contracts before adding code. The dated plans provide historical implementation context; the new specifications define required behavior. The two planned binaries are independent Cargo projects: the indexer builds the index, and the finder queries it. They communicate through `skills.json`, `graph.json`, and `manifest.json`; do not introduce a shared Rust crate without revising the architecture.

## Build, Test & Development Commands

Run commands from each Cargo project's directory once it exists:

```powershell
cargo build --release       # build an optimized binary
cargo test                # run that project's tests
cargo test config::        # run one module's tests
cargo clippy -- -D warnings # reject lint warnings
```

The planned indexer commands are `rebuild`, `rebuild --all`, `rebuild --rebuild`, `status`, and `validate`. The finder accepts JSON requests on stdin and emits JSON on stdout. These commands cannot run in the current documentation-only checkout.

## Coding Style & Naming Conventions

Use standard Rust formatting with `cargo fmt` and follow Clippy. Name modules by responsibility (`config.rs`, `embed.rs`, `search.rs`); keep `main.rs` focused on orchestration. Prefer early returns, named constants, and small functions with cyclomatic complexity at most 5. Document public items. Keep provider implementations behind the `Embedder` trait.

## Testing Guidelines

Use Rust's built-in test framework and write behavior-focused tests before implementation. Give tests readable names and a one-line comment explaining the assertion. Run `cargo test` and Clippy in each affected crate. The plans list component test cases; no coverage percentage is specified.

## Configuration & Data Contracts

Both programs read `skill-indexer.toml`; machine-specific overrides belong in the ignored `skill-indexer.local.toml` or `SKILLS_ROOT`. Keep API keys in environment variables. If index JSON fields change, update the data contract and increment `schema_version` in both programs. Write index files atomically so the finder never sees a partial index.

## Commits & Pull Requests

This directory has no Git metadata, so no commit convention can be inferred. Use a short, imperative subject that names the affected component. In pull requests, describe the behavior changed, link the relevant plan or issue, and include the test and Clippy results. Include sample JSON input and output when changing the finder protocol.
