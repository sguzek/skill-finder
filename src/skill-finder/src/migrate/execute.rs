//! Execution of a plan: runs exactly the plan's filesystem actions, in order.

use super::plan::*;
use super::{MigrateEnv, MigrateError, classify, paths, plan_build, registry};
use crate::i18n::{msg, t};
use crate::settings::Resolved;
use std::collections::{HashMap, HashSet};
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
    notes: Vec<Note>,
}

/// True when the copy and the original both have the expected digest.
fn copy_verified(source: &str, dest: &str, expected: &Option<String>) -> bool {
    let copy = classify::digest_folder(Path::new(dest));
    let original = classify::digest_folder(Path::new(source));
    copy.is_some() && copy == original && original == *expected
}

/// Removes a copy folder that this run created and that failed verification.
fn discard_failed_copy(owners: &HashMap<String, usize>, dest: &str) {
    if owners.contains_key(dest) {
        let _ = remove_dir(Path::new(dest));
    }
}

/// Copies the bootstrap to a temporary folder, clears the destination and renames the copy into place.
fn replace_with_copy(source: &str, tmp: &Path, dest: &str) -> std::io::Result<()> {
    copy_dir(Path::new(source), tmp)?;
    clear_destination(dest)?;
    fs::rename(tmp, dest)
}

/// Removes an existing destination folder. A missing destination is not an error.
fn clear_destination(dest: &str) -> std::io::Result<()> {
    if Path::new(dest).exists() {
        return remove_dir(Path::new(dest));
    }
    Ok(())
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
            notes: Vec::new(),
        }
    }

    fn skill_of(&self, action: &FsAction) -> Option<usize> {
        action
            .source
            .as_ref()
            .and_then(|s| self.by_source.get(s))
            .copied()
    }

    /// Records a note; a later note about the same subject replaces the earlier one.
    fn note(&mut self, kind: NoteKind, status: NoteStatus) {
        record_note(&mut self.notes, Note { kind, status });
    }

    fn blocked(&self, index: usize) -> bool {
        self.failed.contains(&index) || self.conflicted.contains(&index)
    }

    fn apply(&mut self, action: &FsAction) {
        // Flat dispatch: one arm per kind of file action, each arm a single call, so it is not split.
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
            self.note(
                NoteKind::CreateFolder(dest.clone()),
                NoteStatus::Failed(error.to_string()),
            );
        }
    }

    fn seed(&mut self, action: &FsAction) {
        let Some(dest) = &action.destination else {
            return;
        };
        if let Err(error) = registry::write_seed(Path::new(dest)) {
            self.note(NoteKind::ConfigSeed, NoteStatus::Failed(error.to_string()));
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
            self.fail(
                index,
                &t!(msg::MIGRATE_EXECUTE_COPY_FAILED, error = error.to_string()),
            );
        }
    }

    fn fail(&mut self, index: usize, why: &str) {
        self.failed.insert(index);
        let key = self.plan.skills[index].outcome_key();
        self.note(
            NoteKind::SkillReason(key),
            NoteStatus::Reason(why.to_owned()),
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
        if copy_verified(source, dest, &action.digest) {
            return;
        }
        discard_failed_copy(&self.tmp_owner, dest);
        self.fail(index, &t!(msg::MIGRATE_EXECUTE_DIGEST_MISMATCH));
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
        self.move_copy(index, source, dest);
    }

    /// Moves a verified copy into place. An existing destination makes the skill a conflict.
    fn move_copy(&mut self, index: usize, source: &str, dest: &str) {
        if fs::symlink_metadata(dest).is_ok() {
            let _ = remove_dir(Path::new(source));
            self.conflicted.insert(index);
            return;
        }
        if let Err(error) = fs::rename(source, dest) {
            let _ = remove_dir(Path::new(source));
            self.fail(
                index,
                &t!(
                    msg::MIGRATE_EXECUTE_RENAME_FAILED,
                    error = error.to_string()
                ),
            );
        }
    }

    fn remove(&mut self, action: &FsAction) {
        let Some(source) = &action.source else { return };
        let Some(index) = self.skill_of(action) else {
            self.remove_leftover(source);
            return;
        };
        if self.blocked(index) {
            return;
        }
        match remove_dir(Path::new(source)) {
            Ok(()) => {
                self.done.insert(index);
            }
            Err(error) => self.fail(
                index,
                &t!(
                    msg::MIGRATE_EXECUTE_REMOVE_FAILED,
                    error = error.to_string()
                ),
            ),
        }
    }

    /// Removes a source folder that no planned skill owns. A failure is noted, not counted.
    fn remove_leftover(&mut self, source: &str) {
        if let Err(error) = remove_dir(Path::new(source)) {
            self.note(
                NoteKind::Leftover(source.to_owned()),
                NoteStatus::Failed(error.to_string()),
            );
        }
    }

    /// Whether a completed move or removal came from the bootstrap's source folder.
    fn changed_source(&self, bootstrap: &str) -> bool {
        Path::new(bootstrap).parent().is_some_and(|parent| {
            self.done.iter().any(|index| {
                paths::same(Path::new(self.plan.skills[*index].source_folder()), parent)
            })
        })
    }

    fn backup(&mut self, action: &FsAction) {
        let (Some(source), Some(dest)) = (&action.source, &action.destination) else {
            return;
        };
        if !self.changed_source(source) {
            return;
        }
        if let Err(error) = copy_dir(Path::new(source), Path::new(dest)) {
            self.note(
                NoteKind::BootstrapBackup,
                NoteStatus::Failed(error.to_string()),
            );
        }
    }

    fn install(&mut self, action: &FsAction) {
        let (Some(source), Some(dest)) = (&action.source, &action.destination) else {
            return;
        };
        if !self.changed_source(dest) {
            return;
        }
        let tmp = PathBuf::from(dest)
            .with_file_name(format!("skill-finder.installing-{}", self.env.run_id()));
        if let Err(error) = replace_with_copy(source, &tmp, dest) {
            let _ = remove_dir(&tmp);
            self.note(
                NoteKind::Bootstrap(dest.clone()),
                NoteStatus::Failed(error.to_string()),
            );
        }
    }

    fn outcome(&self, index: usize) -> Outcome {
        let skill = &self.plan.skills[index];
        match skill.disposition {
            Disposition::MoveGlobal | Disposition::MoveScope => {
                self.change_outcome(index, Outcome::Moved)
            }
            Disposition::RemoveDuplicate => self.change_outcome(index, Outcome::RemovedDuplicate),
            _ => Outcome::Skipped,
        }
    }

    fn change_outcome(&self, index: usize, done: Outcome) -> Outcome {
        if self.done.contains(&index) {
            return done;
        }
        if self.conflicted.contains(&index) {
            return Outcome::Skipped;
        }
        Outcome::Failed
    }
}

fn record_note(notes: &mut Vec<Note>, note: Note) {
    match notes.iter_mut().find(|existing| existing.kind == note.kind) {
        Some(slot) => *slot = note,
        None => notes.push(note),
    }
}

fn closing_build(plan: &MigratePlan, resolved: &Resolved) -> Result<i32, String> {
    let root = Path::new(&plan.skills_root);
    let index = Path::new(&plan.index_path);
    let copy = plan_build::resolved_for(resolved, root, index);
    let overrides = plan_build::build_overrides(None, root, index);
    crate::maintenance::build(&copy, &overrides, false)
}

/// Run the plan. Source folders of failed skills stay in place.
pub fn run(
    plan: &MigratePlan,
    resolved: &Resolved,
    env: &dyn MigrateEnv,
) -> Result<MigrateReport, MigrateError> {
    check_bootstrap_source(plan, env)?;
    rebuild_before_moves(plan, resolved)?;
    let mut state = State::new(plan, env);
    for action in &plan.fs_actions {
        state.apply(action);
    }
    let mut report = MigrateReport::default();
    let totals = tally_outcomes(plan, &state, &mut report);
    let failed = any_failed(&state, &report);
    let build_failed = finish_build(plan, resolved, &state, &mut report);
    report.notes.extend(state.notes);
    report.totals = totals;
    report.exit_code = i32::from(failed || build_failed);
    Ok(report)
}

fn rebuild_before_moves(plan: &MigratePlan, resolved: &Resolved) -> Result<(), MigrateError> {
    if !plan.index.rebuild_first {
        return Ok(());
    }
    let root = Path::new(&plan.skills_root);
    let index = Path::new(&plan.index_path);
    let copy = plan_build::resolved_for(resolved, root, index);
    match crate::maintenance::rebuild(&copy, None, false) {
        Ok(0) => Ok(()),
        Ok(_) => Err(MigrateError::new(
            1,
            t!(msg::MIGRATE_EXECUTE_REBUILD_FAILED),
        )),
        Err(message) => Err(MigrateError::new(1, message)),
    }
}

/// Fails before any change when the plan installs the bootstrap but its source folder is missing.
fn check_bootstrap_source(plan: &MigratePlan, env: &dyn MigrateEnv) -> Result<(), MigrateError> {
    let needs_install = plan
        .fs_actions
        .iter()
        .any(|a| a.op == FsOp::InstallBootstrap);
    let source = super::bootstrap_source(env);
    if needs_install && !source.is_dir() {
        return Err(MigrateError::new(
            1,
            t!(
                msg::MIGRATE_EXECUTE_BOOTSTRAP_MISSING,
                path = paths::display(&source)
            ),
        ));
    }
    Ok(())
}

/// Records the outcome of every skill in the report and returns the totals.
fn tally_outcomes(plan: &MigratePlan, state: &State<'_>, report: &mut MigrateReport) -> Totals {
    let mut totals = Totals::default();
    for (index, skill) in plan.skills.iter().enumerate() {
        let outcome = state.outcome(index);
        match (outcome, skill.disposition) {
            (Outcome::Moved, Disposition::MoveGlobal) => totals.move_global += 1,
            (Outcome::Moved, _) => totals.move_scope += 1,
            (Outcome::RemovedDuplicate, _) => totals.remove_duplicate += 1,
            _ => totals.not_moved += 1,
        }
        report.outcomes.insert(skill.outcome_key(), outcome);
    }
    totals
}

/// True when a note other than the seed note failed, or when a skill outcome failed.
fn any_failed(state: &State<'_>, report: &MigrateReport) -> bool {
    let notes_failed = state
        .notes
        .iter()
        .any(|note| note.kind != NoteKind::ConfigSeed && note.status.is_failure());
    notes_failed || report.outcomes.values().any(|o| *o == Outcome::Failed)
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
        Ok(code) => closing_build_failed(report, NoteStatus::FailedExitCode(code)),
        Err(message) => closing_build_failed(report, NoteStatus::Failed(message)),
    }
}

/// Notes the failed closing build and returns true.
fn closing_build_failed(report: &mut MigrateReport, status: NoteStatus) -> bool {
    report.notes.push(Note {
        kind: NoteKind::ClosingBuild,
        status,
    });
    true
}

#[cfg(test)]
mod refactor_tests {
    use super::*;

    struct Env;

    impl MigrateEnv for Env {
        fn var(&self, _name: &str) -> Option<String> {
            None
        }
        fn profile_dir(&self) -> Option<PathBuf> {
            None
        }
        fn installation_dir(&self) -> PathBuf {
            PathBuf::new()
        }
        fn run_id(&self) -> String {
            "run1".to_owned()
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("skill-finder-u3-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn folder_with_file(path: &Path, file: &str, text: &str) {
        fs::create_dir_all(path).unwrap();
        fs::write(path.join(file), text).unwrap();
    }

    #[test]
    fn a_copy_is_verified_only_when_both_folders_have_the_expected_digest() {
        let dir = scratch("verify");
        let source = dir.join("source");
        folder_with_file(&source, "SKILL.md", "body");
        let copy = dir.join("copy");
        copy_dir(&source, &copy).unwrap();
        let digest = classify::digest_folder(&source);
        let (source_text, copy_text) = (source.to_string_lossy(), copy.to_string_lossy());
        assert!(copy_verified(&source_text, &copy_text, &digest));
        assert!(!copy_verified(&source_text, &copy_text, &None));
        let missing = dir.join("missing").to_string_lossy().into_owned();
        assert!(!copy_verified(&source_text, &missing, &digest));
    }

    #[test]
    fn only_a_copy_that_this_run_owns_is_removed_after_a_digest_failure() {
        let dir = scratch("discard");
        let owned = dir.join("owned");
        folder_with_file(&owned, "f", "x");
        let kept = dir.join("kept");
        folder_with_file(&kept, "f", "x");
        let mut owners = HashMap::new();
        owners.insert(owned.to_string_lossy().into_owned(), 0);
        discard_failed_copy(&owners, &owned.to_string_lossy());
        discard_failed_copy(&owners, &kept.to_string_lossy());
        assert!(!owned.exists());
        assert!(kept.exists());
    }

    #[test]
    fn a_verified_copy_is_moved_into_place_and_an_existing_destination_is_a_conflict() {
        let dir = scratch("move");
        let mut plan = MigratePlan::default();
        plan.skills.push(SkillPlan::default());
        let env = Env;
        let mut state = State::new(&plan, &env);
        let dest = dir.join("dest").to_string_lossy().into_owned();
        let first = dir.join("first");
        folder_with_file(&first, "f", "x");
        state.move_copy(0, &first.to_string_lossy(), &dest);
        assert!(Path::new(&dest).join("f").exists());
        assert!(!state.conflicted.contains(&0));
        let second = dir.join("second");
        folder_with_file(&second, "f", "y");
        state.move_copy(0, &second.to_string_lossy(), &dest);
        assert!(state.conflicted.contains(&0));
        assert!(!second.exists());
    }

    #[test]
    fn a_rename_that_fails_is_a_failed_skill_with_its_reason() {
        let mut plan = MigratePlan::default();
        plan.skills.push(SkillPlan::default());
        let env = Env;
        let mut state = State::new(&plan, &env);
        let missing = std::env::temp_dir().join("skill-finder-u3-no-such-source-xyz");
        state.move_copy(0, &missing.to_string_lossy(), "dest-unused");
        assert!(state.failed.contains(&0));
        let subject = NoteKind::SkillReason("@".to_owned());
        let reason = state.notes.iter().find(|n| n.kind == subject);
        assert!(matches!(
            reason.map(|n| &n.status),
            Some(NoteStatus::Reason(text)) if text.starts_with("rename failed: ")
        ));
    }

    #[test]
    fn a_leftover_folder_is_removed_and_a_missing_one_is_noted() {
        let dir = scratch("leftover");
        let leftover = dir.join("left");
        folder_with_file(&leftover, "f", "x");
        let plan = MigratePlan::default();
        let env = Env;
        let mut state = State::new(&plan, &env);
        state.remove_leftover(&leftover.to_string_lossy());
        assert!(!leftover.exists());
        assert!(state.notes.is_empty());
        let missing = dir.join("nothing").to_string_lossy().into_owned();
        state.remove_leftover(&missing);
        assert_eq!(state.notes.len(), 1);
        assert_eq!(state.notes[0].kind, NoteKind::Leftover(missing));
        assert!(matches!(state.notes[0].status, NoteStatus::Failed(_)));
    }

    #[test]
    fn a_missing_bootstrap_source_fails_only_when_the_plan_installs_the_bootstrap() {
        let env = Env;
        let mut plan = MigratePlan::default();
        assert!(check_bootstrap_source(&plan, &env).is_ok());
        plan.fs_actions.push(FsAction {
            op: FsOp::InstallBootstrap,
            ..FsAction::default()
        });
        let error = check_bootstrap_source(&plan, &env).unwrap_err();
        assert_eq!(error.exit_code, 1);
        assert!(error.message.starts_with("The bootstrap source "));
        assert!(error.message.ends_with("Nothing was changed."));
    }

    #[test]
    fn a_failed_note_other_than_the_seed_or_a_failed_outcome_counts_as_failure() {
        let plan = MigratePlan::default();
        let env = Env;
        let mut state = State::new(&plan, &env);
        let mut report = MigrateReport::default();
        assert!(!any_failed(&state, &report));
        state.note(NoteKind::ConfigSeed, NoteStatus::Failed("x".to_owned()));
        assert!(!any_failed(&state, &report));
        state.note(
            NoteKind::SkillReason("a@b".to_owned()),
            NoteStatus::Reason("copy failed: x".to_owned()),
        );
        assert!(!any_failed(&state, &report));
        state.note(
            NoteKind::Bootstrap("x".to_owned()),
            NoteStatus::Failed("x".to_owned()),
        );
        assert!(any_failed(&state, &report));
        state.notes.clear();
        report.outcomes.insert("a@b".to_owned(), Outcome::Failed);
        assert!(any_failed(&state, &report));
    }

    #[test]
    fn every_skill_outcome_is_recorded_and_counted_in_the_totals() {
        let mut plan = MigratePlan::default();
        plan.skills.push(SkillPlan {
            name: "a".to_owned(),
            agent: Some("b".to_owned()),
            disposition: Disposition::SkipLink,
            ..SkillPlan::default()
        });
        let env = Env;
        let state = State::new(&plan, &env);
        let mut report = MigrateReport::default();
        let totals = tally_outcomes(&plan, &state, &mut report);
        assert_eq!(totals.not_moved, 1);
        assert_eq!(report.outcomes["a@b"], Outcome::Skipped);
    }

    #[test]
    fn a_bootstrap_copy_replaces_an_existing_destination_and_a_missing_one_is_cleared() {
        let dir = scratch("install");
        let source = dir.join("source");
        folder_with_file(&source, "SKILL.md", "new");
        let dest = dir.join("dest");
        folder_with_file(&dest, "old.txt", "old");
        let tmp = dir.join("tmp");
        replace_with_copy(&source.to_string_lossy(), &tmp, &dest.to_string_lossy()).unwrap();
        assert!(dest.join("SKILL.md").exists());
        assert!(!dest.join("old.txt").exists());
        assert!(!tmp.exists());
        assert!(clear_destination(&dir.join("absent").to_string_lossy()).is_ok());
    }
}
