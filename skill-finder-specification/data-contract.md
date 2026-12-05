# Shared index data contract

The indexer publishes a complete index file; the finder reads it without modifying it. File selection, schema version, atomic publication, and legacy compatibility are authoritative in the [index selection contract](index-selection-contract.md). Generated data and model files are excluded from source control. Published skill paths are full absolute paths to `SKILL.md` and use forward slashes on every platform, for example `/workspace/skills/rust-testing/SKILL.md`. Discovery and exclusion matching continue to use paths relative to `skills_root` internally.

## Published object

The published object is a SQLite database under the [storage contract](sqlite-storage-contract.md), not a top-level JSON object. Its logical contents are:

| Component | Required content |
| --- | --- |
| Application schema version | Integer **5** in `PRAGMA user_version`, authoritative for the database format. Version 5 adds the per-skill `agent` field. |
| `embedding_parameters` | Embedding identity object defined below. |
| `built_at` | Build time in RFC3339 UTC. |
| `skill_count` | Nonnegative integer equal to the number of skill records. |
| `description` | Optional string describing the indexed collection; preserved as application metadata under the [command contract](combined-command-options-proposal.md#index-description). |
| `file_md5` | Source-file digest associations defined below, stored as relational data. |
| Skills | Ordinary table records with the fields below and stable integer IDs. `file` uniquely identifies a record; `name` need not be unique. Broken skills never appear here. |
| Vectors | sqlite-vec binary vector records associated with skill IDs. |
| Lexical index | FTS5 description records associated with the same skill IDs. |
| Resolved profile and storage compatibility | Encoding/retrieval recipe, pinned extension identity and representation settings under the [storage contract](sqlite-storage-contract.md#indexing-time-discovery-and-resolved-profile). |

Required tables, metadata values, types, record relationships and supported versions must validate before use. sqlite-vec and FTS5 internal tables belong to their pinned runtime; they are not unknown extra fields in a JSON envelope. No `graph.json` is produced or consumed. The existing dense search profile retains its [cosine ranking contract](skill-finder-search.md), independent of the storage backend.

A change to published structure or field interpretation requires an application schema-version increment. The finder rejects unsupported versions before using any skill records and directs the caller to rebuild or update the finder. A schema-4 database is such an unsupported version for the finder. The indexer may read it as a reuse source and publish schema 5 in its place without recomputing vectors, as described in the [lifecycle module](skill-indexer-index.md). Legacy JSON compatibility and rebuild requirements follow the [legacy transition](index-selection-contract.md#legacy-transition).

The following diagnostic export illustrates logical values for one skill; it is not the database file format:

```json
{
  "schema_version": 5,
  "embedding_parameters": {
    "provider": "api",
    "model": "example-embedding-model",
    "endpoint": "https://embedding.example/v1/embeddings",
    "preprocessing_version": 2,
    "dimensions": 2
  },
  "built_at": "2026-11-12T12:00:00Z",
  "skill_count": 1,
  "file_md5": {"/workspace/skills/review/SKILL.md": "d41d8cd98f00b204e9800998ecf8427e"},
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

The endpoint, model, source path, and digest in this example are placeholders. The export omits storage/profile metadata and FTS5 internals; vectors are exported as arrays for inspection but stored in binary form. Database `user_version`, rather than an exported JSON field, determines the actual schema version.

The optional index-level `description` is distinct from every skill record's frontmatter `description`. Existing indexes may omit it. A present value must be a string, including an explicitly empty string. It is not part of embedding identity or the retrieval profile.

## Skill record fields

| Field | Type | Description |
| --- | --- | --- |
| `skill_id` | integer | Stable database-local identifier joining ordinary skill metadata, vector records and FTS5 records; not included in normal finder responses. |
| `name` | string | Skill name; matches the containing folder name. Need not be unique across all records. |
| `description` | string | Short description from SKILL.md frontmatter. |
| `file` | string | Full absolute path to SKILL.md using forward slashes; unique across all records. |
| `embedding_text` | string | Exact document input passed to the provider: the document prefix followed by the normalized frontmatter description under the [preprocessing contract](skill-indexer-preprocess.md). Used for diagnostic tokenization without rereading changed source files. |
| `embedding` | binary vector | Logical semantic vector produced by the configured provider and model, stored in the associated sqlite-vec table under the [storage contract](sqlite-storage-contract.md#logical-storage). JSON array form is used only for provider transport or exports. |
| `nested` | boolean | True when the skill folder is more than one level below its scope folder (the skills root for global skills, the agent scope folder for agent skills). |
| `duplicate` | boolean | True when another record with the same name **in the same scope** was selected as canonical by the discovery rules. |
| `agent` | string or null | Agent name when the skill lies in an [agent scope](skill-indexer-discovery.md#agent-scopes) such as `.claude` (value `claude`); null for a global skill. Stored in the `skills` table as the last column, `agent TEXT` (nullable, no default). The table has no uniqueness rule on `(name, agent)`; `file` stays unique. Not part of embedding identity or text. |

## Finder response record

The finder constructs response records from the selected index's skill and vector records at query time. Each response record has:

| Field | Type | Description |
| --- | --- | --- |
| `name` | string | Skill name. |
| `description` | string | Short description. |
| `file` | string | Full absolute path to SKILL.md, returned unchanged from the index. |
| `score` | float | Cosine similarity between the query and this skill's embedding, between 0 and 1. For combined batch results, the highest score among returned occurrences under the [merge rules](skill-finder-search.md#combined-batch-results). |

A record from an agent scope additionally has `agent`, the agent name. The field is omitted for global records, so responses that contain only global skills keep their existing shape.

The `embedding` and `embedding_text` fields are never included in normal finder responses. Debug additions are defined in the [finder protocol module](skill-finder-protocol.md).

## Metadata and embedding identity

`file_md5` associates the MD5 digest of each included source file's bytes with the same absolute path as its skill record's `file`. These associations reside in ordinary database records rather than a companion JSON map. They are used for change detection, not authentication. Relative skill paths or missing prepared embedding text require a complete rebuild; the finder rejects them with a rebuild remedy.

`embedding_parameters` is the single source of embedding identity. It is a JSON object with the following required and optional keys; other keys are rejected:

| Key | Type | Meaning |
| --- | --- | --- |
| `provider` | string | `local`, `ollama`, `api`, or `cli` used during indexing. |
| `model` | string | The model actually used: `embedding.model` for `local`, `api`, and `cli`, `embedding.ollama_model` for `ollama`. |
| `endpoint` | string | `embedding.ollama_url` or `embedding.api_url`. Omitted for `local` and `cli`. |
| `preprocessing_version` | integer | Version of input-selection and normalization rules; the current value is `2`. It is defined in the [preprocessing module](skill-indexer-preprocess.md). |
| `dimensions` | positive integer, optional | Configured output size; must agree with stored vectors. |
| `query_prefix` | string, optional | Nonempty effective query prefix, including the BGE-small model default. |
| `document_prefix` | string, optional | Nonempty document prefix. |
| `document_parameters` | object, optional | Nonempty document-role encoder parameters. |
| `query_parameters` | object, optional | Nonempty query-role encoder parameters. |

Empty prefixes/parameter objects and unconfigured dimensions are omitted. An omitted prefix means the empty effective prefix; the finder must not reapply a model default. Credential names and values, batch size, and CLI transport settings are excluded. Model identifiers distinguish incompatible revisions or pooling configurations. API key values are never recorded. The `status` command reads provider and model from this object. Finder encoder selection follows the [index selection contract](index-selection-contract.md#finder-encoder-settings); session-supplied identity comparison follows the [finder search module](skill-finder-search.md#embedding-identity-comparison). A change to any key triggers a full rebuild.

The finder validates metadata types, supported identity/preprocessing, `skill_count`, record structure, unique absolute source paths, and consistent nonempty finite vector dimensions before embedding or ranking. A configured identity dimension must match every vector. SQLite access additionally obeys the [storage validation and read-only requirements](sqlite-storage-contract.md#read-only-finder-access). Legacy pair validation additionally checks the manifest's `skills_md5` against the bytes of its `skills.json`.

## Classification and visibility

`nested` records come from directories deeper than one level below their scope folder; direct child skill folders are plain. `duplicate` records lost canonical-name selection to another discovered record in the same scope. Every build publishes all valid discovered skills, including nested, duplicate and agent-scope records. Finder visibility follows the [root/all command scope](combined-command-options-proposal.md#indexed-skill-listing-and-search-scope) and the [agent selection](combined-command-options-proposal.md#agent-selection-for-search-list-and-stats); selecting a scope does not alter the stored population or classification.

## Publication and recovery

A successful rebuild exposes one complete index under the [index selection contract](index-selection-contract.md#selecting-paths). A failed or interrupted rebuild leaves the previous complete index available, if one existed. Missing or corrupt published files produce explicit, distinguishable errors; no silent empty result is allowed. The lifecycle module defines [rebuild behavior](skill-indexer-index.md).

On Windows, a replacement can fail when another process has the destination open. The indexer must catch this condition, record the message defined in the [lifecycle module](skill-indexer-index.md) in the selected destination's diagnostic log, and preserve the prior index.

Each destination has an indexer-owned diagnostic log independent of other outputs, as required by the [index selection contract](index-selection-contract.md#selecting-paths). Each line has the form `{RFC3339 UTC timestamp} [{severity}] {message}`, or `{RFC3339 UTC timestamp} [{severity}] {path}: {message}` when a skill path is available. Severity is `INFO`, `WARN`, or `ERROR`, in uppercase. Every discovered broken skill generates a `WARN` naming its validation failures; every valid nested or duplicate skill generates a `WARN` naming its classification. The `status` command counts `[WARN]` lines written by the most recent completed build for its selected destination.

Before each write, if the diagnostic log is larger than 10,485,760 bytes (10 MiB), the indexer rotates it: suffix `.2` becomes `.3`, suffix `.1` becomes `.2`, and the current log becomes `.1`, skipping any source file that does not exist. A new log then starts. At most three prior rotations are kept. The finder neither writes the index nor its log.
