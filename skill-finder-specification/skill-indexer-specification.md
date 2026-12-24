# Skill-indexer specification

## Business outcome

The indexing operation of `skill-finder` prepares a current, searchable view of a skills repository so agents can locate relevant skills later without scanning every `SKILL.md`. It runs on demand or on a schedule and reports discovered problems without leaving a partially published index.

The indexer must preserve each validated frontmatter `name` as a separate published field alongside the description and semantic vector defined in the [data contract](data-contract.md#skill-record-fields). Names must retain their literal spelling and punctuation. This supports the finder's [literal-name matching alongside semantic search](skill-finder-search.md#literal-name-matching), including skills unavailable as slash commands or `@` mentions in the calling host.

## Commands and configuration

`build` discovers skills, refreshes changed ones and removes deleted/excluded records; `rebuild` re-reads every skill already indexed with the current rules, removes those whose file is gone or invalid, and never discovers or adds skills. Both publish complete snapshots including nested/duplicate records and log broken skills without indexing them. `stats` reports count, saved collection description, build time, model, warnings and log location. Indexing and `stats` follow the [configuration migration prompt rules](config-contract.md#python-configuration-migration); source validation is part of indexing. Skills in agent scope folders (`.claude`, `.codex`, ...) are indexed with their agent; the [migrate contract](migrate-contract.md) defines the separate command that moves agent skills into the skills root. The [shared configuration contract](config-contract.md) and [combined command contract](combined-command-options-proposal.md) define command parameters and location behavior.

## Functional modules

Each module has one authoritative behavior specification:

- [Configuration](skill-indexer-config.md): resolve and validate settings.
- [Discovery](skill-indexer-discovery.md): find skills and validate metadata.
- [Preprocessing](skill-indexer-preprocess.md): select only the frontmatter description and normalize it for semantic embedding.
- [Embedding](skill-indexer-embedding.md): obtain skill vectors with the built-in encoder and surface embedding failures.
- [Index lifecycle](skill-indexer-index.md): publish complete snapshots and refresh changes.
- [Commands](skill-indexer-commands.md): expose operations, outcomes, and diagnostics.

The [index selection contract](index-selection-contract.md) defines destination selection and the self-contained published artifact. The [shared index data contract](data-contract.md) defines the records delivered to the finder. The [common coding standards](common-coding-standards.md) apply to every module.
