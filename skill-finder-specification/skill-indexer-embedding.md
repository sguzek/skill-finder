# Indexer embedding module

## Responsibility

Obtain a semantic vector for each valid skill using the configured provider, model, and vector-affecting parameters. Changing any key of `embedding_parameters` (see the [data contract](data-contract.md)) requires a full rebuild before query results can use the new vectors.

## Text preparation

Before embedding, the text is assembled as defined in the [preprocessing module](skill-indexer-preprocess.md). Apply document preparation from the [embedding provider contract](embedding-provider-contract.md), including the document prefix. Translation is not part of this version.

## Required behavior

- `local` uses the `fastembed` crate (ONNX models from the Hugging Face registry). It acquires the selected model on first use and reuses it offline afterward. Other model formats are reached through `ollama`, `api`, or a batch CLI adapter.
- `ollama` uses the configured service and model. Unreachability is a fatal, explicit error; no provider substitution occurs.
- `api` uses the configured endpoint and a key read from the named environment variable. Missing credentials and exhausted retries are explicit failures. Transient failures follow the [provider retry policy](config-contract.md).
- `cli` runs a direct batch adapter under the [embedding provider contract](embedding-provider-contract.md). All providers batch changed records according to that contract.
- A skill that passes validation but whose embedding cannot be obtained, after the retry policy is exhausted, is an embedding failure. The rebuild stops as described in the [lifecycle module](skill-indexer-index.md).
- Never include API keys, sensitive headers, or skill content in errors or logs. The user-facing configuration must make clear that API mode sends skill text to an external service.

## Model file location and acquisition

The local provider stores model files at `{skills_root}/.index/models/{sanitised_model_name}/`. Sanitisation has three steps in this order: replace every `/` with `_`; replace every `\` with `_`; remove every character not in `[A-Za-z0-9_.-]`. Examples: `sentence-transformers/all-MiniLM-L6-v2` becomes `sentence-transformers_all-MiniLM-L6-v2`; `model v2 (beta)` becomes `modelv2beta`. Both binaries apply this rule so they resolve the same path independently.

The `fastembed` cache directory is set to the model folder. Acquisition downloads into `{model_folder}.partial/` and renames it to `{model_folder}` only after all files are written. A `.partial` folder found at startup is deleted and counts as "model not available". A model folder without a `.partial` sibling is complete. The finder never downloads a model.

For newly downloaded non-registry Hugging Face bundles, the finalized folder uses the sanitized original repository name, such as `BAAI_bge-base-en-v1.5`. Remove temporary acquisition prefixes and revision hashes from the normal folder name before finalization. Retain the immutable repository revision and embedding identity in managed metadata; a readable folder name must not replace or weaken identity checks. If that folder belongs to another repository/export/revision, preserve it and use a deterministic collision suffix for the new entry rather than overwriting it. Supported registry caches keep their existing layout.

Store the original Hugging Face repository identifier separately as optional display/source metadata. Its addition or correction must not change the model-content fingerprint. Existing `hf-{sanitized-name}-{revision}` folders and published identities remain loadable; resolve them through managed metadata as needed. Recover a legacy readable name from a validated repository alias when available, without guessing a lossy repository identifier from underscores in an opaque identity. No automatic move, index rewrite, or new download is required merely to display an existing model's readable name. The indexer and finder must both locate cleanly named and legacy folders by their immutable managed identity.

On Windows, paths longer than 260 characters must work; use the `\\?\` extended-length prefix where needed.

## Explicit model selection

The indexer accepts the `--model` selector defined in the [configuration contract](config-contract.md). A named or file-based selection chooses local inference for that invocation, overriding a configured API, Ollama, or CLI provider before provider-specific validation or credential checks. Other vector-affecting settings remain subject to validation and compatibility rules. The selector `?` is handled solely by the [listing operation](skill-indexer-commands.md#model-selection-and-listing).

### Resolution order

1. For a selector identifying an existing regular file, or an explicit filesystem path, attempt to open that file. Absolute paths, drive/UNC paths, `./` or `../` paths, and explicit model-artifact filenames are path selectors. Relative paths resolve from the invocation's working directory. A Hugging Face repository ID containing `/` is not a filesystem path merely because it contains that separator. Missing or unreadable explicit paths fail locally; they do not trigger a repository search.
2. For a name rather than a path, first look in `{skills_root}/.index/models/` for a completed model matching its stored canonical identity, supported alias, or unambiguous cache-directory name. Validate required local artifacts before reuse. If multiple completed models match, fail and list the choices rather than choosing arbitrarily.
3. If no completed cached model matches, interpret the name as a Hugging Face model request. Check an exact repository ID or resolve an unambiguous exact model name to a repository. Supported registry aliases may resolve to their established repository/export, including the existing BGE-small baseline mapping. Do not select a fuzzy, partial, or ambiguous match. Report not-found, ambiguity, access/authentication, and network failures distinctly.
4. Verify that the selected repository provides artifacts compatible with local embedding execution. Repository existence alone is insufficient. Resolve the model identity, apply the force-rebuild guard below, then download into the managed partial cache using the existing acquisition/publication rules. Report download progress, verify the complete model/tokenizer/configuration bundle, and finalize its cache entry only after validation.
5. Activate the validated local model and rebuild using it. Selection, download, import, or load failures leave the prior published index available. Do not substitute a different model or remote inference provider.

A local model file requires the accompanying tokenizer, configuration, and pooling/embedding metadata needed by the supported runtime. Validate that bundle and import its artifacts into the managed models cache so the finder can locate the same model independently. Missing companions or unsupported formats produce actionable errors naming the missing dependency or unsupported artifact. Import does not modify the original files. A file path alone is not an embedding identity: changes to incompatible model/tokenizer/pooling contents must resolve to a different model identity, following the [published identity contract](data-contract.md).

### Force-rebuild guard

For explicit `--model` selection, `--rebuild` is required unless the resolved local model identity matches the model used by the existing valid index at the selected destination under the [index selection contract](index-selection-contract.md#selecting-paths). Compare canonical embedding identity, not a display-name substring, file path alone, or vector length. An existing remote-provider index does not establish equivalence to a newly selected local export solely because their model strings match. No index, an unreadable/incompatible index, or an unresolved model identity cannot establish the exception and therefore requires `--rebuild`.

Reject a missing required `--rebuild` before downloading model artifacts, importing files, initializing the selected model, or modifying the published index. Read-only local metadata inspection or Hugging Face metadata resolution may precede this decision, with console progress as specified in the [command module](skill-indexer-commands.md#model-selection-and-listing). When the guard permits an unchanged model without `--rebuild`, perform the normal incremental rebuild. A download does not waive the guard. Listing with `--model '?'` is exempt.

Hold the selected destination's exclusive rebuild lock across the compatibility decision, model acquisition/import, and index publication. Recover any interrupted publication for that destination under its lock before comparing identities. Serialize shared model acquisition independently under the [index selection contract](index-selection-contract.md#selecting-paths), so concurrent outputs cannot modify the same partial model cache. Read-only model listing does not acquire either lock.

### Identifier diagnostics

An unsuccessful model lookup identifies the attempted selector and explains the accepted forms: a complete Hugging Face `owner/model` identifier, an exact short model name only when unambiguous, an existing cached selector, or an explicit local `.onnx` file path. Include a concrete example such as `skill-indexer rebuild --model BAAI/bge-base-en-v1.5 --rebuild`, and direct the caller to `skill-indexer --model '?'` to inspect downloaded models. Explain that a Hugging Face page URL is not the repository identifier; use its `owner/model` portion. A local path error must not suggest that downloading the path is an alternative.

Malformed identifiers, no exact match, ambiguous matches, repository access failures, connectivity failures, and unsupported artifacts remain distinct errors. Format guidance supplements the actual failure reason; it must not turn authentication or network errors into a claim that the model does not exist. Do not echo credentials or raw remote response bodies.

## Acceptance conditions

For `local`, equivalent input yields element-wise identical vectors across repeated calls in one process. For `ollama` and `api`, vectors for equivalent input have the same length. A missing key, unreachable service, interrupted model acquisition, or unusable provider response stops publication and identifies the failing dependency. Prior published data remains available. The model file path is identical whether resolved by the indexer or the finder.
