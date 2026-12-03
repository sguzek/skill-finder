# Finder configuration module

## Responsibility

Resolve the skills library, result defaults, external-session choice, and transport settings under the [shared configuration contract](config-contract.md). Resolve installation and generated-data locations under the [installation and storage contract](installation-and-storage.md). Select encoder settings from the index under the [index selection contract](index-selection-contract.md), using [read-only database access](sqlite-storage-contract.md#read-only-finder-access). The finder does not validate or apply indexer-only discovery options.

## Required behavior

Resolve `--config`, `SKILL_ROOT`, adjacent configuration and root inference using the [shared precedence](config-contract.md#configuration-and-location-precedence). Honor `--index-path` for every input mode. Validate consumed settings, select the index file, and derive the encoder under the [index selection contract](index-selection-contract.md). Before an automatic API embedding request, check that the configured credential environment-variable name resolves to a nonempty value; if not, return the "API key variable not set" error from the [finder protocol module](skill-finder-protocol.md). Preparation and supplied-vector requests do not check unused API credentials. The finder never applies translation settings.

## Acceptance conditions

An indexer-only setting does not change finder behavior. Root selection changes the root-derived default index under the shared precedence; an explicit index file and the installation model cache retain their locations. Invalid consumed settings produce a specific error. A valid index whose encoder differs from the configuration's build defaults remains searchable under the [encoder-selection acceptance cases](index-selection-contract.md#acceptance).
