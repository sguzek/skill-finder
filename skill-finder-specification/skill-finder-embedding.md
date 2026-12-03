# Finder query embedding module

## Responsibility

Represent a search query in the same semantic space as the selected index's skill vectors, using encoder settings from the [index selection contract](index-selection-contract.md#finder-encoder-settings) or a vector supplied by the host session. Supplied-vector identity comparison is defined in the [finder search module](skill-finder-search.md).

## Required behavior

Previously imported or downloaded models must remain discoverable from the managed cache under their published identity, following the [cache identity contract](skill-indexer-embedding.md#model-file-location-and-acquisition). Load their validated local embedding metadata and artifacts without depending on the original import path or contacting Hugging Face. Existing missing/incompatible-model errors apply when a required bundle cannot be loaded.

The [embedding provider contract](embedding-provider-contract.md) defines exact query preparation, query-role parameters, and external session functions. In `external` mode the host owns embedding; the finder initializes no encoder or provider. An in-process host can use `session::search_with_embedding` to provide a callback receiving the prepared input and encoder settings.

Apply `normalize` from the [preprocessing module](skill-indexer-preprocess.md) to the query. Local mode uses an already available model and never downloads one during a request; a missing model folder, or a `{model_folder}.partial` folder without a complete model folder, returns the "Local model not downloaded" error from the [finder protocol module](skill-finder-protocol.md). The model folder path follows the sanitisation rule in the [indexer embedding module](skill-indexer-embedding.md). Ollama and API modes use the selected index's endpoint and model; API mode reads the key from the configured credential environment-variable name only when an automatic request is needed and retries transient failures under the [provider retry policy](config-contract.md). Missing model files, required credentials, and unavailable services yield specific handled errors. No fallback provider is used.

## Acceptance conditions

For `local`, the same query yields element-wise identical vectors across repeated calls in one process; for `ollama` and `api`, vectors have the same length. A missing local model directs the caller to rebuild. Provider errors do not alter index files or emit secret values.
