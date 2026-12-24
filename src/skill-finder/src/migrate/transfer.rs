//! Scope-preserving transfers between two configured indexes.
use super::*;
use crate::{
    cli::Invocation,
    indexing::{
        config::{Config, Overrides},
        discovery, index,
    },
    listing::NameFilter,
    settings::Target,
};
use std::{collections::HashSet, fs, path::Path};
#[derive(Debug, PartialEq, serde::Serialize)]
/// Version 3 report, sharing all ordinary migration fields.
pub struct Report {
    /// Destination changes and folder actions.
    #[serde(flatten)]
    pub base: MigratePlan,
    index_name: String,
    /// Configured origin.
    pub source_index_name: String,
    source_index_path: String,
    /// Planned removals.
    pub source_index: IndexPlan,
    source_agents: Vec<String>,
}
impl Report {
    /// Render both projections and the complete replay command.
    pub fn render(&self, json: bool) -> String {
        if json {
            return serde_json::to_string(self).unwrap();
        }
        let mut out = format!(
            "{} ({}) -> {} ({})\n",
            self.source_index_name, self.source_index_path, self.index_name, self.base.index_path
        );
        for s in &self.base.skills {
            out += &format!(
                "{:?} [{}] {} -> {}\n",
                s.disposition,
                s.agent
                    .as_deref()
                    .unwrap_or(&t!(msg::MIGRATE_EXECUTE_SCOPE)),
                s.source,
                s.destination
                    .as_deref()
                    .unwrap_or(&t!(msg::MIGRATE_EXECUTE_SKIP))
            )
        }
        out += &t!(
            msg::MIGRATE_EXECUTE_PROJECTION,
            removed = self.source_index.remove.len(),
            add = self.base.index.add.len(),
            update = self.base.index.update.len(),
            remove = self.base.index.remove.len()
        );
        out += "\n";
        out += &self.base.real_command;
        out
    }
}
#[allow(clippy::cognitive_complexity)] // Replay flags follow command order.
fn replay(i: &Invocation) -> String {
    fn quote(text: &str) -> String {
        if text.contains(['*', '?', '[', ']', '$', ';', '<', '>', '^', '\x60']) {
            format!("'{}'", text.replace('\'', "''"))
        } else {
            plan_build::quote(text)
        }
    }
    let mut cmd = format!(
        "skill-finder migrate --source {} --index-name {}",
        quote(i.source.as_ref().unwrap()),
        quote(i.names.as_ref().unwrap())
    );
    if !i.agents.is_empty() {
        cmd += &format!(" --agent {}", i.agents.join(","))
    }
    for (key, value) in [("--config", &i.config), ("--skill-root", &i.skills_root)] {
        if let Some(p) = value {
            cmd += &format!(" {key} {}", quote(&paths::display(p)))
        }
    }
    if let Some(r) = &i.regex {
        cmd += &format!(" --regex {}", quote(r))
    }
    if i.exclude {
        cmd += " --exclude"
    }
    if let Some(p) = &i.pattern {
        cmd += &format!(" {}", quote(p))
    }
    cmd
}
fn config(t: &Target) -> Result<Config, String> {
    Config::from_settings(
        &t.resolved,
        &Overrides {
            description: t.description.clone(),
            ..Default::default()
        },
    )
}
/// Plan against the published source only, reading destination folders for collisions.
#[allow(clippy::cognitive_complexity)] // Assemble both previews without a second filesystem scan.
pub fn plan(
    i: &Invocation,
    targets: &[Target],
    skip: &[(String, String)],
) -> Result<Report, String> {
    let dst = &targets[0];
    let src = &targets[1];
    let destination = config(dst)?;
    let source = config(src)?;
    for p in source.roots() {
        fs::read_dir(&p).map_err(|_| t!(msg::INDEXING_CONFIG_ROOT_MISSING, path = p.display()))?;
    }
    let root = i.skills_root.as_ref().unwrap_or(&dst.resolved.root);
    let mut skills = selected(i, &source, &destination, root, skip)?;
    skills.sort_by(|a, b| a.source.cmp(&b.source));
    let planned = skills
        .iter()
        .filter_map(plan_build::planned_skill)
        .collect::<Vec<_>>();
    let mut source_index = IndexPlan::default();
    let mut changes = IndexPlan::default();
    if !planned.is_empty() {
        changes = index::preview(&destination, &planned)?;
        changes.action = IndexAction::IncrementalBuild;
        source_index.action = IndexAction::IncrementalBuild;
        source_index.remove = skills
            .iter()
            .filter(|s| s.destination.is_some())
            .map(|s| IndexEntry {
                name: s.name.clone(),
                agent: s.agent.clone(),
                file: paths::slashes(&Path::new(&s.source).join("SKILL.md")),
            })
            .collect();
    }
    let mut command = replay(i);
    let mut real_command = command.clone();
    if i.pattern.is_none() && i.regex.is_none() {
        real_command += " --regex \".*\""
    }
    if changes.rebuild_first || i.force_rebuild {
        real_command += " --force-rebuild"
    }
    real_command += " --no-confirm";
    if i.dry_run_json {
        command += " --dry-run-json-report"
    } else if i.dry_run {
        command += " --dry-run"
    }
    let base = MigratePlan {
        report_version: 3,
        dry_run: true,
        command,
        real_command,
        skills_root: paths::display(root),
        index_path: paths::display(&dst.resolved.index_path),
        fs_actions: plan_build::transfer_actions(&skills),
        totals: plan_build::totals(&skills, &changes),
        index: changes,
        skills,
        selection: Selection {
            regex: i.regex.clone(),
            exclude: i.exclude,
            wildcard: i.pattern.clone(),
            mode: if i.pattern.is_some() {
                if i.exclude {
                    SelectionMode::WildcardExclude
                } else {
                    SelectionMode::Wildcard
                }
            } else if i.exclude {
                SelectionMode::RegexExclude
            } else if i.regex.is_some() {
                SelectionMode::Regex
            } else {
                SelectionMode::All
            },
        },
        ..Default::default()
    };
    Ok(Report {
        base,
        index_name: dst.name.clone(),
        source_index_name: src.name.clone(),
        source_index_path: paths::display(&src.resolved.index_path),
        source_agents: i.agents.clone(),
        source_index,
    })
}
fn selected(
    i: &Invocation,
    src: &Config,
    dst: &Config,
    root: &Path,
    skip: &[(String, String)],
) -> Result<Vec<SkillPlan>, String> {
    let filter = NameFilter::new(i.pattern.as_deref(), i.regex.as_deref())?;
    let (_, records) = index::read_snapshot(&src.index_path())?
        .ok_or_else(|| t!(msg::MIGRATE_EXECUTE_TRANSFER_MISSING))?;
    let mut taken: HashSet<_> = discovery::combined(dst, false)?
        .skills
        .into_iter()
        .map(|s| (s.agent, s.name))
        .collect();
    let mut skills = vec![];
    for r in records {
        if !i.agents.is_empty() && !r.agent.as_ref().is_some_and(|a| i.agents.contains(a)) {
            continue;
        }
        if filter.matches(&r.name)? == i.exclude {
            continue;
        }
        let folder = Path::new(&r.file)
            .parent()
            .ok_or_else(|| t!(msg::MIGRATE_EXECUTE_TRANSFER_FOLDER))?;
        if skip.contains(&(r.name.clone(), paths::display(folder))) {
            continue;
        }
        let conflict = !taken.insert((r.agent.clone(), r.name.clone()));
        skills.push(candidate(&r, folder, src, root, conflict)?);
    }
    Ok(skills)
}
fn candidate(
    r: &index::SkillRecord,
    folder: &Path,
    src: &Config,
    root: &Path,
    conflict: bool,
) -> Result<SkillPlan, String> {
    use classify::Status;
    let stale = || t!(msg::MIGRATE_EXECUTE_STALE, file = r.file.as_str());
    let owner = src
        .roots()
        .into_iter()
        .filter(|p| paths::inside(folder, p))
        .max_by_key(|p| p.components().count())
        .ok_or_else(stale)?;
    let rel = folder.strip_prefix(&owner).map_err(|_| stale())?;
    let scope = rel
        .components()
        .next()
        .and_then(|s| s.as_os_str().to_str())
        .and_then(|s| s.strip_prefix('.'));
    if scope != r.agent.as_deref() {
        return Err(stale());
    }
    let parent = folder.parent().ok_or_else(stale)?;
    let (entries, _) = classify::scan("", parent, root);
    let c = entries
        .into_iter()
        .find(|c| c.name == r.name && paths::same(&c.source, folder))
        .ok_or_else(stale)?;
    let dir = r
        .agent
        .as_ref()
        .map_or_else(|| root.to_owned(), |a| root.join(format!(".{a}")));
    let dest = dir.join(folder.file_name().ok_or_else(stale)?);
    let disposition = match c.status {
        Status::Link { .. } => Disposition::SkipLink,
        Status::Bootstrap => Disposition::SkipBootstrap,
        Status::Plugin { .. } => Disposition::SkipPlugin,
        Status::Invalid(_) => return Err(stale()),
        Status::Movable if conflict || dest.exists() || contains_child(folder)? => {
            Disposition::SkipConflict
        }
        Status::Movable if r.agent.is_some() => Disposition::MoveScope,
        Status::Movable => Disposition::MoveGlobal,
    };
    let destination = matches!(
        disposition,
        Disposition::MoveGlobal | Disposition::MoveScope
    )
    .then(|| paths::display(&dest));
    Ok(SkillPlan {
        name: r.name.clone(),
        agent: r.agent.clone(),
        source: paths::display(folder),
        digest: c.digest,
        class: SkillClass::Unique,
        disposition,
        destination,
        ..Default::default()
    })
}
fn contains_child(dir: &Path) -> Result<bool, String> {
    for item in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let path = item.map_err(|e| e.to_string())?.path();
        if path.is_dir()
            && (paths::is_link(&path) || path.join("SKILL.md").exists() || contains_child(&path)?)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

use crate::indexing::{
    database,
    publication::{self, IndexLock, state_dir},
};
use std::collections::BTreeMap;
fn io(e: std::io::Error) -> String {
    e.to_string()
}
fn locks(targets: &[Target]) -> Result<Vec<IndexLock>, String> {
    let mut paths: Vec<_> = targets
        .iter()
        .map(|t| paths::key(&t.resolved.index_path))
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|p| IndexLock::try_acquire(&state_dir(p)).map_err(|e| e.to_string()))
        .collect()
}
/// Revalidate under both writer locks before removing a single source.
#[allow(clippy::cognitive_complexity)] // Hold locks through both independent refresh attempts.
pub fn execute(
    i: &Invocation,
    targets: &[Target],
    skip: &[(String, String)],
    expected: &Report,
) -> Result<(), String> {
    let _locks = locks(targets)?;
    if plan(i, targets, skip)? != *expected {
        return Err(t!(msg::MIGRATE_EXECUTE_TRANSFER_CHANGED));
    }
    let dst = config(&targets[0])?;
    if expected.base.index.rebuild_first {
        crate::maintenance::refresh_destination(&dst, &targets[0].resolved.models_folder, true)?;
    }
    let mut removed = HashSet::new();
    let mut errors = Vec::new();
    for s in expected
        .base
        .skills
        .iter()
        .filter(|s| s.destination.is_some())
    {
        match move_one(s, &dst) {
            Ok(()) => {
                println!(
                    "{}",
                    t!(msg::MIGRATE_EXECUTE_MOVED_FOLDER, file = s.source.as_str())
                );
                removed.insert(paths::key(Path::new(&s.source)));
            }
            Err(e) => errors.push(t!(
                msg::MIGRATE_EXECUTE_REMAINING,
                file = s.source.as_str(),
                error = e
            )),
        }
    }
    if !removed.is_empty() {
        if let Err(e) =
            crate::maintenance::refresh_destination(&dst, &targets[0].resolved.models_folder, false)
        {
            errors.push(t!(
                msg::MIGRATE_EXECUTE_REBUILD_DEST,
                name = targets[0].name.as_str(),
                error = e
            ))
        }
        if let Err(e) = refresh_source(&targets[1].resolved.index_path, &removed) {
            errors.push(t!(
                msg::MIGRATE_EXECUTE_REBUILD_SRC,
                name = targets[1].name.as_str(),
                error = e
            ))
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}
fn move_one(s: &SkillPlan, dst: &Config) -> Result<(), String> {
    let dest = s.destination.as_ref().unwrap();
    let path = Path::new(dest);
    let parent = path
        .parent()
        .ok_or_else(|| t!(msg::MIGRATE_EXECUTE_TRANSFER_INVALID))?;
    if paths::is_link(parent) || !dst.roots().iter().any(|p| paths::inside(path, p)) {
        return Err(t!(msg::MIGRATE_EXECUTE_TRANSFER_UNSAFE));
    }
    fs::create_dir_all(parent).map_err(io)?;
    let temp = plan_build::temp_name(path, &std::process::id().to_string());
    fs::create_dir(&temp).map_err(io)?;
    let source = Path::new(&s.source);
    execute::copy_dir(source, &temp).map_err(io)?;
    if !execute::copy_verified(&s.source, &paths::display(&temp), &s.digest) {
        return Err(t!(msg::MIGRATE_EXECUTE_TRANSFER_VERIFY));
    }
    if path.try_exists().map_err(io)? {
        return Err(t!(msg::MIGRATE_EXECUTE_TRANSFER_EXISTS));
    }
    fs::rename(&temp, path).map_err(io)?;
    let found = discovery::combined(dst, false)?
        .skills
        .into_iter()
        .any(|r| {
            r.name == s.name
                && r.agent == s.agent
                && paths::same(Path::new(&r.file), &path.join("SKILL.md"))
        });
    if !found || !execute::copy_verified(&s.source, dest, &s.digest) {
        return Err(t!(msg::MIGRATE_EXECUTE_TRANSFER_CHECK));
    }
    execute::remove_dir(source).map_err(io)
}
fn refresh_source(path: &Path, removed: &HashSet<PathBuf>) -> Result<(), String> {
    let (mut manifest, mut records) = database::read(path)?;
    let roots = published_roots(path)?;
    records.retain(|r| !removed.contains(&paths::key(Path::new(&r.file).parent().unwrap())));
    manifest.skill_count = records.len();
    manifest.built_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let work = publication::working_dir(path)?;
    let staged = work.path().join("index.sqlite");
    if records.is_empty() {
        database::write_empty(&staged, &manifest, &roots)?;
        let pending = pending_name(path)?;
        fs::rename(&staged, &pending).map_err(io)?;
        return publication::publish_file(path, &pending);
    }
    database::write_reusing(
        &staged,
        &manifest,
        &records,
        &database::skill_ids(path)?,
        &BTreeMap::new(),
        &roots,
    )?;
    publication::publish_file(path, &staged)
}
fn published_roots(path: &Path) -> Result<Vec<PathBuf>, String> {
    let (db, _, _) = database::read_for_rebuild(path)?;
    database::saved_roots(&db, path)
}
fn pending_name(path: &Path) -> Result<PathBuf, String> {
    use ring::digest::{SHA256, digest};
    let hash = digest(&SHA256, &fs::read(path).map_err(io)?);
    let hex: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    Ok(state_dir(path).join(format!("pending-empty-{hex}.sqlite")))
}

/// Recover a verified pending publication without repeating a completed move.
pub fn recover(path: &Path) -> Result<bool, String> {
    let state = state_dir(path);
    if !state.try_exists().map_err(io)? {
        return Ok(false);
    }
    let pending = fs::read_dir(&state)
        .map_err(io)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("pending-empty-") && n.ends_with(".sqlite"))
        })
        .collect::<Vec<_>>();
    if pending.is_empty() {
        return Ok(false);
    }
    let _guard = IndexLock::try_acquire(&state).map_err(|e| e.to_string())?;
    let expected = pending_name(path)?;
    if pending != [expected.clone()] || paths::is_link(&expected) {
        return Err(t!(msg::MIGRATE_EXECUTE_TRANSFER_CONFLICT));
    }
    let (prior, records) = database::read(path)?;
    let (empty, rows) = database::read(&expected)?;
    if !rows.is_empty()
        || prior.embedding_parameters != empty.embedding_parameters
        || prior.description != empty.description
        || published_roots(path)? != published_roots(&expected)?
    {
        return Err(t!(msg::MIGRATE_EXECUTE_TRANSFER_MISMATCH));
    }
    for r in records {
        let folder = Path::new(&r.file)
            .parent()
            .ok_or_else(|| t!(msg::MIGRATE_EXECUTE_TRANSFER_FILE))?;
        if folder.try_exists().map_err(io)? || paths::is_link(folder) {
            return Err(t!(msg::MIGRATE_EXECUTE_RESTORE, file = r.file.as_str()));
        }
    }
    publication::publish_file(path, &expected)?;
    println!(
        "{}",
        t!(msg::MIGRATE_EXECUTE_PENDING, file = path.display())
    );
    Ok(true)
}
