//! Plan and report types for named-agent and explicit-source migration.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The complete plan; a dry run prints it and a real run executes it.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct MigratePlan {
    /// 1 for named-agent selection, 2 for explicit-source selection.
    pub report_version: u32,
    /// Always true in a printed dry-run report.
    pub dry_run: bool,
    /// The invocation as parsed, with resolved agent names.
    pub command: String,
    /// The command that runs this plan, with `--no-confirm` added.
    pub real_command: String,
    /// Absolute skills root.
    pub skills_root: String,
    /// Absolute index path.
    pub index_path: String,
    /// One entry per requested agent.
    pub agents: Vec<AgentPlan>,
    /// Explicit source folders in the order supplied. Present in version 2 reports.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<SourcePlan>,
    /// How skills were selected.
    pub selection: Selection,
    /// One entry per candidate skill.
    pub skills: Vec<SkillPlan>,
    /// Ordered filesystem actions.
    pub fs_actions: Vec<FsAction>,
    /// The closing build preview.
    pub index: IndexPlan,
    /// Warnings, such as conflicts or leftover temporary folders.
    pub warnings: Vec<Warning>,
    /// Counts per stage.
    pub totals: Totals,
    /// 0 for a plan that has no startup problem.
    pub exit_code: i32,
}

/// One explicit source and its candidate counts.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct SourcePlan {
    /// Resolved physical skills directory.
    pub skill_folder: String,
    /// Candidates found.
    pub candidates: usize,
    /// Candidates selected for a move or duplicate removal.
    pub selected: usize,
    /// Candidates left in place.
    pub skipped: usize,
}

/// One agent's resolved folders and counts.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct AgentPlan {
    /// Agent name.
    pub name: String,
    /// Effective home folder.
    pub home: String,
    /// `<home>/skills`.
    pub skill_folder: String,
    /// Redirect variable in use, or `None`.
    pub redirect_variable: Option<String>,
    /// Whether the skill folder exists and was read.
    pub found: bool,
    /// Candidates found.
    pub candidates: usize,
    /// Candidates selected.
    pub selected: usize,
    /// Candidates not selected or not movable.
    pub skipped: usize,
    /// `<root>/.<agent>`.
    pub scope_folder: String,
}

/// Selection rule in use.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Selection {
    /// `all`, `regex` or `regex_exclude`.
    pub mode: SelectionMode,
    /// The pattern, when one was given.
    pub regex: Option<String>,
    /// Whether the pattern was reversed.
    pub exclude: bool,
}

/// How skills were selected.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionMode {
    /// Every candidate.
    #[default]
    All,
    /// Names that match the pattern.
    Regex,
    /// Names that do not match the pattern.
    RegexExclude,
}

/// Classification of a name group.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillClass {
    /// One agent holds the name.
    Unique,
    /// Several agents hold byte-identical folders.
    Identical,
    /// Several agents hold differing folders.
    Differing,
    /// Not classified (not a candidate).
    #[default]
    None,
}

/// What the plan does with one candidate.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    /// Move to the global root.
    #[default]
    MoveGlobal,
    /// Move to the agent's scope folder.
    MoveScope,
    /// Remove an identical copy after a verified match.
    RemoveDuplicate,
    /// Skipped: the root holds a different skill of this name.
    SkipConflict,
    /// Skipped: link, junction, or a folder that contains one.
    SkipLink,
    /// Skipped: plugin-managed.
    SkipPlugin,
    /// Skipped: invalid skill.
    SkipInvalid,
    /// Skipped: the `skill-finder` bootstrap.
    SkipBootstrap,
    /// Skipped: not selected.
    SkipUnselected,
}

/// One candidate skill and its planned disposition.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct SkillPlan {
    /// Skill name (NFC).
    pub name: String,
    /// Holding agent, when a source was selected by agent.
    pub agent: Option<String>,
    /// Source folder, absolute.
    pub source: String,
    /// Folder digest, when computed.
    pub digest: Option<String>,
    /// Name-group class.
    pub class: SkillClass,
    /// Planned action.
    pub disposition: Disposition,
    /// Short reason, for example `already in the root`.
    pub reason: Option<String>,
    /// Destination folder, absolute, when the skill moves.
    pub destination: Option<String>,
    /// Owner or link target, when known.
    pub owner: Option<String>,
}

impl SkillPlan {
    /// Checklist and execution key for the holder, named by agent or directory.
    pub(crate) fn holder(&self) -> &str {
        self.agent
            .as_deref()
            .unwrap_or_else(|| self.source_folder())
    }

    pub(crate) fn source_folder(&self) -> &str {
        std::path::Path::new(&self.source)
            .parent()
            .and_then(std::path::Path::to_str)
            .unwrap_or_default()
    }

    pub(crate) fn outcome_key(&self) -> String {
        format!("{}@{}", self.name, self.holder())
    }
}

/// Kind of filesystem action.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FsOp {
    /// Create a folder.
    #[default]
    CreateDir,
    /// Copy a skill folder to a temporary name.
    Copy,
    /// Compare digests of copy and source.
    Verify,
    /// Rename the temporary folder to its final name.
    Rename,
    /// Remove a source or duplicate folder.
    Remove,
    /// Install the bootstrap in an agent folder.
    InstallBootstrap,
    /// Back up a replaced folder.
    Backup,
    /// Write the default agent seed to configuration.
    SeedConfig,
}

/// One ordered filesystem action.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct FsAction {
    /// Order in which a real run performs the action, starting at 1.
    pub seq: usize,
    /// Kind of action.
    pub op: FsOp,
    /// Source path, absolute, or `None`.
    pub source: Option<String>,
    /// Destination path, absolute, or `None`.
    pub destination: Option<String>,
    /// Folder digest, or `None`.
    pub digest: Option<String>,
}

/// What the closing build does.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IndexAction {
    /// Run an incremental build after the moves.
    IncrementalBuild,
    /// Nothing moved, so no build runs.
    #[default]
    None,
}

/// One skill the build adds, updates or removes.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct IndexEntry {
    /// Skill name.
    pub name: String,
    /// Scope agent, or `None` for a global skill.
    pub agent: Option<String>,
    /// Absolute `SKILL.md` path with forward slashes.
    pub file: String,
}

/// Preview of the closing build; computed without embedding or any write.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct IndexPlan {
    /// Whether a build runs.
    pub action: IndexAction,
    /// Whether the closing build will create a missing index file.
    pub index_missing: bool,
    /// Whether execution asks to rebuild the readable index before it moves skills.
    pub rebuild_first: bool,
    /// Why the planned build must recompute the index, when applicable.
    pub reason: Option<String>,
    /// Skills the build adds.
    pub add: Vec<IndexEntry>,
    /// Skills the build updates.
    pub update: Vec<IndexEntry>,
    /// Skills the build removes.
    pub remove: Vec<IndexEntry>,
    /// Model identity of the index, or `None` when unknown.
    pub model: Option<String>,
}

/// Derive the file state from the report fields so persisted plans render the same text.
impl IndexPlan {
    pub(super) fn availability(&self) -> IndexAvailability {
        match self.reason.as_deref() {
            _ if self.index_missing => IndexAvailability::Missing,
            Some(NO_INDEX_OR_SKILLS) => IndexAvailability::Missing,
            Some(reason) if reason.starts_with(MISSING_INDEX_PREFIX) => IndexAvailability::Missing,
            Some(_) if self.model.is_none() && !self.rebuild_first => IndexAvailability::Unusable,
            _ => IndexAvailability::Ready,
        }
    }
}

pub(super) enum IndexAvailability {
    Ready,
    Missing,
    Unusable,
}

const MISSING_INDEX_PREFIX: &str = "No index exists at ";
pub(crate) const NO_INDEX_OR_SKILLS: &str = "No index exists and there are no skills to index.";
pub(crate) const DIFFERENT_ENCODER: &str = "The index was made by a different encoder.";

pub(crate) fn missing_index_reason(path: &std::path::Path) -> String {
    format!("{MISSING_INDEX_PREFIX}{}.", path.display())
}

/// A warning in the plan.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Warning {
    /// Stable code, for example `conflict`.
    pub code: String,
    /// Plain message.
    pub message: String,
    /// Skill the warning is about, or `None`.
    pub skill: Option<String>,
    /// Agent the warning is about, or `None`.
    pub agent: Option<String>,
}

/// Counts per stage.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Totals {
    /// Skills moved to the global root.
    pub move_global: usize,
    /// Skills moved to agent scopes.
    pub move_scope: usize,
    /// Duplicate copies removed.
    pub remove_duplicate: usize,
    /// Skills not moved.
    pub not_moved: usize,
    /// Index additions.
    pub index_add: usize,
    /// Index updates.
    pub index_update: usize,
    /// Index removals.
    pub index_remove: usize,
}

/// Outcome of a real run.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct MigrateReport {
    /// Final outcome of each skill, by name and agent: `moved`, `removed duplicate`,
    /// `skipped` or `failed`.
    pub outcomes: BTreeMap<String, String>,
    /// Totals of what happened.
    pub totals: Totals,
    /// Exit code: 0 on success, 1 when a skill or the closing build failed.
    pub exit_code: i32,
}
