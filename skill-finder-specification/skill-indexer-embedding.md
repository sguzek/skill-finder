# Indexer embedding module

## Responsibility

Obtain a semantic vector for each valid skill using the configured provider, model, and vector-affecting parameters. Changing any key of `embedding_parameters` (see the [data contract](data-contract.md)) requires a full rebuild before query results can use the new vectors.

## Text preparation

Before embedding, the text is assembled as defined in the [preprocessing module](skill-indexer-preprocess.md). Apply document preparation from the [embedding provider contract](embedding-provider-contract.md), including the document prefix. Translation is not part of this version.

## Required behavior

- `local` uses the `fastembed` crate and the application-owned encoder below. It acquires that export on first use and reuses it offline afterward. Existing `ollama`, `api` and batch CLI provider interfaces remain supported.
- `ollama` uses the configured service and model. Unreachability is a fatal, explicit error; no provider substitution occurs.
- `api` uses the configured endpoint and a key read from the named environment variable. Missing credentials and exhausted retries are explicit failures. Transient failures follow the [provider retry policy](config-contract.md).
- `cli` runs a direct batch adapter under the [embedding provider contract](embedding-provider-contract.md). All providers batch changed records according to that contract.
- A skill that passes validation but whose embedding cannot be obtained, after the retry policy is exhausted, is an embedding failure. The rebuild stops as described in the [lifecycle module](skill-indexer-index.md).
- Never include API keys, sensitive headers, or skill content in errors or logs. The user-facing configuration must make clear that API mode sends skill text to an external service.

## Model file location and acquisition

The local provider stores model files at `{executable_dir}/models/{sanitised_model_name}/`. Sanitisation has three steps in this order: replace every `/` with `_`; replace every `\` with `_`; remove every character not in `[A-Za-z0-9_.-]`. Examples: `sentence-transformers/all-MiniLM-L6-v2` becomes `sentence-transformers_all-MiniLM-L6-v2`; `model v2 (beta)` becomes `modelv2beta`. All operations use this rule to resolve the same cache path.

The `fastembed` cache directory is set to the model folder. Acquisition downloads into `{model_folder}.partial/` and renames it to `{model_folder}` only after all files are written. A `.partial` folder found at startup is deleted and counts as "model not available". A model folder without a `.partial` sibling is complete. The finder never downloads a model.

Existing non-registry managed bundles may use sanitized repository names, such as `BAAI_bge-base-en-v1.5`, or legacy revision-bearing names. Preserve their immutable repository revision and embedding identity in managed metadata; a readable folder name must not replace or weaken identity checks. Default acquisition must not overwrite a cache entry belonging to another export or revision. Supported registry caches keep their existing layout.

Store the original Hugging Face repository identifier separately as optional display/source metadata. Its addition or correction must not change the model-content fingerprint. Existing `hf-{sanitized-name}-{revision}` folders and published identities remain loadable; resolve them through managed metadata as needed. Recover a legacy readable name from a validated repository alias when available, without guessing a lossy repository identifier from underscores in an opaque identity. No automatic move, index rewrite, or new download is required merely to display an existing model's readable name. The indexer and finder must both locate cleanly named and legacy folders by their immutable managed identity.

On Windows, paths longer than 260 characters must work; use the `\\?\` extended-length prefix where needed.

## Application-owned local encoder

For local `build` and `rebuild`, the application selects `BAAI/bge-small-en-v1.5`, with the established quantized `Qdrant/bge-small-en-v1.5-onnx-Q` export, 384 dimensions, empty document prefix and query prefix `Represent this sentence for searching relevant passages: `. Index only normalized frontmatter descriptions. No public model chooser, repository search or model-file import is part of these commands. The [configuration contract](config-contract.md#local-build-encoder-compatibility) defines compatibility validation for existing settings.

Acquire only this supported export when the local cache is missing; reuse its completed artifacts offline afterward. Report acquisition start/completion and distinguish unavailable network/artifacts from an invalid configuration. Failures preserve the prior published index. Search never acquires a model or substitutes the default for a stored identity.

Hold the selected destination's exclusive lock across acquisition and publication. Serialize shared acquisition with `{executable_dir}/models/.lock`, independently of the selected index. Retain existing managed-cache identity loading for older indexes without exposing model selection or arbitrary acquisition through the public CLI.

## Acceptance conditions

For `local`, equivalent input yields element-wise identical vectors across repeated calls in one process. For `ollama` and `api`, vectors for equivalent input have the same length. A missing key, unreachable service, interrupted model acquisition, or unusable provider response stops publication and identifies the failing dependency. Prior published data remains available. The model file path is identical whether resolved by the indexer or the finder.
