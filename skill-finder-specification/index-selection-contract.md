# Self-contained index and encoder selection

## Published artifact

An index is one JSON file containing both metadata and skill records. New indexes use schema version **3** and contain `schema_version`, `embedding_parameters`, `built_at`, `skill_count`, `file_md5`, and `skills`. `skills` contains the skill records defined in the data contract. Metadata formerly stored in `manifest.json` resides in this file. No companion manifest is required or written for schema 3. The old pair checksum `skills_md5` is omitted; atomic single-file publication and strict structural, count, and vector validation replace its torn-pair detection role.

The file contains all encoder-selection and query-preparation information required to interpret its vectors. Encoder weights remain in the shared models cache; credentials remain in environment variables. Neither is embedded in the index. The index's encoder identity is independent of the consuming language model.

## Selecting paths

`skill-indexer rebuild --output PATH` publishes to that file. Without the option, the destination is `{skills_root}/.index/data/index.json`. `--out` and other unique option prefixes are accepted. A relative CLI path resolves from the invocation's working directory. The discovery root and `{skills_root}/.index/models` cache remain independent of the destination. Status and validation inspect the selected destination when `--output` is supplied.

`skill-finder --index PATH` selects that index file for a command query or a piped JSON request. Without it, select the same default path. Startup index selection remains effective when redirected stdin takes precedence over query arguments. An explicitly selected missing, unreadable, corrupt, or incompatible file fails with an actionable JSON error; never fall back to a different index. Relative paths resolve from the invocation's working directory.

Each destination has independent temporary publication files, a lock, and diagnostics. Two files in one directory can hold different embedding spaces without overwriting or reusing one another's records. The force-rebuild compatibility guard compares the selected destination. Shared model acquisition is serialized separately so concurrent outputs cannot corrupt the shared model cache. Publish one complete file atomically without deleting its previous valid version first; failure preserves the prior file.

Per-file diagnostics and locking reside in `{absolute index filename}.state/`, containing `.lock` and `index.log`. The shared model-cache lock resides at `{skills_root}/.index/model-cache/.lock`. A listing does not acquire these writer locks.

## Finder encoder settings

After validating the selected index, the finder derives its provider, model identity, endpoint where relevant, dimensions, prefixes, role parameters, and preprocessing version from `embedding_parameters`. The finder does not compare the index model with an independently configured/default model, and never substitutes BGE-small or another default. Stale model/vector settings in the shared configuration do not prevent a valid index from being searched.

The existing shared `skill-indexer.toml` filename is retained. Its embedding settings remain indexer build defaults. For the finder, configuration supplies the skills/models root, result defaults, external-session choice, and transport-only information such as a credential environment-variable name. The finder checks credentials only when the selected index actually requires an automatic API embedding request. It does not rewrite configuration or index files.

Host-supplied vectors and preparation functions continue to use and validate the selected index's identity. A CLI-built embedding space requires an appropriate host embedding function; do not silently spawn an adapter or switch spaces. Missing local encoder artifacts produce the existing actionable model-availability error. Unsupported preprocessing versions fail before embedding rather than being interpreted using different rules.

## Legacy transition

When the default `index.json` is absent, a finder may read the existing default schema-2 `skills.json` and `manifest.json` pair, validating it and deriving encoder settings from that manifest. This compatibility path is read-only. An explicit `--index` never redirects to an unrelated legacy pair. The next indexer rebuild publishes a self-contained schema-3 file; valid older artifacts remain recoverable until migration has succeeded.

The indexer may read and reuse the valid default legacy snapshot during that migration when encoder settings and source contents match. Explicit output paths do not fall back to an unrelated legacy pair. Legacy recovery and identity checks remain protected by the applicable migration/rebuild locks.

## Acceptance

- An index created with BGE-base is searched using BGE-base even when the shared configuration still names BGE-small.
- Indexer outputs A and B coexist in one directory; selecting A or B selects its corresponding records and encoder settings, with no modification of the other output.
- Human CLI, piped JSON, query preparation, and supplied-vector search all honor `--index`.
- Copying an index file does not require copying a manifest. With the required model cache/transport available, the copy is searchable.
- A failed publication leaves the previous selected file intact. Invalid explicit paths produce errors without silently querying the default.

This contract supersedes older spokes that require two published files or finder configuration identity matching during automatic embedding. The detailed record and identity field definitions remain in the data contract.
