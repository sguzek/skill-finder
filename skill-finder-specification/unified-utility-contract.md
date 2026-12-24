# Unified skill-finder utility

## Application boundary

The application is one command-line utility named `skill-finder`. It performs skill discovery, validation, index rebuilds, index inspection, skill search through selectable operations. Each installation provides the native executable, the Python script or both, with the corresponding runtime dependencies. Each entry point runs every operation independently. Python never delegates to the native executable. An agent selects an available runtime permitted by its host before invoking a command. It must never automatically retry a failed mutating command with the other runtime.

Indexing and querying are responsibilities within this application. The terms "indexer" and "finder" in the module specifications identify those responsibilities within one program. Modules may share configuration resolution, models-folder access and index validation within the application. The published SQLite database remains the persistent boundary between a completed rebuild and a search invocation.

The database schema, embedding identity, description-only preprocessing, ranking, batch merging, atomic publication and read-only search contracts remain applicable. Combining operations does not require re-embedding vectors whose change key is unchanged or changing the database schema by itself.

## Configuration and locations

Every operation uses one application configuration resolver and one configuration source selection. There are no separate indexing and search configuration files or separately inferred application installations.

The [configuration contract](config-contract.md) defines configuration selection, setting overlays, root selection and index precedence. An explicit `--config` selects the same configuration for every operation. Both entry points prefer shared settings beside `SKILL.md`. Only the native executable supports the [bin fallback](config-contract.md#configuration-and-location-precedence). Relative configured index paths retain their source-file origin.

The same configuration, environment and index selector resolve to the same library default, selected index, application installation and models-folder paths for every operation. For `build`, `--skills-root` overrides the [ordered source roots](config-contract.md#ordered-skills-roots) without moving the selected index. The [migration rules](migrate-contract.md#skills-root-requirement) govern destination and default index selection for `migrate`. Operation-specific settings remain distinct: `build` and `rebuild` use the built-in encoder under the [embedding contract](skill-indexer-embedding.md#application-owned-local-encoder); search checks that the selected index records the built-in identity. Neither can select a different models folder; only `model.location` sets it.

The default published index is `<first selected skills root>/skill-finder.index.sqlite`. `--skills-root` changes source discovery for `build` only; it does not change index selection. Search never falls back to another index location. Both entry points use the folder containing `SKILL.md` as the application root. The models folder is `models/` at the application root or the configured `model.location`, under the [installation and storage contract](installation-and-storage.md#locations); it does not follow the selected index. Rebuilding and searching use the same completed model artifacts.

## Operation boundaries

Indexed skill listing and search open published data read-only and never acquire models or rebuild an index implicitly. `build` owns discovery. `build` and `rebuild` own model acquisition when needed, writer locking and complete atomic publication. Validation remains part of indexing/search integrity checks; `stats` retains the index-inspection behavior and diagnostic rules.

`migrate` is the one operation that writes outside the index and cache: it copies and removes skill folders in the selected agent skill folders and in the skills root under the [migrate contract](migrate-contract.md), and finishes by running an incremental build. It never changes search behavior, reads no index during its moves and is never started by another operation.

Operation selection must be resolved before interpreting redirected stdin. An explicit maintenance operation runs that operation even when stdin is redirected; redirected input must not change it into a search. Search input retains JSON batch and single-request support, one JSON response and empty stderr for handled requests. Conflicting operation selectors fail before configuration, encoder initialization or mutation.

## Command interface

The [combined command contract and option plan](combined-command-options-proposal.md) defines `skill-finder command [options]` with the commands `build`, `rebuild`, `search`, `list`, `stats`, `migrate`. Search is the default when neither a command nor an option is supplied. `build` discovers skills and updates the index incrementally; `rebuild` re-reads the skills already indexed, removes those that are gone or invalid, and never discovers or adds skills. Source discovery overrides and index-file selection follow the command contract. Command modules supply detailed operation behavior; their invocation examples are interpreted through this command contract.

The installation contains no separate `skill-indexer` executable or launcher; this is unrelated to the `migrate` command, which moves agent skills into the skills root. Combining the application does not define the separately open guided-setup interface or distribution mechanism.

## Acceptance

- Given either installed entry point and one configuration selecting a separate library, a completed local rebuild followed by search uses the same database and model artifacts without copying, downloading again or adding a filesystem junction.
- With unchanged configuration and environment, running different operations or changing the working directory does not change resolved application/cache locations. Relative CLI path resolution remains invocation-relative.
- Explicit configuration and index selectors apply consistently to build, rebuild, stats and all search input modes.
- A failed rebuild preserves the previous usable database; later search reads that database without repair or mutation.
- `migrate --dry-run` changes no file, folder or index and starts no build.
- A source library with writes denied can be indexed into an explicitly selected writable destination; search works with index-directory writes denied.
- Redirected stdin cannot override an explicitly selected maintenance operation, and conflicting operations cannot cause partial execution.
