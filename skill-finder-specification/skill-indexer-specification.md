# Skill-indexer specification

## Business outcome

`skill-indexer` prepares a current, searchable view of a skills repository so agents can locate relevant skills later without scanning every `SKILL.md`. It runs on demand or on a schedule and reports discovered problems without leaving a partially published index.

## Commands and configuration

`rebuild` refreshes changed skills and removes deleted skills. Every rebuild publishes all valid skills it discovers, including nested and duplicate records. Broken skills are logged but never indexed. `status` reports skill count, last build time, model, warnings, and log location. `validate` reports discovery and validation problems without publishing an index. The utility never prompts. The [shared configuration contract](config-contract.md) defines `[skills]` and `[embedding]` settings and the command parameters that control scan scope and recomputation.

## Functional modules

Each module has one authoritative behavior specification:

- [Configuration](skill-indexer-config.md): resolve and validate settings.
- [Discovery](skill-indexer-discovery.md): find skills and validate metadata.
- [Preprocessing](skill-indexer-preprocess.md): prepare consistent, normalised prose for embedding.
- [Embedding](skill-indexer-embedding.md): obtain skill vectors and surface provider failures.
- [Index lifecycle](skill-indexer-index.md): publish complete snapshots and refresh changes.
- [Commands](skill-indexer-commands.md): expose operations, outcomes, and diagnostics.

The [index selection contract](index-selection-contract.md) defines destination selection and the self-contained published artifact. The [shared index data contract](data-contract.md) defines the records delivered to the finder. The [common coding standards](common-coding-standards.md) apply to every module.
