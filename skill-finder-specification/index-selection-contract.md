# Self-contained index and encoder selection

## Published artifact

An index is one SQLite database containing metadata, skill records, binary vectors and an FTS5 lexical index. New indexes use application schema version **5**, recorded in `PRAGMA user_version`. The [SQLite storage contract](sqlite-storage-contract.md) defines pinned sqlite-vec compatibility, logical contents, read-only access and single-file publication. The [data contract](data-contract.md) defines record and identity semantics. No JSON index or companion manifest is written for a new build.

The file contains all encoder-selection and query-preparation information required to interpret its vectors. Encoder weights remain in the shared models cache; credentials remain in environment variables. Neither is embedded in the index. The index's encoder identity is independent of the consuming language model.

## Selecting paths

All operations select their index using the [configuration and location precedence](config-contract.md#configuration-and-location-precedence): `--index-path`, explicit `--config` settings, `SKILL_ROOT`, executable-adjacent configuration, then the executable-derived root. All accept `--index-path=PATH` and `--config=PATH`, with separate-value forms also supported. A source's `index.path` overrides its root-derived default. Configured selections have the same no-fallback rule as explicit command-line selections; indexer rebuild may create a missing destination.

The default published filename is `skill-finder.index.sqlite`, directly in the configured or derived skills-root directory: `{skills_root}/skill-finder.index.sqlite`. Configuration may override that location with `index.path`; The rebuild operation with `--index-path=PATH` selects the exact publication file at the highest priority. Status and validation inspect the destination selected by the same rules. Changing the effective root changes its root-derived default index; it does not relocate an explicitly selected file or the installation's model cache. Relative CLI paths resolve from the invocation's working directory; relative configured paths resolve from the configuration file that supplied them.

`skill-finder --index-path=PATH` selects that index file for a command query or a piped JSON request. `--config=PATH` selects the explicit configuration source for either mode. With the same roots, configuration and selectors, every operation selects the same index through the single application resolver. Startup selections remain effective when redirected stdin takes precedence over query arguments. A selected missing, unreadable, corrupt, or incompatible file fails with an actionable JSON error; never fall back to a different index.

The [combined command options proposal](combined-command-options-proposal.md#compatibility-and-abbreviations) defines supported selectors, retired spellings and abbreviation behavior. Conflicting file selections in one invocation are argument errors.

Each destination has independent temporary publication files, a lock, and diagnostics. Two files in one directory can hold different embedding spaces without overwriting or reusing one another's records. Incremental compatibility checks compare the selected destination. Shared model acquisition is serialized separately so concurrent outputs cannot corrupt the shared model cache. Publish one complete file atomically without deleting its previous valid version first; failure preserves the prior file.

Per-file diagnostics and locking reside in `{absolute index filename}.state/`, containing `.lock` and `index.log`. The shared model-cache lock resides at `{executable_dir}/models/.lock`, with models under `{executable_dir}/models`. A listing does not acquire these writer locks. Selecting an index does not relocate that cache. The indexer requires writable publication and state locations; when the default lies in a read-only library, supply a writable `--index-path` or configured `index.path`. Never silently select another output or change permissions. Discovery excludes the selected index and its generated publication/state locations; when the publication parent is the skills root, exclusion must not hide the entire source library.

## Finder encoder settings

After validating the selected index, the finder derives its provider, model identity, endpoint where relevant, dimensions, prefixes, role parameters, and preprocessing version from `embedding_parameters`. The finder does not compare the index model with an independently configured/default model, and never substitutes BGE-small or another default. Stale model/vector settings in the shared configuration do not prevent a valid index from being searched.

For a database, the finder also validates the indexing-time resolved profile and storage capabilities under the [SQLite contract](sqlite-storage-contract.md#indexing-time-discovery-and-resolved-profile). It opens the database [read-only](sqlite-storage-contract.md#read-only-finder-access) for every operation. Selecting a database never creates it or migrates its schema.

Operations share configuration under the [configuration contract](config-contract.md). Its local build settings obey the [application-owned encoder compatibility rules](config-contract.md#local-build-encoder-compatibility). For the finder, configuration supplies the skills library, result defaults, external-session choice, and transport-only information such as a credential environment-variable name. Model-cache location follows the installation root. The finder checks credentials only when the selected index actually requires an automatic API embedding request. It does not rewrite configuration or index files.

Host-supplied vectors and preparation functions continue to use and validate the selected index's identity. A CLI-built embedding space requires an appropriate host embedding function; do not silently spawn an adapter or switch spaces. Missing local encoder artifacts produce the existing actionable model-availability error. Unsupported preprocessing versions fail before embedding rather than being interpreted using different rules.

## Legacy transition

When an implicit `{skills_root}/skill-finder.index.sqlite` default is absent, the finder may read existing candidates in this order: `{skills_root}/skill-index.sqlite` (the previous default filename), `{executable_dir}/index/index.sqlite`, `{executable_dir}/index/index.json`, `{executable_dir_parent}/index/index.sqlite`, `{executable_dir_parent}/index/index.json`, `{skills_root}/.index/data/index.json`, then the schema-2 `skills.json` and `manifest.json` pair in that prior data folder. This fallback applies only to implicit root-derived reads. An explicit `--index-path` selects exactly its named file and never falls back. Use the first existing candidate only when its format, preprocessing and encoder profile remain supported. Invalid or incompatible content fails rather than falling through to an older artifact. An explicitly selected schema-3 JSON file may be read through a supported legacy reader; configured index-file selections never redirect to another destination. `--config` selecting only a root does not count as selecting an explicit index file. All legacy access is read-only and a pair still requires its checksum. Unsupported legacy preprocessing requires a rebuild.

The indexer publishes only schema-5 SQLite databases. A selected schema-4 database is not a legacy JSON artifact: `build` and `rebuild` read it read-only as a reuse source and publish a schema-5 file at the same destination, under the lifecycle contract. The finder never opens schema 4. Migrate a legacy JSON index to a distinct database destination and preserve the old artifact; do not overwrite JSON in place with a different file format. A selected existing JSON rebuild target returns a remedy to select a new SQLite output path. Reuse prior vectors only when the complete input/encoder profile matches the target; description-only preprocessing version 2 cannot reuse version-1 vectors. Explicit output paths do not fall back to unrelated snapshots. Hold migration/rebuild locks in writable application/destination storage. Migration does not recover journals or write locks inside a read-only source library. If a prior snapshot cannot be validated without modifying it, report the failure and preserve its files.

## Acceptance

- An existing index created with BGE-base is searched using BGE-base even though new local builds use BGE-small.
- Indexer outputs A and B coexist in one directory; selecting A or B selects its corresponding records and encoder settings, with no modification of the other output.
- Human CLI, piped JSON, query preparation, and supplied-vector search all honor `--index-path` and `--config` under the shared precedence rules.
- Copying an index file does not require copying a manifest. With the required model cache/transport available, the copy is searchable.
- A failed publication leaves the previous selected file intact. Invalid explicit paths produce errors without silently querying the default.
- SQLite selection and all query modes obey the [read-only and standalone-file acceptance cases](sqlite-storage-contract.md#acceptance-conditions).

This contract supersedes older spokes that require two published files or finder configuration identity matching during automatic embedding. The detailed record and identity field definitions remain in the data contract.
