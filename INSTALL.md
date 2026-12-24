# Build and install on Windows, Linux or macOS

Choose an existing library containing at least one skill other than the bootstrap. A read-only library needs a separate writable index destination. Choose one runtime that the host permits. Both commands use the same SQLite index and pinned local model. After a failed build, rebuild or migration, diagnose the failure before retrying. Never automatically replay the operation with another runtime.

## Platform prerequisites and native outputs

Source builds need Rust and native C/C++ build tools. Linux also needs the development headers and libraries used by native TLS, including OpenSSL and pkg-config. macOS needs Xcode Command Line Tools. The Windows x64 build needs the [static ONNX Runtime build and MSVC toolchain](#build-the-windows-executable-from-source).

| Platform | Build command from repository root | Output |
| --- | --- | --- |
| Windows x64 | `./src/skill-finder/build.ps1 build --release --locked` | `src/skill-finder/target/x86_64-pc-windows-msvc/release/skill-finder.exe` |
| Linux | `sh src/skill-finder/build.sh build --release --locked` | `src/skill-finder/target/release/skill-finder` |
| macOS | `sh src/skill-finder/build.sh build --release --locked` | `src/skill-finder/target/release/skill-finder` |

On Linux and macOS, the shell wrapper runs Cargo from `src/skill-finder`. Build separately for each target architecture.

The locked non-Windows dependencies enable ONNX Runtime archive acquisition during compilation. Their archive table includes Linux GNU x64/ARM64 and Apple Silicon. Intel macOS and other unsupported archive targets require a compatible locally built ONNX Runtime, selected with `ORT_LIB_PATH` before Cargo runs. This is a separate native dependency build. Support depends on each target. Native Linux/macOS application builds have not been executed in the Windows validation environment; the shell installers have fixture-based placement checks.

The Windows x64 executable includes ONNX Runtime and the Visual C++ runtime. Using the executable requires no companion DLLs or separately installed Visual C++ Redistributable. The repository does not contain the embedding model because of the GitHub file-size limit. See the model note below.

## Scripted placement

On Windows run the installer from the checkout and choose EXE, Python or both at the prompt. For unattended use specify `-Runtime exe`, `-Runtime python` or `-Runtime both` with `-NonInteractive`. Redirected input defaults to EXE. Use `-ExecutablePath` to select an exact build. Without it, the installer looks in the Windows release directory first and then in the package.

```powershell
./install.ps1 --help
./install.ps1 -InstallRoot "$HOME/tools/skill-finder" -SkillsRoot "$HOME/skills"
```

On Linux or macOS placement defaults to Python without a runtime prompt. Supply absolute paths. To place a locally built native executable instead, add `--runtime native`. For both use `--runtime both`. Native placement accepts `--executable-path` and `--runtime-directory`. Shared libraries go under `lib/`. Ensure your native loader can resolve them before use.

```sh
sh install.sh --help
sh install.sh --install-root "$HOME/.local/opt/skill-finder" --skills-root "$HOME/skills"
```

The package defaults to `<install-root>/skills/skill-finder/`. Select another location with `-SkillDirectory` or `--skill-directory`. The index defaults to `<skills-root>/skill-finder.index.sqlite`. Override it with `-IndexPath` or `--index-path`. Placement sets unlimited discovery and five results. It leaves indexing, dependency installation and bootstrap registration to you.

## Shared drives and multiple indexes

The installer sets up a single library. To separate collections, follow [Named indexes](README.md#named-indexes) after installation. Clear `SKILL_ROOT` before using the adjacent definitions. Each semicolon-separated environment root selects a separate database.

SQLite records absolute physical paths. Reuse a synchronised index only with identical paths or drive mappings on every machine. Otherwise give each machine separate database paths. Keep private roots out of shared indexes and check whether the sync service also copies `skill-finder.local.toml`. Avoid publishing from two machines at once.

After configuration, run `bin/skill-finder.exe build --summary` or `python scripts/skill-finder.py build --summary` from the installed package. Check each database with `stats` and test a query with `search`. Use `--index-name work` to restrict a command to a configured collection called `work`.

## Python setup

Use a separate environment outside the skill package. Python 3.12 or later needs compatible wheels, permission to load native code (ONNX Runtime and SQLite extensions), operating-system file locks and writable index storage for builds. Check the wheel availability for your platform. The Python launcher needs neither the Rust toolchain nor a project-supplied executable. From the installed folder containing `SKILL.md`, with your environment activated, run

```sh
python -m pip install -r scripts/requirements.txt
python scripts/skill-finder.py --help
python scripts/skill-finder.py build --summary
python scripts/skill-finder.py stats
python scripts/skill-finder.py search "review Rust code"
```

From other directories pass the absolute path of the script. Use the same Python interpreter for installation and execution. If a cloud host prohibits SQLite extensions or native modules, Python inference cannot run there.

## Upgrades

Rerun the installer with the same paths. Replaced files are backed up under `<install-root>/backups/`. An existing main file beside `SKILL.md` selects only its sibling overlay. The native executable can also use files under `bin/` when the shared file is absent. Python never loads those files in place.

| Choice | PowerShell | Shell |
| --- | --- | --- |
| Move the native TOML pair beside SKILL.md, preserving relative targets | `-MigrateConfig` | `--migrate-config` |
| Add missing fixed options with blank defaults | `-UpdateConfig` | `--update-config` |
| Move legacy native files out of scripts, keeping Python files | `-RenamePrevious` | `--rename-previous` |
| Replace configuration using the supplied paths | `-ReplaceConfig` | `--replace-config` |
| Suppress questions | `-NonInteractive` | `--non-interactive` |

Migration and adding settings have separate confirmation prompts. The switches explicitly accept the corresponding changes. Declining migration preserves the private settings and suppresses creation of a shared file. Review any local overlay before replacement. The Windows EXE-only updater handles section-based, single-line assignments. For complex TOML, review manually. Windows Python and combined upgrades use the active `python`. Shell configuration upgrades use `python3` (set `PYTHON` to select an interpreter). The installers preserve existing model caches.

## Manual installation

Copy `skills/skill-finder/` to a new directory including the bootstrap, README, LICENSE, notices and locales. For Python-only use omit `bin/`. For native-only use omit `scripts/` and install your platform binary under `bin/`. Avoid copying any private configuration from a working checkout. Set `SKILL_ROOT` or create `skill-finder.toml` alongside `SKILL.md` with an absolute `[skills]` root. Register this directory with your agent after verifying a search.

The model is separate from the repository. On first build allow access to the [pinned model](https://huggingface.co/jinaai/jina-embeddings-v5-text-nano-retrieval/tree/ac5d898c8d382b17167c33e5c8af644a3519b47d) or copy a completed `models/` directory beside `SKILL.md`. The unmodified Jina AI model is licensed separately under [CC BY-NC 4.0](https://creativecommons.org/licenses/by-nc/4.0/). The [Skill Finder licence](LICENSE) permits internal business use of the program and prohibits selling it or offering it as a paid service. It grants no rights to the model. With the cache in place builds and searches run offline. To share another cache, set `[model]` location. Search never downloads.

## Build the Windows executable from source

Use the `stable-x86_64-pc-windows-msvc` Rust toolchain, the x64 C++ tools in Visual Studio 2022, a Windows SDK, Python and CMake. Build ONNX Runtime 1.31.0 from source as a static CPU library with the static MSVC runtime. Microsoft's NuGet metadata identifies the release source commit as `402979ac1bef89dcd55add41eaa7277c407599eb`. [Microsoft's ONNX Runtime package](https://www.nuget.org/packages/Microsoft.ML.OnnxRuntime/1.31.0)

Use a clean checkout of that ONNX Runtime commit. From the Skill Finder repository root, build the static archive and link it into the executable.

```powershell
$nativeBuild = Join-Path (Get-Location) 'temp/onnxruntime-static-1.31.0'
./scripts/build-windows-runtime.ps1 -OnnxRuntimeSource 'D:/src/onnxruntime' -BuildRoot $nativeBuild
$env:ORT_LIB_PATH = Join-Path $nativeBuild 'static-lib'
./src/skill-finder/build.ps1 build --release --locked
```

## Interface language

The native executable embeds English messages. The Python package includes the English catalogue under `locales/`. To add or change a language without a rebuild, create a `locales` folder beside `SKILL.md` and put a file named `skill-finder.<code>.ftl` in it, for example `skill-finder.pl.ftl`. Messages there replace the embedded ones with the same identifiers. Select the language with `language` in the `[output]` section of `skill-finder.toml`. The [localization contract](skill-finder-specification/localization-contract.md) describes the file format and the fallback rules.

## Verify the native installation

From the package root set `$finder = "./bin/skill-finder.exe"` for PowerShell or use `./bin/skill-finder` on Unix.

Create the first index with `build --summary`. Add `--description TEXT` for a custom label. The default is `Global repository of all skills installed at <actual indexed source root>`. Then inspect the index and verify that search can open it using the same executable.

```powershell
& $finder build --summary --description 'Company skills library'
if ($LASTEXITCODE -ne 0) { throw 'Index build did not complete; read the command output and index diagnostics.' }
& $finder stats
if ($LASTEXITCODE -ne 0) { throw 'Index statistics could not be read.' }
$response = & $finder search 'code review' --top-n 3
if ($LASTEXITCODE -ne 0) { throw 'Search could not start; check its configuration and runtime dependencies.' }
$result = $response | ConvertFrom-Json
if ($result.error) { throw $result.error }
$result.results | Format-Table skill_name, skill_file_location, skill_relevance_score
```

Read the returned `skill_file_location` paths to load the best-fitting skills. Search uses the saved paths and the cached model. `stats` reports the selected database, count, build time and age, description, model, warnings, and diagnostics location.

Use `build` to discover skills after they move or when you add new ones. Use `rebuild --summary` to reread the source files of the skills already in the index. Rebuild warns when it removes a missing or invalid skill and keeps the previous index if no valid skills remain.

Both commands preserve an existing description by default. Set `--description TEXT` to change it or use `--description=` to clear it. Both commands reuse saved vectors for effectively unchanged skill descriptions when the encoder identity matches.

Search options and startup selectors require the explicit `search` command. For JSON input with selectors, use `skill-finder search --index-path PATH`; the JSON request or array supplies its own search fields. With no command and no options, the program defaults to search and reads JSON from redirected stdin.

## Recover from an incomplete setup

Follow the remedy in the error message. Find indexing diagnostics under `<index-file>.state/` at the location printed by `stats` or the build output. Check the JSON response for search errors even if the process exits successfully.

Run `build --summary` to recover a missing, corrupt, or unsupported-schema index from the source library. When search reports an encoder mismatch, run `rebuild --summary` to re-embed the skills already in the selected index. A failed publication preserves the prior usable database.

If the library is read-only, choose a writable `--index-path` or configure `[index].path`. Relative command-line paths resolve from the current working directory; relative configuration paths resolve from the supplying TOML file. Follow the setting or path named in an error before retrying. The [configuration contract](skill-finder-specification/config-contract.md) describes advanced settings and precedence.
