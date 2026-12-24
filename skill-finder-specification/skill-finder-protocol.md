# Finder JSON protocol module

The [combined command contract](combined-command-options-proposal.md) is authoritative for invocation: incremental indexing is `build`, refreshing the already indexed skills is `rebuild`, index inspection is `stats`. Standalone validation is not an additional selected command. The [unified utility contract](unified-utility-contract.md) defines the Rust and Python entry points. Operation behavior and JSON semantics below remain applicable.

## Responsibility

Turn a single request or a batch of search requests into one JSON response suitable for an agent or script. Standard output contains exactly one line of JSON per invocation by default. The finder never writes to standard error.

## Required behavior

| Request operation | Required input | Successful response |
| --- | --- | --- |
| `skill_search` | `query` text | JSON object with a `results` array of ranked skill records. |

Each entry in `results` uses the [finder response record](data-contract.md#finder-response-record). The array follows the [search module's literal-name priority and semantic ranking](skill-finder-search.md#required-behavior). A literal-name match can appear ahead of a result with a higher `skill_relevance_score`. A search with no matches returns `{"results":[]}`.

This example shows a global skill result.

```json
{
  "results": [
    {
      "skill_name": "rust-review",
      "skill_description_and_activation": "Review Rust code. Use when checking ownership, lifetimes, or error handling.",
      "skill_file_location": "/workspace/skills/rust-review/SKILL.md",
      "skill_relevance_score": 0.84
    }
  ]
}
```

The optional request field `agent` is one supported agent name selecting global plus that agent's records under the [agent selection rules](skill-finder-search.md#agent-selection). It is valid in a single request and in each batch entry. An entry's own `agent` is used when present. Otherwise the invocation-wide `--agent` option applies, like the root/all scope flags. Without either, only global records are selected.

When `debug` is true, enrich the success wrapper with `query` (the original query exactly as received), `query_embedding_vector` (an ordered JSON array of finite `f32` values representing the exact [encoder output](skill-indexer-embedding.md#application-owned-local-encoder) used for ranking), and `index-description` (defined under "Index description in debug output"). Enrich every returned record in `results` with `skill_embedding_vector` (an ordered JSON array of finite `f32` values from the stored row), keeping `skill_name` as the first emitted key of every result object. An enabled debug query embeds the normalized query and produces `query_embedding_vector` even when it returns no skills (including on an empty index), while a non-debug search on an empty index keeps its empty-index shortcut without loading the encoder. Debug mode does not change ranking, scores, or limits. Without debug, omit all diagnostic fields.

An error response is a JSON object with a single `error` field: `{"error": "message"}`. All error conditions use this shape with no exceptions. Every message follows the "Error messages" rule in the [common coding standards](common-coding-standards.md): what went wrong, the value involved, and how to fix it. The catalogue below gives the required wording; text in `{braces}` is replaced at run time.

Malformed JSON, a missing `query` field, a query that is empty after normalisation, a `top_n` outside 1-100, an unknown `tool`, missing or unreadable index files, an index built by a different encoder, and schema mismatch all produce an error response. No request may produce a panic or partial JSON line. Handled requests exit with code 0; only an unrecoverable startup failure exits with code 1. Startup failures are also reported on standard output as `{"error": "message"}`.

The `tool` field is optional. When present, its value is `"skill_search"`. The search input is the query text only.

## Batch search input

A top-level JSON array must contain at least one entry. Each entry is either a query string, shorthand for `{"query":"that string"}`, or a search request object using the existing request fields. Each entry invokes an independent search with its own query, `top_n` and debug setting. Omitted `tool` means `skill_search`. Nested arrays and other entry types are invalid. Array elements define the searches.

Validate all entries before embedding queries or ranking. Select and validate one snapshot per [selected index](named-indexes.md#selection-and-results) for the entire batch and use the same set for every search even if a rebuild publishes a newer snapshot during execution. The batch does not concatenate queries into one embedding. Successful search lists are merged under the [combined-results rules](skill-finder-search.md#combined-batch-results) and returned as one `{"results":[...]}` object using the same [finder response fields](data-contract.md#finder-response-record) as a single request.

If any entry fails validation or execution, return one error wrapper and no partial results. For entry-specific errors, prefix the existing error message with `Batch entry {position}: `, using a one-based array position. Shared index or startup failures use their existing messages without an entry prefix. Multiple validation failures report the first invalid entry in array order.

For a batch, when at least one entry has `debug = true`, include top-level `index-description` and a `queries` array containing diagnostics only for debug-enabled entries, in input order. Each diagnostic object in `queries` has `request_index` (one-based), original `query`, and `query_embedding_vector` (the ordered JSON array of finite `f32` values produced by the encoder for that entry, even when it returns no skills or runs on an empty index). Add `skill_embedding_vector` (the ordered JSON array of finite `f32` values from the stored row) to each merged result, keeping `skill_name` as the first emitted result key. The batch wrapper uses `queries` in place of the single-query `query` and `query_embedding_vector` fields. Without any debug-enabled entry, omit `queries`, `index-description`, and `skill_embedding_vector`, and keep the empty-index shortcut without loading the encoder. Debug settings do not affect searches, merging, scores, or limits. Single-object debug responses retain their existing shape.

## Error message catalogue

| Condition | Required message |
| --- | --- |
| Request is not valid JSON | `The request is not valid JSON ({parser detail}). Send one JSON request object or a nonempty array of search requests, for example [{"query":"code review"},{"query":"write tests"}].` |
| Top-level JSON is neither object nor array | `The request must be a JSON object or a nonempty array of search requests. Send {"query":"code review"} or ["code review","write tests"].` |
| Empty batch | `The search batch is empty. Add at least one query string or search request object to the array.` |
| Invalid batch entry type | `Batch entry {position}: expected a query string or search request object. Replace this entry with a string or an object containing query.` |
| No `query` field | `The request has no "query" field. Add one, for example {"query": "code review"}.` |
| Command `search` without a query | `No search query was given. Run: skill-finder search "code review", or send a JSON request on standard input.` |
| Query empty after normalisation | `The search query is empty. After formatting characters, punctuation, and extra spaces are removed, nothing is left to search for. Send a query with at least one word, for example {"query": "code review"}.` |
| `top_n` out of range | `top_n is {value}, but it must be a whole number from 1 to 100. Send a value in that range, or leave top_n out to use the default of {default}.` |
| Unknown `agent` | `The agent "{value}" is not supported. Use one of: {names}, or leave the "agent" field out to search global skills only.` |
| Unknown `tool` | `The tool "{value}" is not supported. This finder supports "skill_search". Use that value, or leave the "tool" field out.` |
| No index published | `No skill index was found at {path}. Build one first by running: skill-finder build` |
| Selected database schema version differs | `The selected database at {path} uses application schema version {version}, but this finder requires version 1. Rebuild it by running: skill-finder build --index-path "{path}"` |
| Selected file has invalid skill records | `The selected index file at {path} contains invalid skill records. Rebuild it by running: skill-finder build --index-path "{path}"` |
| Selected index missing or inaccessible | `The selected index file at {path} cannot be read. Check the file path and permissions, or build it by running: skill-finder build --index-path "{path}"` |
| Index unreadable or invalid | `The selected index file at {path} cannot be read or contains invalid metadata. Check the file and permissions, or rebuild it by running: skill-finder build --index-path "{path}"` |
| Required SQLite capability unavailable | `The finder cannot read {path} because the required {capability} capability is unavailable. Install a compatible skill-finder build with sqlite-vec 0.1.9, then retry. The database was not modified.` |
| Vector extension version differs | `The database at {path} requires sqlite-vec {required}, but this finder provides {available}. Use a skill-finder build with the stored extension version, or rebuild the database with a compatible skill-finder release.` |
| Database requires recovery or a companion file | `The database at {path} is not a complete standalone snapshot and cannot be opened safely read-only. Rebuild it by running: skill-finder build --index-path "{path}". The finder will not recover journals or modify the database.` |
| Index built by a different encoder | `The index at {path} was built by a different skill-finder version or encoder, so it cannot be searched. Rebuild it by running: skill-finder rebuild --index-path "{path}"` |
| Local model not downloaded | `The local embedding model "{model}" is not available at {path}. Download it by running: skill-finder build` |

## Index description in debug output

When a search response includes debug diagnostics, add top-level `index-description` containing the selected snapshot's saved collection description. A single search or batch with debug enabled uses that same field. If an index has no description, return JSON null; an explicitly empty description remains an empty string. For a batch, include it when any entry requests debug. Non-debug responses retain their existing fields.

Read the description through the same validated index snapshot as the records. It must not trigger another database connection, source-file reads, model calls or writes. Description text cannot change ranking or replace a skill result's `skill_description_and_activation` field.

## Acceptance conditions

A valid search request returns one parseable line containing a JSON object with a `results` array. A normal global result contains exactly `skill_name`, `skill_description_and_activation`, `skill_file_location`, and `skill_relevance_score`. A scoped result includes `agent` as well. In the emitted JSON, `skill_name` is the first member of every result object in single, batch, normal, and debug responses. Debug and normal requests return identical ranked records and scores, with only diagnostic fields added in debug mode. The original debug query preserves whitespace and case. The `query_embedding_vector` matches the exact finite `f32` [encoder output](skill-indexer-embedding.md#application-owned-local-encoder) used for ranking, and `skill_embedding_vector` matches the finite `f32` vector stored on each returned skill row, with `skill_name` emitted first in each result object. An enabled debug query embeds and returns `query_embedding_vector` even when it returns no skills or runs against an empty index, whereas a non-debug search on an empty index skips loading the encoder. Every invalid-request class yields one parseable JSON object with an `error` field whose text matches the catalogue and includes its remedy. A missing default index returns "No index published"; a missing explicit selection returns "Selected index missing or inaccessible". A database schema mismatch interpolates `PRAGMA user_version` as `{version}`. An identity mismatch returns "Index built by a different encoder" before any ranking. Malformed content or missing/invalid metadata returns "Index unreadable or invalid". Missing or mismatched sqlite-vec and recovery-dependent databases fail with the corresponding storage errors. No request writes to standard error or modifies index files.

An array of strings and the equivalent array of request objects produce identical normal responses. A one-entry batch returns the same normal results as its single-object equivalent. An empty array, nested array, invalid entry, or failed embedding produces one error and no partial results. Invalid second entries identify `Batch entry 2`. A shared index error is not attributed to an entry. Mixed debug settings report only the requested query diagnostics in `queries` (without top-level `query` or `query_embedding_vector`), include `index-description` and per-result `skill_embedding_vector`, and do not alter combined results. A mid-batch index replacement does not change the snapshot used by later searches.
