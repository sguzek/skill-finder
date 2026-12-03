# Repository Guidelines

## Project Structure & Module Organization

Start at `skill-finder-specification/skill-indexer-specification-index.md`, then read the relevant utility and module spokes and shared contracts before changing code. Current specifications define required behavior; dated plans provide historical context. The application is one `skill-finder` executable in `src/skill-finder`. Its indexing responsibilities live in `src/skill-finder/src/indexing`; search and shared functionality live alongside them. The former `src/skill-indexer` source and artifacts remain as legacy reference during consolidation, not as build, runtime, or deployment dependencies. Read `src/skill-finder/IMPLEMENTATION.md` for implementation evidence.

The utility has the commands `build`, `rebuild`, `search`, `list`, `stats`, `migrate`. `migrate` (implemented as `skill-finder-specification/migrate-contract.md` specifies; every option is listed in `option-coverage-matrix.md`) moves agent skills into the skills root, and `--dry-run` (text) or `--dry-run-json-report` (JSON) reports every planned file movement and index action first; skills in agent scope folders (`.claude`, `.codex`, ...) of the root carry an `agent` field (schema version 5), and `--agent NAME` on `search`, `list` and `stats` selects global plus that agent's skills. Read `skill-finder-specification/unified-utility-contract.md`, `combined-command-options-proposal.md`, and the relevant module specifications before changing behavior. `--skills-root PATH` selects source discovery only for `build` and `rebuild`. `--index-path PATH` selects the exact database file; no index-file aliases are supported. `--description TEXT` sets index metadata during `build` or `rebuild`; omission preserves an existing value, and an empty value clears it without requiring re-embedding.

## Build, Test & Development Commands

Run commands from `src/skill-finder` (use `./build.ps1` when the project-local Windows toolchain/runtime is needed):

```powershell
cargo build --release
cargo test
cargo test config::
cargo clippy -- -D warnings
```

`build` incrementally updates the selected index; `rebuild` performs a complete replacement. Do not use `--force` or `--rebuild` action flags. `search` accepts query arguments or JSON on stdin. `list` prints all indexed names by default; `--root-only` filters roots, `--verbose` adds description/type/file, and a wildcard or `--regex` filters names. Search defaults to root-only; `--all` includes nested records. `stats` inspects the selected index.

## Coding Style & Naming Conventions

Use standard Rust formatting with `cargo fmt` and follow Clippy. Name modules by responsibility (`config.rs`, `embed.rs`, `search.rs`); keep `main.rs` focused on orchestration. Prefer early returns, named constants, and small, well-named functions with a cyclomatic complexity of about 5. The goal is a flow that is easy to follow and to debug: each function has one clear job, and comments explain why, not what. Five is a guide, not a hard wall: a few functions (well under 10% of the code) may reach 6 or 7 when a short comment says why splitting further would make the flow harder to follow. `clippy.toml` sets `cognitive-complexity-threshold = 5` and `lib.rs` and `main.rs` enable the lint, so such an exception is written as `#[allow(clippy::cognitive_complexity)]` followed by that comment, and `cargo clippy --all-targets -- -D warnings` fails for any function above 5 that has not been excepted this way. Clippy counts a flat `match` that only dispatches (one call or value per arm) as 1, so it needs no exception, only a comment that says it is a dispatch. When you split a function, write tests that pin its current behavior first, then tests for each new helper, then extract. Document public items. Keep provider implementations behind the `Embedder` trait.

## Testing Guidelines

Use Rust's built-in test framework and write behavior-focused tests before implementation. Give tests readable names and a one-line comment explaining the assertion. Run `cargo test` and Clippy in the affected crate. The plans list component test cases; no coverage percentage is specified.

## Configuration & Data Contracts

All operations use one configuration resolver, one installation and one model cache. Executable-adjacent `skill-finder.toml` and optional `skill-finder.local.toml` are merged by setting, with local values winning. `--config` selects one explicit file and does not load an adjacent local overlay. Root and index precedence follow `skill-finder-specification/config-contract.md`; `SKILL_ROOT` selects a source root and its default index, ahead of adjacent configuration, `--skills-root` affects source discovery for `build` and `rebuild`, while search uses file paths stored in the index. The default index is `<skills root>/skill-finder.index.sqlite`; the model cache is `<executable directory>/models`.

Keep API keys in environment variables. Published database interpretation changes require a data-contract update and application schema-version increment. Publish atomically so search never sees a partial index. Search opens the selected database read-only.

## Commits & Pull Requests

Preserve unrelated worktree changes. Use a short, imperative subject that names the affected component. In pull requests, describe the behavior changed, link the relevant plan or issue, and include the test and Clippy results. Include sample JSON input and output when changing the finder protocol.
