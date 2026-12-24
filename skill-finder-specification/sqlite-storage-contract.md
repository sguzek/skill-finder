# SQLite index storage contract

## Published artifact

One index is one self-contained SQLite database. Its application schema version is **1**, recorded in `PRAGMA user_version`. The database contains skill metadata, resolved encoding and retrieval settings, and binary vectors. Normal SQLite tables coexist with `sqlite-vec` vector virtual tables. JSON remains the request/response format and may be used for bounded metadata values or diagnostic exports; a JSON document is not the published index format.

Encoder weights remain in the models folder and are not embedded in the database. Diagnostic logs and writer locks remain in the selected destination's `.state` directory under the [selection contract](index-selection-contract.md#selecting-paths); they are not companion index data required by readers.

## SQLite and vector capabilities

The `skill-finder` binary must provide SQLite and the **sqlite-vec 0.1.9** extension. This is an exact extension pin. The extension source/artifact checksum and SQLite dependency resolution must be pinned by the build. The selected release is [sqlite-vec v0.1.9](https://github.com/asg017/sqlite-vec/releases/tag/v0.1.9).

Register the bundled extension from the trusted application installation. Database content must not select a library path, download an extension, or enable arbitrary SQL extension loading. Record the extension name and exact version in the database, and compare them with the registered `sqlite-vec 0.1.9` implementation before vector access. A missing or mismatched `sqlite-vec` extension produces an actionable error; the utility does not substitute another extension or rewrite the index to make it load.

The indexer creates all persistent vector structures before publication. sqlite-vec search must work on a read-only connection without creating, repairing, quantizing, or rebuilding any persistent structure during a query. An extension upgrade requires a separately validated decision and rebuild before publishing indexes that require the new pin. A change to physical storage interpretation also requires an application schema-version increment.

## Logical storage

| Component | Required stored content |
| --- | --- |
| Ordinary metadata tables | Build timestamp, skill count, embedding identity, resolved retrieval profile, and storage settings. |
| Ordinary skill tables | `skills` table with stable integer `skill_id`, unique absolute `file`, literal `name`, frontmatter `description`, prepared `embedding_text`, `nested` and `duplicate` classification flags, and nullable `agent TEXT` (null for global skills) under the [data contract](data-contract.md#skill-record-fields). Names need not be unique; the same name may appear once per scope. |
| sqlite-vec `vec0` tables | `skill_vectors` table storing binary `dense_f32` vector values joined 1-to-1 with `skills` by `skill_id`, with dimensions and cosine metric matching the published profile. |

The database must contain every persistent table and vector structure needed to search it. External vector-index sidecars are not permitted. `skills` and `skill_vectors` join by `skill_id` with a strict 1-to-1 row relationship in the published snapshot: every `skills` row has exactly one matching `skill_vectors` row, and every `skill_vectors` row has exactly one matching `skills` row. `skill_count` equals the number of rows in `skills` and `skill_vectors`. Window and token-vector layouts require an explicit supported retrieval contract before use; installing `sqlite-vec` does not itself enable ColBERT or windowing.

Store vectors in `sqlite-vec`'s supported binary representation, with declared scalar format and dimensions. JSON arrays of decimal vector components are diagnostic/export values. Reject nonfinite values, invalid dimensions, invalid metadata, missing vectors, and orphan `skills` or `skill_vectors` rows before publication and before using an invalid snapshot.

Vector updates must be committed transactionally with their source skill metadata. SQL values must be bound; user search text is not executable SQL.

Dense vector retrieval follows the [cosine ranking contract](skill-finder-search.md).

## Indexing-time discovery and resolved profile

Each successful `build` publishes `skill_roots` in the metadata dictionary with `mandatory = 0`. Its JSON value is an array of `{path, skill_ids}` entries in effective root order. Include roots with zero records. Paths are distinct absolute repository paths with forward slashes. Each published skill ID must occur exactly once across the arrays, under the root that discovered it. Validate these constraints when present. Publish ownership atomically with records, including reused skills. `rebuild` preserves root order and ownership, dropping IDs of removed records. Existing schema 1 indexes without this key remain readable. A rebuild of such an index leaves ownership unknown until the next `build`.


Resolve the encoder's capabilities and required query/document behavior during indexing, using the built-in encoder's reviewed profile. Required settings that cannot be established or executed by the supported runtime fail the rebuild; do not infer them from a model-name substring or publish a guess.

Persist the resolved query/document preparation, pooling and normalization, embedding dimension, immutable model identity, preprocessing version, representation type, similarity metric, and representation-to-skill aggregation. Record any supported window policy with its token units and overlap. Record the embedding identity in `embedding_parameters` (`model`, `dimensions`, `preprocessing_version`), with additional profile fields versioned as part of the database contract. Do not rely on an `asymmetric` boolean as a substitute for an executable encoding recipe.

The finder reads and validates this profile; it does not repeat model discovery, reapply defaults absent from the snapshot, or invent different query preparation. Unknown routes, representations, scoring methods, profile versions, or required runtime capabilities produce an error before embedding or ranking. Stored data does not authorize loading arbitrary code. The [description-only preprocessing contract](skill-indexer-preprocess.md) remains authoritative for semantic source text.

## Metadata dictionary and dense profile

Store metadata in `metadata(key TEXT PRIMARY KEY, value TEXT NOT NULL)`, with each value encoded as a JSON value. Define its keys in `metadata_keys(key TEXT PRIMARY KEY, mandatory INTEGER NOT NULL, description TEXT NOT NULL)`. `mandatory` is a boolean encoded as 0 or 1; `description` explains the key's meaning. Every metadata value references a dictionary key. Required keys have exactly one valid value. Dictionary descriptions are documentation only.

The required keys are `embedding_parameters`, `built_at`, `skill_count`, `extension_name`, `extension_version`, and `retrieval_profile`. The extension identity is `sqlite-vec` and `0.1.9`. Optional documented metadata may be retained without changing search behavior; unsupported required keys fail validation. Each newly built index writes its effective [name](named-indexes.md) as a JSON string under `name` with `mandatory = 0`. Validate it when present. Older schema 1 files without it remain readable using the configured or derived name. Direct reads without roots use the stored name or the filename stem. Rebuild preserves the stored name unless a definition supplies the effective name. A configured description overrides the saved description on publication unless `--description` is supplied, which takes precedence. With neither, retain the saved value.

The optional dictionary key `description` has `mandatory = 0` and a JSON string value describing the indexed collection. It may be absent; an empty string represents an explicitly cleared description. Validate its type when present. Readers enforce their supported mandatory keys independently of dictionary flags, so changing a flag cannot bypass validation.

The stored `retrieval_profile` has exact 6 fields (any missing or extra field fails validation): `version` (`1`), `representation` (`"dense_f32"`), `dimensions` (positive integer), `metric` (`"cosine"`), `aggregation` (`"single_vector"`), and `preprocessing_version` (`2`). `retrieval_profile.version` and `preprocessing_version` are separate from the application schema version (`PRAGMA user_version = 1`). The `preprocessing_version` identifies the normalization rules. The immutable encoder identity owns the [encoder recipe](skill-indexer-embedding.md#application-owned-local-encoder), including the prefixes applied at inference. The application stores encoder-output vectors without additional pooling or normalization. Profiles requiring application-side pooling, normalization, windows, token vectors, or other aggregation are unsupported and fail before embedding. Profile fields and values must agree with the stored `embedding_parameters` identity and `skill_vectors` table.

Skill metadata resides in `skills`, keyed by integer `skill_id`, with unique `file` and a nullable `agent TEXT` column (lowercase agent name, or null for global skills) as part of application schema 1. There is no source-digest table. `skill_vectors` is a `sqlite-vec` `vec0` table with a float vector column and cosine metric, joined 1-to-1 with `skills` by `skill_id` so both tables have identical `skill_id` sets and matching row counts. Existing skills retain their IDs across incremental builds; new IDs do not reuse an existing skill's ID within a snapshot.

## Read-only finder access

Open the selected published database using `SQLITE_OPEN_READONLY`, or an equivalent driver option that cannot create or write the file. Do not enable `READWRITE` or `CREATE`; an application convention or `PRAGMA query_only` alone is insufficient. `query_only` may be an additional guard. Apply the same access mode to search, debug output, and metadata inspection.

Keep one read connection and consistent snapshot per selected index for the invocation, including every batch entry. The finder must not issue persistent write operations, schema migrations, checkpoints, journal recovery, metadata repairs, or index creation. It must not create `-wal`, `-shm`, or `-journal` files beside a published index. A database requiring write-based recovery or a missing sidecar is not a valid standalone published snapshot and returns an explicit error with an indexer `build` remedy.

The same database must be searchable from a directory where both file and directory writes are denied. A missing selected file returns an error and is not created. Reject any `PRAGMA user_version` other than `1`, mismatched extension version, unsupported profile, or invalid database structure before any query embedding, directing the caller to run `skill-finder build`. Opening a new connection for a different snapshot midway through a batch is prohibited. Windows publication failures caused by an open reader preserve the previous database under the existing lifecycle rules.

## Build and publication

The indexer owns database creation and mutation. Hold the selected destination's writer lock, then construct a separate working database in that destination's writable publication area. Incremental builds may copy validated unchanged records and vectors from the prior snapshot opened read-only. Never update the published database in place.

Complete all metadata, skill, and vector changes transactionally. Before publication, verify SQLite structural integrity, valid metadata and vectors, 1-to-1 `skills` and `skill_vectors` row consistency by `skill_id`, supported schema (`PRAGMA user_version = 1`) and `retrieval_profile`, and `sqlite-vec` readiness. Commit, finish any WAL checkpoint, return the database to rollback-journal `DELETE` mode, close all writer connections, and verify no live journal/WAL/shared-memory companion is needed. Do not remove an uncheckpointed WAL file to manufacture a single-file database.

Publish only the closed, complete database, using the existing atomic replacement guarantees. A failed build, validation, checkpoint, close, flush or replacement leaves the prior published file intact. Cleanup removes only working files and journals owned by that locked rebuild. Readers never recover or repair working publication state.

## Acceptance conditions

- One copied database, without its writer state directory or any SQLite/vector sidecars, provides metadata and dense vector retrieval when its required encoder and pinned `sqlite-vec 0.1.9` runtime are available.
- `skills` and `skill_vectors` coexist and join 1-to-1 by `skill_id`; source paths and same-name distinct skills retain their existing semantics.
- The finder successfully queries a database and its directory with writes denied. Before/after bytes, size and modification time are unchanged, and no SQLite sidecars appear.
- A missing path is not created. Attempts to write through the finder connection fail at the SQLite connection level.
- Missing `sqlite-vec`, a mismatched extension version, any `PRAGMA user_version` other than `1` (directing the caller to run `build`), unsupported profile, invalid metadata, malformed vectors, or inconsistent/orphan `skills` and `skill_vectors` rows produce explicit errors without mutation or fallback.
- A batch keeps the same snapshot across all entries even if another rebuild publishes a newer database.
- Description changes update `skills` and `skill_vectors` atomically. Body-only source content never enters the semantic representation.
- Interrupted and failed rebuilds preserve the previous searchable database. A database with uncheckpointed WAL content is never published as a standalone file.
- Dense vector scores and ties match the existing ranking contract, including its cap, literal-name priority and zero-vector behavior.
- Windows build and read-only fixture checks use the exact pinned `sqlite-vec 0.1.9` extension before release.
