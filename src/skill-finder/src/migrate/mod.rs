//! `skill-finder migrate`: plan and execute moving agent skills into the skills root.
//!
//! SEAM FREEZE. The types in [`plan`] mirror the JSON report schema in
//! `skill-finder-specification/migrate-contract.md` (report_version 1). The function
//! signatures below are the only interface between the CLI package and the migrate core.
//! The migrate core package replaces the stub bodies and may add private items, but it must
//! not change the public names, fields or signatures without agreeing it with the CLI package.

pub mod checklist;
pub mod classify;
pub mod execute;
pub mod paths;
pub mod persist;
pub mod plan;
pub mod plan_build;
pub mod registry;
pub mod report_text;

use crate::settings::Resolved;
use std::path::PathBuf;

pub use plan::{
    AgentPlan, Disposition, FsAction, FsOp, IndexAction, IndexEntry, IndexPlan, MigratePlan,
    MigrateReport, Selection, SelectionMode, SkillClass, SkillPlan, Totals, Warning,
};

/// Parsed `migrate` arguments, with file selectors already resolved to absolute paths.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MigrateRequest {
    /// Agent names, in the order given, already checked for repeats by the CLI.
    pub agents: Vec<String>,
    /// `--regex` pattern, when given.
    pub regex: Option<String>,
    /// `--exclude`: select skills whose names do not match `regex`.
    pub exclude: bool,
    /// `--dry-run` or `--dry-run-json-report`.
    pub dry_run: bool,
    /// `--no-confirm`.
    pub no_confirm: bool,
    /// `--skills-root`.
    pub skills_root: Option<PathBuf>,
    /// `--index-path`.
    pub index_path: Option<PathBuf>,
    /// `--config`.
    pub config: Option<PathBuf>,
    /// Boxes the user unticked in the checklist, as `(skill name, agent name)` pairs.
    /// Empty for non-interactive runs.
    pub unselected: Vec<(String, String)>,
}

/// One checklist box. A unique or identical group has one row that lists every holder;
/// a differing group has one row per holder.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChecklistRow {
    /// Skill name.
    pub name: String,
    /// Agents whose copies this box covers (ticking moves, unticking adds `(name, agent)`
    /// to `MigrateRequest::unselected` for each of them).
    pub agents: Vec<String>,
    /// Name-group class.
    pub class: SkillClass,
    /// Short plain label, for example `identical in claude, codex`.
    pub label: String,
}

/// Rows for the interactive checklist, grouped as the candidates were found and sorted by name.
/// Reads agent folders only; writes nothing.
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

fn bundled_skill(executable_dir: &std::path::Path) -> Option<&std::path::Path> {
    executable_dir
        .parent()
        .filter(|skill| executable_dir.ends_with("scripts") && skill.join("SKILL.md").is_file())
}

fn bootstrap_source(env: &dyn MigrateEnv) -> PathBuf {
    let executable_dir = env.installation_dir();
    bundled_skill(&executable_dir).map_or_else(
        || executable_dir.join("skills").join("skill-finder"),
        std::path::Path::to_path_buf,
    )
}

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
pub fn render_json(plan: &MigratePlan) -> String {
    let mut printed = plan.clone();
    printed.dry_run = true;
    printed.command = printed
        .command
        .replace(" --dry-run", " --dry-run-json-report");
    serde_json::to_string(&printed).unwrap_or_default()
}

/// A failure that stops `migrate` with a message and an exit code.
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
