# Skill Finder implementation

The [specification index](../../skill-finder-specification/skill-indexer-specification-index.md) links to the command, configuration, storage and protocol contracts for this crate.

| Area | Entry points | Verification |
| --- | --- | --- |
| Configuration and commands | `src/settings.rs`, `src/cli.rs`, `src/help.rs` | Configuration precedence, explicit index selection, command-specific options and unique prefixes |
| Model and preparation | `src/encoder.rs`, `src/embed.rs`, `src/indexing/embed.rs` | Normalized queries and descriptions with the `Query: ` and `Document: ` prefixes, read-only inference, cache acquisition and reuse |
| Index lifecycle | `src/indexing/index.rs`, `src/indexing/database.rs`, `src/indexing/publication.rs` | Schema 1, change-key reuse, recorded-source rebuild, recovery and atomic publication |
| Search and inspection | `src/app.rs`, `src/protocol.rs`, `src/database.rs`, `src/search.rs` | Exact protocol errors, one read-only snapshot per batch, cosine scoring, literal-name priority and result scopes |
| Migration | `src/migrate/` | Dry-run reports, scope moves, bootstrap placement and closing build |
| Packaging | `build.ps1`, `../../scripts/test-installers.ps1`, `../../scripts/test-installers.sh` | Standalone Windows x64 executable and placement on Windows, Linux and macOS |

## Runtime

Build and rebuild publish one SQLite database with application schema 1. Build discovers skills. Rebuild re-reads the recorded source paths and removes entries for missing or invalid skills. Both reuse vectors when the prepared text has the same change key and the recorded identity matches. Both try to take the destination lock before changing index state.

The application uses the reviewed quantized Jina v5 text nano ONNX export (retrieval adapter included) with its external initializer. The Python benchmark pins FastEmbed 0.9.0. The executable uses the Rust FastEmbed crate pinned in `Cargo.lock` and stores the graph's raw 768-dimensional vectors. Cosine scoring accounts for their lengths. Build and rebuild acquire the pinned export under the shared lock in the models folder, only when the shipped model folder is missing. Search validates identity and opens a completed cache read-only.

Interactive `search --debug` formats JSON with indentation, including error responses. The standard-input protocol emits a single JSON line, including for debug requests. Statistics shows the recorded model and warns when the index uses a different embedding identity.

## Verification

Run the Rust checks from this directory. On Windows, set `ORT_LIB_PATH` to the static x64 ONNX Runtime build from the [build instructions](../../INSTALL.md#build-the-windows-executable-from-source).

```powershell
cargo fmt --check
./build.ps1 test --locked
./build.ps1 clippy --locked --all-targets -- -D warnings
./build.ps1 build --release --locked
```

Run installer fixtures from the repository root.

```text
./scripts/test-installers.ps1
sh scripts/test-installers.sh
```

For a local smoke check, use a small skill library and a temporary index destination. Run `build --summary` and verify the results with `stats` and `search`. Edit one indexed skill, remove another and add a new skill. Run `rebuild --summary` and check that it refreshes the edited skill, warns about the removed skill and omits the new skill. Check `--help` on the bundled Windows executable and copy the verified release binary into `skills/skill-finder/bin/` when refreshing the package.
