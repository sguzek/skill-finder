# Indexer configuration module

## Responsibility

Resolve one effective configuration for discovery, embedding, and output. Use the locations, precedence, values, and defaults in the [shared configuration contract](config-contract.md), including `--config` selection. Local encoder settings follow the [application-owned encoder contract](skill-indexer-embedding.md#application-owned-local-encoder); `--index-path` selects the destination under the [index selection contract](index-selection-contract.md#selecting-paths).

## Required behavior

- Resolve explicit configuration, environment, adjacent files and executable-derived defaults under the shared precedence. Report root inference when it is used.
- Apply `SKILL_ROOT` below relevant explicit `--config` settings and above adjacent files. Reject a root that cannot be resolved or accessed before starting discovery.
- Reject a discovery depth outside the contract's ranges, an unknown provider, and unsafe inclusion or exclusion globs. Name the offending setting in each error.
- Reject a configuration file that exists but cannot be parsed, as defined in the shared configuration contract.
- Require the provider-specific endpoint, model, and environment-variable name where applicable for the embedding section. Do not expose a secret value in errors.

## Acceptance conditions

With competing values in all supported sources, the effective value follows the stated precedence. Command-line exclusion globs add to configured exclusions. Every invalid setting stops the command before an index is published. A valid empty `skills.root` resolves to the documented inferred root.
