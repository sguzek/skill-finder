# Skill index specification

## Purpose

One command-line utility, `skill-finder`, prepares and searches a skill index so an agent can find relevant skills without loading every description into context. Indexing and search operations use one application configuration resolver, one installation and one models folder under the [unified utility contract](unified-utility-contract.md).

## Scope and assumptions

The skills repository contains folders with `SKILL.md` files. Indexing and querying run as separate operations of the same utility. Search uses an existing index and leaves it unchanged. The application exposes invalid input and unavailable dependencies clearly, while retaining a usable prior index after an unsuccessful rebuild.

## Read next

- [Unified utility contract](unified-utility-contract.md) defines the interchangeable Rust and Python entry points, configuration/cache boundary and operation isolation.
- [Combined commands and option plan](combined-command-options-proposal.md) defines build, rebuild, search, list, stats, with source and index selection.

- [Installation and storage](installation-and-storage.md) defines first-time setup, read-only libraries, installation layout, and agent/manual installation.
- [SQLite storage contract](sqlite-storage-contract.md) defines one database per index, ordinary tables, pinned `sqlite-vec 0.1.9`, read-only finder access, and database publication.
- [Named indexes](named-indexes.md) defines root grouping, local replacement, command selection and shared-drive requirements.
- [Index selection and encoder contract](index-selection-contract.md) defines the self-contained index, destination selection, and finder encoder selection.
- [Shared configuration contract](config-contract.md) defines settings, request parameters, defaults, ranges, and precedence.
- [Shared index data contract](data-contract.md) defines the published records used by indexing and search operations and publication guarantees.
- [Indexer specification](skill-indexer-specification.md) routes to discovery, validation, embedding, rebuild, and command behavior.
- [Finder specification](skill-finder-specification.md) routes to search and command behavior.
- [Agent registry contract](agent-registry-contract.md) defines the `[agents.home]` and `[agents.redirect]` configuration sections, the default seed of known agents and its initialisation, home-folder redirect variables, and automatic discovery of other agents in the user profile.
- [Migrate command contract](migrate-contract.md) defines filtered transfers between indexes, moving agent skills into the skills root, duplicate detection across agents, agent-specific skills, the bootstrap installation and the dry-run text and JSON reports.
- [Localization contract](localization-contract.md) defines the language of interface text, its selection with `[output] language`, the single shipped English Fluent catalogue, fallback and how to add a language.
- [Option coverage matrix](option-coverage-matrix.md) lists every command, option and input mode with the tests each requires.
- [Common coding standards](common-coding-standards.md) applies to the combined utility.

## Informational material

- [Multiple catalogue proposal](catalogue-search-proposal.md) covers potential semantic routing only. The named index contract governs configuration and explicit selection.
- [Encoder benchmark results and measurement guide](encoder-benchmark-information.md) records experimental results and plain-language measurement explanations. This appendix is informational.
