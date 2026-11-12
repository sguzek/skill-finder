# skill-finder

The Rust indexer is in `src/skill-indexer`; the independent Rust finder is in `src/skill-finder`. They communicate through a self-contained JSON index file containing encoder metadata and skill records.

From the indexer directory:

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
.\target\release\skill-indexer.exe --help
.\target\release\skill-indexer.exe validate --skills-root D:\path\to\skills
.\target\release\skill-indexer.exe rebuild --skills-root D:\path\to\skills
.\target\release\skill-indexer.exe status --skills-root D:\path\to\skills
```

On this machine, `build.ps1` uses the portable GNU compiler under the ignored project `temp/toolchain/w64devkit` folder and Rust's bundled linker libraries. Run `./build.ps1 test`, `./build.ps1 clippy --all-targets -- -D warnings`, or `./build.ps1 build --release`. It does not change the system PATH or Rust defaults. A normal Rust installation with native build tools can use Cargo directly.

Windows GNU builds load ONNX Runtime dynamically. This checkout's wrapper uses the installed Python ONNX Runtime DLLs copied to ignored `src/skill-indexer/native/` and places them beside built executables. When deploying a GNU build, keep these DLLs beside the executable or set `ORT_DYLIB_PATH` to a compatible ONNX Runtime library. Missing libraries produce an explicit dependency error. Other targets use FastEmbed's native runtime acquisition.

Copy `skill-indexer.example.toml` beside the executable as `skill-indexer.toml` when configuring embedding providers. `SKILLS_ROOT` or `--skills-root` can select the repository. Local embeddings acquire an ONNX model on first rebuild; Ollama and API modes use their configured services. API mode sends skill text to that service. Keep API keys in the named environment variable.

Choose an index filename with `rebuild --output PATH` (`--out` also works). The default is `{skills_root}/.index/data/index.json`. `status` and `validate` accept the same option; relative paths resolve from the current directory. Each index file contains its schema, encoder identity, build metadata, source hashes and skill vectors. No companion manifest is written. Each file has its own `<index-file>.state` directory for diagnostics, locks and adapter temporary files. The model cache stays shared at `{skills_root}/.index/models` and has a separate acquisition lock. Existing valid schema-2 pairs remain readable for default-location migration and are preserved when a rebuild publishes schema 3.

```powershell
.\target\release\skill-indexer.exe rebuild --model BAAI/bge-base-en-v1.5 --rebuild --output .\indices\base.json
.\target\release\skill-indexer.exe rebuild --model BAAI/bge-small-en-v1.5 --rebuild --output .\indices\small.json
.\target\release\skill-indexer.exe status --output .\indices\base.json
```

Add `--summary` to a rebuild for provider/model, vector length, attempted and reused skill counts, and minimum/maximum/average embedding time per skill in milliseconds:

```powershell
.\target\release\skill-indexer.exe rebuild --summary
# Unique option prefixes work too:
.\target\release\skill-indexer.exe rebuild --sum
```

Times are batch-amortized: each batch's elapsed embedding time, including initialization and retry waits, is divided among its inputs. Reused skills are excluded. If all skills are reused, the summary reports their count and vector length, zero attempts, and `n/a` timing. API mode also reports finally failed skills, distinct retried skills, and extra retry requests, including retries that succeeded. A failed rebuild still reports its measurements. The [command specification](skill-finder-specification/skill-indexer-commands.md#detailed-rebuild-summary) defines the measurement boundaries.

Long options accept unique prefixes; ambiguous `--s` is rejected because it matches both `--skills-root` and `--summary`. Use a longer prefix or the full option name. `--summary` applies only to `rebuild`; omit it to retain the normal phase output.

Select a local encoder for one invocation with `rebuild --model NAME --rebuild` (or `--mod`). Cached names and supported aliases are checked first; an uncached exact Hugging Face repository ID or unambiguous model name is resolved and downloaded when it has compatible ONNX embedding artifacts. Use `skill-indexer --model '?'` (or `--mod '?'`) to list completed cached models without downloads or indexing; `rebuild --model '?'` also remains supported. The listing prints `model location: {absolute models root}` once, followed by each canonical model ID and six indented fields: size in decimal MB (two decimal places), number of parameters, precision, output dimensions, maximum tokens, and pooling. Parameter counts describe stored dense ONNX initializer values, not original trainable parameters; optimized or quantized exports can differ. Precision comes from stored ONNX tensor types. Token limits are labeled `(metadata)` and do not prove runtime capacity; unavailable or unsupported metadata is shown as `unknown`. Listing reads local artifacts without initializing the runtime. Size includes the ONNX file and distinct declared external weights, excluding tokenizer/configuration files and duplicate cache copies. An optional `--skills-root PATH` may appear before or after the standalone selector. Standalone `--model` accepts only `?`; selecting an encoder requires `rebuild`. The force flag is required unless the resolved encoder and settings match an existing valid index. Every normal rebuild starts with `using: ...`; resolution and download progress follow on stdout.

Use a repository identifier such as `BAAI/bge-base-en-v1.5`, using the `owner/model` portion of a Hugging Face URL. Short names must match exactly and unambiguously. For example: `skill-indexer rebuild --model BAAI/bge-base-en-v1.5 --rebuild`. Newly downloaded generic exports use clean portable folders such as `.index/models/BAAI_bge-base-en-v1.5`; an occupied source folder gets a deterministic revision discriminator. Human output uses the recorded repository name, with a discriminator for duplicate names. Immutable descriptor and index identities remain independent of that display name. Existing `hf-...` cache folders remain usable offline without migration. When multiple cached revisions match a name, select the exact cache folder or displayed discriminator.

Import a local file with `rebuild --model './model.onnx' --rebuild`. Beside the ONNX file, supply `tokenizer.json`, `config.json`, `special_tokens_map.json`, and `tokenizer_config.json`. Known registry encoders can infer pooling and query preparation from `config.json`'s `_name_or_path`; otherwise supply sentence-transformers `1_Pooling/config.json` with exactly one supported CLS or mean pooling mode. For explicit pooling, quantization, prefixes, or external initializers, place `model-bundle.json` beside the ONNX file:

```json
{
  "pooling": "mean",
  "quantization": "none",
  "query_prefix": "",
  "additional_files": []
}
```

Use `pooling: "cls"` or `"mean"`, and `quantization: "none"`, `"static"`, or `"dynamic"` according to the actual export. `query_prefix` defaults to empty in an explicit descriptor; set any encoder-recommended query instruction. `additional_files` names ONNX external initializer files relative to the bundle. Optional `output_key` accepts `last_hidden_state`, `sentence_embedding`, or `token_embeddings`; omit it for automatic output selection. Identity, aliases, artifact filename, checksums and fingerprint are generated during import. The source files stay unchanged; the managed copy under `.index/models` contains everything the finder needs. The finder reads the bundle model identity and embedding settings directly from the selected index. An explicit selection does not rewrite either utility's configuration.

Set `$env:SKILL_INDEXER_DEBUG='1'` to print debug diagnostics at critical phases. Disable it with `Remove-Item Env:SKILL_INDEXER_DEBUG`. Diagnostic output excludes skill text and API keys; timestamped warnings and errors are written to `<index-file>.state/index.log`.

See [implementation tasks](src/skill-indexer/IMPLEMENTATION.md) and the [specification index](skill-finder-specification/skill-indexer-specification-index.md).

Build and test the finder from `src/skill-finder` using the same Cargo commands or `./build.ps1 test`, `./build.ps1 clippy --all-targets -- -D warnings`, and `./build.ps1 build --release`. Its GNU build uses the ignored `native/` directory beside its manifest for the ONNX Runtime DLLs, with the same deployment requirements as the indexer.

Both binaries read `skill-indexer.toml` and the ignored `skill-indexer.local.toml` beside their executables. The finder also honors `SKILLS_ROOT`. It obtains its model and vector-affecting settings from the selected index, so a stale model setting in the shared configuration does not cause a mismatch. Configuration supplies roots, result defaults, transport credentials and the external-session choice. Session mode accepts a host-produced query vector matching that index. `[output].max_results_default` defaults to five. An ignored local configuration beside this checkout's release finder selects the global skills root.

Select a self-contained index file with `--index PATH`; the default is `{skills_root}/.index/data/index.json`. Relative paths resolve from the current directory. This startup option also applies when the query arrives on stdin:

```powershell
.\src\skill-finder\target\release\skill-finder.exe --index .\indices\base.json "code review" --debug
'{"query":"code review","top_n":3}' | .\src\skill-finder\target\release\skill-finder.exe --index .\indices\small.json
```

Copying one index file requires no manifest. Its encoder files must still be available in the shared model cache, or its configured embedding service/session function must be accessible. An explicitly missing or invalid index produces an error and never falls back to the default.

From the repository root, send one JSON request:

```powershell
'{"query":"Rust test driven development","top_n":3}' |
    .\src\skill-finder\target\release\skill-finder.exe
```

An interactive terminal can run the query directly. The explicit `search` keyword is also supported:

```powershell
.\src\skill-finder\target\release\skill-finder.exe "Rust test driven development" --top-n 3
```

Redirected stdin always takes precedence over command arguments. Successful searches return `{"results":[...]}`, containing `{name, description, file, score}` records. Each `file` is the full absolute path to the skill's `SKILL.md`. Errors return `{"error":"message"}`. Each invocation writes exactly one JSON line and nothing on stderr. Handled request errors exit zero; invalid startup settings exit one.

Use `--debug` to include the original query, query tokens, and tokens for each returned match:

```powershell
.\src\skill-finder\target\release\skill-finder.exe "code review" --debug --top-n 3
# Equivalent JSON input: {"query":"code review","debug":true,"top_n":3}
```

Debug successes enrich the wrapper with `query`, `query-tokens`, and `tokenization`, and add `tokens` to each result. Local mode exposes actual model subword and special tokens; remote mode labels its whitespace-token fallback as `normalized-words`. Result tokens come from the exact prepared embedding text saved in the index, not from rereading source files. Token order is preserved; ranking remains cosine similarity without a separate word-order penalty. New self-contained indexes use schema version 3. The default location can still read a valid schema-2 pair until migration; version-1 indexes require rebuilding.

The finder validates schema, record counts, embedding settings and vectors before searching. Legacy pairs additionally require their matching checksum. It reads cached ONNX/tokenizer files directly and never downloads a model, changes index files, or writes indexer logs. Run `skill-indexer rebuild` first when the index or local model is missing. See [finder implementation tasks](src/skill-finder/IMPLEMENTATION.md).

Compare local retrieval encoders using the standalone [encoder benchmark](benchmarks/README.md). It freezes the published skill text and evaluates a default three-model suite or an expanded suite of 15 encoders with 768/1024 output dimensions. Reports include ranking quality, repeated query timings, encoding time, and effective truncation under ignored project `temp/`. It does not change production search.

The baseline encoder is **BGE-small v1.5**, producing 384-element vectors. The local alias `BAAI/bge-small-en-v1.5` selects the quantized Qdrant ONNX export used by the benchmark. Its query prefix is applied automatically; documents use an empty prefix. The [informational benchmark appendix](skill-finder-specification/encoder-benchmark-information.md) contains all 17 results, timings, and measurement explanations.

For provider-neutral indexing choose `provider = "api"` with `model`, a complete `api_url`, and `api_key_env` holding the **environment-variable name** for the key. The endpoint accepts the OpenAI-compatible embeddings envelope. Optional `dimensions`, `document_parameters`, and `query_parameters` describe encoder settings; `batch_size` controls changed-document batches. Endpoints with another format can use `provider = "cli"` with a native `cli_program` and literal `cli_args`. The [provider contract](skill-finder-specification/embedding-provider-contract.md) defines its batch stdin/stdout JSON, failure handling, and timeout. No key belongs in TOML or command arguments. Both options have examples in the indexer's example TOML.

For a cloud agent or CLI session, set the finder's `[embedding]` provider to `"external"`. The host registers the provider-neutral [function definitions](interfaces/skill-functions.json) and maps each function name into the finder's `tool` field:

1. Send `{"tool":"skill_prepare_query","query":"code review","top_n":3}`.
2. Call the host's embedding function with the returned `input`, `model`, `dimensions`, and query-role `parameters`. Obtain a real encoder vector.
3. Send `{"tool":"skill_search","query":"code review","top_n":3,"embedding":[...],"embedding_parameters":{...}}`, echoing the identity from preparation unchanged.
4. Give the returned skill names and absolute file paths to the agent so it can read the skill.

Only the index and query vectors need compatible embedding spaces. The consuming agent can use any reasoning LLM. The finder needs no indexer credentials or model files in external mode. The host owns its embedding function, API client, credentials, and endpoint mapping. Function registration and calls run in that host; the finder does not make an LLM request to obtain numbers. Preparation must be repeated if the index changes to a different embedding identity.

An in-process Rust host can call the finder library directly:

```rust,ignore
let results = skill_finder::session::search_with_embedding(
    skills_root, "code review", 3,
    |request| host_embed(&request.model, &request.input,
                        request.dimensions, &request.parameters),
)?;
```

The callback runs once for a nonempty validated index. It receives the exact prepared query and the complete embedding identity. The result keeps the existing `{name, description, file, score}` fields.
