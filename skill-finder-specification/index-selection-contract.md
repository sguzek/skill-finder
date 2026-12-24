# Self-contained index and encoder selection

## Published artifact

An index is one SQLite database containing metadata, skill records, and binary vectors. An index uses application schema version **1**, recorded in `PRAGMA user_version`. The [SQLite storage contract](sqlite-storage-contract.md) defines the pinned `sqlite-vec 0.1.9` version, logical contents, 1-to-1 `skills`/`skill_vectors` relationship, read-only access, and single-file publication. The [data contract](data-contract.md) defines record and identity semantics. No JSON index or companion manifest is written.

The file records the embedding identity of its vectors under the [data contract](data-contract.md#metadata-and-embedding-identity). Encoder weights remain in the models folder and are not embedded in the index. The index's encoder identity is independent of the consuming language model.

## Selecting paths

[Named indexes](named-indexes.md) governs selection of one or more targets. The following file rules apply per target. Operations select their index using the [configuration and location precedence](config-contract.md#configuration-and-location-precedence): `--index-path`, explicit `--config` settings, `SKILL_ROOT`, automatically selected configuration, then the executable-derived root. All accept `--index-path=PATH` and `--config=PATH`, with separate-value forms also supported. A source's `index.path` overrides its root-derived default. Configured selections have the same no-fallback rule as explicit command-line selections; `build` may create a missing destination; `rebuild` fails when the destination is missing.

The default published filename is `skill-finder.index.sqlite`, in the first directory of the [ordered roots](config-contract.md#ordered-skills-roots) selected by the winning index tier, at `{first_root}/skill-finder.index.sqlite`. When search selects this implicit default and the file is absent, search fails with the missing-index error defined in the [finder protocol](skill-finder-protocol.md); it reads no other location. Configuration may override that location with `index.path`; `build` and `rebuild` with `--index-path=PATH` select the exact publication file at the highest priority. Status and validation inspect the destination selected by the same rules. Changing the effective root changes its root-derived default index; it does not relocate an explicitly selected file, and it does not change the models folder. Relative CLI paths resolve from the invocation's working directory; relative configured paths resolve from the configuration file that supplied them.

`skill-finder --index-path=PATH` selects that index file for a command query or a piped JSON request. `--config=PATH` selects the explicit configuration source for either mode. With the same roots, configuration and selectors, every operation selects the same index through the single application resolver. Startup selections remain effective when redirected stdin takes precedence over query arguments. A selected missing, unreadable, corrupt, or unsupported file fails with an actionable JSON error; never fall back to a different index.

The [combined command options proposal](combined-command-options-proposal.md#abbreviations) defines supported selectors and abbreviation behavior. Conflicting file selections in one invocation are argument errors.

Each destination has independent temporary publication files, a lock, and diagnostics. Two files in one directory can hold different embedding spaces without overwriting or reusing one another's records. Incremental checks compare the selected destination. Shared model acquisition is serialized separately so concurrent outputs cannot corrupt the models folder. Publish one complete file atomically without deleting its previous valid version first; failure preserves the prior file.

The per-index lock is `{absolute index filename}.state/.lock`. This state directory is also the default directory for diagnostics. The [diagnostic log settings](config-contract.md#diagnostic-log-destination) select the log destination independently of the database and its lock. When configuring logs for separate indexes, assign distinct paths for their active and rotated files. If any of those paths matches the selected index or its lock, reject the configuration before logging or publication and report the conflicting path.

The models folder and acquisition lock follow the [installation and storage contract](installation-and-storage.md#locations). A listing does not acquire these writer locks. The indexer requires writable publication and state locations; when the default lies in a read-only library, supply a writable `--index-path` or configured `index.path`. Never silently select another output or change permissions. Discovery excludes the selected index and its generated publication/state locations; when the publication parent is the skills root, exclusion must not hide the entire source library.

## Finder encoder settings

After validating the selected index, the finder compares the recorded `embedding_parameters` with the executable's built-in identity. When they differ, `search` and `list` fail with the identity-mismatch error defined in the [finder protocol](skill-finder-protocol.md) before embedding a query or listing records. `stats` follows the [indexer command contract](skill-indexer-commands.md) and reports the recorded model with a warning. Stale model or vector settings in the shared configuration cannot exist, because the configuration has no such settings.

For a database, the finder also validates the indexing-time resolved profile and storage capabilities under the [SQLite contract](sqlite-storage-contract.md#indexing-time-discovery-and-resolved-profile). It opens the database [read-only](sqlite-storage-contract.md#read-only-finder-access) for every operation. Selecting a database never creates it or migrates its schema.

Operations share configuration under the [configuration contract](config-contract.md). For the finder, configuration supplies the skills library and result defaults. The models folder follows `model.location` or the default at the application root, not the selected index. The finder does not rewrite configuration or index files.

Missing local encoder artifacts produce the existing actionable model-availability error. An index recorded with another preprocessing version is not interpreted using different rules: search fails, and `rebuild` recomputes every skill.

## Acceptance

- An index whose recorded `model`, `dimensions` or `preprocessing_version` differs from the built-in identity is not searched. Search fails with the identity-mismatch error naming the index path, before any query embedding, and the index file is unchanged.
- With the implicit default selected and no `{skills_root}/skill-finder.index.sqlite`, search fails with the missing-index error and reads no other location.
- Indexer outputs A and B coexist in one directory; selecting A or B selects its corresponding records, with no modification of the other output.
- Human CLI and piped JSON search both honor `--index-path` and `--config` under the shared precedence rules.
- Copying an index file does not require copying a manifest. With the models folder available, the copy is searchable.
- A failed publication leaves the previous selected file intact. Invalid explicit paths produce errors without silently querying the default.
- SQLite selection and all query modes obey the [read-only and standalone-file acceptance cases](sqlite-storage-contract.md#acceptance-conditions).

The detailed record and identity field definitions remain in the data contract.
