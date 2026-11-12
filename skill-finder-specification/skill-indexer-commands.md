# Indexer command module

## Responsibility

Expose indexing and inspection to a person or scheduler through noninteractive commands.

## Required behavior

`rebuild`, `status`, and `validate` accept `--output PATH` under the [index selection contract](index-selection-contract.md#selecting-paths). Selection applies to publication, existing-index inspection, locking, and diagnostic paths without changing discovery or model-cache roots.

- `rebuild` refreshes the discovery scope specified by the [shared configuration contract](config-contract.md), applying its scan and recomputation flags. Its first console line is `using: {model}`, even without `--summary`. It identifies the requested model name or file path when `--model` is supplied, otherwise the configured effective model. Resolution messages subsequently identify the actual canonical model when different. This line precedes inferred-root, model-resolution, discovery, and embedding messages. Argument/configuration errors before a model can be selected, help, and model listing are exempt. All output goes to standard output as plain text. After any model-resolution progress, phase lines are `Discovery: {n} skills found`, then `Embedding: {n}/{total} skills`, then after publication `Done: {indexed} indexed, {broken} broken, {nested} nested, {duplicate} duplicate`. On failure it prints `Failed: ` followed by an error message that follows the "Error messages" rule in the [common coding standards](common-coding-standards.md). A completed build with nonfatal skill warnings exits successfully; a failure preventing a complete publication exits unsuccessfully.
- `validate` discovers candidates and reports without changing published index files. It prints one line per finding: `VALID {path}`, `BROKEN {path}: {codes}`, `NESTED {path}`, or `DUPLICATE {path} (shadows {canonical_path})`, followed by a summary line. It exits 0 when no skill is broken and 1 when at least one skill is broken or a fatal operational error occurs. It accepts the contract's scan flags and records the same timestamped warnings as an indexing run.
- `status` prints one `key: value` pair per line: `skills:`, `built:` (RFC3339 UTC), `age:` (for example `3 hours ago`), `provider:`, `model:`, `warnings:`, and `log:` (absolute path). When no index exists it prints `status: no index found at {path}. Build one by running: skill-indexer rebuild`. When the schema is incompatible it prints `status: the index at {path} uses schema version {N}, but this indexer writes version {expected}. Run: skill-indexer rebuild`.
- Never prompt for input. Record diagnostic failures with paths where available, without exposing secrets.

## Model selection and listing

`rebuild --model SELECTOR` follows the [explicit model selection contract](skill-indexer-embedding.md#explicit-model-selection). It applies only to that invocation and does not rewrite configuration files. Each resolution step and its outcome is written to the console without requiring `--summary` or debug mode: path/cache lookup, found/missing result, Hugging Face lookup when needed, download start/progress/completion, artifact validation, compatibility decision, and model activation. A cache hit explicitly reports that downloading is skipped. Errors identify the failed step and its remedy; no unsuccessful selection silently falls back to another model or provider.

`skill-indexer --model '?'` is a read-only listing operation and does not require a subcommand. `skill-indexer rebuild --model '?'` remains an equivalent supported form. Unique prefixes such as `--mod '?'` work in either form, and `--skills-root PATH` may precede or follow the model option in standalone form. Other standalone model selectors produce an argument error directing the caller to `rebuild --model SELECTOR`; they must not implicitly trigger indexing or acquisition. Explicit `status` and `validate` commands continue to reject `--model`.

Listing reports completed downloaded/imported models in deterministic name/path order. Its first line is `model location: {absolute models-directory path}`. Print that shared location once; omit repetitive per-model paths. Each model appears as its canonical name followed by a colon, with the six fields below indented underneath it. Incomplete `.partial` entries are excluded. An absent or empty models directory prints the location line followed by `No downloaded models` and exits successfully.

For a Hugging Face download, the displayed model name is its original `owner/model` repository identifier rather than an internal `hf-...-revision` key. Use that readable name in listing blocks, selection/activation progress, summary `Mode`, and status output. Internal immutable identities remain available for compatibility checks and accepted as legacy selectors. If cached revisions/exports share a readable name, add a revision or export discriminator only where needed to distinguish them and ensure the displayed selector can identify the intended cache entry. If no trustworthy readable name is available, retain the stored identity rather than inventing one.

| Field | Required meaning |
| --- | --- |
| `size` | Primary ONNX artifact plus declared external weight/initializer files, counted once each. Exclude tokenizer/configuration files, cache metadata, and duplicate blob/snapshot copies. Use decimal MB (1 MB = 1,000,000 bytes), two decimal places and an `MB` suffix. |
| `number of parameters` | Sum of scalar elements in distinct stored dense ONNX initializer tensors, computed from tensor shapes without materializing tensor values. Label the number `(stored ONNX initializer values)` because it may include constants and quantization data and is not a guaranteed original trainable-parameter count. |
| `precision` | Stored tensor element types obtained from ONNX initializers, identifying mixed types when present. Do not infer the quantized export's precision solely from an original model's `torch_dtype` setting. |
| `output dimensions` | Embedding-vector dimension from trusted registry metadata or an unambiguous relevant static ONNX output shape. |
| `maximum tokens` | Positive token limit available in model/tokenizer metadata, labelled `(metadata)`. Ignore unbounded/sentinel values; this field does not claim a measured runtime capacity. |
| `pooling` | Configured registry or managed-bundle pooling method, such as `cls` or `mean`. |

Print all six fields for every model. Use `unknown` when a value cannot be established reliably; do not invent estimates. Unsupported sparse parameter representations, malformed metadata, or count overflow must not produce a misleading parameter count. A model whose optional inspection metadata is unavailable can still be listed if its existing completed-cache checks pass.

An illustrative block is:

```text
model location: D:/skills/.index/models
example/encoder:
  size: 2.50 MB
  number of parameters: 600000 (stored ONNX initializer values)
  precision: mixed (float32, int8)
  output dimensions: 384
  maximum tokens: 512 (metadata)
  pooling: cls
```

Listing reads local cached artifacts and metadata without initializing an encoder, executing inference, contacting a provider, acquiring the rebuild lock, or changing model/index files. It does not require `--rebuild` or API credentials. `--summary` does not turn listing into a rebuild.

For example, `skill-indexer rebuild --model BAAI/bge-small-en-v1.5 --rebuild` explicitly selects a named local model, and `skill-indexer rebuild --model './model.onnx' --rebuild` selects a local file. Unique option prefixes also apply to `--model`; selector values remain literal, including `?`.

### Model selection acceptance conditions

- A normal rebuild without `--summary` starts with `using: {model}` before any inferred-root or model-resolution message.
- Selecting a different model without `--rebuild` fails before importing/downloading model artifacts or replacing the index and directs the caller to add `--rebuild`. A missing index cannot establish a model match and also requires `--rebuild` for explicit selection.
- Selecting the same resolved model as the existing index without `--rebuild` is accepted; ordinary incremental reuse remains available. Supplying `--rebuild` always recomputes all valid skills.
- A named completed cached model is loaded without network access. A missing named model is checked on Hugging Face, downloaded locally if found and compatible, validated, activated, and used to rebuild; console output shows every step.
- A missing explicit file path fails with that path and a remedy, without treating the path as a Hugging Face search. A readable but unsupported or incomplete model bundle fails validation without replacing the previous index.
- Standalone `--model '?'`, abbreviated `--mod '?'`, and `rebuild --model '?'` produce equivalent listings without changing files or making network calls. An empty cache returns success with an explicit empty-list message. Standalone named/file selectors fail before acquisition or index changes and explain the required `rebuild` syntax.
- A model with a 2,000,000-byte ONNX file and a 500,000-byte external weight file has `size: 2.50 MB`, regardless of tokenizer/configuration sizes or duplicate cache copies. Managed imports and legacy registry caches both use the six-field block format.
- A listing with several models prints the common location exactly once. Known initializer shapes/types produce the expected stored-value count and precision; missing or unsupported metadata prints `unknown` for the affected fields without losing the model entry.
- A legacy cached identity such as `hf-BAAI_bge-base-en-v1.5-{revision}` with a recorded repository alias displays `BAAI/bge-base-en-v1.5` without changing its artifacts or published embedding identity. A new download finalizes under its clean source-name folder unless a collision requires a suffix. Both folder layouts remain loadable by the finder.
- An unknown or malformed identifier reports its failure reason, accepted selector formats, a complete command example, and the cache-listing command. Ambiguous, inaccessible, or unreachable repositories are not reported simply as nonexistent.

## Detailed rebuild summary

When `rebuild --summary` is requested, append a plain-text `Summary:` section after the normal completion or failure output once configuration has loaded and the rebuild has been invoked. Without the flag, retain the existing phase output. `validate` and `status` reject the flag as an argument error.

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

- A full option and any of its unique prefixes produce the same command behavior. `--sum` enables the summary; `--s` fails with code 2 and lists both matching option names without accessing the index.
- A two-skill API batch that succeeds after one retry reports two attempted skills, zero reused skills, zero finally failed skills, two retried skills, and one retry request.
- If that batch exhausts three retries, the summary reports two finally failed skills, two retried skills, and three retry requests; the previous publication remains unchanged.
- An unchanged rebuild reports zero attempted skills, the reused-skill count, the stored vector length, unavailable timing measurements, and zero API retry/failure counts without initializing a provider.
- For a two-skill batch taking 4 ms and a one-skill batch taking 1 ms, minimum time is 1 ms, maximum is 2 ms, and average is 5/3 ms per skill.

## Other command acceptance conditions

Running `validate` before and after a built index leaves the published files unchanged. `status` reflects the last completed build. A failed rebuild reports failure and leaves the prior status readable.
