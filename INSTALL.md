# Build and install on Windows, Linux or macOS

The repository supplies noninteractive placement scripts for Windows and Linux/macOS. Windows x64 users can install the bundled executable on a supported Windows system. To build the executable yourself, use the toolchain for the target OS and CPU. Keep the directory containing the index writable for index builds and model downloads. A read-only skills library can use an explicitly selected writable index and a separately registered bootstrap skill.

## Platform prerequisites and native outputs

Source builds need Rust and native C/C++ build tools. Linux also needs the development headers and libraries used by native TLS, including OpenSSL and pkg-config. macOS needs Xcode Command Line Tools. The Windows x64 build needs the [static ONNX Runtime build and MSVC toolchain](#build-the-windows-executable-from-source).

| Platform | Build command from repository root | Output |
| --- | --- | --- |
| Windows x64 | `./src/skill-finder/build.ps1 build --release --locked` | `src/skill-finder/target/x86_64-pc-windows-msvc/release/skill-finder.exe` |
| Linux | `sh src/skill-finder/build.sh build --release --locked` | `src/skill-finder/target/release/skill-finder` |
| macOS | `sh src/skill-finder/build.sh build --release --locked` | `src/skill-finder/target/release/skill-finder` |

On Linux and macOS, the shell wrapper runs Cargo from `src/skill-finder`. Build separately for each target architecture.

The locked non-Windows dependencies enable ONNX Runtime archive acquisition during compilation. Their archive table includes Linux GNU x64/ARM64 and Apple Silicon; it has no Intel macOS archive. Intel macOS and other unsupported archive targets require a compatible locally built ONNX Runtime, selected with `ORT_LIB_PATH` before Cargo runs. This is a separate native dependency build, not a guarantee of support for every target. Native Linux/macOS application builds have not been executed in the Windows validation environment; the shell installers have fixture-based placement checks.

The Windows x64 executable includes ONNX Runtime and the Visual C++ runtime. Using the executable requires no companion DLLs or separately installed Visual C++ Redistributable. The first local index build still downloads and caches the embedding model.

## Scripted placement

Run the Windows example from the downloaded repository root. The installer uses a local standalone x64 build if available, or the bundled executable otherwise. It copies the executable, bootstrap and licence notices and writes configuration automatically.

```powershell
./install.ps1 -InstallRoot (Join-Path $HOME 'tools/skill-finder') -SkillsRoot (Resolve-Path -LiteralPath './skills').Path
```

For a skills library without an index, run `build --summary` with the executable path printed by the installer. It downloads the local model automatically on the first build and creates the index. Later searches reuse both.

After a native Linux/macOS build:

```sh
sh install.sh --install-root "$HOME/.local/opt/skill-finder" --skills-root "$HOME/skills"
finder="$HOME/.local/opt/skill-finder/skills/skill-finder/scripts/skill-finder"
"$finder" build --summary
"$finder" stats
"$finder" search 'review Rust code' --top-n 3
```

Both scripts accept an index path, executable path and bootstrap directory. PowerShell uses `-IndexPath`, `-ExecutablePath` and `-SkillDirectory`. The shell script uses `--index-path`, `--executable-path` and `--skill-directory` with absolute paths. Linux and macOS also accept `--runtime-directory` for custom shared-library builds. The default index is `<skills root>/skill-finder.index.sqlite`. For a read-only library, supply a writable index path.

The default skill package is `<install-root>/skills/skill-finder/`. It contains `SKILL.md`, with the executable, runtime libraries, and configuration in `scripts/`. `-SkillDirectory` or `--skill-directory` selects a different package folder. Register that directory through your agent's supported skill mechanism; the scripts do not alter agent profiles. Existing configuration is preserved by default. To replace the main configuration explicitly, pass `-ReplaceConfig` or `--replace-config`; first review/move any `skill-finder.local.toml` overlay. New/replaced configuration selects the requested root/index, recursive discovery depth 0 and five results by default. Replaced files are backed up under `<installation>/backups/<timestamp>/`. No model download or indexing happens during placement; run the installed `build --summary`, `stats`, and a search to finish setup.

Run `./scripts/test-installers.ps1` to test Windows placement without companion DLLs. Supply `-ModelCacheDirectory` with a completed cache to also exercise local indexing and semantic search on the installed executable. Run `sh scripts/test-installers.sh` for Linux/macOS placement fixtures.

## Build the Windows executable from source

Use the `stable-x86_64-pc-windows-msvc` Rust toolchain, the x64 C++ tools in Visual Studio 2022, a Windows SDK, Python and CMake. Build ONNX Runtime 1.31.0 from source as a static CPU library with the static MSVC runtime. Microsoft's NuGet metadata identifies the release source commit as `402979ac1bef89dcd55add41eaa7277c407599eb`. [Microsoft's ONNX Runtime package](https://www.nuget.org/packages/Microsoft.ML.OnnxRuntime/1.31.0)

Use a clean checkout of that ONNX Runtime commit. From the Skill Finder repository root, build the static archive and link it into the executable.

```powershell
$nativeBuild = Join-Path (Get-Location) 'temp/onnxruntime-static-1.31.0'
./scripts/build-windows-runtime.ps1 -OnnxRuntimeSource 'D:/src/onnxruntime' -BuildRoot $nativeBuild
$env:ORT_LIB_PATH = Join-Path $nativeBuild 'static-lib'
./src/skill-finder/build.ps1 build --release --locked
```

## Place the executable and configuration

Choose a writable application directory and a readable library. The executable directory is the application/installation root. For a manual Windows skill package, copy the bundled executable and its licence notices into the `scripts` folder.

```powershell
$installRoot = Join-Path $HOME 'tools/skill-finder/skills/skill-finder/scripts'
$env:SKILL_ROOT = (Resolve-Path -LiteralPath './skills').Path
New-Item -ItemType Directory -Path $installRoot -Force | Out-Null
Copy-Item './skills/skill-finder/scripts/skill-finder.exe' $installRoot
Copy-Item './skills/skill-finder/scripts/onnxruntime-*.txt' $installRoot
Copy-Item './skills/skill-finder/SKILL.md' (Split-Path -Parent $installRoot)
$finder = Join-Path $installRoot 'skill-finder.exe'
```

If an installation already exists, inspect and preserve its executable, configuration and index before copying files. The executable's directory contains `skill-finder.toml` and optional `skill-finder.local.toml`; the latter overrides matching settings in the main file. For a writable index under the application root, create `skill-finder.toml` with the following setting. Clear `SKILL_ROOT` before using this layout because that variable selects the library's default index. To keep a separate library in this layout, set `[skills].root` to its resolved absolute path.

```toml
[index]
path = 'index/skill-finder.index.sqlite'
```

The relative `index.path` is resolved from the configuration file's directory. This layout puts the database at `<application root>/index/skill-finder.index.sqlite` and model files at `<application root>/index/models`. With no explicit index path, the default is `<skills root>/skill-finder.index.sqlite`.

To select a library for one session, resolve its path at runtime as in the PowerShell example. If the library moves, update any configured absolute paths and rebuild its index to refresh the stored skill locations. Root selection uses an explicit `--config` root, `SKILL_ROOT`, adjacent main/local settings, then the executable directory. Index selection uses CLI `--index-path` first; without it, the first applicable explicit-config index/root, `SKILL_ROOT` default, adjacent index/root, or executable-directory default wins. A higher-priority root supplies its default index before a lower-priority index setting. `--config PATH` selects one required explicit file and does not load a local overlay beside it. Use `--index-path PATH` for an exact writable database file, especially when the library is read-only. Use only `--index-path` for this selector.

Do not put API credentials in TOML or command arguments. Configure the name of the credential environment variable, then put the key in that environment variable. See the [provider contract](skill-finder-specification/embedding-provider-contract.md).

## Build the first index and verify search

The first local build downloads the model into `models/` beside the selected index. Later builds reuse those files offline. For an upgrade, you can move the existing cache from beside the executable to beside the index. Search can read the old cache while it is still in place.

Run one full initial build with a summary, then inspect the same index using the same executable. A new index receives the default description `Global repository of all skills installed at <actual indexed source root>`; pass `--description TEXT` during `build` or `rebuild` to supply a label suited to your library:

```powershell
& $finder rebuild --summary --description 'Company skills library'
if ($LASTEXITCODE -ne 0) { throw 'Index build did not complete; read the command output and index diagnostics.' }
& $finder stats
if ($LASTEXITCODE -ne 0) { throw 'Index statistics could not be read.' }
$response = & $finder search 'code review' --top-n 3
if ($LASTEXITCODE -ne 0) { throw 'Search could not start; check its configuration and runtime dependencies.' }
$result = $response | ConvertFrom-Json
if ($result.error) { throw $result.error }
$result.results | Format-Table name, file, score
```

Read the returned `file` paths to load the best-fitting skills. Search uses the skill file paths recorded in the index; it does not rediscover skills or download models. `stats` reports the selected database, count, build time/age, index description, warnings and diagnostic location. Omitting `--description` preserves an existing description, including on full rebuild; supplying an empty value clears it. A description-only update does not re-embed skills.

Search options and startup selectors require the explicit `search` command. For JSON input with selectors, use `skill-finder search --index-path PATH`; the JSON request or array supplies its own search fields. With no command and no options, the program defaults to search and reads JSON from redirected stdin.

## Recover from an incomplete setup

Read the error output and follow its reported path, configuration, runtime, permission, model or provider remedy. For indexing issues, inspect the diagnostic location printed by `stats` or the build/rebuild output; per-index logs are under `<index-file>.state/`. Search errors are JSON responses and may be reported even when the process exits successfully.

After correcting the cause, run `build --summary` to incrementally update a compatible index or `rebuild --summary` to recompute it completely. There is no `--force` or `--rebuild` action flag. A supplied `--description` replaces the index description; an empty value clears it, and omission preserves the current value. A description-only change does not re-embed skills. A failed publication preserves the prior usable database; do not delete it as a retry step. A legacy JSON index has a different format and preprocessing contract: retain it and choose a separate SQLite destination for migration.

If the library is read-only, choose a writable `--index-path` or configure `[index].path`. Relative command-line paths resolve from the current working directory; relative configuration paths resolve from the supplying TOML file. Follow the setting or path named in an error before retrying. The [configuration contract](skill-finder-specification/config-contract.md) describes advanced settings and precedence.
