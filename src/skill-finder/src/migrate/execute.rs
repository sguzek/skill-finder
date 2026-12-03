//! Execution of a plan: runs exactly the plan's filesystem actions, in order.

use super::plan::*;
use super::{MigrateEnv, MigrateError, classify, paths, plan_build, registry};
use crate::settings::Resolved;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Recursively copy a folder, skipping links.
pub fn copy_dir(source: &Path, dest: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let from = entry.path();
        let to = dest.join(entry.file_name());
        if paths::is_link(&from) {
            continue;
        }
        if entry.file_type()?.is_dir() {
            copy_dir(&from, &to)?;
        } else {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

/// Remove a folder, clearing read-only flags when the first try fails.
pub fn remove_dir(path: &Path) -> std::io::Result<()> {
    if fs::remove_dir_all(path).is_ok() {
        return Ok(());
    }
    clear_readonly(path);
    fs::remove_dir_all(path)
}

fn clear_readonly(path: &Path) {
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let child = entry.path();
        if let Ok(meta) = fs::symlink_metadata(&child) {
            let mut permissions = meta.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            let _ = fs::set_permissions(&child, permissions);
            if meta.is_dir() {
                clear_readonly(&child);
            }
        }
    }
}

struct State<'a> {
    plan: &'a MigratePlan,
    env: &'a dyn MigrateEnv,
    by_source: HashMap<String, usize>,
    tmp_owner: HashMap<String, usize>,
    failed: HashSet<usize>,
    conflicted: HashSet<usize>,
    done: HashSet<usize>,
    notes: BTreeMap<String, String>,
}

fn is_change(d: Disposition) -> bool {
    matches!(
        d,
        Disposition::MoveGlobal | Disposition::MoveScope | Disposition::RemoveDuplicate
    )
}

impl<'a> State<'a> {
    fn new(plan: &'a MigratePlan, env: &'a dyn MigrateEnv) -> Self {
        let by_source = plan
            .skills
            .iter()
            .enumerate()
            .filter(|(_, s)| is_change(s.disposition))
            .map(|(i, s)| (s.source.clone(), i))
            .collect();
        Self {
            plan,
            env,
            by_source,
            tmp_owner: HashMap::new(),
            failed: HashSet::new(),
            conflicted: HashSet::new(),
            done: HashSet::new(),
            notes: BTreeMap::new(),
        }
    }

    fn skill_of(&self, action: &FsAction) -> Option<usize> {
        action
            .source
            .as_ref()
            .and_then(|s| self.by_source.get(s))
            .copied()
    }

    fn blocked(&self, index: usize) -> bool {
        self.failed.contains(&index) || self.conflicted.contains(&index)
    }

    fn apply(&mut self, action: &FsAction) {
        match action.op {
            FsOp::CreateDir => self.create_dir(action),
            FsOp::SeedConfig => self.seed(action),
            FsOp::Copy => self.copy(action),
            FsOp::Verify => self.verify(action),
            FsOp::Rename => self.rename(action),
            FsOp::Remove => self.remove(action),
            FsOp::Backup => self.backup(action),
            FsOp::InstallBootstrap => self.install(action),
        }
    }

    fn create_dir(&mut self, action: &FsAction) {
        let Some(dest) = &action.destination else {
            return;
        };
        if let Err(error) = fs::create_dir_all(dest) {
            self.notes.insert(
                format!("(create folder {dest})"),
                format!("failed: {error}"),
            );
        }
    }

    fn seed(&mut self, action: &FsAction) {
        let Some(dest) = &action.destination else {
            return;
        };
        if let Err(error) = registry::write_seed(Path::new(dest)) {
            self.notes.insert(
                "(configuration seed)".to_owned(),
                format!("failed: {error}"),
            );
        }
    }

    fn copy(&mut self, action: &FsAction) {
        let (Some(index), Some(source), Some(tmp)) =
            (self.skill_of(action), &action.source, &action.destination)
        else {
            return;
        };
        self.tmp_owner.insert(tmp.clone(), index);
        if let Err(error) = copy_dir(Path::new(source), Path::new(tmp)) {
            let _ = remove_dir(Path::new(tmp));
            self.fail(index, &format!("copy failed: {error}"));
        }
    }

    fn fail(&mut self, index: usize, why: &str) {
        self.failed.insert(index);
        let skill = &self.plan.skills[index];
        self.notes.insert(
            format!("{}@{} (reason)", skill.name, skill.agent),
            why.to_owned(),
        );
    }

    fn verify(&mut self, action: &FsAction) {
        let Some(index) = self.skill_of(action) else {
            return;
        };
        if self.blocked(index) {
            return;
        }
        let (Some(source), Some(dest)) = (&action.source, &action.destination) else {
            return;
        };
        let copy = classify::digest_folder(Path::new(dest));
        let original = classify::digest_folder(Path::new(source));
        if copy.is_some() && copy == original && original == action.digest {
            return;
        }
        if self.tmp_owner.contains_key(dest) {
            let _ = remove_dir(Path::new(dest));
        }
        self.fail(index, "the digests do not match");
    }

    fn rename(&mut self, action: &FsAction) {
        let (Some(source), Some(dest)) = (&action.source, &action.destination) else {
            return;
        };
        let Some(index) = self.tmp_owner.get(source).copied() else {
            return;
        };
        if self.blocked(index) {
            return;
        }
        if fs::symlink_metadata(dest).is_ok() {
            let _ = remove_dir(Path::new(source));
            self.conflicted.insert(index);
            return;
        }
        if let Err(error) = fs::rename(source, dest) {
            let _ = remove_dir(Path::new(source));
            self.fail(index, &format!("rename failed: {error}"));
        }
    }

    fn remove(&mut self, action: &FsAction) {
        let Some(source) = &action.source else { return };
        let Some(index) = self.skill_of(action) else {
            if let Err(error) = remove_dir(Path::new(source)) {
                self.notes
                    .insert(format!("(leftover {source})"), format!("failed: {error}"));
            }
            return;
        };
        if self.blocked(index) {
            return;
        }
        match remove_dir(Path::new(source)) {
            Ok(()) => {
                self.done.insert(index);
            }
            Err(error) => self.fail(index, &format!("the source could not be removed: {error}")),
        }
    }

    /// The agent whose skill folder holds the given path, when that agent changed something.
    fn changed_agent(&self, inside: &str) -> Option<&'a AgentPlan> {
        let parent = Path::new(inside).parent()?;
        let agent = self
            .plan
            .agents
            .iter()
            .find(|a| paths::same(Path::new(&a.skill_folder), parent))?;
        let changed = self
            .done
            .iter()
            .any(|i| self.plan.skills[*i].agent == agent.name);
        changed.then_some(agent)
    }

    fn backup(&mut self, action: &FsAction) {
        let (Some(source), Some(dest)) = (&action.source, &action.destination) else {
            return;
        };
        if self.changed_agent(source).is_none() {
            return;
        }
        if let Err(error) = copy_dir(Path::new(source), Path::new(dest)) {
            self.notes
                .insert("(bootstrap backup)".to_owned(), format!("failed: {error}"));
        }
    }

    fn install(&mut self, action: &FsAction) {
        let (Some(source), Some(dest)) = (&action.source, &action.destination) else {
            return;
        };
        if self.changed_agent(dest).is_none() {
            return;
        }
        let tmp = PathBuf::from(dest)
            .with_file_name(format!("skill-finder.installing-{}", self.env.run_id()));
        let result = copy_dir(Path::new(source), &tmp)
            .and_then(|()| {
                if Path::new(dest).exists() {
                    remove_dir(Path::new(dest))
                } else {
                    Ok(())
                }
            })
            .and_then(|()| fs::rename(&tmp, dest));
        if let Err(error) = result {
            let _ = remove_dir(&tmp);
            self.notes
                .insert(format!("(bootstrap {dest})"), format!("failed: {error}"));
        }
    }

    fn outcome(&self, index: usize) -> &'static str {
        let skill = &self.plan.skills[index];
        match skill.disposition {
            Disposition::MoveGlobal | Disposition::MoveScope => self.change_outcome(index, "moved"),
            Disposition::RemoveDuplicate => self.change_outcome(index, "removed duplicate"),
            _ => "skipped",
        }
    }

    fn change_outcome(&self, index: usize, done: &'static str) -> &'static str {
        if self.done.contains(&index) {
            return done;
        }
        if self.conflicted.contains(&index) {
            return "skipped";
        }
        "failed"
    }
}

fn closing_build(plan: &MigratePlan, resolved: &Resolved) -> Result<i32, String> {
    let root = Path::new(&plan.skills_root);
    let index = Path::new(&plan.index_path);
    let copy = plan_build::resolved_for(resolved, root, index);
    let overrides = plan_build::build_overrides(None, root, index);
    crate::maintenance::build(&copy, &overrides, false, false)
}

/// Run the plan. Source folders of failed skills stay in place.
pub fn run(
    plan: &MigratePlan,
    resolved: &Resolved,
    env: &dyn MigrateEnv,
) -> Result<MigrateReport, MigrateError> {
    let needs_install = plan
        .fs_actions
        .iter()
        .any(|a| a.op == FsOp::InstallBootstrap);
    let source = env.installation_dir().join("skills").join("skill-finder");
    if needs_install && !source.is_dir() {
        return Err(MigrateError::new(
            1,
            format!(
                "The bootstrap source {} is missing. Reinstall skill-finder and run migrate again. Nothing was changed.",
                paths::display(&source)
            ),
        ));
    }
    let mut state = State::new(plan, env);
    for action in &plan.fs_actions {
        state.apply(action);
    }
    let mut report = MigrateReport::default();
    let mut totals = Totals::default();
    for (index, skill) in plan.skills.iter().enumerate() {
        let outcome = state.outcome(index);
        match (outcome, skill.disposition) {
            ("moved", Disposition::MoveGlobal) => totals.move_global += 1,
            ("moved", _) => totals.move_scope += 1,
            ("removed duplicate", _) => totals.remove_duplicate += 1,
            _ => totals.not_moved += 1,
        }
        report.outcomes.insert(
            format!("{}@{}", skill.name, skill.agent),
            outcome.to_owned(),
        );
    }
    let notes_failed = state
        .notes
        .iter()
        .any(|(key, value)| key != "(configuration seed)" && value.starts_with("failed"));
    let failed = notes_failed || report.outcomes.values().any(|o| o == "failed");
    let build_failed = finish_build(plan, resolved, &state, &mut report);
    report.outcomes.extend(state.notes);
    report.totals = totals;
    report.exit_code = i32::from(failed || build_failed);
    Ok(report)
}

fn finish_build(
    plan: &MigratePlan,
    resolved: &Resolved,
    state: &State<'_>,
    report: &mut MigrateReport,
) -> bool {
    if state.done.is_empty() {
        return false;
    }
    match closing_build(plan, resolved) {
        Ok(0) => false,
        Ok(code) => {
            report.outcomes.insert(
                "(closing build)".to_owned(),
                format!("failed: exit code {code}"),
            );
            true
        }
        Err(message) => {
            report
                .outcomes
                .insert("(closing build)".to_owned(), format!("failed: {message}"));
            true
        }
    }
}
