# Indexing and inspection commands

The [combined command contract](combined-command-options-proposal.md) defines command and option syntax for the single `skill-finder` utility.

## Responsibility

Expose indexing and inspection through noninteractive commands. The separate `migrate` command, which can prompt on a terminal, is defined by the [migrate contract](migrate-contract.md).

## Required behavior

`build`, `rebuild` and `stats` accept the common configuration and index selectors under the [selection contract](index-selection-contract.md#selecting-paths). Source discovery overrides apply only to `build`; publication selection and the models folder remain independent of that override.

Print `index file: {filename}` and `index location: {absolute parent-directory path}` for the selected index. Indexing prints these after its initial `using: {model}` line and before discovery; no summary/debug flag is needed. Help, `list` omit these lines.

- `build` incrementally refreshes changed/new skills, reuses vectors whose [change key](skill-indexer-preprocess.md#change-key) is unchanged and removes deleted/excluded records. When the recorded embedding identity differs from the built-in identity, `build` re-embeds every discovered skill. `rebuild` starts from the skills recorded in the selected index. It checks that each source file still exists, reads it again with the current preprocessing rules, and embeds again only when the [change key](skill-indexer-preprocess.md#change-key) of the embedding text differs or the recorded identity differs from the built-in identity; otherwise it saves the new description and embedding text and keeps the vector. It removes a skill whose file is gone or no longer valid, with a warning (`Skill "{name}" was removed from the index because its file is gone: {path}` or `Skill "{name}" was removed from the index because {path} is no longer a valid skill: {reason}`), and logs the same text as WARN. It never discovers or adds skills and applies no exclusion globs; only `build` does. If no recorded skill remains valid, `rebuild` fails with `No recorded skill is valid any more, so nothing was changed and the previous index was kept. Run: skill-finder build`, keeps the previous index and exits nonzero. `rebuild` accepts an index made with another model, dimensions or preprocessing version and recomputes everything then. It needs a readable index of the current schema version and otherwise fails with the remedy to run `build`. The [lifecycle module](skill-indexer-index.md) has the full rules. Both start with `using: {model}`, identifying the built-in encoder. This line precedes inferred-root, resolution, discovery and embedding output; `rebuild` prints no `Discovery:` line and reports each removed skill as a warning; configuration/argument errors, help and listing are exempt. After any resolution progress, phase lines are `Discovery: {n} skills found`, `Embedding: {n}/{total} skills`, and `Done: {indexed} indexed, {broken} broken, {nested} nested, {duplicate} duplicate`, followed by `Scopes: global {n}, {agent} {n}, ...` when any agent-scope skill was indexed. Failures print `Failed: ` and an actionable message. All output is plain text on stdout. Nonfatal skill warnings do not make a completed publication fail.
- Source validation, broken-skill reporting and timestamped warnings follow the discovery and lifecycle contracts.
- Apply [named selection and grouping](named-indexes.md#selection-and-results) to build, rebuild and stats. Within each index group, `stats` reports `skills:` (total), then one `scope {global|name}:` count line per scope that holds records, `description:`, `built:` (RFC3339 UTC), `age:`, `model:`, `warnings:` and `log:` (absolute path when enabled), one key/value pair per line. When logging is disabled, use the [disabled log and warning values](config-contract.md#diagnostic-log-destination). Use `(not set)` when the index has no saved description; an explicit empty description remains empty. Escape CR/LF characters within the displayed description as `\r`/`\n` so its value remains one line. A missing index reports its selected path and a `skill-finder build` remedy. Corrupt or unsupported-schema indexes return the applicable actionable error and are never repaired implicitly.
- Only interactive Python `build` and `rebuild` may ask about [configuration migration](config-contract.md#python-configuration-migration). All other indexing and inspection runs are noninteractive. Preserve the prior usable index on failure. `stats` does not initialize an encoder or acquire a model.
- `--description` persistence, defaults, replacement and clearing follow the [index description contract](combined-command-options-proposal.md#index-description). Description changes are published atomically with the database and do not affect vector identity.

## Statistics by skills root

After the overall skill and scope counts, `stats` prints one block per [saved repository](data-contract.md#published-object) in build order. Start each block with `root: {absolute path}`, then indent its `skills:` count and counts for each populated scope. Apply the same `--agent` selection to each block and the totals. Count each selected record once, including nested and duplicate records. Show `skills: 0` for a root with no selected records. Print collection description, build time, age, model, warnings and log location once for the whole index.

For example, given two global skills under A and one Claude skill under B, `stats` includes the following lines.

```text
skills: 3
scope global: 2
scope claude: 1
root: D:/A
  skills: 2
  scope global: 2
root: D:/B
  skills: 1
  scope claude: 1
```

Root counts must sum to the displayed total, including after agent filtering or a rebuild that removes records. Changing the configured roots or disconnecting the repositories leaves the report for a given snapshot intact. If the selected index lacks root metadata, retain overall counts and print `roots: unavailable (run skill-finder build)` without guessing ownership or modifying the index.

## Model acquisition

Builds follow the [built-in encoder contract](skill-indexer-embedding.md#application-owned-local-encoder). Missing model artifacts are acquired during indexing; completed artifacts are reused.

Build summaries show the built-in model's name. Stats shows the model name recorded in the index. If the recorded encoder identity differs, stats exits successfully and prints `warning: this index was made by a different encoder, so search cannot use it. To re-embed it, run: skill-finder rebuild --index-path "{path}"`.

Acceptance: indexing with an empty cache acquires the default model; an unchanged incremental build reuses unchanged vectors without inference.

## Verbose skill folders

For `build --verbose` and `rebuild --verbose`, group processed skills by [repository](config-contract.md#ordered-skills-roots) in selection order. Begin each group on standard output with `Processing skills repository: {absolute skills root}`. Follow it with one line per processed skill, containing only the repository-relative folder and frontmatter embedding time in seconds, separated by a tab. Keep the block together before the final `Done` or `Failed` line. Command help describes both fields.

```text
Processing skills repository: D:/skills
review	0.012400 s
tools/testing	0.000000 s
.codex/docs/writing	0.003200 s
```

Compute each relative path from its group’s root. For `rebuild`, use saved root ownership when available. Otherwise group recorded paths by their most specific configured root without discovering new files. Group unmatched paths under the primary root. Derive each folder from the actual source path, preserving nested and agent directories with forward slashes. Omit the filename and outcome. For `rebuild`, use the recorded source paths. Use `..` components for folders outside the root and an absolute folder only when a relative path is impossible across volumes.

Show only time spent embedding the skill's prepared frontmatter description. Divide each embedding call's elapsed time equally among its batch participants and sum each skill's shares across attempts. Format seconds to six decimal places. Skills processed without an embedding call, including reused vectors, show `0.000000 s`. Exclude discovery, file reads, preprocessing, model loading and publication.

- For `D:/skills/tools/testing/SKILL.md` under `D:/skills`, a 4 ms embedding call shared by two skills yields `tools/testing` and `0.002000 s`, regardless of time spent reading the file.
- Print each processed folder once, including on retries. Excluded folders have no row. Ordinary warnings and errors remain separate from the block.
- With `--verbose --summary`, the aggregate summary follows the normal completion or failure line. File logging settings have no effect on verbose output. Omit the block unless verbose output is requested.

## Detailed rebuild summary

When `build --summary` or `rebuild --summary` is requested, append a plain-text `Summary:` section after the normal completion or failure output once configuration has loaded and the rebuild has been invoked. Without the flag, retain the existing phase output. `search`, `list` and `stats` reject the flag as an argument error.

The summary reports:

| Field | Required meaning |
| --- | --- |
| Model | The built-in embedding model identifier. |
| Vector length | Number of components in the run's available skill vectors, including reused vectors. Report `n/a` when no vector is available. |
| Attempted skills | Number of distinct changed/new skills sent for embedding during this run. |
| Reused skills | Number of valid skill vectors reused in this run. Reused skills are excluded from embedding timing. |
| Minimum, maximum, average indexing time per skill | Milliseconds for embedding calls, including lazy model initialization and encoding. Exclude discovery, vector reuse, and publication. For a batch, assign its elapsed wall time divided by its input count to each skill in that batch. Minimum and maximum are over these assigned per-skill times; the average is total measured embedding-call time divided by attempted skills. Label the measurements as batch-amortized. Include finally failed calls. Report `n/a (no skills embedded)` when no embedding was attempted. |

Invalid source skills remain reported by the normal broken-skill count and do not count as failed embedding results. Summary statistics are diagnostic output and are not added to published index files.

## Summary and option acceptance conditions

- A full option and any of its unique prefixes produce the same command behavior. `--sum` enables the summary; `--s` fails with code 2 and lists every matching option name, including `--skills-root`, without accessing the index.
- An unchanged `build` reports zero attempted skills, the reused-skill count, the stored vector length, unavailable timing measurements, without initializing a model.
- For a two-skill batch taking 4 ms and a one-skill batch taking 1 ms, minimum time is 1 ms, maximum is 2 ms, and average is 5/3 ms per skill.

## Other command acceptance conditions

`stats` reflects the last completed build and leaves the selected index unchanged. A failed rebuild reports failure and leaves the prior status readable.
