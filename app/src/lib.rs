//! JSON-facing types for the skill index workbench.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Settings read from a JSON configuration file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub skills: SkillsConfig,
    pub embedding: EmbeddingConfig,
    pub output: OutputConfig,
}

/// Skill discovery settings. An absent root is inferred after JSON is loaded.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillsConfig {
    pub root: Option<PathBuf>,
    pub exclude_paths: Vec<String>,
    pub discovery_depth: u32,
    pub include_dirs: Vec<String>,
}

impl Default for SkillsConfig {
    fn default() -> Self {
        Self {
            root: None,
            exclude_paths: vec![
                ".archive".into(),
                ".system".into(),
                ".git".into(),
                ".obsidian".into(),
                ".index".into(),
            ],
            discovery_depth: 1,
            include_dirs: Vec::new(),
        }
    }
}

/// A known embedding provider; unknown JSON strings are rejected by Serde.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EmbeddingProvider {
    Local,
    Ollama,
    Api,
}

/// Non-secret embedding settings. `api_key_env` is a variable name, never a key.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EmbeddingConfig {
    pub provider: EmbeddingProvider,
    pub model: String,
    pub ollama_url: String,
    pub ollama_model: Option<String>,
    pub api_url: Option<String>,
    pub api_key_env: Option<String>,
}

impl Default for EmbeddingConfig {
    fn default() -> Self {
        Self {
            provider: EmbeddingProvider::Local,
            model: "all-MiniLM-L6-v2".into(),
            ollama_url: "http://localhost:11434".into(),
            ollama_model: None,
            api_url: None,
            api_key_env: None,
        }
    }
}

/// Finder settings; validate the 1–100 range after deserialization.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputConfig {
    pub max_results_default: u8,
}

impl Default for OutputConfig {
    fn default() -> Self {
        Self {
            max_results_default: 5,
        }
    }
}

/// One object in the published `skills.json` array.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillRecord {
    pub name: String,
    pub description: String,
    pub file: String,
    pub embedding: Vec<f32>,
    pub nested: bool,
    pub duplicate: bool,
}

/// The non-secret identity of the vectors stored in the index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbeddingParameters {
    pub provider: EmbeddingProvider,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    pub preprocessing_version: u32,
}

/// The complete published `manifest.json` object.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub schema_version: u32,
    pub embedding_parameters: EmbeddingParameters,
    pub built_at: DateTime<Utc>,
    pub skill_count: usize,
    pub skills_md5: String,
    pub file_md5: BTreeMap<String, String>,
}

/// A search response record, assembled at query time rather than published.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub name: String,
    pub description: String,
    pub file: String,
    pub score: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_skill_uses_exact_json_field_names() {
        // The JSON exchange format must have only the six contracted fields.
        let value = serde_json::to_value(SkillRecord {
            name: "review".into(),
            description: "Reviews code".into(),
            file: "review/SKILL.md".into(),
            embedding: vec![0.5],
            nested: false,
            duplicate: false,
        })
        .unwrap();
        assert_eq!(value.as_object().unwrap().len(), 6);
        assert_eq!(value["file"], "review/SKILL.md");
    }

    #[test]
    fn json_config_rejects_unknown_provider() {
        // An invalid provider must not silently become the local provider.
        assert!(serde_json::from_str::<Config>(r#"{"embedding":{"provider":"other"}}"#).is_err());
    }

    #[test]
    fn local_embedding_identity_omits_endpoint() {
        // The local provider has no endpoint key in published JSON.
        let value = serde_json::to_value(EmbeddingParameters {
            provider: EmbeddingProvider::Local,
            model: "all-MiniLM-L6-v2".into(),
            endpoint: None,
            preprocessing_version: 1,
        })
        .unwrap();
        assert!(value.get("endpoint").is_none());
    }
}
