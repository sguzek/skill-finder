# Indexing and inspection commands

The [combined command contract](combined-command-options-proposal.md) defines command and option syntax for the single `skill-finder` utility.

## Responsibility

Expose indexing and inspection through noninteractive commands. The separate `migrate` command, which can prompt on a terminal, is defined by the [migrate contract](migrate-contract.md).

## Required behavior

`build`, `rebuild` and `stats` accept the common configuration and index selectors under the [selection contract](index-selection-contract.md#selecting-paths). Source discovery overrides apply only to `build`; publication selection and the models folder remain independent of that override.

Print `index file: {filename}` and `index location: {absolute parent-directory path}` for the selected index. Indexing prints these after its initial `using: {model}` line and before discovery; no summary/debug flag is needed. Help, `list` omit these lines.

- `build` incrementally refreshes changed/new skills, reuses vectors whose [change key](skill-indexer-preprocess.md#change-key) is unchanged and removes deleted/excluded records. When the recorded embedding identity differs from the built-in identity, `build` re-embeds every discovered skill. `rebuild` starts from the skills recorded in the selected index. It checks that each source file still exists, reads it again with the current preprocessing rules, and embeds again only when the [change key](skill-indexer-preprocess.md#change-key) of the embedding text differs or the recorded identity differs from the built-in identity; otherwise it saves the new description and embedding text and keeps the vector. It removes a skill whose file is gone or no longer valid, with a warning (`Skill "{name}" was removed from the index because its file is gone: {path}` or `Skill "{name}" was removed from the index because {path} is no longer a valid skill: {reason}`), and logs the same text as WARN. It never discovers or adds skills and applies no exclusion globs; only `build` does. If no recorded skill remains valid, `rebuild` fails with `No recorded skill is valid any more, so nothing was changed and the previous index was kept. Run: skill-finder build`, keeps the previous index and exits nonzero. `rebuild` accepts an index made with another model, dimensions or preprocessing version and recomputes everything then. It needs a readable index of the current schema version and otherwise fails with the remedy to run `build`. The [lifecycle module](skill-indexer-index.md) has the full rules. Both start with `using: {model}`, identifying the built-in encoder. This line precedes inferred-root, resolution, discovery and embedding output; `rebuild` prints no `Discovery:` line and reports each removed skill as a warning; configuration/argument errors, help and listing are exempt. After any resolution progress, phase lines are `Discovery: {n} skills found`, `Embedding: {n}/{total} skills`, and `Done: {indexed} indexed, {broken} broken, {nested} nested, {duplicate} duplicate`, followed by `Scopes: global {n}, {agent} {n}, ...` when any agent-scope skill was indexed. Failures print `Failed: ` and an actionable message. All output is plain text on stdout. Nonfatal skill warnings do not make a completed publication fail.
- Source validation, broken-skill reporting and timestamped warnings follow the discovery and lifecycle contracts.
- `stats` reports `skills:` (total), then one `scope {global|name}:` count line per scope that holds records, `description:`, `built:` (RFC3339 UTC), `age:`, `model:`, `warnings:` and `log:` (absolute path), one key/value pair per line. Use `(not set)` when the index has no saved description; an explicit empty description remains empty. Escape CR/LF characters within the displayed description as `\r`/`\n` so its value remains one line. A missing index reports its selected path and a `skill-finder build` remedy. Corrupt or unsupported-schema indexes return the applicable actionable error and are never repaired implicitly.
- `build`, `rebuild` and `stats` never prompt. Preserve the prior usable index on failure. `stats` does not initialize an encoder or acquire a model.
- `--description` persistence, defaults, replacement and clearing follow the [index description contract](combined-command-options-proposal.md#index-description). Description changes are published atomically with the database and do not affect vector identity.

## Model acquisition

Builds follow the [built-in encoder contract](skill-indexer-embedding.md#application-owned-local-encoder). Missing model artifacts are acquired during indexing; completed artifacts are reused.

Build summaries show the built-in model's name. Stats shows the model name recorded in the index. If the recorded encoder identity differs, stats exits successfully and prints `warning: this index was made by a different encoder, so search cannot use it. To re-embed it, run: skill-finder rebuild --index-path "{path}"`.

Acceptance: indexing with an empty cache acquires the default model; an unchanged incremental build reuses unchanged vectors without inference.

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
