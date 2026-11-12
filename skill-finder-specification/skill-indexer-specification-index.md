# Skill index specification

## Purpose

Two independent Rust command-line utilities help an agent find relevant skills without loading every skill description into its context. `skill-indexer` prepares a searchable index of a skill repository; `skill-finder` returns focused results to agents, scripts, and people. They share configuration and published data, with no shared runtime library.

## Scope and assumptions

The skills repository contains folders with `SKILL.md` files. Indexing runs separately from querying. The finder uses an existing index and does not change it. The utilities expose invalid input and unavailable dependencies clearly, while retaining a usable prior index after an unsuccessful rebuild.

## Read next

- [Index selection and encoder contract](index-selection-contract.md) defines the self-contained index, destination selection, finder encoder selection, and legacy transition.
- [Shared configuration contract](config-contract.md) defines settings, request parameters, defaults, ranges, and precedence.
- [Shared index data contract](data-contract.md) defines the records exchanged by the utilities and publication guarantees.
- [Indexer specification](skill-indexer-specification.md) routes to discovery, validation, embedding, rebuild, and command behavior.
- [Finder specification](skill-finder-specification.md) routes to search and command behavior.
- [Common coding standards](common-coding-standards.md) applies to both utilities.
- [Embedding provider and session contract](embedding-provider-contract.md) defines HTTP, batch CLI, and host-managed query embedding.

## Informational material

- [Encoder benchmark results and measurement guide](encoder-benchmark-information.md) records experimental results and plain-language measurement explanations. This appendix is informational and does not define required behavior.
