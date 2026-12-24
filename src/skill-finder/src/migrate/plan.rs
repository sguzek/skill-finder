//! Plan and report types for named-agent and explicit-source migration.
//!
//! `migrate` first builds one `MigratePlan` and only then acts on it. A dry run prints the plan
//! and stops. A real run executes the same plan. Because both paths use one value, the dry run
//! cannot promise something that the real run does not do.
//!
//! The plan is also the public JSON report for external tools. Field names and enum spellings
//! (see `serde` attributes) are therefore part of the contract: within one `report_version`
//! a field is never removed or changed in meaning.
//!
//! This module only holds data and small text conversions. It must not read or write the
//! filesystem. Building the plan is the job of `plan_build`; carrying it out is `execute`.

use crate::i18n::{msg, t};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// The complete plan; a dry run prints it and a real run executes it.
///
/// It is the single source of truth for one `migrate` call: what is selected, what moves where,
/// what is left alone and why, and what the closing index build will do.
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

/// One explicit `--skill-source` folder and its candidate counts (report version 2 only).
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

/// One requested agent: where its skills were looked for, and how many were found.
///
/// The home folder can be moved by a redirect variable, so the plan records which one applied.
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

/// The rule that chose which skills take part, as reported to the user.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Selection {
    /// `all`, `regex` or `regex_exclude`.
    pub mode: SelectionMode,
    /// The pattern, when one was given.
    pub regex: Option<String>,
    /// Positional filter in version 3 reports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wildcard: Option<String>,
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
    /// Include matching names.
    Wildcard,
    /// Exclude matching names.
    WildcardExclude,
}

/// Classification of a name group, found by comparing folder digests across holders.
///
/// The class decides the default destination: global root or per-agent scope folder.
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

/// What the plan does with one candidate. Every candidate gets exactly one disposition.
///
/// The `Skip*` values exist so that a skill that is left in place is still reported with a reason.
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
    /// Skipped: the root holds a different skill of this name. `migrate` never overwrites.
    SkipConflict,
    /// Skipped: link, junction, or a folder that contains one. Its owner manages it.
    SkipLink,
    /// Skipped: plugin-managed. The agent and the plugin own its registration.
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
    pub reason: Option<SkillReason>,
    /// Destination folder, absolute, when the skill moves.
    pub destination: Option<String>,
    /// Owner or link target, when known.
    pub owner: Option<String>,
}

impl SkillPlan {
    /// Checklist and execution key for the holder, named by agent or directory.
    ///
    /// Explicit sources have no agent, so the source folder names the holder instead.
    pub(crate) fn holder(&self) -> &str {
        self.agent
            .as_deref()
            .unwrap_or_else(|| self.source_folder())
    }

    /// The folder that holds the skill folder (the parent of `source`).
    pub(crate) fn source_folder(&self) -> &str {
        std::path::Path::new(&self.source)
            .parent()
            .and_then(std::path::Path::to_str)
            .unwrap_or_default()
    }

    /// The reason as shown to a person; empty when the skill has none.
    pub(crate) fn reason_text(&self) -> String {
        self.reason
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default()
    }

    /// Key that ties a plan entry to its outcome in the run report. The same name can be held
    /// by several agents, so the name alone is not unique.
    pub(crate) fn outcome_key(&self) -> String {
        format!("{}@{}", self.name, self.holder())
    }
}

/// Why the plan treats a skill as it does. The persisted plan keeps one English text per
/// reason; the text shown to a person comes from the catalogue.
///
/// The type is stored as a plain string in JSON (`serde(from, into)`). This keeps the report
/// format simple for tools, while the program can still translate the text on screen.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(from = "String", into = "String")]
pub enum SkillReason {
    /// A reason that is already a finished text.
    Text(String),
    /// Copies of one skill differ in these files.
    Differs(Vec<String>),
}

// The JSON text of a `Differs` reason is this prefix plus the file names. Reading a saved plan
// recognises the prefix to get the typed value back.
const DIFFERS_PREFIX: &str = "differs: ";
const FILE_SEPARATOR: &str = ", ";

/// Reads the persisted text of a reason.
impl From<String> for SkillReason {
    fn from(text: String) -> Self {
        match text.strip_prefix(DIFFERS_PREFIX) {
            Some(files) => Self::Differs(files.split(FILE_SEPARATOR).map(str::to_owned).collect()),
            None => Self::Text(text),
        }
    }
}

/// Writes the persisted text of a reason.
impl From<SkillReason> for String {
    fn from(reason: SkillReason) -> Self {
        match reason {
            SkillReason::Text(text) => text,
            SkillReason::Differs(files) => {
                format!("{DIFFERS_PREFIX}{}", files.join(FILE_SEPARATOR))
            }
        }
    }
}

impl fmt::Display for SkillReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => f.write_str(text),
            Self::Differs(files) => f.write_str(&t!(
                msg::MIGRATE_PLAN_DIFFERS,
                files = files.join(FILE_SEPARATOR)
            )),
        }
    }
}

/// Kind of filesystem action. A skill move is a copy, a verify, a rename and then a remove,
/// so that the source is deleted only after the copy is proven equal.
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

/// One ordered filesystem action. A tool can replay these in `seq` order to check a real run.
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

/// What the closing build does. Moving skills changes the folders that the index describes,
/// so the index is brought up to date after the moves.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IndexAction {
    /// Run an incremental build after the moves.
    IncrementalBuild,
    /// Every skill stayed in place, so the build is skipped.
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
    pub reason: Option<IndexReason>,
    /// Skills the build adds.
    pub add: Vec<IndexEntry>,
    /// Skills the build updates.
    pub update: Vec<IndexEntry>,
    /// Skills the build removes.
    pub remove: Vec<IndexEntry>,
    /// Model identity of the index, or `None` when unknown.
    pub model: Option<String>,
}

/// Why the planned build must recompute the index. The persisted plan keeps one English text per
/// reason; the text shown to a person comes from the catalogue.
///
/// Like `SkillReason`, it is stored as a plain string in JSON.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(from = "String", into = "String")]
pub enum IndexReason {
    /// No index file exists at this path.
    Missing(String),
    /// No index file exists and there is nothing to index.
    NoIndexOrSkills,
    /// The index was made by a different model, so all skills must be embedded again.
    DifferentEncoder,
    /// The index file cannot be used, for the stated finished text.
    Other(String),
}

// These texts are the persisted form. Reading a saved plan matches them exactly, so changing
// one would stop old plan files from being read back as the right variant.
const MISSING_PREFIX: &str = "No index exists at ";
const NO_INDEX_OR_SKILLS_TEXT: &str = "No index exists and there are no skills to index.";
const DIFFERENT_ENCODER_TEXT: &str = "The index was made by a different encoder.";

impl IndexReason {
    /// The reason for a missing index file at `path`.
    pub fn missing(path: &std::path::Path) -> Self {
        Self::Missing(path.display().to_string())
    }
}

/// Reads the persisted text of a reason.
impl From<String> for IndexReason {
    fn from(text: String) -> Self {
        match text.as_str() {
            NO_INDEX_OR_SKILLS_TEXT => Self::NoIndexOrSkills,
            DIFFERENT_ENCODER_TEXT => Self::DifferentEncoder,
            _ => match text
                .strip_prefix(MISSING_PREFIX)
                .and_then(|rest| rest.strip_suffix('.'))
            {
                Some(path) => Self::Missing(path.to_owned()),
                None => Self::Other(text),
            },
        }
    }
}

/// Writes the persisted text of a reason.
impl From<IndexReason> for String {
    fn from(reason: IndexReason) -> Self {
        match reason {
            IndexReason::Missing(path) => format!("{MISSING_PREFIX}{path}."),
            IndexReason::NoIndexOrSkills => NO_INDEX_OR_SKILLS_TEXT.to_owned(),
            IndexReason::DifferentEncoder => DIFFERENT_ENCODER_TEXT.to_owned(),
            IndexReason::Other(text) => text,
        }
    }
}

impl fmt::Display for IndexReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(path) => {
                f.write_str(&t!(msg::MIGRATE_PLAN_INDEX_MISSING, path = path.as_str()))
            }
            Self::NoIndexOrSkills => f.write_str(&t!(msg::MIGRATE_PLAN_INDEX_NO_INDEX_OR_SKILLS)),
            Self::DifferentEncoder => f.write_str(&t!(msg::MIGRATE_PLAN_INDEX_DIFFERENT_ENCODER)),
            Self::Other(text) => f.write_str(text),
        }
    }
}

/// Derive the file state from the report fields so persisted plans render the same text.
///
/// A plan read back from a file has only the report fields, so the state is rebuilt from them.
impl IndexPlan {
    pub(super) fn availability(&self) -> IndexAvailability {
        match &self.reason {
            _ if self.index_missing => IndexAvailability::Missing,
            Some(IndexReason::Missing(_) | IndexReason::NoIndexOrSkills) => {
                IndexAvailability::Missing
            }
            Some(_) if self.model.is_none() && !self.rebuild_first => IndexAvailability::Unusable,
            _ => IndexAvailability::Ready,
        }
    }
}

/// Whether the selected index file can be used as it is, is absent, or is unusable.
pub(super) enum IndexAvailability {
    Ready,
    Missing,
    Unusable,
}

/// A warning in the plan. A warning never stops the run; it tells the user about a risk.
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
    /// Skills that stayed in place.
    pub not_moved: usize,
    /// Index additions.
    pub index_add: usize,
    /// Index updates.
    pub index_update: usize,
    /// Index removals.
    pub index_remove: usize,
}

/// What happened to one skill in a real run. One skill failing does not stop the others.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The skill moved to its destination.
    Moved,
    /// The duplicate copy was removed.
    RemovedDuplicate,
    /// The skill was left in place.
    Skipped,
    /// The move or removal failed.
    Failed,
}

/// What a note in the report is about. Notes carry data, so the report can be
/// translated when it is shown.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum NoteKind {
    /// Creating a destination folder.
    CreateFolder(String),
    /// Writing the default agent seed to the configuration.
    ConfigSeed,
    /// The reason a skill failed; holds the skill's outcome key.
    SkillReason(String),
    /// Removing a source folder that no planned skill owns.
    Leftover(String),
    /// Backing up the replaced bootstrap.
    BootstrapBackup,
    /// Installing the bootstrap in this folder.
    Bootstrap(String),
    /// The closing index build.
    ClosingBuild,
}

/// The result a note reports.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum NoteStatus {
    /// The step failed with this error text.
    Failed(String),
    /// The closing build ended with this nonzero exit code.
    FailedExitCode(i32),
    /// The finished reason text for a failed skill.
    Reason(String),
}

impl NoteStatus {
    /// Whether the note records a failed step. A reason explains a skill outcome and is not one.
    pub fn is_failure(&self) -> bool {
        matches!(self, Self::Failed(_) | Self::FailedExitCode(_))
    }
}

/// One extra line of the real-run report, besides the per-skill outcomes.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Note {
    /// What the note is about.
    pub kind: NoteKind,
    /// What happened.
    pub status: NoteStatus,
}

/// Outcome of a real run. It is the counterpart of the plan: the plan says what should happen
/// and the report says what did happen.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct MigrateReport {
    /// Final outcome of each skill, by name and agent.
    pub outcomes: BTreeMap<String, Outcome>,
    /// Failed steps and failure reasons, one per subject.
    pub notes: Vec<Note>,
    /// Totals of what happened.
    pub totals: Totals,
    /// Exit code: 0 on success, 1 when a skill or the closing build failed.
    pub exit_code: i32,
}
