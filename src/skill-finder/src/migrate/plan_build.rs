//! The one planner: reads agent folders and the root and produces a `MigratePlan`.
//!
//! Planning is split from doing on purpose. A move deletes the original, and there is no undo.
//! So `migrate` first works out every action, shows it (dry run), and only then runs the same
//! list (`execute`). The dry run and the real run cannot disagree, because both use this plan.
//!
//! Work happens in two steps. `prepare` checks the arguments and reads the agent folders.
//! `build` classifies the skills, chooses a destination for each, orders the filesystem actions
//! and previews the closing index build.
//!
//! It must only read. It must not create, move, copy or delete anything, write configuration,
//! take a lock or load a model, because a dry run calls it and must change nothing.

use super::classify::{self, Candidate, Status};
use super::plan::*;
use super::registry::{self, AgentFolder, AgentState};
use super::{MigrateEnv, MigrateError, MigrateRequest, paths};
use crate::i18n::{msg, t};
use crate::settings::Resolved;
use fancy_regex::RegexBuilder;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Upper bound on regex work per name, the same limit as `list --regex`. It stops a pattern
/// that backtracks without end from hanging the command.
const BACKTRACK_LIMIT: usize = 1_000_000;

/// Name selection by `--regex` and `--exclude`.
///
/// It is built once, so a bad pattern is an argument error before any folder is read.
pub struct Selector {
    wildcard: Option<globset::GlobMatcher>,
    regex: Option<fancy_regex::Regex>,
    exclude: bool,
}

impl Selector {
    /// Compile the pattern. Argument errors exit with code 2.
    pub fn new(request: &MigrateRequest) -> Result<Self, MigrateError> {
        if let Some(pattern) = &request.wildcard {
            let wildcard = globset::GlobBuilder::new(pattern)
                .case_insensitive(true)
                .build()
                .map_err(|_| MigrateError::new(2, t!(msg::LISTING_WILDCARD_INVALID)))?
                .compile_matcher();
            return Ok(Self {
                wildcard: Some(wildcard),
                regex: None,
                exclude: request.exclude,
            });
        }
        let Some(pattern) = &request.regex else {
            if request.exclude {
                return Err(MigrateError::new(
                    2,
                    t!(msg::MIGRATE_PLAN_BUILD_EXCLUDE_NEEDS_REGEX),
                ));
            }
            return Ok(Self {
                wildcard: None,
                regex: None,
                exclude: false,
            });
        };
        let regex = RegexBuilder::new(pattern)
            .case_insensitive(true)
            .backtrack_limit(BACKTRACK_LIMIT)
            .build()
            .map_err(|_| MigrateError::new(2, t!(msg::MIGRATE_PLAN_BUILD_REGEX_INVALID)))?;
        Ok(Self {
            wildcard: None,
            regex: Some(regex),
            exclude: request.exclude,
        })
    }

    /// Whether the name is selected.
    pub fn selects(&self, name: &str) -> Result<bool, MigrateError> {
        if let Some(g) = &self.wildcard {
            return Ok(g.is_match(name) != self.exclude);
        }
        let Some(regex) = &self.regex else {
            return Ok(true);
        };
        let matched = regex
            .is_match(name)
            .map_err(|_| MigrateError::new(2, t!(msg::MIGRATE_PLAN_BUILD_REGEX_LIMIT)))?;
        Ok(matched != self.exclude)
    }

    /// The mode as reported in the plan.
    fn mode(&self) -> SelectionMode {
        if self.wildcard.is_some() {
            return if self.exclude {
                SelectionMode::WildcardExclude
            } else {
                SelectionMode::Wildcard
            };
        }
        match (&self.regex, self.exclude) {
            (None, _) => SelectionMode::All,
            (Some(_), false) => SelectionMode::Regex,
            (Some(_), true) => SelectionMode::RegexExclude,
        }
    }
}

/// Everything read before planning: resolved root, index, sources and their candidates.
///
/// The checklist uses the same value, so it shows exactly what the planner will see.
pub struct Prepared {
    /// Effective skills root.
    pub root: PathBuf,
    /// Effective index path.
    pub index: PathBuf,
    /// Resolved agents, in the order given.
    pub agents: Vec<AgentFolder>,
    /// Resolved explicit skill folders, in the order given.
    pub sources: Vec<PathBuf>,
    /// Candidates per agent, in the same order.
    pub scans: Vec<Vec<Candidate>>,
    /// Name selection.
    pub selector: Selector,
}

/// Fail when no root was given and none can be inferred from an existing index.
///
/// The executable folder is an unsafe default. Moving the skills of a user there by accident
/// is hard to undo, so a fresh run must name the root.
fn check_established(request: &MigrateRequest, resolved: &Resolved) -> Result<(), MigrateError> {
    let established =
        request.skills_root.is_some() || !resolved.inferred_root || resolved.index_path.exists();
    if !established {
        return Err(MigrateError::new(2, t!(msg::MIGRATE_PLAN_BUILD_NO_ROOT)));
    }
    Ok(())
}

/// True when only the root was given, so the index belongs inside that root.
/// This is the one case where `--skills-root` also picks the index.
fn index_in_root(request: &MigrateRequest, resolved: &Resolved) -> bool {
    request.skills_root.is_some() && resolved.inferred_root && !resolved.explicit_index
}

/// The index path: the one given, else the one inside the root, else the resolved one.
fn choose_index(request: &MigrateRequest, resolved: &Resolved, root: &Path) -> PathBuf {
    if let Some(index) = &request.index_path {
        return paths::native(index);
    }
    if index_in_root(request, resolved) {
        return crate::settings::default_index_in(root);
    }
    paths::native(&resolved.index_path)
}

/// Establish the root and index without writing configuration.
fn establish(
    request: &MigrateRequest,
    resolved: &Resolved,
) -> Result<(PathBuf, PathBuf), MigrateError> {
    check_established(request, resolved)?;
    let root = paths::native(request.skills_root.as_ref().unwrap_or(&resolved.root));
    let index = choose_index(request, resolved, &root);
    Ok((root, index))
}

/// Fail when an agent folder is, lies in, or contains the root. Source and destination must be
/// separate, or a move could copy a folder into itself or delete the destination.
fn check_overlap(agents: &[AgentFolder], root: &Path) -> Result<(), MigrateError> {
    for agent in agents.iter().filter(|a| a.state == AgentState::Found) {
        let folder = &agent.skill_folder;
        if paths::inside(folder, root) || paths::inside(root, folder) {
            return Err(MigrateError::new(
                2,
                t!(
                    msg::MIGRATE_PLAN_BUILD_AGENT_OVERLAP,
                    agent = agent.name.as_str(),
                    folder = paths::display(folder),
                    root = paths::display(root)
                ),
            ));
        }
    }
    Ok(())
}

/// Validate arguments, resolve root and agents, and read every agent folder.
///
/// All argument checks run here, before any folder is read, so a mistake exits with code 2
/// and nothing has been touched.
pub fn prepare(
    request: &MigrateRequest,
    resolved: &Resolved,
    env: &dyn MigrateEnv,
) -> Result<Prepared, MigrateError> {
    super::validate_selectors(&request.agents, &request.skill_sources)
        .map_err(|message| MigrateError::new(2, message))?;
    let selector = Selector::new(request)?;
    let (root, index) = establish(request, resolved)?;
    let others = resolved_for(resolved, &root, &index).extra_roots;
    for other in &others {
        if std::fs::read_dir(other).is_err() {
            return Err(MigrateError::new(
                2,
                t!(
                    msg::INDEXING_DISCOVERY_ROOT_UNREADABLE,
                    path = other.display()
                ),
            ));
        }
    }
    if !request.skill_sources.is_empty() {
        for other in &others {
            super::sources::resolve(&request.skill_sources, other, env)?;
        }
        return prepare_explicit(request, root, index, selector, env);
    }
    let agents = registry::resolve(&request.agents, &resolved.values, env)?;
    reject_missing_folders(&agents)?;
    check_overlap(&agents, &root)?;
    for other in &others {
        check_overlap(&agents, other)?;
    }
    let scans = agents
        .iter()
        .map(|agent| match agent.state {
            AgentState::Found => classify::scan(&agent.name, &agent.skill_folder, &root).0,
            _ => Vec::new(),
        })
        .collect();
    Ok(Prepared {
        root,
        index,
        agents,
        sources: Vec::new(),
        scans,
        selector,
    })
}

/// A named agent whose skill folder does not exist is an argument error that names the folder
/// and points to `--skill-source`.
fn reject_missing_folders(agents: &[AgentFolder]) -> Result<(), MigrateError> {
    let mut lines: Vec<String> = agents
        .iter()
        .filter(|agent| agent.state == AgentState::Missing)
        .map(missing_message)
        .collect();
    if lines.is_empty() {
        return Ok(());
    }
    lines.push(t!(msg::MIGRATE_PLAN_BUILD_AGENT_MISSING_HINT));
    Err(MigrateError::new(2, lines.join(" ")))
}

/// The `--skill-source` variant of `prepare`. Explicit sources need no agent registry lookup.
fn prepare_explicit(
    request: &MigrateRequest,
    root: PathBuf,
    index: PathBuf,
    selector: Selector,
    env: &dyn MigrateEnv,
) -> Result<Prepared, MigrateError> {
    let sources = super::sources::resolve(&request.skill_sources, &root, env)?;
    let scans = sources
        .iter()
        .map(|source| classify::scan(&paths::display(source), source, &root).0)
        .collect();
    Ok(Prepared {
        root,
        index,
        agents: Vec::new(),
        sources,
        scans,
        selector,
    })
}

/// What already exists at a destination path.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Dest {
    /// The destination is free, so a move is safe.
    Absent,
    /// A folder with the same digest is there, so the source is a duplicate.
    Same,
    /// Something else is there. `migrate` never overwrites it.
    Different,
}

/// Compare a destination with the digest of the skill that would go there.
///
/// A link at the destination counts as `Different`, because the plan must not write through it.
fn dest_state(dest: &Path, digest: &str) -> Dest {
    if std::fs::symlink_metadata(dest).is_err() {
        return Dest::Absent;
    }
    if paths::is_link(dest) {
        return Dest::Different;
    }
    match classify::digest_folder(dest) {
        Some(found) if found == digest => Dest::Same,
        _ => Dest::Different,
    }
}

/// One plan entry per candidate. Entries that cannot move get their skip reason here.
/// Movable ones are decided later, per name group.
fn base_plans(prepared: &Prepared) -> Vec<SkillPlan> {
    let mut plans = Vec::new();
    for scan in &prepared.scans {
        for candidate in scan {
            plans.push(skill_plan(candidate, prepared.sources.is_empty()));
        }
    }
    plans
}

/// Turn one scanned candidate into its first plan entry.
///
/// `named` is true for agent sources. Explicit sources carry no agent name.
fn skill_plan(c: &Candidate, named: bool) -> SkillPlan {
    let mut plan = SkillPlan {
        name: c.name.clone(),
        agent: named.then(|| c.agent.clone()),
        source: paths::display(&c.source),
        digest: c.digest.clone(),
        ..SkillPlan::default()
    };
    match &c.status {
        Status::Movable => {}
        Status::Invalid(codes) => {
            plan.disposition = Disposition::SkipInvalid;
            plan.reason = Some(classify::join_codes(codes).into());
        }
        Status::Link { reason, owner } => {
            plan.disposition = Disposition::SkipLink;
            plan.reason = Some(reason.clone().into());
            plan.owner = owner.clone();
        }
        Status::Plugin { owner } => {
            plan.disposition = Disposition::SkipPlugin;
            plan.reason = Some(t!(msg::MIGRATE_PLAN_BUILD_PLUGIN_MANAGED).into());
            plan.owner = owner.clone();
        }
        Status::Bootstrap => {
            plan.disposition = Disposition::SkipBootstrap;
            plan.reason = Some(bootstrap_reason(&c.name, &plan.source).into());
        }
    }
    plan
}

/// Why a folder is treated as the bootstrap. A different spelling of the name needs a longer
/// explanation, because the user may not expect the match.
fn bootstrap_reason(name: &str, path: &str) -> String {
    let reason = t!(msg::SETTINGS_SKIP_MIGRATE, path = path);
    if name == "skill-finder" {
        return reason;
    }
    format!("{} {}", reason, t!(msg::SETTINGS_CASE))
}

/// Movable candidates that share one skill name, found in one or more sources.
struct Group {
    /// The shared NFC name.
    name: String,
    /// Positions of the copies in the flat list of plan entries.
    members: Vec<usize>,
}

/// Flat plan indexes of movable candidates, grouped by NFC name.
fn groups(prepared: &Prepared) -> Vec<Group> {
    let mut by_name: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut flat = 0;
    for scan in &prepared.scans {
        for candidate in scan {
            if candidate.status == Status::Movable {
                by_name
                    .entry(candidate.name.clone())
                    .or_default()
                    .push(flat);
            }
            flat += 1;
        }
    }
    by_name
        .into_iter()
        .map(|(name, members)| Group { name, members })
        .collect()
}

/// Unique, identical or differing, from the folder digests of the group members.
fn class_of(plans: &[SkillPlan], members: &[usize]) -> SkillClass {
    if members.len() == 1 {
        return SkillClass::Unique;
    }
    let first = &plans[members[0]].digest;
    if members.iter().all(|m| &plans[*m].digest == first) {
        SkillClass::Identical
    } else {
        SkillClass::Differing
    }
}

/// Files that are not the same in every copy, for the report.
fn differing_files(prepared: &Prepared, members: &[usize]) -> Vec<String> {
    let flat: Vec<&Candidate> = prepared.scans.iter().flatten().collect();
    let mut all: BTreeMap<&str, Vec<Option<&String>>> = BTreeMap::new();
    for member in members {
        for path in flat[*member].files.keys() {
            all.entry(path.as_str()).or_default();
        }
    }
    let mut out = Vec::new();
    for path in all.keys() {
        let hashes: Vec<Option<&String>> =
            members.iter().map(|m| flat[*m].files.get(*path)).collect();
        if hashes.iter().any(|h| *h != hashes[0]) {
            out.push((*path).to_owned());
        }
    }
    out
}

/// The inputs that every deciding step needs. Borrowed, so planning cannot change them.
struct Ctx<'a> {
    request: &'a MigrateRequest,
    prepared: &'a Prepared,
}

/// The folder name to use at the destination. The folder name wins over the NFC name, so the
/// moved folder keeps the spelling that the agent folder used.
fn destination_name(plans: &[SkillPlan], member: usize) -> String {
    Path::new(&plans[member].source)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| plans[member].name.clone())
}

/// Leave a copy in place because the user or the pattern did not select it.
fn mark_unselected(plans: &mut [SkillPlan], member: usize, reason: &str) {
    plans[member].disposition = Disposition::SkipUnselected;
    plans[member].reason = Some(reason.to_owned().into());
}

/// Files that differ between the copies of a group. Empty unless the group differs.
fn group_files(ctx: &Ctx<'_>, class: SkillClass, group: &Group) -> Vec<String> {
    if class == SkillClass::Differing {
        differing_files(ctx.prepared, &group.members)
    } else {
        Vec::new()
    }
}

/// Set the class of one copy and, for differing copies, the reason that lists the files.
fn set_class(plan: &mut SkillPlan, class: SkillClass, files: &[String]) {
    plan.class = class;
    if !files.is_empty() {
        plan.reason = Some(SkillReason::Differs(files.to_vec()));
    }
}

/// Mark one copy as not selected when the name or its box says so. True when it stays ticked.
fn tick_member(ctx: &Ctx<'_>, member: usize, selected: bool, plans: &mut [SkillPlan]) -> bool {
    let pair = (
        plans[member].name.clone(),
        plans[member].holder().to_owned(),
    );
    if !selected {
        mark_unselected(plans, member, &t!(msg::MIGRATE_PLAN_BUILD_NOT_SELECTED));
        false
    } else if ctx.request.unselected.contains(&pair) {
        mark_unselected(plans, member, &t!(msg::MIGRATE_PLAN_BUILD_NOT_TICKED));
        false
    } else {
        true
    }
}

/// Decide the ticked copies: per agent scope when several differ, else one root move.
fn decide_ticked(ctx: &Ctx<'_>, class: SkillClass, ticked: &[usize], plans: &mut [SkillPlan]) {
    if class == SkillClass::Differing && ticked.len() >= 2 {
        decide_differing(ctx, ticked, plans);
    } else if !ticked.is_empty() {
        decide_global(ctx, ticked, plans);
    }
}

/// Several differing copies are ticked. Named agents get one scope folder each. Explicit
/// sources have no agent scopes, so the copies conflict and every one stays in place.
fn decide_differing(ctx: &Ctx<'_>, ticked: &[usize], plans: &mut [SkillPlan]) {
    if ctx.prepared.sources.is_empty() {
        decide_scopes(ctx, ticked, plans);
        return;
    }
    for member in ticked {
        let plan = &mut plans[*member];
        plan.disposition = Disposition::SkipConflict;
        plan.reason = Some(t!(msg::MIGRATE_PLAN_BUILD_COPIES_DIFFER).into());
    }
}

/// Decide the disposition of every copy of one skill name.
fn decide_group(ctx: &Ctx<'_>, group: &Group, plans: &mut [SkillPlan]) -> Result<(), MigrateError> {
    let class = class_of(plans, &group.members);
    let files = group_files(ctx, class, group);
    let selected = ctx.prepared.selector.selects(&group.name)?;
    let mut ticked = Vec::new();
    for member in &group.members {
        set_class(&mut plans[*member], class, &files);
        if tick_member(ctx, *member, selected, plans) {
            ticked.push(*member);
        }
    }
    decide_ticked(ctx, class, &ticked, plans);
    Ok(())
}

/// Mark a copy as a conflict: the destination holds something different. The copy stays put.
fn conflict(plan: &mut SkillPlan) {
    plan.disposition = Disposition::SkipConflict;
    plan.reason = Some(t!(msg::MIGRATE_PLAN_BUILD_ROOT_DIFFERS).into());
    plan.destination = None;
}

/// Place each ticked differing copy in its own agent's scope folder.
fn decide_scopes(ctx: &Ctx<'_>, ticked: &[usize], plans: &mut [SkillPlan]) {
    for member in ticked {
        let dest = ctx
            .prepared
            .root
            .join(format!(".{}", plans[*member].holder()))
            .join(destination_name(plans, *member));
        let digest = plans[*member].digest.clone().unwrap_or_default();
        match dest_state(&dest, &digest) {
            Dest::Absent => set_move(&mut plans[*member], Disposition::MoveScope, &dest),
            Dest::Same => set_duplicate(
                &mut plans[*member],
                &dest,
                &t!(msg::MIGRATE_PLAN_BUILD_IN_SCOPE),
            ),
            Dest::Different => conflict(&mut plans[*member]),
        }
    }
}

/// Record that the copy moves to `dest`.
fn set_move(plan: &mut SkillPlan, disposition: Disposition, dest: &Path) {
    plan.disposition = disposition;
    plan.destination = Some(paths::display(dest));
}

/// Record that the copy is already present at `dest` and only its source is removed.
fn set_duplicate(plan: &mut SkillPlan, dest: &Path, reason: &str) {
    plan.disposition = Disposition::RemoveDuplicate;
    plan.destination = Some(paths::display(dest));
    plan.reason = Some(reason.to_owned().into());
}

/// Move one ticked copy to the global root and remove the other identical copies.
///
/// If the root already holds the same skill, every copy is only removed. If it holds a different
/// skill, every copy conflicts and nothing is overwritten.
fn decide_global(ctx: &Ctx<'_>, ticked: &[usize], plans: &mut [SkillPlan]) {
    let dest = ctx.prepared.root.join(destination_name(plans, ticked[0]));
    let digest = plans[ticked[0]].digest.clone().unwrap_or_default();
    match dest_state(&dest, &digest) {
        Dest::Different => ticked.iter().for_each(|m| conflict(&mut plans[*m])),
        Dest::Same => ticked.iter().for_each(|m| {
            set_duplicate(&mut plans[*m], &dest, &t!(msg::MIGRATE_PLAN_BUILD_IN_ROOT))
        }),
        Dest::Absent => {
            set_move(&mut plans[ticked[0]], Disposition::MoveGlobal, &dest);
            let keeper = plans[ticked[0]].holder();
            let reason = t!(msg::MIGRATE_PLAN_BUILD_IDENTICAL_KEPT, keeper = keeper);
            ticked[1..]
                .iter()
                .for_each(|m| set_duplicate(&mut plans[*m], &dest, &reason));
        }
    }
}

/// True for dispositions that change the disk.
fn is_change(d: Disposition) -> bool {
    matches!(
        d,
        Disposition::MoveGlobal | Disposition::MoveScope | Disposition::RemoveDuplicate
    )
}

/// True for dispositions that leave the skill where it is.
fn is_skip(d: Disposition) -> bool {
    !matches!(
        d,
        Disposition::MoveGlobal | Disposition::MoveScope | Disposition::RemoveDuplicate
    )
}

/// The temporary folder name beside the destination, `<name>.migrating-<id>`.
///
/// The copy goes to a temporary name first, so a half-copied skill never looks like a finished
/// one. A later run can find and clear such leftovers by the `.migrating-` marker.
pub(super) fn temp_name(dest: &Path, run_id: &str) -> PathBuf {
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    dest.with_file_name(format!("{name}.migrating-{run_id}"))
}

/// The ordered list of filesystem actions under construction.
pub(super) fn transfer_actions(skills: &[SkillPlan]) -> Vec<FsAction> {
    let mut a = Actions { list: vec![] };
    for skill in skills.iter().filter(|s| s.destination.is_some()) {
        skill_actions(&mut a, skill, &std::process::id().to_string());
    }
    a.list
}
struct Actions {
    list: Vec<FsAction>,
}

impl Actions {
    /// Add an action. The sequence number is its position, so the order cannot be lost.
    fn push(
        &mut self,
        op: FsOp,
        source: Option<&Path>,
        destination: Option<&Path>,
        digest: Option<&str>,
    ) {
        self.list.push(FsAction {
            seq: self.list.len() + 1,
            op,
            source: source.map(paths::display),
            destination: destination.map(paths::display),
            digest: digest.map(str::to_owned),
        });
    }
}

/// The steps for one skill: copy, verify, rename, remove. The source is removed last, only
/// after the copy is proven equal. A duplicate has nothing to copy, so it is verified against
/// the copy that already exists and then removed.
fn skill_actions(actions: &mut Actions, plan: &SkillPlan, run_id: &str) {
    let source = PathBuf::from(&plan.source);
    let dest = PathBuf::from(plan.destination.clone().unwrap_or_default());
    let digest = plan.digest.as_deref();
    if plan.disposition == Disposition::RemoveDuplicate {
        actions.push(FsOp::Verify, Some(&source), Some(&dest), digest);
        actions.push(FsOp::Remove, Some(&source), None, digest);
        return;
    }
    let temp = temp_name(&dest, run_id);
    actions.push(FsOp::Copy, Some(&source), Some(&temp), digest);
    actions.push(FsOp::Verify, Some(&source), Some(&temp), digest);
    actions.push(FsOp::Rename, Some(&temp), Some(&dest), digest);
    actions.push(FsOp::Remove, Some(&source), None, digest);
}

/// Leftover `<name>.migrating-*` folders in the root and in the scope folders.
fn leftovers(root: &Path, agents: &[&AgentFolder]) -> Vec<PathBuf> {
    let mut places = vec![root.to_path_buf()];
    places.extend(agents.iter().map(|a| root.join(format!(".{}", a.name))));
    let mut found = Vec::new();
    for place in places {
        let Ok(entries) = std::fs::read_dir(&place) else {
            continue;
        };
        let mut names: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().contains(".migrating-"))
            .map(|e| e.path())
            .collect();
        names.sort();
        found.extend(names);
    }
    found
}

/// Path of the configuration file the seed is written to.
///
/// The seed goes only to the selected file. The local overlay file is never written.
pub fn selected_config(resolved: &Resolved, explicit: Option<&Path>) -> PathBuf {
    explicit.map_or_else(
        || {
            crate::settings::config_dir(&resolved.installation_root, &resolved.binary_dir)
                .join("skill-finder.toml")
        },
        Path::to_path_buf,
    )
}

/// True when the selected configuration file lacks `[agents.home]`.
///
/// A file that cannot be parsed is left alone: `migrate` must not overwrite a file that the
/// user may have edited by hand.
pub fn needs_seed(resolved: &Resolved, explicit: Option<&Path>) -> bool {
    let path = selected_config(resolved, explicit);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return !path.exists();
    };
    match toml::from_str::<toml::Value>(&crate::settings::normalize(&text)) {
        Ok(values) => !registry::has_agents_home(&values),
        Err(_) => false,
    }
}

/// The `skill-finder` bootstrap skill that is installed into each changed source.
struct Bootstrap {
    /// Folder to copy from.
    source: PathBuf,
    /// Its digest, or `None` when the folder is missing or unreadable.
    digest: Option<String>,
}

/// True when the agent already holds the same bootstrap skill, so nothing is installed.
fn bootstrap_current(dest: &Path, exists: bool, boot: &Bootstrap) -> bool {
    exists && boot.digest.is_some() && classify::digest_folder(dest) == boot.digest
}

/// Plan the bootstrap install for one source. Returns true when an install is planned.
///
/// An identical copy is left alone. A different copy is backed up before it is replaced, so
/// the user can get it back. A mixed-case folder such as `Skill-Finder` is never replaced.
fn bootstrap_actions(
    actions: &mut Actions,
    folder: &Path,
    plans: &[SkillPlan],
    boot: &Bootstrap,
    backup: &Path,
) -> bool {
    let dest = folder.join("skill-finder");
    let exists = std::fs::symlink_metadata(&dest).is_ok();
    if bootstrap_current(&dest, exists, boot) || mixed_case_bootstrap(&dest, plans) {
        return false;
    }
    if exists {
        let backup = backup.join("skill-finder");
        actions.push(FsOp::Backup, Some(&dest), Some(&backup), None);
    }
    actions.push(
        FsOp::InstallBootstrap,
        Some(&boot.source),
        Some(&dest),
        boot.digest.as_deref(),
    );
    true
}

/// True when the install target is a folder that was skipped as a mixed-case bootstrap name.
fn mixed_case_bootstrap(dest: &Path, plans: &[SkillPlan]) -> bool {
    plans.iter().any(|plan| {
        plan.disposition == Disposition::SkipBootstrap
            && plan.name != "skill-finder"
            && paths::same(dest, Path::new(&plan.source))
    })
}

/// Actions that clear leftovers from an earlier run, or create the root when it is missing.
fn root_actions(actions: &mut Actions, root: &Path, processed: &[&AgentFolder]) {
    if root.exists() {
        for left in leftovers(root, processed) {
            actions.push(FsOp::Remove, Some(&left), None, None);
        }
    } else {
        actions.push(FsOp::CreateDir, None, Some(root), None);
    }
}

/// Actions for one agent: its scope folder, its moves, and the bootstrap when it moves anything.
/// Returns true when the bootstrap source is needed.
fn agent_actions(
    actions: &mut Actions,
    agent: &AgentFolder,
    plans: &[SkillPlan],
    root: &Path,
    boot: &Bootstrap,
    backups: &Path,
    run_id: &str,
) -> bool {
    let scope = root.join(format!(".{}", agent.name));
    if !scope.exists() {
        actions.push(FsOp::CreateDir, None, Some(&scope), None);
    }
    source_actions(
        actions,
        &agent.skill_folder,
        plans,
        boot,
        &backups.join(&agent.name),
        run_id,
    )
}

/// Actions for one source folder: its moves, then the bootstrap install when something changed.
/// Returns true when the bootstrap source is needed.
fn source_actions(
    actions: &mut Actions,
    folder: &Path,
    plans: &[SkillPlan],
    boot: &Bootstrap,
    backup: &Path,
    run_id: &str,
) -> bool {
    let folder_display = paths::display(folder);
    let mut changed = false;
    for plan in plans
        .iter()
        .filter(|p| p.source_folder() == folder_display && is_change(p.disposition))
    {
        skill_actions(actions, plan, run_id);
        changed = true;
    }
    changed && bootstrap_actions(actions, folder, plans, boot, backup)
}

/// Locate the bootstrap source and compute its digest.
fn bootstrap(env: &dyn MigrateEnv) -> Bootstrap {
    let source = super::bootstrap_source(env);
    Bootstrap {
        digest: classify::digest_folder(&source),
        source,
    }
}

/// The action list for explicit sources. There are no agent scopes and no configuration seed.
/// The second value is true when the bootstrap source is needed but missing.
fn explicit_actions(
    prepared: &Prepared,
    plans: &[SkillPlan],
    env: &dyn MigrateEnv,
    run_id: &str,
) -> (Vec<FsAction>, bool) {
    let mut actions = Actions { list: Vec::new() };
    if prepared.root.exists() || plans.iter().any(|p| is_change(p.disposition)) {
        root_actions(&mut actions, &prepared.root, &[]);
    }
    let boot = bootstrap(env);
    let backups = super::bootstrap_backups(env).join(run_id);
    let mut needs_source = false;
    for (index, folder) in prepared.sources.iter().enumerate() {
        let backup = backups.join(format!("source-{}", index + 1));
        needs_source |= source_actions(&mut actions, folder, plans, &boot, &backup, run_id);
    }
    (actions.list, needs_source && !boot.source.is_dir())
}

/// The ordered filesystem actions for the whole plan. The second value is true when the
/// bootstrap source is needed but missing.
///
/// Order: configuration seed, cleanup of old temporary folders or root creation, then per
/// agent its scope folder, its moves and its bootstrap.
fn build_actions(
    ctx: &Ctx<'_>,
    plans: &[SkillPlan],
    resolved: &Resolved,
    env: &dyn MigrateEnv,
    run_id: &str,
) -> (Vec<FsAction>, bool) {
    let root = &ctx.prepared.root;
    let mut actions = Actions { list: Vec::new() };
    if !ctx.prepared.sources.is_empty() {
        return explicit_actions(ctx.prepared, plans, env, run_id);
    }
    if needs_seed(resolved, ctx.request.config.as_deref()) {
        let config = selected_config(resolved, ctx.request.config.as_deref());
        actions.push(FsOp::SeedConfig, None, Some(&config), None);
    }
    let processed: Vec<&AgentFolder> = ctx
        .prepared
        .agents
        .iter()
        .filter(|a| a.state == AgentState::Found)
        .collect();
    root_actions(&mut actions, root, &processed);
    let boot = bootstrap(env);
    let backups = super::bootstrap_backups(env).join(run_id);
    let mut needs_source = false;
    for agent in processed {
        needs_source |= agent_actions(&mut actions, agent, plans, root, &boot, &backups, run_id);
    }
    (actions.list, needs_source && !boot.source.is_dir())
}

/// Preview of the closing build. It uses no model, so a dry run stays cheap and offline.
///
/// If nothing changes on disk, no build runs. If the preview itself fails, the plan carries a
/// warning and the plain state of the index file, and planning goes on.
fn index_plan(
    ctx: &Ctx<'_>,
    plans: &[SkillPlan],
    resolved: &Resolved,
    warnings: &mut Vec<Warning>,
) -> IndexPlan {
    if !plans.iter().any(|p| is_change(p.disposition)) {
        return index_without_build(ctx, resolved);
    }
    let planned: Vec<crate::indexing::index::PlannedSkill> = plans
        .iter()
        .filter(|p| {
            matches!(
                p.disposition,
                Disposition::MoveGlobal | Disposition::MoveScope
            )
        })
        .filter_map(planned_skill)
        .collect();
    let mut index = preview(ctx, &planned, resolved).unwrap_or_else(|message| {
        warnings.push(Warning {
            code: "index_preview_failed".to_owned(),
            message: t!(msg::MIGRATE_PLAN_BUILD_PREVIEW_FAILED, message = message),
            skill: None,
            agent: None,
        });
        crate::indexing::index::inspect_for_migrate(&ctx.prepared.index)
    });
    index.action = IndexAction::IncrementalBuild;
    index
}

/// The index section for a run that moves nothing: the index state is shown, no work is planned.
fn index_without_build(ctx: &Ctx<'_>, resolved: &Resolved) -> IndexPlan {
    let preview = preview(ctx, &[], resolved)
        .unwrap_or_else(|_| crate::indexing::index::inspect_for_migrate(&ctx.prepared.index));
    IndexPlan {
        action: IndexAction::None,
        index_missing: false,
        add: Vec::new(),
        update: Vec::new(),
        remove: Vec::new(),
        ..preview
    }
}

/// A skill as it will appear in the index after the move, at its destination path.
///
/// Only a scope move carries an agent name. A global skill belongs to no agent.
pub(super) fn planned_skill(plan: &SkillPlan) -> Option<crate::indexing::index::PlannedSkill> {
    let dest = PathBuf::from(plan.destination.as_ref()?);
    let embedding_text =
        crate::indexing::index::planned_embedding_text(&Path::new(&plan.source).join("SKILL.md"))?;
    let agent = plan
        .agent
        .clone()
        .filter(|_| plan.disposition == Disposition::MoveScope);
    Some(crate::indexing::index::PlannedSkill {
        name: plan.name.clone(),
        agent,
        file: paths::slashes(&dest.join("SKILL.md")),
        embedding_text,
    })
}

/// A copy of the resolution whose root and index match the plan.
///
/// The closing build must use the root and index that the plan chose.
/// The settings alone could give other values.
pub fn resolved_for(resolved: &Resolved, root: &Path, index: &Path) -> Resolved {
    let mut copy = resolved.clone();
    if !resolved.inferred_root && paths::key(root) != paths::key(&resolved.root) {
        copy.extra_roots.insert(0, resolved.root.clone());
    }
    copy.extra_roots
        .retain(|other| paths::key(root) != paths::key(other));
    copy.root = root.to_path_buf();
    copy.index_path = index.to_path_buf();
    copy.explicit_index = true;
    copy.inferred_root = false;
    copy
}

/// Build overrides for the closing build.
pub fn build_overrides(
    request_config: Option<&Path>,
    root: &Path,
    index: &Path,
) -> crate::indexing::config::Overrides {
    crate::indexing::config::Overrides {
        config: request_config.map(Path::to_path_buf),
        output: Some(index.to_path_buf()),
        skills_root: Some(root.to_path_buf()),
        ..Default::default()
    }
}

/// Ask the index code what a build would do for these skills, without writing or embedding.
///
/// A root that does not exist yet has no index to compare with, so it takes a shortcut.
fn preview(
    ctx: &Ctx<'_>,
    planned: &[crate::indexing::index::PlannedSkill],
    resolved: &Resolved,
) -> Result<IndexPlan, String> {
    let mut copy = resolved_for(resolved, &ctx.prepared.root, &ctx.prepared.index);
    if !ctx.prepared.root.exists() && copy.extra_roots.is_empty() {
        return Ok(crate::indexing::index::preview_new_root(
            &ctx.prepared.root,
            &ctx.prepared.index,
            planned,
        ));
    }
    if !ctx.prepared.root.exists() {
        copy.root = copy.extra_roots.remove(0);
    }
    let overrides = build_overrides(
        ctx.request.config.as_deref(),
        &copy.root,
        &ctx.prepared.index,
    );
    let config = crate::indexing::config::Config::from_settings(&copy, &overrides)?;
    crate::indexing::index::preview(&config, planned)
}

/// The per-agent section of the plan: folders, found state and counts.
fn agent_plans(prepared: &Prepared, plans: &[SkillPlan]) -> Vec<AgentPlan> {
    prepared
        .agents
        .iter()
        .map(|agent| {
            let mine: Vec<&SkillPlan> = plans
                .iter()
                .filter(|p| p.agent.as_deref() == Some(&agent.name))
                .collect();
            let selected = mine.iter().filter(|p| is_change(p.disposition)).count();
            AgentPlan {
                name: agent.name.clone(),
                home: paths::display(&agent.home),
                skill_folder: paths::display(&agent.skill_folder),
                redirect_variable: agent.redirect_variable.clone(),
                found: agent.state == AgentState::Found,
                candidates: mine.len(),
                selected,
                skipped: mine.len() - selected,
                scope_folder: paths::display(&prepared.root.join(format!(".{}", agent.name))),
            }
        })
        .collect()
}

/// The per-source section of the plan for explicit sources.
fn source_plans(prepared: &Prepared, plans: &[SkillPlan]) -> Vec<SourcePlan> {
    prepared
        .sources
        .iter()
        .map(|source| {
            let skill_folder = paths::display(source);
            let mine: Vec<_> = plans
                .iter()
                .filter(|p| p.source_folder() == skill_folder)
                .collect();
            let selected = mine.iter().filter(|p| is_change(p.disposition)).count();
            SourcePlan {
                skill_folder,
                candidates: mine.len(),
                selected,
                skipped: mine.len() - selected,
            }
        })
        .collect()
}

/// The warning code and text for one agent, or none when the agent needs no warning.
fn agent_message(agent: &AgentFolder, env: &dyn MigrateEnv) -> Option<(&'static str, String)> {
    match &agent.state {
        AgentState::Found => found_message(agent, env),
        // Rejected by `reject_missing_folders` before a plan is built.
        AgentState::Missing => None,
        AgentState::RedirectMissing => Some(("agent_folder_missing", redirect_message(agent))),
        AgentState::Unreadable(why) => Some(("agent_unreadable", unreadable_message(agent, why))),
        AgentState::SameFolder(first) => {
            Some(("agent_same_folder", same_folder_message(agent, first)))
        }
    }
}

/// A warning only for an agent that was found automatically.
fn found_message(agent: &AgentFolder, env: &dyn MigrateEnv) -> Option<(&'static str, String)> {
    agent
        .discovered
        .then(|| ("agent_discovered", discovered_message(agent, env)))
}

/// Text for an agent whose skill folder does not exist.
fn missing_message(agent: &AgentFolder) -> String {
    t!(
        msg::MIGRATE_PLAN_BUILD_AGENT_MISSING,
        agent = agent.name.as_str(),
        folder = paths::display(&agent.skill_folder)
    )
}

/// Text for an agent whose home folder is redirected and missing.
fn redirect_message(agent: &AgentFolder) -> String {
    t!(
        msg::MIGRATE_PLAN_BUILD_AGENT_REDIRECT,
        agent = agent.name.as_str(),
        variable = agent.redirect_variable.clone().unwrap_or_default(),
        home = paths::display(&agent.home)
    )
}

/// Text for an agent whose skill folder cannot be read.
fn unreadable_message(agent: &AgentFolder, why: &str) -> String {
    t!(
        msg::MIGRATE_PLAN_BUILD_AGENT_UNREADABLE,
        agent = agent.name.as_str(),
        folder = paths::display(&agent.skill_folder),
        why = why
    )
}

/// Text for an agent that shares its folder with an earlier agent.
fn same_folder_message(agent: &AgentFolder, first: &str) -> String {
    t!(
        msg::MIGRATE_PLAN_BUILD_AGENT_SAME_FOLDER,
        agent = agent.name.as_str(),
        first = first
    )
}

/// One warning per agent that needs one, in agent order.
fn agent_warnings(prepared: &Prepared, env: &dyn MigrateEnv) -> Vec<Warning> {
    prepared
        .agents
        .iter()
        .filter_map(|agent| {
            agent_message(agent, env).map(|(code, message)| Warning {
                code: code.to_owned(),
                message,
                skill: None,
                agent: Some(agent.name.clone()),
            })
        })
        .collect()
}

/// Text for an agent that discovery found automatically.
fn discovered_message(agent: &AgentFolder, env: &dyn MigrateEnv) -> String {
    let relative = env
        .profile_dir()
        .and_then(|profile| {
            agent
                .home
                .strip_prefix(&profile)
                .ok()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
        })
        .unwrap_or_else(|| paths::slashes(&agent.home));
    t!(
        msg::MIGRATE_PLAN_BUILD_AGENT_DISCOVERED,
        agent = agent.name.as_str(),
        relative = relative
    )
}

/// Quote a value for a printed command line when it holds characters a shell would split on.
pub(super) fn quote(text: &str) -> String {
    if text.is_empty() || text.contains([' ', '"', '\'', '|', '&', '(', ')']) {
        format!("\"{}\"", text.replace('"', "\\\""))
    } else {
        text.to_owned()
    }
}

/// Append the path options (`--skills-root`, `--index-path`, `--config`) that were given.
fn push_path_options(base: &mut String, request: &MigrateRequest) {
    for (flag, value) in [
        ("--skills-root", &request.skills_root),
        ("--index-path", &request.index_path),
        ("--config", &request.config),
    ] {
        if let Some(value) = value {
            base.push_str(&format!(" {flag} {}", quote(&paths::display(value))));
        }
    }
}

/// The invocation as parsed, without the run-only flags.
#[allow(clippy::cognitive_complexity)] // Replay the supplied filters in argument order.
fn base_command(request: &MigrateRequest, sources: &[PathBuf]) -> String {
    let mut base = "skill-finder migrate".to_owned();
    if sources.is_empty() {
        base.push_str(&format!(" --agent {}", request.agents.join(",")));
    }
    for source in sources {
        base.push_str(&format!(
            " --skill-source {}",
            quote(&paths::display(source))
        ));
    }
    if let Some(name) = &request.index_name {
        base += &format!(" --index-name {}", quote(name))
    }
    if let Some(p) = &request.wildcard {
        base += &format!(" '{}'", p.replace('\'', "''"))
    }
    if let Some(regex) = &request.regex {
        base.push_str(&format!(" --regex {}", quote(regex)));
    }
    if request.exclude {
        base.push_str(" --exclude");
    }
    push_path_options(&mut base, request);
    base
}

/// Append a flag to the text when the condition holds.
fn push_flag(text: &mut String, on: bool, flag: &str) {
    if on {
        text.push_str(flag);
    }
}

/// The invocation as parsed, and the command that runs the plan.
///
/// The second command is what a person or a tool can run to do the plan for real. It adds
/// `--no-confirm` and, for a dry run without a pattern, `--regex ".*"` to repeat the same
/// all-skills selection without the checklist.
fn commands(
    request: &MigrateRequest,
    sources: &[PathBuf],
    rebuild_first: bool,
) -> (String, String) {
    let base = base_command(request, sources);
    let mut command = base.clone();
    push_flag(&mut command, request.no_confirm, " --no-confirm");
    push_flag(&mut command, request.force_rebuild, " --force-rebuild");
    push_flag(&mut command, request.dry_run, " --dry-run");
    let mut real_command = base;
    push_flag(
        &mut real_command,
        request.dry_run && request.regex.is_none() && request.wildcard.is_none(),
        " --regex \".*\"",
    );
    real_command.push_str(" --no-confirm");
    push_flag(
        &mut real_command,
        rebuild_first || request.force_rebuild,
        " --force-rebuild",
    );
    (command, real_command)
}

/// A warning for each temporary folder that an interrupted run left behind.
/// A dry run only lists them. A real run removes them.
fn leftover_warnings(actions: &[FsAction]) -> Vec<Warning> {
    actions
        .iter()
        .filter(|a| {
            a.op == FsOp::Remove
                && a.digest.is_none()
                && a.destination.is_none()
                && a.source
                    .as_deref()
                    .is_some_and(|s| s.contains(".migrating-"))
        })
        .map(|a| Warning {
            code: "leftover_temp".to_owned(),
            message: t!(
                msg::MIGRATE_PLAN_BUILD_LEFTOVER_TEMP,
                path = a.source.clone().unwrap_or_default()
            ),
            skill: None,
            agent: None,
        })
        .collect()
}

/// A warning for each copy left in place because of a conflict, so it is not missed.
fn conflict_warnings(plans: &[SkillPlan]) -> Vec<Warning> {
    plans
        .iter()
        .filter(|p| p.disposition == Disposition::SkipConflict)
        .map(|p| Warning {
            code: "conflict".to_owned(),
            message: t!(
                msg::MIGRATE_PLAN_BUILD_CONFLICT_STAYS,
                name = p.name.as_str(),
                holder = p.holder(),
                reason = p.reason_text().trim_end_matches('.')
            ),
            skill: Some(p.name.clone()),
            agent: p.agent.clone(),
        })
        .collect()
}

/// Counts per stage for the summary. They come from the same entries as the lists.
pub(super) fn totals(plans: &[SkillPlan], index: &IndexPlan) -> Totals {
    let count = |d: Disposition| plans.iter().filter(|p| p.disposition == d).count();
    Totals {
        move_global: count(Disposition::MoveGlobal),
        move_scope: count(Disposition::MoveScope),
        remove_duplicate: count(Disposition::RemoveDuplicate),
        not_moved: plans.iter().filter(|p| is_skip(p.disposition)).count(),
        index_add: index.add.len(),
        index_update: index.update.len(),
        index_remove: index.remove.len(),
    }
}

/// Build the plan from what was read. Writes nothing.
///
/// This is the single place where the plan is made. The dry run prints its result and the real
/// run executes it. The exit code is 1 only when the bootstrap source is missing.
#[allow(clippy::cognitive_complexity)] // Keep report version and source selection together.
pub fn build(
    request: &MigrateRequest,
    resolved: &Resolved,
    env: &dyn MigrateEnv,
    prepared: &Prepared,
) -> Result<MigratePlan, MigrateError> {
    let ctx = Ctx { request, prepared };
    let mut plans = base_plans(prepared);
    for group in groups(prepared) {
        decide_group(&ctx, &group, &mut plans)?;
    }
    let run_id = env.run_id();
    let (fs_actions, missing_bootstrap) = build_actions(&ctx, &plans, resolved, env, &run_id);
    check_secondary_writes(
        &fs_actions,
        &resolved_for(resolved, &prepared.root, &prepared.index).extra_roots,
    )?;
    let mut warnings = agent_warnings(prepared, env);
    if resolved.ignored > 0 {
        warnings.push(Warning {
            code: "extra_skill_roots".into(),
            message: t!(
                msg::SETTINGS_EXTRA_ROOTS,
                path = paths::display(&prepared.root),
                count = resolved.ignored
            ),
            skill: None,
            agent: None,
        });
    }
    warnings.extend(conflict_warnings(&plans));
    warnings.extend(leftover_warnings(&fs_actions));
    if missing_bootstrap {
        warnings.push(Warning {
            code: "bootstrap_source_missing".to_owned(),
            message: t!(
                msg::MIGRATE_PLAN_BUILD_BOOTSTRAP_SOURCE_MISSING,
                path = paths::display(&super::bootstrap_source(env))
            ),
            skill: None,
            agent: None,
        });
    }
    let index = index_plan(&ctx, &plans, resolved, &mut warnings);
    let (command, real_command) = commands(request, &prepared.sources, index.rebuild_first);
    Ok(MigratePlan {
        report_version: if request.wildcard.is_some() {
            3
        } else if prepared.sources.is_empty() {
            1
        } else {
            2
        },
        dry_run: request.dry_run,
        command,
        real_command,
        skills_root: paths::display(&prepared.root),
        index_path: paths::display(&prepared.index),
        agents: agent_plans(prepared, &plans),
        sources: source_plans(prepared, &plans),
        selection: Selection {
            mode: prepared.selector.mode(),
            regex: request.regex.clone(),
            wildcard: request.wildcard.clone(),
            exclude: request.exclude,
        },
        totals: totals(&plans, &index),
        skills: plans,
        fs_actions,
        index,
        warnings,
        exit_code: i32::from(missing_bootstrap),
    })
}

fn check_secondary_writes(actions: &[FsAction], others: &[PathBuf]) -> Result<(), MigrateError> {
    for action in actions.iter().filter(|a| a.op != FsOp::Verify) {
        let Some(path) = action.destination.as_deref().map(Path::new) else {
            continue;
        };
        if let Some(root) = others.iter().find(|r| paths::inside(path, r)) {
            return Err(MigrateError::new(
                2,
                t!(
                    msg::SETTINGS_SECONDARY,
                    path = path.display(),
                    root = root.display()
                ),
            ));
        }
    }
    Ok(())
}
