# Finder configuration module

## Responsibility

Resolve the skills library, and result defaults under the [shared configuration contract](config-contract.md). Resolve installation and generated-data locations under the [installation and storage contract](installation-and-storage.md). Read the index identity under the [index selection contract](index-selection-contract.md), using [read-only database access](sqlite-storage-contract.md#read-only-finder-access). The finder does not validate or apply indexer-only discovery options.

## Required behavior

Resolve `--config`, `SKILL_ROOT`, adjacent configuration and root inference using the [shared precedence](config-contract.md#configuration-and-location-precedence). Honor `--index-path` for every input mode. Validate consumed settings, and select the index file under the [index selection contract](index-selection-contract.md). The finder never applies translation settings.

## Acceptance conditions

An indexer-only setting does not change finder behavior. Root selection changes the root-derived default index under the shared precedence; an explicit index file retains its location. The models folder follows `model.location` and is unaffected by root or index selection. Invalid consumed settings produce a specific error. An index whose recorded identity differs from the built-in identity fails search with the identity-mismatch error of the [finder protocol module](skill-finder-protocol.md).
