# Indexing and inspection commands

The [combined command contract](combined-command-options-proposal.md) defines command and option syntax for the single `skill-finder` utility.

## Responsibility

Expose indexing and inspection through noninteractive commands. The separate `migrate` command, which can prompt on a terminal, is defined by the [migrate contract](migrate-contract.md).

## Required behavior

`build`, `rebuild` and `stats` accept the common configuration and index selectors under the [selection contract](index-selection-contract.md#selecting-paths). Source discovery overrides apply only to `build` and `rebuild`; publication selection and the model cache remain independent of that override.

Print `index file: {filename}` and `index location: {absolute parent-directory path}` for the selected index. Indexing prints these after its initial `using: {model}` line and before discovery; no summary/debug flag is needed. Help, `list` omit these lines.

- `build` incrementally refreshes changed/new skills, reuses compatible unchanged vectors and removes deleted/excluded records. `rebuild` recomputes all valid discovered skills without another force flag. Both start with `using: {model}`, identifying the effective encoder. This line precedes inferred-root, resolution, discovery and embedding output; configuration/argument errors, help and listing are exempt. After any resolution progress, phase lines are `Discovery: {n} skills found`, `Embedding: {n}/{total} skills`, and `Done: {indexed} indexed, {broken} broken, {nested} nested, {duplicate} duplicate`, followed by `Scopes: global {n}, {agent} {n}, ...` when any agent-scope skill was indexed. Failures print `Failed: ` and an actionable message. All output is plain text on stdout. Nonfatal skill warnings do not make a completed publication fail.
- Source validation, broken-skill reporting and timestamped warnings follow the discovery and lifecycle contracts. There is no separate public `validate` command.
- `stats` reports `skills:` (total), then one `scope {global|name}:` count line per scope that holds records, `description:`, `built:` (RFC3339 UTC), `age:`, `provider:`, `model:`, `warnings:` and `log:` (absolute path), one key/value pair per line. Use `(not set)` when an older index has no saved description; an explicit empty description remains empty. Escape CR/LF characters within the displayed description as `\r`/`\n` so its value remains one line. A missing index reports its selected path and a `skill-finder build` remedy. Corrupt/incompatible indexes return the applicable actionable error and are never repaired implicitly.
- `build`, `rebuild` and `stats` never prompt. Preserve secrets and the prior usable index on failure. `stats` does not initialize an encoder or acquire a model.
- `--description` persistence, defaults, replacement and clearing follow the [index description contract](combined-command-options-proposal.md#index-description). Description changes are published atomically with the database and do not affect vector identity.

## Model acquisition

Local builds follow the [application-owned encoder contract](skill-indexer-embedding.md#application-owned-local-encoder). Missing default artifacts are acquired during indexing; completed artifacts are reused. There is no public model-listing or model-selection command.

Build summaries and stats use a managed bundle's readable model name when available, falling back to its stored identity. Existing completed cache layouts remain readable offline by their published identities.

Acceptance: indexing with an empty cache acquires the default model; an unchanged incremental build reuses compatible vectors without inference. Unsupported chooser options fail before configuration, acquisition or mutation; supported option values remain literal.

## Detailed rebuild summary

When `build --summary` or `rebuild --summary` is requested, append a plain-text `Summary:` section after the normal completion or failure output once configuration has loaded and the rebuild has been invoked. Without the flag, retain the existing phase output. `search`, `list` and `stats` reject the flag as an argument error.

The summary reports:

| Field | Required meaning |
| --- | --- |
| Mode | Configured provider (`local`, `api`, `ollama`, or `cli`) and the actual embedding model identifier. Credentials and endpoint URLs are omitted. |
| Vector length | Number of components in the run's available skill vectors, including reused vectors. Report `n/a` when no vector is available. |
| Attempted skills | Number of distinct changed/new skills sent for embedding during this run. Retries do not increase this number. |
| Reused skills | Number of unchanged valid skill vectors reused in this run. Reused skills are excluded from embedding timing and API retry/failure counts. |
| Minimum, maximum, average indexing time per skill | Milliseconds for embedding calls, including lazy model initialization, encoding, request/retry work, and retry waits. Exclude discovery, unchanged-record reuse, and publication. For a batch, assign its elapsed wall time divided by its input count to each skill in that batch. Minimum and maximum are over these assigned per-skill times; the average is total measured embedding-call time divided by attempted skills. Label the measurements as batch-amortized. Include finally failed calls. Report `n/a (no skills embedded)` when no embedding was attempted. |
| API failed skills | For `api` only: attempted skills that still have no valid vector after their final attempt. A batch failure counts each affected skill once. |
| API retried skills | For `api` only: distinct attempted skills included in at least one retry request. A skill counts once even if its batch is retried repeatedly. |
| API retry requests | For `api` only: extra HTTP requests after the initial request for each batch. Retries that recover successfully remain counted. |

Failure and retry counters describe the current run and do not change the configured retry policy or publication guarantees. Invalid source skills remain reported by the normal broken-skill count and do not count as failed embedding results. Summary statistics are diagnostic output and are not added to published index files.

## Summary and option acceptance conditions

- A full option and any of its unique prefixes produce the same command behavior. `--sum` enables the summary; `--s` fails with code 2 and lists every matching option name, including `--skills-root`, without accessing the index.
- A two-skill API batch that succeeds after one retry reports two attempted skills, zero reused skills, zero finally failed skills, two retried skills, and one retry request.
- If that batch exhausts three retries, the summary reports two finally failed skills, two retried skills, and three retry requests; the previous publication remains unchanged.
- An unchanged rebuild reports zero attempted skills, the reused-skill count, the stored vector length, unavailable timing measurements, and zero API retry/failure counts without initializing a provider.
- For a two-skill batch taking 4 ms and a one-skill batch taking 1 ms, minimum time is 1 ms, maximum is 2 ms, and average is 5/3 ms per skill.

## Other command acceptance conditions

`stats` reflects the last completed build and leaves the selected index unchanged. A failed rebuild reports failure and leaves the prior status readable.
