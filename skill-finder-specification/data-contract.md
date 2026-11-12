# Shared index data contract

The indexer publishes a complete index file; the finder reads it without modifying it. File selection, schema version, atomic publication, and legacy compatibility are authoritative in the [index selection contract](index-selection-contract.md). Generated data and model files are excluded from source control. Published skill paths are full absolute paths to `SKILL.md` and use forward slashes on every platform, for example `D:/skills/rust-testing/SKILL.md`. Discovery and exclusion matching continue to use paths relative to `skills_root` internally.

## Published object

| Field | Required content |
| --- | --- |
| `schema_version` | Integer identifying the published format defined in the [index selection contract](index-selection-contract.md#published-artifact). |
| `embedding_parameters` | Embedding identity object defined below. |
| `built_at` | Build time in RFC3339 UTC. |
| `skill_count` | Nonnegative integer equal to the number of skill records. |
| `file_md5` | Source-file digest map defined below. |
| `skills` | Array of valid skill records with the fields below. `file` uniquely identifies a record; `name` need not be unique. Broken skills never appear here. |

The published object accepts exactly the six fields above; unknown fields are rejected. No `graph.json` is produced or consumed. The finder performs cosine similarity search directly against skill vectors in `skills`. Schema-3 skill-record and embedding-identity fields retain their schema-2 meanings; the published object combines the records and metadata.

A change to published fields or their meanings requires a schema-version increment. The finder rejects unsupported versions before using any skill records and directs the caller to rebuild or update the finder. Version-1 snapshots require a complete rebuild.

Illustrative schema-3 file with one two-dimensional API embedding:

```json
{
  "schema_version": 3,
  "embedding_parameters": {
    "provider": "api",
    "model": "example-embedding-model",
    "endpoint": "https://embedding.example/v1/embeddings",
    "preprocessing_version": 1,
    "dimensions": 2
  },
  "built_at": "2026-11-12T12:00:00Z",
  "skill_count": 1,
  "file_md5": {"D:/skills/review/SKILL.md": "d41d8cd98f00b204e9800998ecf8427e"},
  "skills": [{
    "name": "review",
    "description": "Review code",
    "file": "D:/skills/review/SKILL.md",
    "embedding_text": "Review code",
    "embedding": [0.6, 0.8],
    "nested": false,
    "duplicate": false
  }]
}
```

The endpoint, model, source path, and digest in this example are placeholders.

## Skill record fields

| Field | Type | Description |
| --- | --- | --- |
| `name` | string | Skill name; matches the containing folder name. Need not be unique across all records. |
| `description` | string | Short description from SKILL.md frontmatter. |
| `file` | string | Full absolute path to SKILL.md using forward slashes; unique across all records. |
| `embedding_text` | string | Exact document prefix followed by normalized skill text passed to the embedding provider under preprocessing version 1. Used for diagnostic tokenization without rereading changed source files. |
| `embedding` | array of float | Semantic vector produced by the configured provider and model. |
| `nested` | boolean | True when the skill folder is more than one level below the skills root. |
| `duplicate` | boolean | True when another record with the same name was selected as canonical by the discovery rules. |

## Finder response record

The finder constructs response records from the selected index's `skills` array at query time. Each response record has:

| Field | Type | Description |
| --- | --- | --- |
| `name` | string | Skill name. |
| `description` | string | Short description. |
| `file` | string | Full absolute path to SKILL.md, returned unchanged from the index. |
| `score` | float | Cosine similarity between the query and this skill's embedding, between 0 and 1. |

The `embedding` and `embedding_text` fields are never included in normal finder responses. Debug additions are defined in the [finder protocol module](skill-finder-protocol.md).

## Metadata and embedding identity

`file_md5` contains the MD5 digest of each included source file's bytes, keyed by the same absolute path as its skill record's `file`. It is used for change detection, not authentication. A version-1 snapshot, relative skill paths, or missing prepared embedding text requires a complete rebuild; the finder rejects it with a rebuild remedy.

`embedding_parameters` is the single source of embedding identity. It is a JSON object with the following required and optional keys; other keys are rejected:

| Key | Type | Meaning |
| --- | --- | --- |
| `provider` | string | `local`, `ollama`, `api`, or `cli` used during indexing. |
| `model` | string | The model actually used: `embedding.model` for `local`, `api`, and `cli`, `embedding.ollama_model` for `ollama`. |
| `endpoint` | string | `embedding.ollama_url` or `embedding.api_url`. Omitted for `local` and `cli`. |
| `preprocessing_version` | integer | Version of the text-preparation rules; the current value is `1`. It is defined in the [preprocessing module](skill-indexer-preprocess.md). |
| `dimensions` | positive integer, optional | Configured output size; must agree with stored vectors. |
| `query_prefix` | string, optional | Nonempty effective query prefix, including the BGE-small model default. |
| `document_prefix` | string, optional | Nonempty document prefix. |
| `document_parameters` | object, optional | Nonempty document-role encoder parameters. |
| `query_parameters` | object, optional | Nonempty query-role encoder parameters. |

Empty prefixes/parameter objects and unconfigured dimensions are omitted. An omitted prefix means the empty effective prefix; the finder must not reapply a model default. Credential names and values, batch size, and CLI transport settings are excluded. Model identifiers distinguish incompatible revisions or pooling configurations. API key values are never recorded. The `status` command reads provider and model from this object. Finder encoder selection follows the [index selection contract](index-selection-contract.md#finder-encoder-settings); session-supplied identity comparison follows the [finder search module](skill-finder-search.md#embedding-identity-comparison). A change to any key triggers a full rebuild.

The finder validates metadata types, supported identity/preprocessing, `skill_count`, record structure, unique absolute source paths, and consistent nonempty finite vector dimensions before embedding or ranking. A configured identity dimension must match every vector. Legacy pair validation additionally checks the manifest's `skills_md5` against the bytes of its `skills.json`.

## Classification and visibility

`nested` records come from directories deeper than one level below the skills root; direct child skill folders are plain. `duplicate` records lost canonical-name selection to another discovered record. Every build publishes all valid discovered skills, including nested and duplicate records. The finder returns all valid indexed skills regardless of classification.

## Publication and recovery

A successful rebuild exposes one complete index under the [index selection contract](index-selection-contract.md#selecting-paths). A failed or interrupted rebuild leaves the previous complete index available, if one existed. Missing or corrupt published files produce explicit, distinguishable errors; no silent empty result is allowed. The lifecycle module defines [rebuild behavior](skill-indexer-index.md).

On Windows, a replacement can fail when another process has the destination open. The indexer must catch this condition, record the message defined in the [lifecycle module](skill-indexer-index.md) in the selected destination's diagnostic log, and preserve the prior index.

Each destination has an indexer-owned diagnostic log independent of other outputs, as required by the [index selection contract](index-selection-contract.md#selecting-paths). Each line has the form `{RFC3339 UTC timestamp} [{severity}] {message}`, or `{RFC3339 UTC timestamp} [{severity}] {path}: {message}` when a skill path is available. Severity is `INFO`, `WARN`, or `ERROR`, in uppercase. Every discovered broken skill generates a `WARN` naming its validation failures; every valid nested or duplicate skill generates a `WARN` naming its classification. The `status` command counts `[WARN]` lines written by the most recent completed build for its selected destination.

Before each write, if the diagnostic log is larger than 10,485,760 bytes (10 MiB), the indexer rotates it: suffix `.2` becomes `.3`, suffix `.1` becomes `.2`, and the current log becomes `.1`, skipping any source file that does not exist. A new log then starts. At most three prior rotations are kept. The finder neither writes the index nor its log.
