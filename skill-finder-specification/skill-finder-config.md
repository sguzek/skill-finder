# Finder configuration module

## Responsibility

Resolve the skills/models root, result defaults, external-session choice, and transport settings under the [shared configuration contract](config-contract.md). Select encoder settings from the index under the [index selection contract](index-selection-contract.md). The finder does not validate or apply indexer-only discovery options.

## Required behavior

Read the common and local configuration files beside the binary, apply `SKILLS_ROOT`, and infer the root as defined in "Skills root inference" in the shared configuration contract when the configured root is empty or the main file is absent. Validate consumed settings, select the index file, and derive the encoder under the [index selection contract](index-selection-contract.md). Before an automatic API embedding request, check that the configured credential environment-variable name resolves to a nonempty value; if not, return the "API key variable not set" error from the [finder protocol module](skill-finder-protocol.md). Preparation and supplied-vector requests do not check unused API credentials. The finder never applies translation settings.

## Acceptance conditions

An indexer-only setting does not change finder behavior. A local or environment root override selects the corresponding default index and model cache. Invalid consumed settings produce a specific error. A valid index whose encoder differs from the configuration's build defaults remains searchable under the [encoder-selection acceptance cases](index-selection-contract.md#acceptance).
