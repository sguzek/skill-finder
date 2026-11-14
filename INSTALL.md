# Build and install on Windows, Linux or macOS

The repository supplies noninteractive placement scripts: `install.ps1` for Windows and `install.sh` for Linux/macOS. Build the executable on its target OS/CPU, then install it and explicitly build/verify the index. Keep the installation directory writable for the model cache. A read-only skills library can use an explicitly selected writable index and a separately registered bootstrap skill.

## Platform prerequisites and native outputs

Use a Rust toolchain compatible with the locked dependencies and native C/C++ build tools. Linux also needs the development headers/libraries used by native TLS, including OpenSSL and pkg-config; macOS needs Xcode Command Line Tools. Windows can use the project's GNU build wrapper and matching ONNX Runtime DLLs.

| Platform | Build command from repository root | Output |
| --- | --- | --- |
| Windows | `./src/skill-finder/build.ps1 build --release --locked` | `src/skill-finder/target/release/skill-finder.exe` |
| Linux | `sh src/skill-finder/build.sh build --release --locked` | `src/skill-finder/target/release/skill-finder` |
| macOS | `sh src/skill-finder/build.sh build --release --locked` | `src/skill-finder/target/release/skill-finder` |

Direct Cargo equivalent on every platform: change to `src/skill-finder` and run `cargo build --release --locked`. Build separately for x64 and ARM64 where needed. Renaming a Windows executable does not make it a Unix executable.

The locked non-Windows dependencies enable ONNX Runtime archive acquisition during compilation. Their archive table includes Linux GNU x64/ARM64 and Apple Silicon; it has no Intel macOS archive. Intel macOS and other unsupported archive targets require a compatible locally built ONNX Runtime, selected with `ORT_LIB_PATH` before Cargo runs. This is a separate native dependency build, not a guarantee of support for every target. Native Linux/macOS application builds have not been executed in the Windows validation environment; the shell installers have fixture-based placement checks.

`dist/windows-x86_64/skill-finder.exe` contains the verified Windows x64 GNU executable. The required `onnxruntime.dll` and `onnxruntime_providers_shared.dll` are separate runtime dependencies; they are not bundled in that executable or committed alongside it. Supply the matching runtime directory when installing this artifact. The project-local Windows wrapper copies these DLLs beside a build when they are present in `src/skill-finder/native/`.

## Scripted placement

After a Windows build with matching DLLs beside it:

```powershell
./install.ps1 -InstallRoot 'D:/tools/skill-finder' -SkillsRoot 'D:/skills'
# Or place the checked-in executable using a separately available matching runtime:
./install.ps1 -InstallRoot 'D:/tools/skill-finder' -SkillsRoot 'D:/skills' -ExecutablePath './dist/windows-x86_64/skill-finder.exe' -RuntimeDirectory 'D:/matching-onnx-runtime'
```

After a native Linux/macOS build:

```sh
sh install.sh --install-root "$HOME/.local/opt/skill-finder" --skills-root "$HOME/skills"
finder="$HOME/.local/opt/skill-finder/skill-finder"
"$finder" build --summary
"$finder" stats
"$finder" search 'review Rust code' --top-n 3
```

Both scripts accept an index path, executable path, runtime directory and bootstrap directory. PowerShell uses `-IndexPath`, `-ExecutablePath`, `-RuntimeDirectory`, `-SkillDirectory`; shell uses `--index-path`, `--executable-path`, `--runtime-directory`, `--skill-directory` with absolute paths. The Unix runtime directory is optional for custom shared-library builds; native loader configuration must match that build. The default index is `<skills root>/skill-finder.index.sqlite`. For a read-only library, supply a writable index path.

The bootstrap is placed at `<installation>/skills/skill-finder/SKILL.md` unless overridden. Register that directory through your agent's supported skill mechanism; the scripts do not alter agent profiles. Existing configuration is preserved by default. To replace the main configuration explicitly, pass `-ReplaceConfig` or `--replace-config`; first review/move any `skill-finder.local.toml` overlay. New/replaced configuration selects the requested root/index, recursive discovery depth 0 and five results by default. Replaced files are backed up under `<installation>/backups/<timestamp>/`. No model download or indexing happens during placement; run the installed `build --summary`, `stats`, and a search to finish setup.

Installer checks: `./scripts/test-installers.ps1` exercises the Windows release and DLL placement; `sh scripts/test-installers.sh` exercises Linux/macOS placement branches using shell fixtures. These do not replace native application build/inference checks on each target platform.

## Manual Windows build and placement

From the repository root, build the application from its only active Cargo project. The project wrapper uses the repository's supported local Windows toolchain and runtime files when available:

```powershell
Push-Location .\src\skill-finder
./build.ps1 build --release
Pop-Location
```

The release files are in `src\skill-finder\target\release`. For Windows GNU builds, copy the supported `onnxruntime.dll` and `onnxruntime_providers_shared.dll` beside the executable. Use the DLLs produced/provided with this build; do not substitute unrelated versions.

## Place the executable and configuration

Choose a writable application directory and a readable library. The executable directory is the application/installation root. Copy the executable and runtime DLLs directly into it:

```powershell
$installRoot = 'D:\path\to\skill-finder-install'
$library = 'D:\path\to\skills-library'
New-Item -ItemType Directory -Path $installRoot -Force | Out-Null
Copy-Item '.\src\skill-finder\target\release\skill-finder.exe' $installRoot
Copy-Item '.\src\skill-finder\target\release\onnxruntime.dll' $installRoot
Copy-Item '.\src\skill-finder\target\release\onnxruntime_providers_shared.dll' $installRoot
$finder = Join-Path $installRoot 'skill-finder.exe'
```

If an installation already exists, inspect and preserve its executable, configuration and index before copying files. The executable's directory contains `skill-finder.toml` and optional `skill-finder.local.toml`; the latter overrides matching settings in the main file. For a separate library and a writable index under the application root, create `skill-finder.toml` with:

```toml
[skills]
root = 'D:/path/to/skills-library'

[index]
path = 'index/skill-finder.index.sqlite'
```

The relative `index.path` is resolved from the configuration file's directory. This layout puts the database at `<application root>/index/skill-finder.index.sqlite` and model files at `<executable directory>/models`; the model acquisition lock is stored in that model directory. With no explicit index path, the default is `<skills root>/skill-finder.index.sqlite`.

To select a library for one session instead, set `SKILL_ROOT` to its absolute path. Root selection uses an explicit `--config` root, `SKILL_ROOT`, adjacent main/local settings, then the executable directory. Index selection uses CLI `--index-path` first; without it, the first applicable explicit-config index/root, `SKILL_ROOT` default, adjacent index/root, or executable-directory default wins. A higher-priority root supplies its default index before a lower-priority index setting. `--config PATH` selects one required explicit file and does not load a local overlay beside it. Use `--index-path PATH` for an exact writable database file, especially when the library is read-only. The old `--skill-index`, `--index`, `--output`, and `--out` option names remain aliases.

Do not put API credentials in TOML or command arguments. Configure the name of the credential environment variable, then put the key in that environment variable. See the [provider contract](skill-finder-specification/embedding-provider-contract.md).

## Build the first index and verify search

Local indexing uses the application-owned BGE-small-en-v1.5 encoder with its quantized `Qdrant/bge-small-en-v1.5-onnx-Q` export and 384 dimensions. The first build acquires its model artifacts in `<executable directory>/models`; later builds reuse them offline. Only normalized frontmatter descriptions are embedded, with an empty document prefix. Query preparation uses `Represent this sentence for searching relevant passages: `, including the trailing space. No model selection is needed.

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

Read the returned `file` paths to load the best-fitting skills. Search uses the skill file paths recorded in the index; it does not rediscover skills or download models. `stats` reports the selected database, count, build time/age, encoder, index description, warnings and diagnostic location. Omitting `--description` preserves an existing description, including on full rebuild; supplying an empty value clears it. A description-only update does not re-embed skills. `list-model` inspects completed local model artifacts without a network request:

```powershell
& $finder list-model
```

Search options and startup selectors require the explicit `search` command. For JSON input with selectors, use `skill-finder search --index-path PATH`; the JSON request or array supplies its own search fields. With no command and no options, the program defaults to search and reads JSON from redirected stdin.

## Recover from an incomplete setup

Read the error output and follow its reported path, configuration, runtime, permission, model or provider remedy. For indexing issues, inspect the diagnostic location printed by `stats` or the build/rebuild output; per-index logs are under `<index-file>.state/`. Search errors are JSON responses and may be reported even when the process exits successfully.

After correcting the cause, run `build --summary` to incrementally update a compatible index or `rebuild --summary` to recompute it completely. There is no `--force` or `--rebuild` action flag. A supplied `--description` replaces the index description; an empty value clears it, and omission preserves the current value. A description-only change does not re-embed skills. A failed publication preserves the prior usable database; do not delete it as a retry step. A legacy JSON index has a different format and preprocessing contract: retain it and choose a separate SQLite destination for migration.

If the library is read-only, choose a writable `--index-path` or configure `[index].path`. Local builds reject incompatible model, dimension, prefix or nonempty role-parameter overrides before model lookup or publication; remove the setting named in the error to use the application defaults. Explicit default values remain accepted. Search retains the selected index's stored encoder and query preparation, including older non-default indexes; it needs the matching artifacts or configured provider. Existing API, Ollama, CLI and host-session interfaces remain supported. Relative command-line paths resolve from the invocation directory, while relative configuration paths resolve from the supplying TOML file. The [configuration contract](skill-finder-specification/config-contract.md) describes detailed precedence and setting behavior.
