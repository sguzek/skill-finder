# Finder JSON protocol module

The [combined command contract](combined-command-options-proposal.md) is authoritative for invocation: incremental indexing is `build`, full recomputation is `rebuild`, index inspection is `stats`. Older command spellings and repair-command examples below require alignment with that contract; standalone validation is not an additional selected command. The [unified utility contract](unified-utility-contract.md) defines one `skill-finder` executable; operation behavior and JSON semantics below remain applicable.

## Responsibility

Turn a single request or a batch of search requests into one JSON response suitable for an agent or script. Standard output contains exactly one line of JSON per invocation. The finder never writes to standard error.

## Required behavior

| Request operation | Required input | Successful response |
| --- | --- | --- |
| `skill_prepare_query` | `query` text | Exact prepared input and encoder settings under the [session contract](embedding-provider-contract.md). |
| `skill_search` | `query` text; session mode also supplies vector and identity | JSON object with a `results` array of ranked skill records. |

Each record in `results` has `name`, `description`, `file`, and `score` fields, plus `agent` for a record from an agent scope (omitted for global records). The optional request field `agent` is one supported agent name selecting global plus that agent's records under the [agent selection rules](skill-finder-search.md#agent-selection); it is valid in a single request and in each batch entry. An entry's own `agent` is used when present; otherwise the invocation-wide `--agent` option applies, like the root/all scope flags. Without either, only global records are selected. `file` is the full absolute path stored in the index. `score` is a float between 0 and 1 representing semantic similarity. The array follows the [search module's literal-name priority and semantic ranking](skill-finder-search.md#required-behavior); scores need not be in descending order across the name-match boundary. An empty result is `{"results":[]}`, not an error.

When `debug` is true, enrich the success wrapper with `query` (the original query exactly as received), `query-tokens` (an ordered array of token strings for its exact prepared embedding input), and `tokenization` (the diagnostic tokenization scheme). Enrich every returned record with a `tokens` array derived from its stored `embedding_text`. For local embeddings, `tokenization` is `local-model` and tokens come from the loaded embedding model's tokenizer, including special tokens, subword splitting, and truncation. Remote providers do not expose a tokenizer through their embedding response; for them `tokenization` is `normalized-words` and diagnostics split prepared text on whitespace while preserving order. Session mode labels its whitespace diagnostic `external-words`. Debug mode does not change ranking or limits. Without debug, omit diagnostic fields.

An error response is a JSON object with a single `error` field: `{"error": "message"}`. All error conditions use this shape with no exceptions. Every message follows the "Error messages" rule in the [common coding standards](common-coding-standards.md): what went wrong, the value involved, and how to fix it. The catalogue below gives the required wording; text in `{braces}` is replaced at run time.

Malformed JSON, a missing `query` field, a query that is empty after normalisation, a `top_n` outside 1–100, an unknown `tool`, missing or incompatible index files, and schema mismatch all produce an error response. No request may produce a panic or partial JSON line. Handled requests exit with code 0; only an unrecoverable startup failure exits with code 1. Startup failures are also reported on standard output as `{"error": "message"}`.

The `tool` field is optional. When present, its value is `"skill_search"` or `"skill_prepare_query"`. Preparation and external-vector search follow the [embedding provider contract](embedding-provider-contract.md). Preparation cannot include an embedding; an embedding requires an object-valued `embedding_parameters`. Invalid vectors, missing identity, identity mismatch, and wrong dimensions return the same error wrapper.

## Batch search input

A top-level JSON array must contain at least one entry. Each entry is either a query string, shorthand for `{"query":"that string"}`, or a search request object using the existing request fields. Each entry invokes an independent search with its own query, `top_n`, debug setting, and optional supplied embedding and identity. Omitted `tool` means `skill_search`; `skill_prepare_query` is not accepted inside a batch. Nested arrays and other entry types are invalid. Array elements, rather than physical input lines, define the searches.

Validate all entries before obtaining automatic embeddings or ranking. Select and validate one index snapshot for the entire batch and use it for every search even if a rebuild publishes a newer snapshot during execution. Supplied vectors must each match that snapshot. Automatic and supplied-vector searches may coexist where the selected encoder supports them. The batch does not concatenate queries into one embedding. Successful search lists are merged under the [combined-results rules](skill-finder-search.md#combined-batch-results) and returned as one `{"results":[...]}` object, with the existing result fields.

If any entry fails validation or execution, return one error wrapper and no partial results. For entry-specific errors, prefix the existing error message with `Batch entry {position}: `, using a one-based array position. Shared index or startup failures use their existing messages without an entry prefix. Multiple validation failures report the first invalid entry in array order.

For a batch, when at least one entry has `debug = true`, include a `queries` array containing diagnostics only for those entries, in input order. Each diagnostic object has `request_index` (one-based), `query`, `query-tokens`, and `tokenization`, with the existing single-query meanings. Add stored embedding-text `tokens` to every combined result. Without any debug-enabled entry, omit `queries` and result tokens. Do not include the single-query wrapper fields `query`, `query-tokens`, or `tokenization` at batch top level. Debug settings do not affect searches, merging, scores, or limits. Single-object debug responses retain their existing shape.

## Error message catalogue

| Condition | Required message |
| --- | --- |
| Request is not valid JSON | `The request is not valid JSON ({parser detail}). Send one JSON request object or a nonempty array of search requests, for example [{"query":"code review"},{"query":"write tests"}].` |
| Top-level JSON is neither object nor array | `The request must be a JSON object or a nonempty array of search requests. Send {"query":"code review"} or ["code review","write tests"].` |
| Empty batch | `The search batch is empty. Add at least one query string or search request object to the array.` |
| Invalid batch entry type | `Batch entry {position}: expected a query string or search request object. Replace this entry with a string or an object containing query.` |
| Preparation operation inside a batch | `Batch entry {position}: skill_prepare_query is not supported in a search batch. Prepare this query with a separate request, then include its embedding and embedding_parameters in a batch search entry.` |
| No `query` field | `The request has no "query" field. Add one, for example {"query": "code review"}.` |
| Command `search` without a query | `No search query was given. Run: skill-finder search "code review", or send a JSON request on standard input.` |
| Query empty after normalisation | `The search query is empty. After formatting characters, punctuation, and extra spaces are removed, nothing is left to search for. Send a query with at least one word, for example {"query": "code review"}.` |
| `top_n` out of range | `top_n is {value}, but it must be a whole number from 1 to 100. Send a value in that range, or leave top_n out to use the default of {default}.` |
| Unknown `agent` | `The agent "{value}" is not supported. Use one of: {names}, or leave the "agent" field out to search global skills only.` |
| Unknown `tool` | `The tool "{value}" is not supported. This finder supports "skill_search" and "skill_prepare_query". Use either value, or leave the "tool" field out.` |
| No index published | `No skill index was found at {path}. Build one first by running: skill-finder build` |
| Legacy schema version differs | `The legacy index at {path} uses unsupported schema version {version}. Build it to a separate SQLite destination with skill-finder build --index-path NEW.sqlite, or update skill-finder if the index schema is newer.` |
| Selected database schema version differs | `The selected database at {path} uses application schema version {version}, but this finder requires version 5. Rebuild it by running: skill-finder rebuild --index-path "{path}". If the database schema is newer, update skill-finder instead.` |
| Selected file has invalid skill records | `The selected index file at {path} contains invalid skill records. Rebuild it by running: skill-finder rebuild --index-path "{path}"` |
| Selected index missing or inaccessible | `The selected index file at {path} cannot be read. Check the file path and permissions, or build it by running: skill-finder build --index-path "{path}"` |
| Index unreadable or invalid | `The selected index file at {path} cannot be read or contains invalid metadata. Check the file and permissions, or rebuild it by running: skill-finder rebuild --index-path "{path}"` |
| Required SQLite capability unavailable | `The finder cannot read {path} because the required {capability} capability is unavailable. Install a compatible skill-finder build with FTS5 and sqlite-vec 0.1.9, then retry. The database was not modified.` |
| Vector extension version differs | `The database at {path} requires sqlite-vec {required}, but this finder provides {available}. Use a skill-finder build with the stored extension version, or rebuild the database with a compatible skill-finder release.` |
| Database requires recovery or a companion file | `The database at {path} is not a complete standalone snapshot and cannot be opened safely read-only. Rebuild it by running: skill-finder rebuild --index-path "{path}". The finder will not recover journals or modify the database.` |
| Legacy manifest unreadable | `The index manifest at {path} cannot be read, so the index may be damaged. Rebuild it by running: skill-finder rebuild` |
| Eligible legacy `skills.json` without a matching manifest, or `skills_md5` differs | `The index at {path} is incomplete; a previous rebuild was probably interrupted. Run again: skill-finder rebuild` |
| Embedding identity differs | `The supplied embedding uses different settings: {key} is "{index_value}" in the index but "{supplied_value}" in the supplied embedding identity. Prepare the query and embed it using this index's settings, then send the returned embedding_parameters unchanged.` |
| Local model not downloaded | `The local embedding model "{model}" is not available at {path}. Download it by running: skill-finder build` |
| API key variable not set | `The selected index requires API embeddings, but the environment variable "{name}" is not set. Set it to the API key for the selected index, or supply a host embedding with skill_prepare_query and skill_search.` |

## Index description in debug output

When a search response includes debug diagnostics, add top-level `index-description` containing the selected snapshot's saved collection description. A single search, batch, host-vector request or preparation request with debug enabled uses that same field. If an older index has no description, return JSON null; an explicitly empty description remains an empty string. For a batch, include it when any entry requests debug. Non-debug responses retain their existing fields.

Read the description through the same validated index snapshot as the records. It must not trigger another database connection, source-file reads, model calls or writes. Description text cannot change ranking or replace a skill result's own `description` field.

## Acceptance conditions

A valid search request returns one parseable line containing a JSON object with a `results` array. Debug and normal requests return identical ranked records and scores, with only diagnostic fields added in debug mode. The original debug query preserves whitespace and case; diagnostic token order is preserved. Every invalid-request class yields one parseable JSON object with an `error` field whose text matches the catalogue and includes its remedy. A missing default index with no eligible prior snapshot returns "No index published"; a missing explicit selection returns "Selected index missing or inaccessible". A database schema mismatch interpolates `PRAGMA user_version` as `{version}`; a legacy error uses its stored `schema_version`. Malformed content or missing/invalid metadata returns "Index unreadable or invalid". Missing FTS5, missing or mismatched sqlite-vec, and recovery-dependent databases fail with the corresponding storage errors. Eligible legacy-pair fallback uses the legacy manifest errors under the [index selection contract](index-selection-contract.md#legacy-transition). No request writes to standard error or modifies index files.

An array of strings and the equivalent array of request objects produce identical normal responses. A one-entry batch returns the same normal results as its single-object equivalent. An empty array, nested array, invalid entry, unsupported preparation entry, or failed embedding produces one error and no partial results. Invalid second entries identify `Batch entry 2`. A shared index error is not attributed to an entry. Mixed debug settings report only the requested query diagnostics and do not alter combined results. A mid-batch index replacement does not change the snapshot used by later searches.
