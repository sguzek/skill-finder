//! `skill-finder migrate`: plan and execute moving agent skills into the skills root.
//!
//! `migrate` collects the skills that agents keep in their own folders into the one skills root
//! that `skill-finder` indexes. It then installs the `skill-finder` bootstrap in each folder it
//! changed. The contract is in the migrate contract and the agent registry contract.
//!
//! The command works in two steps that never mix. `plan` reads the disk and builds one
//! `MigratePlan`. `execute` runs that plan. A dry run stops after the first step, so what it
//! prints is exactly what a real run does. The types in [`plan`] mirror the JSON reports in
//! the migrate contract.
//!
//! This module is the public face of the command. The command-line layer calls these
//! functions and does the questions to the user (checklist, confirmation). Nothing here
//! prompts or prints. Only `execute`, `seed_agents_if_missing` and the `persist` plan file
//! may change the disk.
//!
//! Sub modules:
//! - `registry`: agent names to folders, redirects, discovery and the default seed.
//! - `sources`: validation of explicit `--skill-source` folders.
//! - `classify`: finds candidate skills and their digests.
//! - `plan_build`: builds the plan. `plan`: the plan types.
//! - `checklist`: the rows of the interactive checklist.
//! - `execute`: runs the plan. `persist`: saves the plan file.
//! - `report_text`: text output. `paths`: path helpers.

pub mod checklist;
pub mod classify;
pub mod execute;
pub mod paths;
pub mod persist;
pub mod plan;
pub mod plan_build;
pub mod registry;
pub mod report_text;
mod sources;
pub mod transfer;

use crate::i18n::{msg, t};
use crate::settings::Resolved;
use std::path::PathBuf;

pub use plan::{
    AgentPlan, Disposition, FsAction, FsOp, IndexAction, IndexEntry, IndexPlan, IndexReason,
    MigratePlan, MigrateReport, Note, NoteKind, NoteStatus, Outcome, Selection, SelectionMode,
    SkillClass, SkillPlan, SkillReason, SourcePlan, Totals, Warning,
};

/// Parsed `migrate` arguments, with file selectors already resolved to absolute paths.
///
/// The command-line layer fills it, and the planner only reads it. Keeping it apart from the
/// raw arguments lets the planner be tested without a terminal.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MigrateRequest {
    /// Agent names, in the order given, already checked for repeats by the CLI.
    pub agents: Vec<String>,
    /// User-selected directories in argument order, before path expansion.
    pub skill_sources: Vec<PathBuf>,
    /// `--regex` pattern, when given.
    pub regex: Option<String>,
    /// Optional whole-name wildcard.
    pub wildcard: Option<String>,
    /// Selected destination for replay.
    pub index_name: Option<String>,
    /// `--exclude`: select skills whose names do not match `regex`.
    pub exclude: bool,
    /// `--dry-run` or `--dry-run-json-report`.
    pub dry_run: bool,
    /// `--no-confirm`.
    pub no_confirm: bool,
    /// Answer yes to the rebuild question without prompting.
    pub force_rebuild: bool,
    /// `--skills-root`.
    pub skills_root: Option<PathBuf>,
    /// `--index-path`.
    pub index_path: Option<PathBuf>,
    /// `--config`.
    pub config: Option<PathBuf>,
    /// Boxes the user unticked in the checklist, keyed by skill name and holder.
    /// Empty for non-interactive runs.
    pub unselected: Vec<(String, String)>,
}

/// Exactly one kind of source is allowed: agent names or explicit folders, never both and
/// never neither. The check runs before any configuration is read.
pub(crate) fn validate_selectors(agents: &[String], sources: &[PathBuf]) -> Result<(), String> {
    if agents.is_empty() == sources.is_empty() {
        return Err(t!(msg::MIGRATE_MOD_SELECTOR_REQUIRED));
    }
    Ok(())
}

/// One checklist box. A unique or identical group has one row that lists every holder;
/// a differing group has one row per holder.
///
/// The rows are plain data. The terminal layer draws them and reports the unticked ones back in
/// `MigrateRequest::unselected`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChecklistRow {
    /// Skill name.
    pub name: String,
    /// Agent names or resolved source paths whose copies this box covers. Unticking adds
    /// `(name, holder)` to `MigrateRequest::unselected` for each holder.
    pub agents: Vec<String>,
    /// Name-group class.
    pub class: SkillClass,
    /// Short plain label, for example `identical in claude, codex`.
    pub label: String,
}

/// Rows for the interactive checklist, grouped as the candidates were found and sorted by name.
/// Reads agent folders only; writes nothing.
///
/// It uses the same preparation as `plan`, so the checklist shows what the planner will see.
pub fn checklist_rows(
    request: &MigrateRequest,
    resolved: &Resolved,
    env: &dyn MigrateEnv,
) -> Result<Vec<ChecklistRow>, MigrateError> {
    let prepared = plan_build::prepare(request, resolved, env)?;
    checklist::rows(&prepared)
}

/// Write the default `[agents.home]` seed to the selected configuration file when the section
/// is missing (see the agent registry contract). Called by `build`, `rebuild` and `migrate`
/// before they write. Never writes the local overlay. A write failure is returned as `Err`
/// text; the caller prints it as a warning and continues.
pub fn seed_agents_if_missing(
    resolved: &Resolved,
    explicit_config: Option<&std::path::Path>,
) -> Result<(), String> {
    if !plan_build::needs_seed(resolved, explicit_config) {
        return Ok(());
    }
    registry::write_seed(&plan_build::selected_config(resolved, explicit_config))
}

/// Everything `migrate` reads from the process environment, so tests can supply a disposable one.
///
/// A trait (a set of methods that a type can provide) is used here so that tests never touch the
/// real profile, real environment variables or the real installation folder.
pub trait MigrateEnv {
    /// Value of an environment variable, such as `CODEX_HOME` or `SKILL_ROOT`.
    fn var(&self, name: &str) -> Option<String>;
    /// The user profile folder (`%USERPROFILE%` or `$HOME`).
    fn profile_dir(&self) -> Option<PathBuf>;
    /// The executable's folder.
    fn installation_dir(&self) -> PathBuf;
    /// A unique, filesystem-safe id for temporary folder names and backup folders.
    fn run_id(&self) -> String;
}

/// The folder of the bundled `skill-finder` skill, when the executable runs from its `scripts`
/// folder and the parent holds a `SKILL.md`. `None` for a plain installation.
fn bundled_skill(executable_dir: &std::path::Path) -> Option<&std::path::Path> {
    executable_dir
        .parent()
        .filter(|skill| executable_dir.ends_with("bin") && skill.join("SKILL.md").is_file())
}

/// The folder that the bootstrap is copied from. Inside a skill package that is the package.
/// Otherwise it is `skills/skill-finder` beside the executable.
fn bootstrap_source(env: &dyn MigrateEnv) -> PathBuf {
    let executable_dir = env.installation_dir();
    bundled_skill(&executable_dir).map_or_else(
        || executable_dir.join("skills").join("skill-finder"),
        std::path::Path::to_path_buf,
    )
}

/// The folder for backups of a replaced bootstrap. A package keeps them in its own `.archive`,
/// so a backup never ends up inside a folder that agents read as skills.
fn bootstrap_backups(env: &dyn MigrateEnv) -> PathBuf {
    let executable_dir = env.installation_dir();
    bundled_skill(&executable_dir)
        .and_then(std::path::Path::parent)
        .map_or_else(
            || executable_dir.join("backups"),
            |parent| parent.join(".archive").join("skill-finder-backups"),
        )
}

/// Build the complete plan without writing anything.
///
/// This is the whole of a dry run. The real run calls it too, then `execute`.
///
/// Errors are argument or startup errors described in the contract. `Err` carries the message
/// and the exit code that applies (2 for argument errors, 1 for startup failures).
pub fn plan(
    request: &MigrateRequest,
    resolved: &Resolved,
    env: &dyn MigrateEnv,
) -> Result<MigratePlan, MigrateError> {
    let prepared = plan_build::prepare(request, resolved, env)?;
    plan_build::build(request, resolved, env, &prepared)
}

/// Execute a plan that [`plan`] produced for a real run, and return the outcome.
///
/// It does not plan again. The caller shows the plan, asks for confirmation, and then runs this.
pub fn execute(
    plan: &MigratePlan,
    resolved: &Resolved,
    env: &dyn MigrateEnv,
) -> Result<MigrateReport, MigrateError> {
    execute::run(plan, resolved, env)
}

/// Render the human-readable dry-run text report (stages, grouped by source folder).
pub fn render_text(plan: &MigratePlan) -> String {
    report_text::render_text(plan)
}

/// Render the grouped text output of a real run (one heading per source folder, one line per
/// skill, then totals).
pub fn render_report(plan: &MigratePlan, report: &MigrateReport) -> String {
    report_text::render_report(plan, report)
}

/// Render the JSON dry-run report as one line, without a trailing newline.
///
/// Tools read this form. It is always marked as a dry run, and its `command` field names
/// `--dry-run-json-report` as the user asked.
pub fn render_json(plan: &MigratePlan) -> String {
    let mut printed = plan.clone();
    printed.dry_run = true;
    if let Some(command) = printed.command.strip_suffix(" --dry-run") {
        printed.command = format!("{command} --dry-run-json-report");
    }
    serde_json::to_string(&printed).unwrap_or_default()
}

/// A failure that stops `migrate` with a message and an exit code.
///
/// The exit code travels with the message, so the command-line layer needs no case analysis.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MigrateError {
    /// Process exit code: 1 for startup failures, 2 for argument errors.
    pub exit_code: i32,
    /// Plain, actionable message.
    pub message: String,
}

impl MigrateError {
    /// Create an error with an exit code and a message.
    pub fn new(exit_code: i32, message: impl Into<String>) -> Self {
        Self {
            exit_code,
            message: message.into(),
        }
    }
}
