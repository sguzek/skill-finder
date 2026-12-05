# Unified skill-finder utility

## Application boundary

The application is one Rust command-line utility named `skill-finder`. It performs skill discovery, validation, index rebuilds, index inspection, skill search through selectable operations. Deployment requires one application executable and its supported runtime dependencies.

Indexing and querying are responsibilities within this application. The terms "indexer" and "finder" in the module specifications identify those responsibilities, not independently installed programs. Modules may share configuration resolution, model-cache access and index validation within the application. The published SQLite database remains the persistent boundary between a completed rebuild and a search invocation.

The database schema, embedding identity, description-only preprocessing, ranking, batch merging, atomic publication and read-only search contracts remain applicable. Combining operations does not require re-embedding compatible vectors or changing the database schema by itself.

## Configuration and locations

Every operation uses one application configuration resolver and one configuration source selection. There are no separate indexing and search configuration files or separately inferred application installations.

The [configuration contract](config-contract.md) defines configuration selection, setting overlays, root selection and index precedence. An explicit `--config` selects the same configuration for every operation. Default lookup uses the single `skill-finder` executable's directory; optional local overlays belong to that same lookup. Relative configured index paths retain their source-file origin.

The same configuration, environment and index selector resolve to the same library default, selected index, application installation and model-cache paths for every operation. The indexing-only `--skills-root` override selects different source content without moving the selected index. Operation-specific settings remain distinct: local rebuilding uses the application-owned encoder under the [embedding contract](skill-indexer-embedding.md#application-owned-local-encoder); search obtains its encoder identity from the selected index. This distinction cannot select a different model-cache directory.

The default published index is `<selected skills root>/skill-finder.index.sqlite`. `--skills-root` changes source discovery for `build` and `rebuild` only; it does not change index selection. An implicit read may use the previous `<selected skills root>/skill-index.sqlite` when the new default is absent, while explicit `--index-path` never falls back. The application/installation root is the executable's containing directory. The model cache follows the selected index under the [installation and storage contract](installation-and-storage.md#locations). Rebuilding and searching the same local embedding space use the same completed model artifacts.

## Operation boundaries

Indexed skill listing, search, query preparation and host-supplied-vector search open published data read-only and never acquire models or rebuild an index implicitly. Rebuild owns discovery, model acquisition when needed, writer locking and complete atomic publication. Validation remains part of indexing/search integrity checks; `stats` retains the index-inspection behavior and diagnostic rules.

`migrate` is the one operation that writes outside the index and cache: it copies and removes skill folders in the selected agent skill folders and in the skills root under the [migrate contract](migrate-contract.md), and finishes by running an incremental build. It never changes search behavior, reads no index during its moves and is never started by another operation.

Operation selection must be resolved before interpreting redirected stdin. An explicit maintenance operation runs that operation even when stdin is redirected; redirected input must not change it into a search. Search input retains JSON batch and single-request support, one JSON response line and empty stderr for handled requests. Conflicting operation selectors fail before configuration, provider initialization or mutation.

## Command interface

The [combined command contract and option plan](combined-command-options-proposal.md) defines `skill-finder command [options]` with the commands `build`, `rebuild`, `search`, `list`, `stats`, `migrate`. Search is the default when neither a command nor an option is supplied. `build` is incremental; `rebuild` requests complete recomputation. Source discovery overrides and index-file selection follow the command contract. Existing command modules supply detailed operation behavior; their older invocation examples and repair-command spellings must be interpreted through this command contract.

The `skill-indexer` executable is not part of the combined installation. No separate launcher for the former indexer is required; this is unrelated to the `migrate` command, which moves agent skills into the skills root. Combining the application does not define the separately open guided-setup interface or distribution mechanism.

## Acceptance

- Given one installed executable and one configuration selecting a separate library, a completed local rebuild followed by search uses the same database and model artifacts without copying, downloading again or adding a filesystem junction.
- With unchanged configuration and environment, running different operations or changing the working directory does not change resolved application/cache locations. Relative CLI path resolution remains invocation-relative.
- Explicit configuration and index selectors apply consistently to build, rebuild, stats and all search input modes.
- A failed rebuild preserves the previous usable database; later search reads that database without repair or mutation.
- `migrate --dry-run` changes no file, folder or index and starts no build.
- A source library with writes denied can be indexed into an explicitly selected writable destination; search works with index-directory writes denied.
- Redirected stdin cannot override an explicitly selected maintenance operation, and conflicting operations cannot cause partial execution.
