# Skill-finder specification

## Business outcome

`skill-finder` turns an agent's or person's question into a short, ranked list of relevant skills from a previously published index. It is read-only with respect to index data and never downloads a model during a query.

## Interface and configuration

The utility accepts one JSON request on standard input or one equivalent human command. It returns a single-line JSON value on standard output. Supported operations are `skill_search` and `skill_prepare_query`. The [shared configuration contract](config-contract.md) defines consumed settings and request parameters. The [index selection contract](index-selection-contract.md) defines file selection and encoder selection. The [shared index data contract](data-contract.md) defines source records and identity fields.

## Functional modules

- [Configuration](skill-finder-config.md): resolve and validate finder settings.
- [Query embedding](skill-finder-embedding.md): turn a query into a vector in the same embedding space as the index without changing model files.
- [Search](skill-finder-search.md): rank skills by semantic similarity and return a bounded list.
- [Protocol](skill-finder-protocol.md): validate requests and shape JSON responses.
- [Commands](skill-finder-commands.md): map human commands to the same behavior.

The [common coding standards](common-coding-standards.md) apply throughout.
