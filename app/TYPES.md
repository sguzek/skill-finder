# Rust types for the JSON files

The actual Rust definitions are in `src/lib.rs`. A `struct` groups named values. `String` holds text, `bool` holds true or false, `u32` holds a nonnegative whole number, and `f32` holds a vector or similarity number. `Vec<T>` is an array of `T`; `Option<T>` means a value may be absent. Serde's `Serialize` and `Deserialize` turn these types into JSON and back.

| JSON file | Rust type | Why |
| --- | --- | --- |
| Configuration JSON | `Config` containing `SkillsConfig`, `EmbeddingConfig`, and `OutputConfig` | Mirrors the `skills`, `embedding`, and `output` sections. `EmbeddingProvider` is an enum so only `local`, `ollama`, and `api` can be selected. The optional `root` can be inferred later. |
| `skills.json` | `Vec<SkillRecord>` | The file is an array. Each record has the six published fields; `embedding: Vec<f32>` is its numeric vector. |
| `manifest.json` | `Manifest` containing `EmbeddingParameters` and `BTreeMap<String, String>` | The map holds one MD5 string per source path. `DateTime<Utc>` represents the UTC build time. The optional endpoint is omitted for the local provider. |

`SearchResult` is a separate type for responses: it has `score` instead of `embedding`, so vectors are not sent to callers. JSON parsing checks the *shape* of these values; the program must still validate business rules such as `max_results_default` being 1–100, required provider settings, paths, and matching vector lengths. API key **values** belong in environment variables, never in configuration or the manifest.

Example configuration JSON:

```json
{
  "skills": { "root": "D:/my-skills", "discovery_depth": 1 },
  "embedding": { "provider": "local", "model": "all-MiniLM-L6-v2" },
  "output": { "max_results_default": 5 }
}
```

The current project specification names TOML configuration files. This example and the Rust types use JSON because the latest request says the file format was JSON; the configuration filename and loader need to be aligned before the utilities are implemented.
