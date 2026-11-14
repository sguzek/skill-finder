# skill-finder

`skill-finder` is one Rust utility for building and searching a local skills index. Indexing modules live under `src/skill-finder/src/indexing`; the former `src/skill-indexer` source and artifacts remain as legacy reference during consolidation, not as build, runtime, or deployment dependencies.

## Build and quick start

Build the single executable on the operating system and CPU where it will run. The active source is `src/skill-finder`; its `Cargo.lock` pins dependency versions. Windows PowerShell:

```powershell
Push-Location .\src\skill-finder
./build.ps1 build --release
Pop-Location

$finder = '.\src\skill-finder\target\release\skill-finder.exe'
$env:SKILL_ROOT = 'D:\path\to\skills-library'
& $finder rebuild --summary
& $finder search 'code review' --top-n 5
& $finder stats
```

Linux and macOS (with Rust and native C/C++ build tools installed):

```sh
sh src/skill-finder/build.sh build --release --locked
# Equivalent: cd src/skill-finder && cargo build --release --locked
src/skill-finder/target/release/skill-finder --help
sh install.sh --install-root "$HOME/.local/opt/skill-finder" --skills-root "$HOME/skills"
```

The output is `skill-finder.exe` on Windows and `skill-finder` on Linux/macOS. The checked-in binary at `dist/windows-x86_64/skill-finder.exe` is the Windows x64 GNU build; Linux/macOS users generate their own native binary. The locked ONNX dependency supplies Linux GNU x64/ARM64 and Apple Silicon archives; Intel macOS requires a compatible locally supplied ONNX Runtime because that dependency has no Intel macOS download. See [installation and runtime instructions](INSTALL.md) for prerequisites, Windows DLLs, installer options and platform verification limits.

Windows installation uses `./install.ps1 -InstallRoot PATH -SkillsRoot PATH`. Both installers preserve existing configuration unless explicitly replaced, back up replaced files, and leave indexes/model caches intact. The bootstrap defaults to `<installation>/skills/skill-finder`; register that directory with the consuming agent. Initial indexing remains an explicit `build --summary` step.

`build` incrementally creates or refreshes the index, reusing unchanged compatible vectors. `rebuild` recomputes all valid skills and atomically replaces the selected index. A failed rebuild preserves the previous usable index. `search` reads the existing index and never downloads a model or rebuilds it. `stats` reports index counts, build time, encoder, description and diagnostics. `list-model` lists completed models in the one installation cache without network access or inference.

The default database is `<skills root>/skill-finder.index.sqlite`; the default skills root is the executable directory unless configuration or `SKILL_ROOT` selects one. An implicit read may use the previous `<skills root>/skill-index.sqlite` if the new default is absent; an explicit `--index-path` never falls back. A read-only skills library needs a separately writable database, selected with `--index-path PATH` or `index.path`:

```powershell
& $finder rebuild --index-path 'D:\path\to\writable-index\skill-finder.index.sqlite' --summary
& $finder search --index-path 'D:\path\to\writable-index\skill-finder.index.sqlite' 'code review'
```

## Commands and input

The supported commands are `build`, `rebuild`, `search`, `stats`, and `list-model`. Commands require their full names. `rebuild` is already the full rebuild operation; there are no `--force` or `--rebuild` action flags.

When no command and no option are supplied, the utility selects search: `skill-finder "python code review"` searches one quoted phrase, while bare words are separate queries. With redirected stdin and no arguments, it reads one JSON request object or nonempty array. Options require an explicit command, so use `skill-finder search --top-n 5 "python code review"` or `skill-finder search --index-path PATH` when using selectors with JSON stdin. Search emits one JSON line with `results` or an `error` field. The `file` field is the absolute path to a `SKILL.md`.

Examples:

```powershell
# One positional query; each argument in a batch is a separate query.
& $finder search 'Rust testing' 'review Rust code' --top-n 3

# JSON stdin supports per-query settings and is emitted as one JSON response.
'[{"query":"rust-testing","top_n":1},{"query":"review Rust code","top_n":3}]' | & $finder search

# Help is local and exits without loading configuration, reading stdin, or initializing a provider.
& $finder -h
& $finder search -h
```

`--top-n N` accepts 1–100 results per query; the default is `[output].max_results_default`, normally 5. `--debug` adds query-token and match diagnostics without changing ranking, including the selected index's top-level `index-description`. `--summary` applies to `build` and `rebuild`. Build and rebuild also accept `--description TEXT`, `--discovery-depth N`, and repeatable `--exclude-path GLOB`. `--discovery-depth 0` means unlimited. `--skill-root PATH` (alias `--skills-root`) overrides source discovery for `build` and `rebuild` only; use configuration or `SKILL_ROOT` to choose the global source root.

The default description for a new index is `Global repository of all skills installed at <actual indexed source root>`. Supply `--description TEXT` to set or replace it; `--description ''` clears it. When omitted for an existing index, its current description is preserved, including on `rebuild`. A description-only change does not re-embed skills. `stats` reports the index description.

`--index-path PATH` selects one exact SQLite database file for build, rebuild, search and stats. It also accepts `--skill-index`, `--index`, `--output`, and `--out` aliases and equals forms such as `--index-path=PATH`. A selected missing or invalid database fails without falling back. Relative command-line paths resolve from the current directory.

## Configuration and storage

All commands use one resolver and one installation. By default, the executable directory supplies `skill-finder.toml` and optional `skill-finder.local.toml`; the local file overrides matching settings in the main file. `--config PATH` selects one explicit configuration file and does not load a local overlay beside that path. Keep secrets in environment variables, not TOML or command arguments.

For example, an adjacent configuration can select a library and a writable index location:

```toml
[skills]
root = 'D:/path/to/skills-library'

[index]
path = '../index/skill-finder.index.sqlite'
```

Relative `index.path` values resolve from the file that supplies them. Root selection follows explicit `--config` settings, `SKILL_ROOT`, adjacent main/local configuration, then the executable directory. Index selection uses CLI `--index-path` first; otherwise it uses the first applicable explicit-config index/root, `SKILL_ROOT` default, adjacent index/root, or executable-directory default. A higher-priority root supplies its default index before a lower-priority explicit index. `--index-path` selects a database file without changing the source root. `SKILL_ROOT` selects the skills root and its default database, but does not move the model cache. The model cache and its `.lock` acquisition lock are shared by every command at `<executable directory>/models`.

New indexes use one self-contained SQLite database with descriptions, vectors, metadata and full-text search data. The finder opens it read-only. Per-index diagnostics and locks live in a sibling `<index-file>.state/` directory. A version-1 JSON index uses a different preprocessing contract: keep it intact and build SQLite to a distinct destination during migration.

## Search and embedding providers

Search ranks dense embeddings by cosine similarity, with complete skill-name matches taking priority. Describe the intended task with useful context; use a phrase or a sentence or two as appropriate. Only normalized frontmatter descriptions are embedded, rather than skill bodies.

Local builds use the application-owned BGE-small-en-v1.5 encoder (`BAAI/bge-small-en-v1.5`), with the quantized `Qdrant/bge-small-en-v1.5-onnx-Q` export and 384-element vectors. Documents have no prefix; queries use `Represent this sentence for searching relevant passages: `, including the trailing space. The model is acquired on first indexing and reused offline from the shared installation cache. Use `list-model` to inspect completed cached models without downloading or initializing them:

```powershell
& $finder list-model
& $finder build --description 'Team approved skills for Rust development'
```

Local builds reject incompatible configured models, dimensions, query/document prefixes or nonempty role parameters before model lookup or publication. Remove the reported override to use the application defaults; explicit values equal to those defaults remain accepted. Search uses the exact encoder identity and query preparation stored in the selected index, including older non-default indexes.

Existing Ollama, OpenAI-compatible API and batch CLI provider configurations remain supported compatibility interfaces. Configure endpoints and the *name* of an API-key environment variable in `skill-finder.toml`; store the key itself in that environment variable. API mode sends skill text to the configured endpoint. See [the provider contract](skill-finder-specification/embedding-provider-contract.md) and [the example configuration](src/skill-finder/skill-finder.example.toml).

For a host that supplies query embeddings, configure finder provider `external` and use the JSON protocol: send `{"tool":"skill_prepare_query","query":"code review"}`, encode the returned input using the returned model and parameters, then send `skill_search` with the original query, vector, and unchanged `embedding_parameters` identity. Re-prepare when the selected index changes. The host owns its embedding function, API client and credentials; the finder does not ask a reasoning LLM to create vectors. Function definitions are in [interfaces/skill-functions.json](interfaces/skill-functions.json).

An in-process Rust host can use `skill_finder::session::search_with_embedding`; see the [session API](src/skill-finder/src/session.rs).

## Manual installation

Build natively, then use the matching installation script above or copy the executable and required runtime files directly into the application directory. Put `skill-finder.toml` there when configuration is needed. The cache and its `.lock` acquisition lock remain under `<executable directory>/models`. A skills library can be read-only when the index is directed to a writable location. Follow [INSTALL.md](INSTALL.md) for complete platform instructions, manual steps and first-index verification. The placement scripts are noninteractive; no hosted release download is provided.

## Benchmarking

The standalone [encoder benchmark](benchmarks/README.md) compares retrieval encoders against a frozen skill set. It reports ranking quality, repeated query timings, encoding time and effective truncation. It does not change production search.
