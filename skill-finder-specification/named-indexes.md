# Named indexes

## Definitions and defaults

Each index owns an ordered, nonempty set of skill roots and one SQLite file. Each repeated TOML table defines one index. Only `roots` is required.

```toml
# Repeat [[index]] for each index. The first root folder supplies the default name.
[[index]]
roots = ['D:/skills/accounting']

[[index]]
name = "software"
description = "Development and testing"
roots = ['D:/skills/development', 'D:/skills/testing']
path = 'D:/indexes/software.sqlite'
```

Apply the [configuration path rules](config-contract.md#ordered-skills-roots) to each root and the configured index path, including environment expansion. Require an array of absolute root paths. Default the file to `skill-finder.index.sqlite` inside the first root. Default the name to that root's final folder component after expansion and removal of trailing separators. Require an explicit name when no usable component exists. Names are exact, case-sensitive strings without commas, surrounding whitespace or an empty value. Descriptions are optional strings.

Resolve names before merging. Reject duplicate names within a file, including derived collisions. In the automatic pair, a matching local name replaces the entire definition in place, including defaults for omitted properties. Append new local names in declaration order. For example, local roots `E:/accounting` and `E:/personal` replace accounting and append personal in the example above. Software stays unchanged. Reject distinct effective names targeting the same physical database. Other settings retain their normal overlay rules.

The [location tiers](config-contract.md#configuration-and-location-precedence) select a complete set of definitions. Explicit configuration with definitions wins over `SKILL_ROOT`, which wins over automatic configuration. Each distinct environment root supplies its own default index. Reject duplicate derived names across distinct roots. A repeated physical root contributes only once. The legacy `[skills].root` and `[index].path` form retains one combined index, including for a root array. Blank legacy settings contribute no location. Reject mixing nonempty legacy location settings and repeated tables within one configuration tier. To retain a combined index for several environment roots, configure one table containing those roots and unset `SKILL_ROOT` or select the file explicitly.

## Selection and results

`build`, `rebuild`, `search`, `list` and `stats` accept one `--index-name=a,b` or `--index-name a,b`. Without it select all effective indexes. Process the selected subset in configuration order. [Migration](migrate-contract.md#index-sources-and-destinations) selects one destination. Validate the complete selector before opening databases or making changes. Empty, repeated or unknown names and combining name and path selectors are argument errors. Never fall back to another index. Startup selection applies equally to redirected JSON and command arguments.

`--index-path` retains direct single-file access. For a configured file use its definition. For an unregistered file retain single-index rules and require unambiguous source roots for discovery. A build root override requires a single target. Never apply one override to several databases.

- Build and rebuild apply the [lifecycle](skill-indexer-index.md) independently per target. Identify each outcome by name and path. A failure returns nonzero and leaves that target's prior snapshot intact. Successful publications stand. Leave unselected databases untouched.
- Search validates every selected snapshot before ranking. Failure identifies the affected index and returns no partial results. Apply visibility within each index. For each query combine candidates before applying the global result limit. Retain the highest score per absolute skill file, breaking ties by configuration order. Apply the existing search ordering and batch merge rules. Include the winning index name in multi-index results.
- Human-readable stats and lists identify each selected group by name, description (or `(not set)`) and absolute database path, including empty groups. Preserve counts in stats and filtered skill rows in list. Show the heading even for a single selected index. Plain list prints names beneath it and verbose list prints the detailed table.

## Shared drives

Installation and configuration documentation must explain that SQLite stores absolute physical skill paths. To reuse a synchronised database, use identical paths or drive mappings on every computer. Otherwise keep separate indexes per computer, even when the skills themselves are synchronised. Keep machine-private roots out of shared indexes. Avoid concurrent publication from different computers. A local overlay in a synchronised folder may itself replicate.

## Acceptance

- With the example above, build without a selector publishes two files. Selecting software discovers both its roots and leaves accounting unchanged. An unknown second selector prevents both writes.
- A local replacement dropping an explicit path uses the replacement's own first root. Duplicate derived names in one file fail before publication.
- Search across two indexes with a limit of one returns the stronger match even when the second index supplies it. A named list and stats omit unselected collections.
