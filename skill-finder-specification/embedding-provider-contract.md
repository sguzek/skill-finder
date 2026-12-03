# Embedding provider and session contract

## Responsibility

The indexer generates document embeddings. The finder compares a query embedding with those document embeddings using cosine similarity. The agent that consumes the returned skill names and paths may use any language model. Its reasoning model is independent of the embedding model.

Configuration names and build defaults are authoritative in [shared configuration](config-contract.md). Published embedding identity fields are authoritative in the [data contract](data-contract.md). Published artifact selection, schema version, and finder encoder selection are authoritative in the [index selection contract](index-selection-contract.md).

## Prepared input and identity

Document input is the effective document prefix followed by the normalized frontmatter description selected under the [preprocessing contract](skill-indexer-preprocess.md#interface). The index stores this exact input in `embedding_text`. Query input uses the selected index's effective query prefix followed by the normalized query. Local builds use the fixed preparation in the [application-owned encoder contract](skill-indexer-embedding.md#application-owned-local-encoder). Existing nonlocal provider configurations retain explicit prefix overrides, including an explicitly empty query prefix. Finder interpretation of omitted prefixes follows the [identity field rules](data-contract.md#metadata-and-embedding-identity).

The identity includes nonempty prefixes, nonempty document/query parameter objects, and a configured output dimension. Changing any of these values requires re-embedding before searching with the changed settings. Credentials and batch size are excluded from embedding identity. A model identifier must distinguish incompatible model revisions or pooling configurations.

## Indexer HTTP API

`provider = "api"` posts to the complete configured `api_url`, authenticating with the value of `api_key_env` as a bearer credential. No vendor URL, SDK, or account is hardcoded. The endpoint implements the OpenAI-compatible embeddings JSON envelope; providers with another native envelope can be reached through a CLI adapter.

A request contains `model`, `input`, `encoding_format: "float"`, optional `dimensions`, and the configured document parameters. A single input may be a string; a batch uses an array of strings. Parameters must not replace `model`, `input`, `encoding_format`, or `dimensions`. Secrets belong in environment variables, not parameter objects.

The response contains one `data` entry per input, each with an `embedding` array. When response indices are present, every entry must have a unique integer `index` covering the complete input range; the indexer restores input order. Without indices, response order must equal input order. Missing, extra, duplicate, nonnumeric, nonfinite, or dimensionally inconsistent vectors fail the affected batch. Transient failures follow the shared retry policy. No failed rebuild publishes a partial index.

## Indexer batch CLI

`provider = "cli"` runs `cli_program` with `cli_args` directly, without shell expansion. Script adapters use an explicit native interpreter; `.bat` and `.cmd` programs are rejected. One noninteractive process receives each batch as one UTF-8 JSON object on standard input:

```json
{"model":"example-embedding-model","input":["prepared skill one","prepared skill two"],"input_type":"document","parameters":{}}
```

`dimensions` and `credential_env` are included when configured. `credential_env` is the environment-variable name, never its value. The child inherits the process environment. The adapter obtains vectors from an embedding encoder or embedding service; it must not synthesize numeric vectors through text generation.

Standard output contains one JSON object:

```json
{"embeddings":[[0.1,0.2],[0.3,0.4]]}
```

Vectors must correspond to inputs in order and meet the same finite-value, count, and dimension checks as HTTP vectors. A nonzero exit, malformed response, or timeout fails the batch. The indexer terminates the direct child on timeout. Adapters must wait for any child work before exiting and must not detach processes. CLI stderr is not copied into indexer diagnostics. Prepared text, credentials, and raw adapter output must not appear in errors or logs. Temporary request/response files are private to the rebuild and removed after use. A response larger than 64 MiB fails the batch.

`batch_size` limits the number of changed documents passed to one provider call. Unchanged reusable records do not enter a batch. Local and Ollama providers remain supported. Individual failures retain their source-skill attribution.

## Finder session functions

`provider = "external"` makes embedding a responsibility of the calling session. This mode does not initialize a local model, invoke a CLI, call an HTTP provider, or require an API key. It reads the embedding identity from the validated published snapshot.

1. The host calls `skill_prepare_query` with `query` and optional `top_n`.
2. The finder returns `input` containing exact prepared query text, `model`, `parameters` for the query role, `dimensions` from the indexed vectors or published identity, and the full `embedding_parameters` identity.
3. The host calls its embedding function using that input and the index's model/settings.
4. The host calls `skill_search` with the original `query`, the numeric `embedding`, and the unchanged `embedding_parameters` identity.
5. The finder checks identity and vector dimension against the snapshot, then returns the existing `results` JSON wrapper with skill name, description, file, and score.

The supplied identity declares the embedding space used for the vector. It does not constrain the consuming LLM or the transport used by its embedding function. The host is responsible for obtaining the vector from the declared encoder. An equal dimension alone is insufficient evidence of compatibility.

An external vector must be nonempty, numeric, finite, nonzero, and have the indexed dimension when the snapshot is nonempty. Identity must match before ranking. Missing vectors in external search produce an actionable error directing the host to preparation and embedding. Preparing and searching never mutate the index. An empty compatible snapshot returns an empty results array.

Session debug diagnostics label whitespace tokens as `external-words`; they do not claim access to the external encoder's tokenizer. Ordinary local/API/Ollama searches compute their own query embeddings with the selected index's query prefix and query parameters. CLI-built indexes require host-managed embedding under the [finder encoder contract](index-selection-contract.md#finder-encoder-settings).

## Acceptance conditions

- A BGE-small default index and default finder use the documented document/query preparation and return compatible 384-element vectors.
- API and CLI batches preserve input/vector correspondence, including reversed indexed HTTP responses and incremental rebuilds with reusable records.
- Failed, truncated, timed-out, or wrongly sized batches preserve the previous complete publication and never expose private payloads in diagnostics.
- A session can prepare and search an API- or CLI-built index without possessing indexer credentials or model files.
- External vectors with missing identity, changed identity, invalid numbers, zero magnitude, or incorrect dimension fail before ranking.
- The consuming LLM's identity is neither requested nor compared by the finder.
