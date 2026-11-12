# Finder JSON protocol module

## Responsibility

Turn one search request into one JSON response suitable for an agent or script. Standard output contains exactly one line of JSON. The finder never writes to standard error.

## Required behavior

| Request operation | Required input | Successful response |
| --- | --- | --- |
| `skill_prepare_query` | `query` text | Exact prepared input and encoder settings under the [session contract](embedding-provider-contract.md). |
| `skill_search` | `query` text; session mode also supplies vector and identity | JSON object with a `results` array of ranked skill records. |

Each record in `results` has `name`, `description`, `file`, and `score` fields. `file` is the full absolute path stored in the index. `score` is a float between 0 and 1 representing semantic similarity. The array is ordered by descending score. An empty result is `{"results":[]}`, not an error.

When `debug` is true, enrich the success wrapper with `query` (the original query exactly as received), `query-tokens` (an ordered array of token strings for its exact prepared embedding input), and `tokenization` (the diagnostic tokenization scheme). Enrich every returned record with a `tokens` array derived from its stored `embedding_text`. For local embeddings, `tokenization` is `local-model` and tokens come from the loaded embedding model's tokenizer, including special tokens, subword splitting, and truncation. Remote providers do not expose a tokenizer through their embedding response; for them `tokenization` is `normalized-words` and diagnostics split prepared text on whitespace while preserving order. Session mode labels its whitespace diagnostic `external-words`. Debug mode does not change ranking or limits. Without debug, omit diagnostic fields.

An error response is a JSON object with a single `error` field: `{"error": "message"}`. All error conditions use this shape with no exceptions. Every message follows the "Error messages" rule in the [common coding standards](common-coding-standards.md): what went wrong, the value involved, and how to fix it. The catalogue below gives the required wording; text in `{braces}` is replaced at run time.

Malformed JSON, a missing `query` field, a query that is empty after normalisation, a `top_n` outside 1–100, an unknown `tool`, missing or incompatible index files, and schema mismatch all produce an error response. No request may produce a panic or partial JSON line. Handled requests exit with code 0; only an unrecoverable startup failure exits with code 1. Startup failures are also reported on standard output as `{"error": "message"}`.

The `tool` field is optional. When present, its value is `"skill_search"` or `"skill_prepare_query"`. Preparation and external-vector search follow the [embedding provider contract](embedding-provider-contract.md). Preparation cannot include an embedding; an embedding requires an object-valued `embedding_parameters`. Invalid vectors, missing identity, identity mismatch, and wrong dimensions return the same error wrapper.

## Error message catalogue

| Condition | Required message |
| --- | --- |
| Request is not valid JSON | `The request is not valid JSON ({parser detail}). Send one JSON object, for example {"query": "code review"}.` |
| No `query` field | `The request has no "query" field. Add one, for example {"query": "code review"}.` |
| Command `search` without a query | `No search query was given. Run: skill-finder search "code review", or send a JSON request on standard input.` |
| Query empty after normalisation | `The search query is empty. After formatting characters, punctuation, and extra spaces are removed, nothing is left to search for. Send a query with at least one word, for example {"query": "code review"}.` |
| `top_n` out of range | `top_n is {value}, but it must be a whole number from 1 to 100. Send a value in that range, or leave top_n out to use the default of {default}.` |
| Unknown `tool` | `The tool "{value}" is not supported. This finder supports "skill_search" and "skill_prepare_query". Use either value, or leave the "tool" field out.` |
| No index published | `No skill index was found at {path}. Build one first by running: skill-indexer rebuild` |
| Legacy schema version differs | `The index at {path} uses schema version {version}, but this finder requires a schema-3 index file or a default legacy schema-2 pair. Rebuild the selected index with skill-indexer rebuild --output PATH, or update skill-finder if the indexer is newer.` |
| Selected file schema version differs | `The selected index file at {path} uses schema version {version}, but this finder requires schema version 3. Rebuild it by running: skill-indexer rebuild --output "{path}". If the indexer is newer, update skill-finder instead.` |
| Selected file has invalid skill records | `The selected index file at {path} contains invalid skill records. Rebuild it by running: skill-indexer rebuild --output "{path}"` |
| Selected index missing or inaccessible | `The selected index file at {path} cannot be read. Check the file path and permissions, or build it by running: skill-indexer rebuild --output "{path}"` |
| Index unreadable or invalid | `The selected index file at {path} cannot be read or contains invalid metadata. Check the file and permissions, or rebuild it by running: skill-indexer rebuild --output "{path}"` |
| Legacy manifest unreadable | `The index manifest at {path} cannot be read, so the index may be damaged. Rebuild it by running: skill-indexer rebuild` |
| Eligible legacy `skills.json` without a matching manifest, or `skills_md5` differs | `The index at {path} is incomplete; a previous rebuild was probably interrupted. Run again: skill-indexer rebuild` |
| Embedding identity differs | `The supplied embedding uses different settings: {key} is "{index_value}" in the index but "{supplied_value}" in the supplied embedding identity. Prepare the query and embed it using this index's settings, then send the returned embedding_parameters unchanged.` |
| Local model not downloaded | `The local embedding model "{model}" is not available at {path}. Download it by running: skill-indexer rebuild` |
| API key variable not set | `The selected index requires API embeddings, but the environment variable "{name}" is not set. Set it to the API key for the selected index, or supply a host embedding with skill_prepare_query and skill_search.` |

## Acceptance conditions

A valid search request returns one parseable line containing a JSON object with a `results` array. Debug and normal requests return identical ranked records and scores, with only diagnostic fields added in debug mode. The original debug query preserves whitespace and case; diagnostic token order is preserved. Every invalid-request class yields one parseable JSON object with an `error` field whose text matches the catalogue and includes its remedy. A missing default index with no eligible legacy pair returns "No index published"; a missing explicit selection returns "Selected index missing or inaccessible". A schema mismatch interpolates the integer `schema_version` from the selected index as `{version}`. Malformed content or missing/invalid metadata returns "Index unreadable or invalid". Eligible legacy fallback uses the legacy manifest errors under the [index selection contract](index-selection-contract.md#legacy-transition). No request writes to standard error or modifies index files.
