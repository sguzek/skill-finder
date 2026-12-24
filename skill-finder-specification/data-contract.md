# Shared index data contract

The indexer publishes a complete index file; the finder reads it without modifying it. File selection, schema version, and atomic publication are authoritative in the [index selection contract](index-selection-contract.md). Generated data and model files are excluded from source control. Published skill paths are full absolute paths to `SKILL.md` and use forward slashes on every platform, for example `/workspace/skills/rust-testing/SKILL.md`. Discovery and exclusion matching continue to use paths relative to `skills_root` internally.

## Published object

The published object is a SQLite database under the [storage contract](sqlite-storage-contract.md). Its logical contents are:

| Component | Required content |
| --- | --- |
| Application schema version | Integer **1** in `PRAGMA user_version`, authoritative for the database format. Schema 1 includes the per-skill `agent` column in `skills`. |
| `embedding_parameters` | Embedding identity object defined below. |
| `built_at` | Build time in RFC3339 UTC. |
| `skill_roots` | Ordered repository paths and record ownership for [per-root statistics](skill-indexer-commands.md#statistics-by-skills-root), stored under the [SQLite contract](sqlite-storage-contract.md#indexing-time-discovery-and-resolved-profile). |
| `skill_count` | Nonnegative integer equal to the number of skill records. |
| `description` | Optional string describing the indexed collection; preserved as application metadata under the [command contract](combined-command-options-proposal.md#index-description). |
| Skills | Ordinary `skills` table records with the fields below and stable integer `skill_id` keys. `file` uniquely identifies a record; `name` need not be unique. Broken skills never appear here. |
| Vectors | `sqlite-vec` binary vector records in `skill_vectors`, joined 1-to-1 with `skills` by `skill_id`. |
| Resolved profile and storage settings | Encoding/retrieval recipe, pinned `sqlite-vec 0.1.9` extension identity, and representation settings under the [storage contract](sqlite-storage-contract.md#indexing-time-discovery-and-resolved-profile). |

Required tables, metadata values, types, 1-to-1 `skills`/`skill_vectors` row relationships, and supported versions must validate before use. `sqlite-vec` internal tables belong to the pinned `sqlite-vec 0.1.9` runtime. No `graph.json` is produced or consumed. The existing dense search profile retains its [cosine ranking contract](skill-finder-search.md), independent of the storage backend.

A change to published structure or field interpretation requires an application schema-version increment. The finder rejects any `PRAGMA user_version` other than **1** before using any skill records and directs the caller to run `skill-finder build`. The indexer publishes only schema 1, as described in the [lifecycle module](skill-indexer-index.md).

The following diagnostic export illustrates logical values for one skill; it is not the database file format:

```json
{
  "schema_version": 1,
  "embedding_parameters": {
    "model": "example-embedding-model",
    "dimensions": 2,
    "preprocessing_version": 2
  },
  "built_at": "2026-11-12T12:00:00Z",
  "skill_count": 1,
  "skills": [{
    "name": "review",
    "description": "Review code",
    "file": "/workspace/skills/review/SKILL.md",
    "embedding_text": "review code",
    "embedding": [0.6, 0.8],
    "nested": false,
    "duplicate": false,
    "agent": null
  }]
}
```

The model and source path in this example are placeholders. The export omits storage and profile metadata; vectors are exported as arrays for inspection but stored in binary form. The database `user_version` determines the schema version.

The optional index-level `description` is distinct from every skill record's frontmatter `description`. An index may omit it. A present value must be a string, including an explicitly empty string. It is not part of embedding identity or the retrieval profile.

## Skill record fields

| Field | Type | Description |
| --- | --- | --- |
| `skill_id` | integer | Stable database-local identifier joining `skills` and `skill_vectors` 1-to-1; not included in normal finder responses. |
| `name` | string | Skill name; matches the containing folder name. Need not be unique across all records. |
| `description` | string | Short description from SKILL.md frontmatter. |
| `file` | string | Full absolute path to SKILL.md using forward slashes; unique across all records. |
| `embedding_text` | string | The normalized frontmatter description under the [preprocessing contract](skill-indexer-preprocess.md), before the [encoder prepares its input](skill-indexer-embedding.md#text-preparation). Retained for `build` and `rebuild` change detection. |
| `embedding` | binary vector | Logical semantic vector produced by the built-in encoder, stored in `skill_vectors` under the [storage contract](sqlite-storage-contract.md#logical-storage). JSON array form is used only for exports. |
| `nested` | boolean | True when the skill folder is more than one level below its scope folder (the skills root for global skills, the agent scope folder for agent skills). |
| `duplicate` | boolean | True when another record with the same name **in the same scope** was selected as canonical by the discovery rules. |
| `agent` | string or null | Agent name when the skill lies in an [agent scope](skill-indexer-discovery.md#agent-scopes) such as `.claude` (value `claude`); null for a global skill. Part of application schema 1; stored in the `skills` table as the last column, `agent TEXT` (nullable, no default). The table has no uniqueness rule on `(name, agent)`; `file` stays unique. Not part of embedding identity or text. |

## Finder response record

The finder constructs response records from the selected index's skill and vector records at query time. The serialized JSON starts each result object with `skill_name`, including in batch and debug responses. Each response record has the following fields.

| Field | Type | Description |
| --- | --- | --- |
| `skill_name` | string | Registered skill name, returned unchanged from the index. |
| `index_name` | string | Effective index name for searches spanning multiple indexes. Omit for single-index searches. |
| `skill_description_and_activation` | string | The stored `SKILL.md` frontmatter description, including any guidance it provides on when to use the skill. |
| `skill_file_location` | string | Full absolute path to `SKILL.md`, returned unchanged from the index. Read this file for the skill's instructions. |
| `skill_relevance_score` | float | Cosine similarity between the query and skill embeddings, clamped to `[0, 1]`. A combined batch result carries the highest similarity among its returned occurrences under the [merge rules](skill-finder-search.md#combined-batch-results). |

A record from an agent scope additionally has `agent`, the agent name. Global records omit `agent`.

The `embedding` and `embedding_text` fields are never included in normal finder responses. Debug additions are defined in the [finder protocol module](skill-finder-protocol.md).

## Metadata and embedding identity

The index stores no digest of source files. Change detection compares the [change key](skill-indexer-preprocess.md#change-key) of freshly prepared text with the change key of the stored `embedding_text`, under the [lifecycle rules](skill-indexer-index.md). Relative skill paths or missing prepared embedding text require `build`; the finder rejects them with the remedy to run `build`.

`embedding_parameters` is the single source of embedding identity. It is a JSON object with exactly the following keys; other keys are rejected:

| Key | Type | Meaning |
| --- | --- | --- |
| `model` | string | The identifier of the encoder that produced the vectors. |
| `dimensions` | positive integer | The number of elements in every stored vector; must agree with the stored vectors. |
| `preprocessing_version` | integer | Version of input-selection and normalization rules; the current value is `2` (separate from application schema version `1`). It is defined in the [preprocessing module](skill-indexer-preprocess.md). |

The model identifier owns the [encoder recipe](skill-indexer-embedding.md#application-owned-local-encoder), including prefixes, pooling and any vector normalization performed by the graph.

The finder commands compare the recorded identity with the executable's built-in identity under the [index selection contract](index-selection-contract.md#finder-encoder-settings). `build` recomputes every discovered skill when the recorded identity differs from the built-in identity.

The finder validates metadata types, supported preprocessing, `skill_count`, record structure, unique absolute source paths, 1-to-1 `skills`/`skill_vectors` row consistency by `skill_id`, and consistent nonempty finite vector dimensions before embedding or ranking. The identity dimension must match every vector. SQLite access additionally obeys the [storage validation and read-only requirements](sqlite-storage-contract.md#read-only-finder-access).

## Classification and visibility

`nested` records come from directories deeper than one level below their scope folder; direct child skill folders are plain. `duplicate` records lost canonical-name selection to another discovered record in the same scope. Every build publishes all valid discovered skills, including nested, duplicate and agent-scope records. Finder visibility follows the [root/all command scope](combined-command-options-proposal.md#indexed-skill-listing-and-search-scope) and the [agent selection](combined-command-options-proposal.md#agent-selection-for-search-list-and-stats); selecting a scope does not alter the stored population or classification.

## Publication and recovery

A successful rebuild exposes one complete index under the [index selection contract](index-selection-contract.md#selecting-paths). A failed or interrupted rebuild leaves the previous complete index available, if one existed. Missing or corrupt published files produce explicit, distinguishable errors; no silent empty result is allowed. The lifecycle module defines [rebuild behavior](skill-indexer-index.md).

All file logging and log-based warning counts below apply when [file logging is enabled](config-contract.md#diagnostic-log-destination).

On Windows, a replacement can fail when another process has the destination open. The indexer must catch this condition, record the message defined in the [lifecycle module](skill-indexer-index.md) in the selected destination's diagnostic log, and preserve the prior index.

Each destination has an indexer-owned diagnostic log independent of other outputs, as required by the [index selection contract](index-selection-contract.md#selecting-paths). Each line has the form `{RFC3339 UTC timestamp} [{severity}] {message}`, or `{RFC3339 UTC timestamp} [{severity}] {path}: {message}` when a skill path is available. Severity is `INFO`, `WARN`, or `ERROR`, in uppercase. Every discovered broken skill generates a `WARN` naming its validation failures; every valid nested or duplicate skill generates a `WARN` naming its classification. The `stats` command counts `[WARN]` lines written by the most recent completed build for its selected destination.

The [diagnostic log settings](config-contract.md#diagnostic-log-destination) select the active file and the directory for all its rotations. `stats` reads the active file and its rotations at that destination. If those files contain no completed build, the warning count is `0`. Changing the configured destination only affects subsequent log access. Existing files stay at their previous destination.

Before each write, if the diagnostic log is larger than 10,485,760 bytes (10 MiB), the indexer moves rotation 2 to 3, rotation 1 to 2, and the active log to rotation 1, skipping any source file that does not exist. A new log then starts. At most three prior rotations are kept. For `index.log`, rotate to `index.log.1` through `index.log.3` to preserve existing log history. For any custom filename, add `-1` through `-3` before its final extension, or at the end of a filename without an extension. The finder neither writes the index nor its log.

With an oversized `team-index.txt` at a configured destination, the next write creates `team-index-1.txt` beside the active log. With an oversized extensionless `team-index`, it creates `team-index-1` in the same directory. If a completed build spans a rotation, `stats` counts its warnings across the active file and its rotations.
