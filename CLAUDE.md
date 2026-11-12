# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

Two independent Rust CLI binaries that build and query a semantic index of skill files:

- **skill-indexer** — build-time tool: discovers SKILL.md files, preprocesses text, generates embeddings, detects skill relationships, writes JSON index files
- **skill-finder** — query-time tool: embeds a user query, runs cosine similarity search + graph traversal, returns JSON results via stdin/stdout (MCP-compatible)

Start at `skill-finder-specification/skill-indexer-specification-index.md`, then read the relevant utility and module spokes and shared contracts before implementing a module. The dated plans are historical implementation context.

## Commands

Each binary is a separate Cargo project:

```powershell
# Build
cd skill-indexer && cargo build --release
cd skill-finder  && cargo build --release

# Test all / single module
cargo test
cargo test config::

# Lint (warnings are errors)
cargo clippy -- -D warnings

# Run skill-indexer
skill-indexer rebuild           # incremental rebuild
skill-indexer rebuild --all     # scan every nested folder
skill-indexer rebuild --rebuild # re-embed every discovered skill
skill-indexer status            # index summary
skill-indexer validate          # dry-run validation

# Run skill-finder (JSON on stdin)
echo '{"tool":"skill_search","query":"code review","top_n":3}' | skill-finder
```

## Architecture

```
skill-indexer/   ← Cargo project
  src/
    main.rs       thin CLI orchestrator (clap)
    config.rs     loads skill-indexer.toml + env/CLI overrides
    discover.rs   walks skill repo, validates SKILL.md, derives categories
    preprocess.rs 11-step deterministic text cleaning
    embed.rs      Embedder trait + local/Ollama/API implementations
    graph.rs      detects 4 edge types: same_category, family, cross_ref, semantic_neighbor
    index.rs      builds/loads index; incremental rebuild via MD5 comparison

skill-finder/    ← separate Cargo project (no shared crate)
  src/
    main.rs       entry point (stdin vs CLI detection)
    config.rs     reads skill-indexer.toml (skills.root + embedding sections only)
    embed.rs      embeds queries using pre-downloaded model (no download at query time)
    search.rs     cosine similarity + graph traversal
    protocol.rs   JSON stdin/stdout handler
```

**Inter-process contract** — a consistent JSON index published under `{skills_root}/.index/data/`:

- `skills.json` — valid skill objects with embeddings, categories, nesting and duplicate markers
- `graph.json` — edges with type and weight
- `manifest.json` — schema version, model/provider parameters, build time, per-file MD5 digests

## Key Conventions

- **No shared library crate** — duplication is intentional; the two binaries are coupled only via the JSON data contract
- **TDD** — write tests before implementation; test names are readable sentences
- **Embedder trait** — all embedding providers implement a common trait; skill-finder reuses the same trait but must not download models at query time
- **Incremental rebuilds** — compare source MD5 digests in `manifest.json`; re-embed new or changed skills, or all skills when embedding settings change
- **Consistent publication** — expose a complete index or preserve the prior complete index on failure
- **Cyclomatic complexity ≤ 5** — use early returns; no deeply nested branches
- **skill-finder stderr** — never write to stderr; exit 0 for all handled conditions, exit 1 only for unrecoverable startup failure

## Read before implementing

| File | Covers |
| --- | --- |
| `skill-finder-specification/skill-indexer-specification-index.md` | Thin router to the current specification |
| `skill-finder-specification/config-contract.md` | Accepted settings and precedence |
| `skill-finder-specification/data-contract.md` | Published JSON fields and compatibility |
| `skill-finder-specification/common-coding-standards.md` | Standards shared by both binaries |
