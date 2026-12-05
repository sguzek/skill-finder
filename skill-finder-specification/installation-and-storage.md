# Installation, setup and storage

## Locations

The application and installation root is the directory containing the running `skill-finder` executable and required runtime libraries. `skill-finder.toml` and optional `skill-finder.local.toml` files sit beside the executable under the [configuration contract](config-contract.md). All operations use that same directory under the [unified utility contract](unified-utility-contract.md).

The default published index is `{skills_root}/skill-finder.index.sqlite`, directly in the configured or derived skills root. The utility supports `--index-path=PATH` to select another file and `--config=PATH` to select configuration, under the [configuration precedence](config-contract.md#configuration-and-location-precedence). Configuration can override the index location through `index.path`. The model cache is `{index_directory}/models`, where `index_directory` is the selected index file's containing directory. The acquisition lock is `{index_directory}/models/.lock`. Per-index locks and diagnostics follow the [index selection contract](index-selection-contract.md#selecting-paths).

Build and rebuild acquire local models only in the selected index directory. Indexes in the same directory share their cache. Search opens models read-only. When the matching model is absent beside an existing index, search may reuse a legacy cache beside the executable.

Each published index is one SQLite database under the [SQLite storage contract](sqlite-storage-contract.md). SQLite with FTS5 and the pinned sqlite-vec implementation are application runtime dependencies. Setup must install or bundle the supported runtime for the utility and verify that the finder can open the published database read-only. No external vector-index file or writable database-directory access may be required for searching.

The skills library is selected through `skills.root`, `SKILL_ROOT`, or the executable-directory fallback under the configuration contract; the indexer's invocation-only source-discovery override remains available. A writable library can hold its default index. For a read-only library, setup must explicitly select a separate writable index with `index.path` or `--index-path` before indexing. Indexing requires writes only to the selected publication/state and model-cache locations; discovery remains read-only. Finder search never requires writes to the library, index file or index directory. When generated application/output locations lie inside the library, exclude them from discovery without excluding the whole skills root merely because it contains the default index.

## Interactive first-time setup

Setup is a distinct installation operation, separate from finder search requests and ordinary indexer commands. It guides a person through these steps:

1. Select or confirm the skills library. Require readable source files; do not require write access or relocate skills merely to index them.
2. Select or confirm the installation root and index file. Explain the executable/runtime and model-cache locations, the default `{skills_root}/skill-finder.index.sqlite`, any configured index override, and the files setup will create. For a read-only library, require a writable index override. If the installation or publication location is read-only or inaccessible, explain the affected path and offer another writable location. Do not change permissions or require elevation to make the original location writable.
3. Before changing files, show the resolved source, executable, configuration, model-cache and index locations, the selected embedding provider/model, and any required downloads. Obtain the user's confirmation for this setup operation. Preserve existing configuration, skills and usable indexes; replacing an existing installation requires an explicit choice.
4. Create the selected installation infrastructure, install the utility and required runtime files, and persist the selected source location when it differs from the inferred default. Secrets remain in environment variables. Local embeddings use the configured baseline unless another encoder is selected.
5. Run the installed indexer to build the initial selected index and show its progress and detailed summary. Report discovered invalid skills and distinguish a usable completed index from a failed build.
6. Verify that the finder can search the published index and that returned skill paths are readable in the consuming agent's environment. Report the executable and index paths and give the command to retry any unsuccessful step.

An incomplete installation remains identifiable and retryable. Setup must not report readiness when installation, initial indexing or verification fails. Cancelling before confirmation creates no installation files. Repeating setup must preserve existing source skills and a usable prior index; it must not force model downloads or re-embedding solely because setup was rerun.

A missing index or model during an ordinary finder request produces the actionable protocol error. It does not start an interactive installer, download models, or mix setup output into the JSON response.

## Agent and manual installation

Provide an agent-readable installation guide covering tool acquisition, supported platform/runtime requirements, source and installation selection, initial indexing, verification and recovery. An installation agent can supply the same setup choices explicitly and run without terminal prompts. Missing required choices produce a clear result identifying the missing input; they do not silently choose a different library or overwrite existing files. Provide equivalent manual steps and commands for a person who does not use an installation agent.

The Windows x64 distribution uses one native executable. Its executable starts and performs local embedding inference using the libraries supplied by supported Windows installations. Installation and use require no separately deployed ONNX Runtime DLL, Visual C++ Redistributable, or developer toolchain. The application configuration, downloaded model cache, and published index retain their specified locations and lifecycle.

An agent may expose a single skill-finder bootstrap skill while the library remains in a separate readable location. The bootstrap identifies the installed finder, explains search followed by reading the returned `SKILL.md`, and provides a setup remedy when the installation is unavailable. Installation must not require moving a read-only library. Register the bootstrap only in a supported writable agent location; when that is unavailable, explain the required manual registration instead of reporting success.

`skill-finder migrate --agent NAME` is a supported way to register the bootstrap. After it moves an agent's skills into the skills root, it installs the bootstrap from the installed skill package into that agent's skill folder, as defined in the [migrate contract](migrate-contract.md#bootstrap-installation). Installers do not run it; the user chooses when to migrate. The skills root for `migrate` must be established explicitly, so the installation folder is never selected silently.

## Acceptance

- Given an explicit index in a separate directory, a local build creates or reuses the model under that directory and search reads it from there. The executable directory receives no model files.
- On a supported clean Windows x64 installation with no added development or inference runtimes, place the distribution, run the first local `build` against a readable skills library, then perform a semantic `search` successfully. The application directory contains one executable and no runtime DLLs. The first local build may acquire the model files.
- With source-directory writes denied, setup selects a separate writable installation and explicit/configured index destination, then builds and verifies a query without modifying the library.
- Selecting a read-only installation root presents a location choice before installation. Selecting a writable alternative places the executable and any platform runtime files directly in that directory. Model acquisition uses the selected index directory.
- Launching any operation from another working folder uses the same root-derived default index and its adjacent cache when location settings are unchanged. Relative CLI selectors resolve from the invocation directory.
- Changing `SKILL_ROOT` changes the source library and its root-derived default index according to precedence. An explicit index selector continues to select its exact file and adjacent model cache.
- An unsuccessful initial build is reported as incomplete; retrying preserves source files and any previous valid index.
- Interactive, agent-driven and manual installation produce equivalent resolved locations and a verified usable index.

## Setup interface decision

Interactive setup and hosted release downloads remain undefined. Manual noninteractive installation uses repository-root `install.ps1` on Windows or `install.sh` on Linux/macOS. Ordinary command spelling follows the selected [combined interface](combined-command-options-proposal.md).

Both scripts require an installation directory and readable skills root. Optional inputs select the index file, executable and bootstrap-skill directory. PowerShell uses `-InstallRoot`, `-SkillsRoot`, `-IndexPath`, `-ExecutablePath`, `-SkillDirectory` and `-ReplaceConfig`. The Linux/macOS installer uses lowercase hyphenated options and also accepts `--runtime-directory` for a native build that needs shared libraries. Paths supplied to the shell installer must be absolute. The default index is the root-local SQLite file. The skill package defaults to `<install-root>/skills/skill-finder/`. Place `SKILL.md` at the package root and the executable, application configuration and any supported platform runtime libraries under its `scripts/` directory. Resolve the executable path from `SKILL.md`.

Installation copies the platform-native executable, required supplied runtime libraries and repository bootstrap. Validate required files before writing installation files. Preserve replaced files in a timestamped installation-owned backup directory. Preserve existing configuration unless replacement is explicitly selected; a new or replaced configuration sets the requested root/index and recursive discovery depth 0 without changing the utility's default depth. Preserve local overlays; reject configuration replacement while a local overlay exists, with its path and a remedy. Leave model caches, indexes and source skills intact. Placement does not acquire models or build an index; print the installed command and initial build/verification steps. Bootstrap registration remains an explicit host operation.

Given a native build and required runtime files, both installers place equivalent application/configuration/bootstrap files. Repeating installation preserves configuration by default and backs up replaced files. Missing required inputs/runtime files or a conflicting local overlay fail before replacement. Native binaries are built on each OS/CPU using the active crate's locked Cargo dependencies; a Windows executable is not a Linux/macOS release.
