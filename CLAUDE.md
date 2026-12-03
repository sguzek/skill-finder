# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

One Rust executable, `skill-finder` (crate in `src/skill-finder`), indexes and searches agent skills. It reads the frontmatter `description` of each `SKILL.md`, embeds it (default: local BGE-small through ONNX/fastembed), and stores the vectors in one SQLite file (sqlite-vec plus FTS5). Search opens that file read-only and prints JSON. Agents call it through the bootstrap skill `skills/skill-finder/SKILL.md`.

Commands: `build` (incremental), `rebuild` (full replace), `search`, `list`, `stats`, and `migrate`. `migrate` (`src/migrate/`) and agent scopes (`--agent`, `.claude`/`.codex` folders in the skills root, database schema 5) are implemented as `skill-finder-specification/migrate-contract.md` and `option-coverage-matrix.md` specify. `migrate --dry-run` prints a staged text plan; `--dry-run-json-report` prints it as JSON; `--no-confirm` skips the final question. One planner serves dry and real runs. Agent names and home folders are not hardcoded: they live in the `[agents.home]` config section, seeded on first write, plus auto-discovery (`agent-registry-contract.md`).

## Where to start

Read `skill-finder-specification/skill-indexer-specification-index.md` (router), then `unified-utility-contract.md`, `config-contract.md`, `data-contract.md` and `sqlite-storage-contract.md` before changing behavior. The specs define required behavior. `src/skill-finder/IMPLEMENTATION.md` records implementation evidence. Dated `2026-*.md` files in the repo root are history. `*-proposal.md` and `encoder-benchmark-information.md` are informational, not requirements. Rules for contributors are also in `AGENTS.md`.

## Commands

Run from `src/skill-finder`. On Windows, use `./build.ps1 <cargo args>` instead of `cargo`: it puts the portable GNU toolchain from `temp/toolchain/w64devkit` on PATH, sets `ORT_DYLIB_PATH`, and copies `native/onnxruntime*.dll` beside the build. On Linux/macOS use `sh build.sh <cargo args>`.

```powershell
cargo build --release --locked
cargo test                          # all tests
cargo test config::                 # one module/filter
cargo test --test cli <name>        # one integration test file
cargo clippy --all-targets -- -D warnings
cargo fmt
```

One real-model-cache test is `#[ignore]`d. Other checks: `scripts/test-installers.ps1` / `.sh` (installer placement), and `python -m unittest discover -s benchmarks -p 'test_*.py'` (standalone Python encoder benchmark).

Run it: `skill-finder build --summary`, `skill-finder search 'review Rust code' --top-n 3`, or `echo '{"query":"review Rust code","top_n":3}' | skill-finder search`. Selection options: `SKILL_ROOT`, `--index-path`, `--skills-root` (build/rebuild only), `--config`.

## Architecture

Entry flow: `main.rs` → `help` / `cli` (arguments, unique-prefix commands) → `settings` (finds config and index) → `app` (request orchestration, no process I/O) → `search`, `listing`, `maintenance`.

- **Location precedence** (`settings.rs`, `config-contract.md`): CLI index, explicit `--config` file, `SKILL_ROOT`, adjacent `skill-finder.toml` plus ignored `skill-finder.local.toml`, then the executable directory. Default index: `<skills root>/skill-finder.index.sqlite`; model cache: beside the executable.
- **Read path**: `snapshot` and `database` open the index read-only and validate it. `embed`, `session` and `managed_model` embed the query using already-cached models, never downloading. A literal skill-name match outranks cosine score. Multiple queries are searched separately and merged by file.
- **Write path** (`src/indexing/`): `discovery` → `preprocess` → `embed` → `index` (incremental by source digest) → `publication` (locked, atomic swap; a failed rebuild keeps the previous index). `indexing/` has its own `config`, `embed`, `database` and `managed_model`, so some modules exist twice on purpose.
- **Providers** sit behind the `Embedder` trait: local, Ollama, HTTP API, batch CLI, host-managed session.
- **Other top-level items**: `src/*.rs` at the repo root are legacy indexer files kept for reference only (not built); `app/` is a separate `skill-workbench` crate; `dist/` holds the checked-in Windows exe, which needs the matching ONNX DLLs; `install.ps1` / `install.sh` place a built binary.

## Conventions

- Output is one JSON line on stdout. Handled request errors go in an `error` field, so callers must check it. The finder writes nothing to stderr. Exit codes: 0 for handled conditions, 1 for startup failure, 2 for bad arguments.
- Search never writes to the index and never downloads a model.
- A change to how the database is interpreted needs a `data-contract.md` update and a schema-version increment.
- Indexing and search share no library; duplication is intentional.
- Do not add `--force` or `--rebuild` flags. Keep API keys in environment variables.
- Write tests before implementation; give them readable sentence names. Keep functions small and readable: cyclomatic complexity about 5 with early returns. Five is a guide; 6 or 7 is fine for a few functions (well under 10%) with a comment saying why. `clippy.toml` and the `cognitive_complexity` lint in `lib.rs`/`main.rs` flag anything above 5, so an exception is `#[allow(clippy::cognitive_complexity)]` plus that comment; a flat dispatch `match` counts as 1. Warnings from clippy are errors.
- Preserve unrelated uncommitted changes in the worktree.
