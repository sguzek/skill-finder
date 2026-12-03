# SQLite index storage contract

## Published artifact

One index is one self-contained SQLite database. Its application schema version is **5**, recorded in `PRAGMA user_version`. Version 5 adds the nullable `agent` column to the `skills` table; version 4 lacks it. The database contains skill metadata, source digests, resolved encoding and retrieval settings, binary vectors, and the FTS5 lexical index. Normal SQLite tables coexist with vector and FTS5 virtual tables. JSON remains the request/response format and may be used for bounded metadata values or diagnostic exports; a JSON document is not the current published index format.

Encoder weights remain in the shared model cache. Credentials remain in environment variables. Neither is embedded in the database. Diagnostic logs and writer locks remain in the selected destination's `.state` directory under the [selection contract](index-selection-contract.md#selecting-paths); they are not companion index data required by readers.

## SQLite and vector capabilities

Both binaries must provide SQLite with FTS5 enabled and the **sqlite-vec 0.1.9** extension. This is an exact extension pin, not a compatible-version range or a request to obtain the latest release. The extension source/artifact checksum and SQLite dependency resolution must be pinned by the build. The selected release is [sqlite-vec v0.1.9](https://github.com/asg017/sqlite-vec/releases/tag/v0.1.9).

Register the bundled extension from the trusted application installation. Database content must not select a library path, download an extension, or enable arbitrary SQL extension loading. Record the extension name and exact version in the database, and compare them with the registered implementation before vector access. A missing or mismatched extension produces an actionable compatibility error; neither utility substitutes another extension or rewrites the index to make it load.

The indexer creates all persistent vector structures before publication. sqlite-vec search must work on a read-only connection without creating, repairing, quantizing, or rebuilding any persistent structure during a query. An extension upgrade requires a separately validated compatibility decision and rebuild before publishing indexes that require the new pin. A change to physical storage interpretation also requires an application schema-version increment.

## Logical storage

| Component | Required stored content |
| --- | --- |
| Ordinary metadata tables | Build timestamp, skill count, source digests, embedding identity, resolved retrieval profile, and storage compatibility settings. |
| Ordinary skill tables | Stable integer skill ID, unique absolute `file`, literal `name`, frontmatter `description`, prepared `embedding_text`, nested/duplicate classification and nullable `agent` (null for global skills) under the [data contract](data-contract.md#skill-record-fields). Names need not be unique; the same name may appear once per scope. |
| sqlite-vec `vec0` tables | Binary vector values associated with their skill ID, with dimensions and metric matching the published profile. Vector rows must have corresponding skill records. |
| FTS5 tables | Searchable frontmatter descriptions associated with the same skill IDs. Do not put the skill body into the lexical index. Literal-name matching uses the separately preserved name metadata. |

The database must contain every persistent table and vector/lexical structure needed to search it. External vector-index sidecars are not permitted. References between ordinary, vector, and lexical records must be consistent in the published snapshot. `skill_count` counts skills rather than vector rows or FTS5 terms. The current dense profile has one vector and one lexical document per valid skill. Window and token-vector layouts require an explicit supported retrieval contract before use; installing sqlite-vec does not itself enable ColBERT or windowing.

Store vectors in sqlite-vec's supported binary representation, with declared scalar format and dimensions. JSON arrays of decimal vector components are diagnostic/export values, not the persisted vector representation. Reject nonfinite values, invalid dimensions, orphan records, missing vectors, or inconsistent lexical content before publication and before using an invalid snapshot.

FTS5 tokenization settings are part of the stored lexical profile. The FTS5 index must be rebuilt or updated whenever its source descriptions or tokenizer settings change. FTS5 and vector updates must be committed together with their source skill metadata. SQL values must be bound; user search text is not executable SQL. Any interpretation of full-text query syntax must follow the supported search interface rather than silently exposing a new query language.

FTS5 provides BM25 retrieval capability. Enabling its storage does not change the [current dense ranking and JSON score semantics](skill-finder-search.md). Hybrid fusion, lexical tokenization choices for technical identifiers, and additional score fields require their own agreed search contract. Raw BM25 ranks/distances and cosine scores must not be combined as if they shared one numeric scale.

## Indexing-time discovery and resolved profile

Resolve encoder capabilities and required query/document behavior during indexing, using explicit settings, supported model metadata, and reviewed model profiles. Required settings that cannot be established or executed by the supported runtime fail the rebuild; do not infer them from a model-name substring or publish a guess.

Persist the resolved query/document preparation, pooling and normalization, embedding dimension, immutable model identity, preprocessing version, representation type, similarity metric, and representation-to-skill aggregation. Record any supported window policy with its token units and overlap. Retain the existing `embedding_parameters` identity for provider/session compatibility, with additional profile fields versioned as part of the database contract. Do not rely on an `asymmetric` boolean as a substitute for an executable encoding recipe.

The finder reads and validates this profile; it does not repeat model discovery, reapply defaults absent from the snapshot, or invent different query preparation. Unknown routes, representations, scoring methods, profile versions, or required runtime capabilities produce a compatibility error before embedding or ranking. Stored data does not authorize loading arbitrary code. The [description-only preprocessing contract](skill-indexer-preprocess.md) remains authoritative for semantic source text.

## Metadata dictionary and dense profile

Store metadata in `metadata(key TEXT PRIMARY KEY, value TEXT NOT NULL)`, with each value encoded as a JSON value. Define its keys in `metadata_keys(key TEXT PRIMARY KEY, mandatory INTEGER NOT NULL, description TEXT NOT NULL)`. `mandatory` is a boolean encoded as 0 or 1; `description` explains the key's meaning. Every metadata value references a dictionary key. Required keys have exactly one valid value. Dictionary descriptions are documentation, not executable instructions or authority to change supported runtime behavior.

The required keys are `embedding_parameters`, `built_at`, `skill_count`, `extension_name`, `extension_version`, and `retrieval_profile`. The extension identity is `sqlite-vec` and `0.1.9`. Optional documented metadata may be retained without changing search behavior; unsupported required keys fail compatibility validation. The optional dictionary key `description` has `mandatory = 0` and a JSON string value describing the indexed collection. It may be absent in existing databases; an empty string represents an explicitly cleared description. Validate its type when present. This uses the existing optional-metadata extension point and does not change the schema version. Readers enforce their supported mandatory keys independently of dictionary flags, so changing a flag cannot bypass validation.

The supported retrieval profile has `version: 1`, `representation: "dense_f32"`, positive integer `dimensions`, `metric: "cosine"`, `aggregation: "single_vector"`, `lexical_tokenizer: "unicode61"`, and `preprocessing_version: 2`. Query and document preparation are the normalization, effective prefixes and role parameters in `embedding_parameters`; the immutable encoder identity owns its internal pooling and normalization recipe. The application stores provider-output vectors without additional pooling or normalization. Profiles requiring application-side pooling, normalization, windows, token vectors or other aggregation are unsupported and fail before embedding. Profile fields and values must agree with the stored identity, vector table and lexical structure.

Skill metadata resides in `skills`, keyed by integer `skill_id`, with unique `file` and a nullable `agent` text column (lowercase agent name, or null for global skills); source digests reside in `source_digests` and reference the same IDs. `skill_vectors` is a sqlite-vec `vec0` table with a float vector column and cosine metric. `skill_fts` is an FTS5 table containing only descriptions, using `unicode61`, with row IDs equal to skill IDs. All three record sets and source digests agree exactly. Existing skills retain their IDs across compatible incremental builds; new IDs do not reuse an existing skill's ID within a snapshot.

## Read-only finder access

Open the selected published database using `SQLITE_OPEN_READONLY`, or an equivalent driver option that cannot create or write the file. Do not enable `READWRITE` or `CREATE`; an application convention or `PRAGMA query_only` alone is insufficient. `query_only` may be an additional guard. Apply the same access mode to search, query preparation, supplied-vector search, debug output, and metadata inspection.

Keep one read connection and consistent snapshot per selected index for the invocation, including every batch entry. The finder must not issue persistent write operations, schema migrations, FTS5 maintenance, checkpoints, journal recovery, metadata repairs, or index creation. It must not create `-wal`, `-shm`, or `-journal` files beside a published index. A database requiring write-based recovery or a missing sidecar is not a valid standalone published snapshot and returns an explicit error with an indexer rebuild remedy.

The same database must be searchable from a directory where both file and directory writes are denied. A missing selected file returns an error and is not created. Reject unsupported `user_version`, extension version, profile or database structure before any query embedding. Opening a new connection for a different snapshot midway through a batch is prohibited. Windows publication failures caused by an open reader preserve the previous database under the existing lifecycle rules.

## Build and publication

The indexer owns database creation and mutation. Hold the selected destination's writer lock, then construct a separate working database in that destination's writable publication area. Incremental builds may copy validated unchanged records and vectors from the prior snapshot opened read-only. Never update the published database in place.

Complete all metadata, vector and FTS5 changes transactionally. Before publication, verify SQLite structural integrity, logical row/relationship consistency, supported schema and profiles, and FTS5/vector readiness. Commit, finish any WAL checkpoint, return the database to rollback-journal `DELETE` mode, close all writer connections, and verify no live journal/WAL/shared-memory companion is needed. Do not remove an uncheckpointed WAL file to manufacture a single-file database.

Publish only the closed, complete database, using the existing atomic replacement guarantees. A failed build, validation, checkpoint, close, flush or replacement leaves the prior published file intact. Cleanup removes only working files and journals owned by that locked rebuild. Readers never recover or repair working publication state. Rebuilds preserve earlier valid artifacts under the [legacy transition](index-selection-contract.md#legacy-transition).

## Acceptance conditions

- One copied database, without its writer state directory or any SQLite/vector sidecars, provides metadata, vectors and BM25 retrieval when its required encoder and pinned runtime are available.
- Normal skill tables, sqlite-vec vector tables and FTS5 coexist and join by skill ID; source paths and same-name distinct skills retain their existing semantics.
- The finder successfully queries a database and its directory with writes denied. Before/after bytes, size and modification time are unchanged, and no SQLite sidecars appear.
- A missing path is not created. Attempts to write through the finder connection fail at the SQLite connection level.
- Missing FTS5, missing sqlite-vec, a mismatched extension version, unsupported schema/profile, malformed vectors or inconsistent records produce explicit errors without mutation or fallback.
- A batch keeps the same snapshot across all entries even if another rebuild publishes a newer database.
- Description or tokenizer changes update the corresponding FTS5 content consistently with skill/vector metadata. Body-only source content never enters the lexical or semantic representation.
- Interrupted and failed rebuilds preserve the previous searchable database. A database with uncheckpointed WAL content is never published as a standalone file.
- Dense vector scores and ties match the existing ranking contract, including its cap, literal-name priority and zero-vector behavior; BM25 availability does not silently change the response ranking.
- Windows build and read-only fixture checks use the exact pinned extension before either binary is released.
