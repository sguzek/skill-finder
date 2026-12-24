//! Text reports: the seven-stage dry-run report and the grouped output of a real run.
//!
//! The dry run exists so that a person can check every planned change before a real run. This
//! module turns a `MigratePlan` (or a finished run) into text for that person. Tools must use
//! the JSON report instead, because the wording here may change between versions.
//!
//! The stages have a fixed order, the same as the order of execution. A stage with nothing in
//! it still prints its heading and `none`, so a reader can tell "nothing" from "forgotten".
//! A folder is printed once as a group heading, and its skills follow one per line. Lines stay
//! within 78 columns, and long paths wrap only at a separator.
//!
//! This module only formats. It must not read the disk or decide anything about the plan.
//! All visible words come from the message catalogue so that they can be translated.

use super::plan::*;
use crate::i18n::{msg, t};
use std::collections::BTreeMap;

/// Maximum line width of the report, as the contract requires. It fits a narrow terminal.
const WIDTH: usize = 78;

/// The report under construction. It keeps the width rule in one place, so no stage can
/// produce a line that is too long.
struct Out {
    text: String,
}

impl Out {
    fn new() -> Self {
        Self {
            text: String::new(),
        }
    }

    /// One logical line. Wrap at a separator when it fits within the report width.
    fn line(&mut self, indent: usize, text: &str) {
        let mut pad = indent;
        let mut rest: Vec<char> = text.chars().collect();
        while pad + rest.len() > WIDTH {
            let room = WIDTH.saturating_sub(pad).max(1);
            let cut = break_at(&rest, room).unwrap_or(room);
            let head: String = rest[..cut].iter().collect();
            self.push(pad, head.trim_end());
            rest = rest[cut..]
                .iter()
                .skip_while(|c| **c == ' ')
                .copied()
                .collect();
            pad = indent + 4;
        }
        let tail: String = rest.iter().collect();
        self.push(pad, &tail);
    }

    /// Append one finished line, with its indent.
    fn push(&mut self, pad: usize, text: &str) {
        self.text.push_str(&" ".repeat(pad));
        self.text.push_str(text);
        self.text.push('\n');
    }

    fn blank(&mut self) {
        self.text.push('\n');
    }

    /// The text for a stage that has nothing to report.
    fn none(&mut self) {
        self.line(2, &t!(msg::MIGRATE_REPORT_TEXT_NONE));
    }
}

/// Position after which a line can break, within `room` characters.
fn break_at(chars: &[char], room: usize) -> Option<usize> {
    let limit = room.min(chars.len().saturating_sub(1));
    let is_break = |c: char| matches!(c, '\\' | '/' | ' ');
    (1..=limit).rev().find(|i| is_break(chars[*i - 1]))
}

/// The source folder of a skill. A named agent uses its resolved skill folder. An explicit
/// source uses the parent of the skill.
fn skill_folder<'a>(plan: &'a MigratePlan, skill: &'a SkillPlan) -> &'a str {
    if skill.agent.is_none() {
        return skill.source_folder();
    }
    plan.agents
        .iter()
        .find(|a| Some(a.name.as_str()) == skill.agent.as_deref())
        .map_or("", |a| a.skill_folder.as_str())
}

/// Skills with the given dispositions, grouped by source folder in order of first appearance.
fn by_source<'a>(
    plan: &'a MigratePlan,
    wanted: &[Disposition],
) -> Vec<(String, Vec<&'a SkillPlan>)> {
    let mut groups: Vec<(String, Vec<&SkillPlan>)> = Vec::new();
    for skill in plan
        .skills
        .iter()
        .filter(|s| wanted.contains(&s.disposition))
    {
        let folder = skill_folder(plan, skill).to_owned();
        match groups.iter_mut().find(|(f, _)| *f == folder) {
            Some((_, list)) => list.push(skill),
            None => groups.push((folder, vec![skill])),
        }
    }
    groups
}

/// The heading of one numbered stage, after a blank line.
fn stage_title(out: &mut Out, number: usize, title: &str) {
    out.blank();
    out.line(
        0,
        &t!(
            msg::MIGRATE_REPORT_TEXT_STAGE_HEADING,
            number = number,
            title = title
        ),
    );
}

/// The selection rule in words, for the heading of stage 1.
fn selection_text(selection: &Selection) -> String {
    let pattern = selection
        .regex
        .clone()
        .or_else(|| selection.wildcard.clone())
        .unwrap_or_default();
    match selection.mode {
        SelectionMode::All => t!(msg::MIGRATE_REPORT_TEXT_SELECTION_ALL),
        SelectionMode::Regex | SelectionMode::Wildcard => {
            t!(msg::MIGRATE_REPORT_TEXT_SELECTION_REGEX, pattern = pattern)
        }
        SelectionMode::RegexExclude | SelectionMode::WildcardExclude => t!(
            msg::MIGRATE_REPORT_TEXT_SELECTION_REGEX_EXCLUDE,
            pattern = pattern
        ),
    }
}

/// The text "N candidates, N selected" for one source.
fn source_counts(candidates: usize, selected: usize, skipped: usize) -> String {
    t!(
        msg::MIGRATE_REPORT_TEXT_SOURCE_COUNTS,
        candidates = candidates,
        selected = selected,
        skipped = skipped
    )
}

/// The resolved skill folder of a source, indented under its count line.
fn skills_folder_line(out: &mut Out, folder: &str) {
    out.line(
        10,
        &t!(msg::MIGRATE_REPORT_TEXT_SKILLS_FOLDER, folder = folder),
    );
}

/// Stage 1: what was found in each source and how many skills were selected.
fn stage_selection(out: &mut Out, plan: &MigratePlan) {
    let selection = selection_text(&plan.selection);
    stage_title(
        out,
        1,
        &t!(
            msg::MIGRATE_REPORT_TEXT_SELECTION_TITLE,
            selection = selection
        ),
    );
    for agent in &plan.agents {
        agent_selection_lines(out, agent);
    }
    for source in &plan.sources {
        out.line(
            2,
            &source_counts(source.candidates, source.selected, source.skipped),
        );
        skills_folder_line(out, &source.skill_folder);
    }
    if plan.agents.is_empty() && plan.sources.is_empty() {
        out.none();
    }
}

/// The count line of one agent, its skills folder, and its redirect when one is set.
fn agent_selection_lines(out: &mut Out, agent: &AgentPlan) {
    let note = if agent.found {
        String::new()
    } else {
        skipped_note(agent)
    };
    let counts = source_counts(agent.candidates, agent.selected, agent.skipped);
    out.line(
        2,
        &t!(
            msg::MIGRATE_REPORT_TEXT_AGENT_LINE,
            name = agent.name.as_str(),
            counts = counts,
            note = note
        ),
    );
    skills_folder_line(out, &agent.skill_folder);
    if let Some(variable) = &agent.redirect_variable {
        out.line(
            10,
            &t!(
                msg::MIGRATE_REPORT_TEXT_HOME_REDIRECTED,
                variable = variable.as_str()
            ),
        );
    }
}

/// The note for an agent that was skipped: its redirect variable points to a missing folder, or
/// the folder cannot be used.
fn skipped_note(agent: &AgentPlan) -> String {
    match &agent.redirect_variable {
        Some(variable) => t!(
            msg::MIGRATE_REPORT_TEXT_SKIPPED_REDIRECT_MISSING,
            variable = variable.as_str()
        ),
        None => t!(msg::MIGRATE_REPORT_TEXT_SKIPPED_NOT_USABLE),
    }
}

/// The group heading that names a source folder once, above the skills taken from it.
fn from_line(out: &mut Out, indent: usize, folder: &str) {
    out.line(indent, &t!(msg::MIGRATE_REPORT_TEXT_FROM, folder = folder));
}

/// Stage 2: skills that move to the global root, grouped by source folder.
fn stage_move_global(out: &mut Out, plan: &MigratePlan) {
    let groups = by_source(plan, &[Disposition::MoveGlobal]);
    let count: usize = groups.iter().map(|(_, l)| l.len()).sum();
    stage_title(
        out,
        2,
        &t!(msg::MIGRATE_REPORT_TEXT_MOVE_GLOBAL_TITLE, count = count),
    );
    if groups.is_empty() {
        return out.none();
    }
    for (folder, skills) in groups {
        from_line(out, 2, &folder);
        out.line(
            4,
            &t!(
                msg::MIGRATE_REPORT_TEXT_TO,
                root = plan.skills_root.as_str()
            ),
        );
        skills.iter().for_each(|s| out.line(6, &s.name));
    }
}

/// Stage 3: skills that differ between agents and move to agent scope folders.
fn stage_move_scope(out: &mut Out, plan: &MigratePlan) {
    let names = scope_skill_names(plan);
    stage_title(
        out,
        3,
        &t!(
            msg::MIGRATE_REPORT_TEXT_MOVE_SCOPE_TITLE,
            count = names.len()
        ),
    );
    if names.is_empty() {
        return out.none();
    }
    for name in names {
        scope_group_lines(out, plan, name);
    }
}

/// Distinct names of the skills that move to agent scopes, in order of first appearance.
fn scope_skill_names(plan: &MigratePlan) -> Vec<&str> {
    let mut names: Vec<&str> = Vec::new();
    for skill in plan
        .skills
        .iter()
        .filter(|s| s.disposition == Disposition::MoveScope)
    {
        if !names.contains(&skill.name.as_str()) {
            names.push(&skill.name);
        }
    }
    names
}

/// The agent names joined into one phrase.
fn joined_agents(agents: &[&str]) -> String {
    let mut parts = agents.iter();
    let first = parts.next().map(|a| (*a).to_owned()).unwrap_or_default();
    parts.fold(first, |left, right| {
        t!(
            msg::MIGRATE_REPORT_TEXT_AGENTS_JOINED,
            left = left,
            right = *right
        )
    })
}

/// The files in which the copies of a skill differ.
fn differing_files(copy: &SkillPlan) -> String {
    match &copy.reason {
        Some(SkillReason::Differs(files)) => files.join(", "),
        _ => copy.reason_text(),
    }
}

/// The heading for one skill that differs between agents, then one line per agent copy.
fn scope_group_lines(out: &mut Out, plan: &MigratePlan, name: &str) {
    let copies: Vec<&SkillPlan> = plan
        .skills
        .iter()
        .filter(|s| s.name == name && s.disposition == Disposition::MoveScope)
        .collect();
    let agents: Vec<&str> = copies.iter().map(|s| s.holder()).collect();
    let files = differing_files(copies[0]);
    out.line(
        2,
        &t!(
            msg::MIGRATE_REPORT_TEXT_SCOPE_DIFFERS,
            name = name,
            agents = joined_agents(&agents),
            files = files
        ),
    );
    for copy in copies {
        out.line(
            4,
            &t!(
                msg::MIGRATE_REPORT_TEXT_COPY_DESTINATION,
                holder = copy.holder(),
                destination = copy.destination.clone().unwrap_or_default()
            ),
        );
    }
}

/// Stage 4: duplicate copies that are removed after a verified match.
fn stage_remove(out: &mut Out, plan: &MigratePlan) {
    let groups = by_source(plan, &[Disposition::RemoveDuplicate]);
    let count: usize = groups.iter().map(|(_, l)| l.len()).sum();
    stage_title(
        out,
        4,
        &t!(msg::MIGRATE_REPORT_TEXT_REMOVE_TITLE, count = count),
    );
    if groups.is_empty() {
        return out.none();
    }
    let text = if plan.sources.is_empty() {
        t!(msg::MIGRATE_REPORT_TEXT_REMOVE_INTRO_AGENT)
    } else {
        t!(msg::MIGRATE_REPORT_TEXT_REMOVE_INTRO_SOURCE)
    };
    out.line(2, &text);
    for (folder, skills) in groups {
        from_line(out, 4, &folder);
        skills.iter().for_each(|s| out.line(6, &s.name));
    }
}

/// The groups of stage 5, in display order. The short label is not shown to a reader.
/// A conflict has a different meaning for explicit sources (copies differ) and for named agents
/// (the root holds a different skill), so the title depends on `explicit`.
fn not_moved_groups(explicit: bool) -> [(String, &'static str, Disposition); 6] {
    let conflict = if explicit {
        t!(msg::MIGRATE_REPORT_TEXT_GROUP_CONFLICT_EXPLICIT)
    } else {
        t!(msg::MIGRATE_REPORT_TEXT_GROUP_CONFLICT_ROOT)
    };
    [
        (conflict, "conflict", Disposition::SkipConflict),
        (
            t!(msg::MIGRATE_REPORT_TEXT_GROUP_LINK),
            "link",
            Disposition::SkipLink,
        ),
        (
            t!(msg::MIGRATE_REPORT_TEXT_GROUP_PLUGIN),
            "plugin",
            Disposition::SkipPlugin,
        ),
        (
            t!(msg::MIGRATE_REPORT_TEXT_GROUP_INVALID),
            "invalid",
            Disposition::SkipInvalid,
        ),
        (
            t!(msg::MIGRATE_REPORT_TEXT_GROUP_BOOTSTRAP),
            "bootstrap",
            Disposition::SkipBootstrap,
        ),
        (
            t!(msg::MIGRATE_REPORT_TEXT_GROUP_UNSELECTED),
            "unselected",
            Disposition::SkipUnselected,
        ),
    ]
}

/// A skill name followed by the reason that it stays.
fn skill_with_reason(skill: &SkillPlan, reason: &str) -> String {
    t!(
        msg::MIGRATE_REPORT_TEXT_SKILL_REASON,
        name = skill.name.as_str(),
        reason = reason
    )
}

/// One line of stage 5. Each kind of skip shows what helps the reader most: a link shows its
/// target, a plugin shows its owner, and a conflict shows why.
fn not_moved_line(skill: &SkillPlan) -> String {
    let reason = skill.reason_text();
    match skill.disposition {
        Disposition::SkipLink => link_line(skill, &reason),
        Disposition::SkipPlugin => plugin_line(skill),
        Disposition::SkipInvalid | Disposition::SkipUnselected => skill_with_reason(skill, &reason),
        Disposition::SkipBootstrap => reason,
        Disposition::SkipConflict if skill.agent.is_none() => skill_with_reason(skill, &reason),
        _ => skill.name.clone(),
    }
}

/// A link line: the owner the link points at, when it is known.
fn link_line(skill: &SkillPlan, reason: &str) -> String {
    match &skill.owner {
        Some(owner) => t!(
            msg::MIGRATE_REPORT_TEXT_LINK_OWNER,
            name = skill.name.as_str(),
            owner = owner.as_str(),
            reason = reason
        ),
        None => t!(
            msg::MIGRATE_REPORT_TEXT_LINK_PLAIN,
            name = skill.name.as_str(),
            reason = reason
        ),
    }
}

/// A plugin line: the plugin name when known, and the agent that keeps it registered.
fn plugin_line(skill: &SkillPlan) -> String {
    let keeper = skill
        .agent
        .clone()
        .unwrap_or_else(|| t!(msg::MIGRATE_REPORT_TEXT_OWNING_APPLICATION));
    match &skill.owner {
        Some(owner) => t!(
            msg::MIGRATE_REPORT_TEXT_PLUGIN_OWNER,
            name = skill.name.as_str(),
            owner = owner.as_str(),
            keeper = keeper
        ),
        None => t!(
            msg::MIGRATE_REPORT_TEXT_PLUGIN_PACKAGE,
            name = skill.name.as_str(),
            keeper = keeper
        ),
    }
}

/// Stage 5: skills that stay where they are, grouped by reason, then by source folder.
/// A skill that stays is still advertised by its agent, so the reader must know why.
fn stage_not_moved(out: &mut Out, plan: &MigratePlan) {
    let count = plan.totals.not_moved;
    stage_title(
        out,
        5,
        &t!(msg::MIGRATE_REPORT_TEXT_NOT_MOVED_TITLE, count = count),
    );
    if count == 0 {
        return out.none();
    }
    for (title, _, disposition) in not_moved_groups(!plan.sources.is_empty()) {
        let groups = by_source(plan, &[disposition]);
        if groups.is_empty() {
            continue;
        }
        out.line(
            2,
            &t!(msg::MIGRATE_REPORT_TEXT_GROUP_HEADING, title = title),
        );
        for (folder, skills) in groups {
            from_line(out, 4, &folder);
            skills.iter().for_each(|s| out.line(6, &not_moved_line(s)));
        }
    }
}

/// Stage 6: changes that are not skill moves (new folders, bootstrap installs, configuration
/// seed, leftovers of an earlier run).
fn stage_other(out: &mut Out, plan: &MigratePlan) {
    stage_title(out, 6, &t!(msg::MIGRATE_REPORT_TEXT_OTHER_TITLE));
    let mut any = false;
    for action in &plan.fs_actions {
        if let Some(text) = other_text(plan, action) {
            out.line(2, &text);
            any = true;
        }
    }
    if !any {
        out.none();
    }
}

/// The stage 6 text for one action. Actions that belong to a skill move are not repeated here.
fn other_text(plan: &MigratePlan, action: &FsAction) -> Option<String> {
    let dest = action.destination.clone().unwrap_or_default();
    let source = action.source.clone().unwrap_or_default();
    match action.op {
        FsOp::CreateDir => Some(create_dir_text(plan, &dest)),
        FsOp::SeedConfig => Some(t!(msg::MIGRATE_REPORT_TEXT_SEED_CONFIG, destination = dest)),
        FsOp::InstallBootstrap => Some(install_text(plan, &dest)),
        FsOp::Remove => leftover_text(action, &source),
        _ => None,
    }
}

/// A created folder is a scope folder when an agent names it; otherwise it is the skills root.
fn create_dir_text(plan: &MigratePlan, dest: &str) -> String {
    if plan.agents.iter().any(|a| a.scope_folder == dest) {
        t!(
            msg::MIGRATE_REPORT_TEXT_CREATE_SCOPE_FOLDER,
            destination = dest
        )
    } else {
        t!(
            msg::MIGRATE_REPORT_TEXT_CREATE_SKILLS_ROOT,
            destination = dest
        )
    }
}

/// A removal without a digest of a `.migrating-` folder is a leftover from an earlier run.
fn leftover_text(action: &FsAction, source: &str) -> Option<String> {
    if action.digest.is_none() && source.contains(".migrating-") {
        Some(t!(
            msg::MIGRATE_REPORT_TEXT_REMOVE_LEFTOVER,
            source = source
        ))
    } else {
        None
    }
}

/// A bootstrap install is "new" or "replaces a different copy" with the place of its backup.
fn install_text(plan: &MigratePlan, dest: &str) -> String {
    let backup = plan
        .fs_actions
        .iter()
        .find(|a| a.op == FsOp::Backup && a.source.as_deref() == Some(dest));
    match backup {
        Some(backup) => t!(
            msg::MIGRATE_REPORT_TEXT_INSTALL_REPLACES,
            destination = dest,
            backup = backup.destination.clone().unwrap_or_default()
        ),
        None => t!(msg::MIGRATE_REPORT_TEXT_INSTALL_NEW, destination = dest),
    }
}

/// A split of index entries by scope, for example `global 18, .claude 1`.
fn scope_counts(entries: &[IndexEntry]) -> String {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for entry in entries {
        let key = entry
            .agent
            .as_ref()
            .map_or_else(|| "global".to_owned(), |a| format!(".{a}"));
        *counts.entry(key).or_default() += 1;
    }
    let parts: Vec<String> = counts
        .iter()
        .map(|(k, v)| {
            let scope = if k == "global" {
                t!(msg::MIGRATE_REPORT_TEXT_SCOPE_GLOBAL)
            } else {
                k.clone()
            };
            t!(
                msg::MIGRATE_REPORT_TEXT_SCOPE_COUNT,
                scope = scope,
                count = *v
            )
        })
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        t!(
            msg::MIGRATE_REPORT_TEXT_SCOPE_COUNTS,
            parts = parts.join(", ")
        )
    }
}

/// Stage 7: what the closing index build would do. The preview uses no model, because the plan
/// only compares keys of the prepared descriptions.
fn stage_index(out: &mut Out, plan: &MigratePlan) {
    let index = &plan.index;
    stage_title(
        out,
        7,
        &t!(
            msg::MIGRATE_REPORT_TEXT_INDEX_TITLE,
            mode = index_mode(index)
        ),
    );
    if index.action == IndexAction::None {
        out.none();
        index_status_line(out, index);
        return index_path_line(out, plan);
    }
    out.line(2, &index_counts_line(index));
    index_status_line(out, index);
    index_path_line(out, plan);
    let model = index
        .model
        .clone()
        .unwrap_or_else(|| t!(msg::MIGRATE_REPORT_TEXT_MODEL_UNKNOWN));
    out.line(2, &t!(msg::MIGRATE_REPORT_TEXT_MODEL, model = model));
    index_entry_lines(out, index);
}

/// The path of the index that the build would use.
fn index_path_line(out: &mut Out, plan: &MigratePlan) {
    out.line(
        2,
        &t!(
            msg::MIGRATE_REPORT_TEXT_INDEX_PATH,
            path = plan.index_path.as_str()
        ),
    );
}

/// Says whether the index file is missing, usable or unusable. When a rebuild is needed first,
/// it also says so, so the user knows that a real run will ask a question.
fn index_status_line(out: &mut Out, index: &IndexPlan) {
    match index.availability() {
        IndexAvailability::Missing => out.line(2, &t!(msg::MIGRATE_REPORT_TEXT_INDEX_MISSING_YES)),
        IndexAvailability::Ready => out.line(2, &t!(msg::MIGRATE_REPORT_TEXT_INDEX_MISSING_NO)),
        IndexAvailability::Unusable => {
            let reason = index
                .reason
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default();
            out.line(
                2,
                &t!(msg::MIGRATE_REPORT_TEXT_INDEX_UNUSABLE, reason = reason),
            );
        }
    }
    if index.rebuild_first {
        out.line(
            2,
            &t!(
                msg::MIGRATE_REPORT_TEXT_INDEX_REBUILD_FIRST,
                encoder = IndexReason::DifferentEncoder.to_string()
            ),
        );
    }
}

/// The mode shown in the stage heading.
fn index_mode(index: &IndexPlan) -> String {
    if index.action == IndexAction::IncrementalBuild {
        t!(msg::MIGRATE_REPORT_TEXT_INDEX_MODE_INCREMENTAL)
    } else {
        t!(msg::MIGRATE_REPORT_TEXT_INDEX_MODE_NONE)
    }
}

/// The add, update and remove counts, each with its split by agent scope.
fn index_counts_line(index: &IndexPlan) -> String {
    let add = t!(
        msg::MIGRATE_REPORT_TEXT_INDEX_ADD_COUNT,
        count = index.add.len(),
        scopes = scope_counts(&index.add)
    );
    let update = t!(
        msg::MIGRATE_REPORT_TEXT_INDEX_UPDATE_COUNT,
        count = index.update.len(),
        scopes = scope_counts(&index.update)
    );
    let remove = t!(
        msg::MIGRATE_REPORT_TEXT_INDEX_REMOVE_COUNT,
        count = index.remove.len(),
        scopes = scope_counts(&index.remove)
    );
    t!(
        msg::MIGRATE_REPORT_TEXT_INDEX_COUNTS,
        add = add,
        update = update,
        remove = remove
    )
}

/// One indented line per planned index entry, labelled Add, Update or Remove.
fn index_entry_lines(out: &mut Out, index: &IndexPlan) {
    for (label, entries) in [
        (msg::MIGRATE_REPORT_TEXT_INDEX_ADD_ENTRY, &index.add),
        (msg::MIGRATE_REPORT_TEXT_INDEX_UPDATE_ENTRY, &index.update),
        (msg::MIGRATE_REPORT_TEXT_INDEX_REMOVE_ENTRY, &index.remove),
    ] {
        entries.iter().for_each(|e| {
            let agent = e
                .agent
                .as_ref()
                .map(|a| format!(" (.{a})"))
                .unwrap_or_default();
            out.line(4, &t!(label, name = e.name.as_str(), agent = agent));
        });
    }
}

/// The closing lines: totals, warnings, the exit code a real run aims for, and the exact
/// command that runs the plan for real.
fn summary(out: &mut Out, plan: &MigratePlan) {
    let t = &plan.totals;
    out.blank();
    out.line(
        0,
        &t!(
            msg::MIGRATE_REPORT_TEXT_SUMMARY,
            global = t!(msg::MIGRATE_REPORT_TEXT_MOVE_COUNT, count = t.move_global),
            scope = t.move_scope,
            removals = t!(
                msg::MIGRATE_REPORT_TEXT_REMOVAL_COUNT,
                count = t.remove_duplicate
            ),
            not_moved = t.not_moved
        ),
    );
    if plan.warnings.is_empty() {
        out.line(0, &t!(msg::MIGRATE_REPORT_TEXT_WARNINGS_NONE));
    } else {
        out.line(
            0,
            &t!(
                msg::MIGRATE_REPORT_TEXT_WARNINGS_COUNT,
                count = plan.warnings.len()
            ),
        );
        plan.warnings.iter().for_each(|w| {
            out.line(
                2,
                &t!(
                    msg::MIGRATE_REPORT_TEXT_WARNING_ITEM,
                    message = w.message.as_str()
                ),
            );
        });
    }
    out.line(
        0,
        &t!(
            msg::MIGRATE_REPORT_TEXT_EXIT_CODE_AIM,
            code = i64::from(plan.exit_code)
        ),
    );
    out.line(
        0,
        &t!(
            msg::MIGRATE_REPORT_TEXT_RUN_FOR_REAL,
            command = plan.real_command.as_str()
        ),
    );
}

/// The skills root line, shown at the top of both report kinds.
fn skills_root_line(out: &mut Out, plan: &MigratePlan) {
    out.line(
        0,
        &t!(
            msg::MIGRATE_REPORT_TEXT_SKILLS_ROOT,
            root = plan.skills_root.as_str()
        ),
    );
}

/// The seven-stage dry-run report.
///
/// The first line says whether nothing is changed (a dry run), so a reader never mistakes a
/// preview for a result. The same text is saved by `--persist-plan` for `.txt`, `.text` and
/// `.md` files.
pub fn render_text(plan: &MigratePlan) -> String {
    let mut out = Out::new();
    out.line(
        0,
        &if plan.dry_run {
            t!(msg::MIGRATE_REPORT_TEXT_HEADING_DRY_RUN)
        } else {
            t!(msg::MIGRATE_REPORT_TEXT_HEADING_PLAN)
        },
    );
    out.line(
        0,
        &t!(
            msg::MIGRATE_REPORT_TEXT_COMMAND,
            command = plan.command.as_str()
        ),
    );
    skills_root_line(&mut out, plan);
    out.line(
        0,
        &t!(
            msg::MIGRATE_REPORT_TEXT_INDEX,
            path = plan.index_path.as_str()
        ),
    );
    stage_selection(&mut out, plan);
    stage_move_global(&mut out, plan);
    stage_move_scope(&mut out, plan);
    stage_remove(&mut out, plan);
    stage_not_moved(&mut out, plan);
    stage_other(&mut out, plan);
    stage_index(&mut out, plan);
    summary(&mut out, plan);
    out.text
}

/// Grouped output of a real run: one heading per source folder, one line per skill, totals.
///
/// The layout follows the dry-run report, so a person can compare the plan and the result.
pub fn render_report(plan: &MigratePlan, report: &MigrateReport) -> String {
    let mut out = Out::new();
    skills_root_line(&mut out, plan);
    let mut folders: Vec<String> = Vec::new();
    for skill in &plan.skills {
        let folder = skill_folder(plan, skill).to_owned();
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    for folder in folders {
        out.blank();
        from_line(&mut out, 0, &folder);
        for skill in plan
            .skills
            .iter()
            .filter(|s| skill_folder(plan, s) == folder)
        {
            out.line(2, &outcome_line(skill, report));
        }
    }
    notes(&mut out, report);
    let t = &report.totals;
    out.blank();
    out.line(
        0,
        &t!(
            msg::MIGRATE_REPORT_TEXT_TOTALS,
            global = t.move_global,
            scope = t.move_scope,
            removed = t.remove_duplicate,
            not_moved = t.not_moved
        ),
    );
    persistence_hints(&mut out, plan);
    out.line(
        0,
        &t!(
            msg::MIGRATE_REPORT_TEXT_EXIT_CODE,
            code = i64::from(report.exit_code)
        ),
    );
    out.text
}

/// One line for a skill: what happened to it, or why it was left in place.
fn outcome_line(skill: &SkillPlan, report: &MigrateReport) -> String {
    let outcome = report
        .outcomes
        .get(&skill.outcome_key())
        .copied()
        .unwrap_or(Outcome::Skipped);
    match (outcome, &skill.reason) {
        (Outcome::Skipped, Some(reason)) if skill.disposition == Disposition::SkipBootstrap => {
            reason.to_string()
        }
        (Outcome::Skipped, Some(reason)) => t!(
            msg::MIGRATE_REPORT_TEXT_OUTCOME_SKIPPED,
            name = skill.name.as_str(),
            reason = reason.to_string()
        ),
        _ => t!(
            msg::MIGRATE_REPORT_TEXT_OUTCOME,
            name = skill.name.as_str(),
            outcome = outcome_word(outcome)
        ),
    }
}

/// The word shown for an outcome.
fn outcome_word(outcome: Outcome) -> String {
    match outcome {
        Outcome::Moved => t!(msg::MIGRATE_REPORT_TEXT_OUTCOME_MOVED),
        Outcome::RemovedDuplicate => t!(msg::MIGRATE_REPORT_TEXT_OUTCOME_REMOVED_DUPLICATE),
        Outcome::Skipped => t!(msg::MIGRATE_REPORT_TEXT_OUTCOME_SKIPPED_WORD),
        Outcome::Failed => t!(msg::MIGRATE_REPORT_TEXT_OUTCOME_FAILED),
    }
}

/// What a note is about, as text. The notes are sorted by this text.
fn note_subject(kind: &NoteKind) -> String {
    match kind {
        NoteKind::CreateFolder(dest) => {
            t!(
                msg::MIGRATE_REPORT_TEXT_NOTE_CREATE_FOLDER,
                dest = dest.as_str()
            )
        }
        NoteKind::ConfigSeed => t!(msg::MIGRATE_REPORT_TEXT_NOTE_CONFIG_SEED),
        NoteKind::SkillReason(skill) => {
            t!(
                msg::MIGRATE_REPORT_TEXT_NOTE_SKILL_REASON,
                skill = skill.as_str()
            )
        }
        NoteKind::Leftover(source) => {
            t!(
                msg::MIGRATE_REPORT_TEXT_NOTE_LEFTOVER,
                source = source.as_str()
            )
        }
        NoteKind::BootstrapBackup => t!(msg::MIGRATE_REPORT_TEXT_NOTE_BOOTSTRAP_BACKUP),
        NoteKind::Bootstrap(dest) => {
            t!(
                msg::MIGRATE_REPORT_TEXT_NOTE_BOOTSTRAP,
                dest = dest.as_str()
            )
        }
        NoteKind::ClosingBuild => t!(msg::MIGRATE_REPORT_TEXT_NOTE_CLOSING_BUILD),
    }
}

/// The result of a note, as text.
fn note_result(status: &NoteStatus) -> String {
    match status {
        NoteStatus::Failed(detail) => {
            t!(
                msg::MIGRATE_REPORT_TEXT_NOTE_FAILED,
                detail = detail.as_str()
            )
        }
        NoteStatus::FailedExitCode(code) => t!(
            msg::MIGRATE_REPORT_TEXT_NOTE_FAILED_EXIT_CODE,
            code = i64::from(*code)
        ),
        NoteStatus::Reason(text) => text.clone(),
    }
}

/// The notes in the order of their subject text, after a blank line.
fn notes(out: &mut Out, report: &MigrateReport) {
    let mut lines: Vec<(String, String)> = report
        .notes
        .iter()
        .map(|note| (note_subject(&note.kind), note_result(&note.status)))
        .collect();
    if lines.is_empty() {
        return;
    }
    lines.sort();
    out.blank();
    for (key, value) in lines {
        out.line(
            0,
            &t!(
                msg::MIGRATE_REPORT_TEXT_EXTRA_OUTCOME,
                key = key,
                value = value
            ),
        );
    }
}

/// Tells the user what to keep for later runs. A root that came only from `--skills-root` is
/// not saved by `migrate`, and an agent found by discovery is not added to the configuration.
fn persistence_hints(out: &mut Out, plan: &MigratePlan) {
    if plan.command.contains("--skills-root") {
        out.line(
            0,
            &t!(
                msg::MIGRATE_REPORT_TEXT_KEEP_ROOT,
                root = plan.skills_root.as_str()
            ),
        );
    }
    for warning in plan
        .warnings
        .iter()
        .filter(|w| w.code == "agent_discovered")
    {
        out.line(0, &warning.message);
    }
}

#[cfg(test)]
mod refactor_tests {
    use super::*;

    fn text_of(write: impl FnOnce(&mut Out)) -> String {
        let mut out = Out::new();
        write(&mut out);
        out.text
    }

    fn skill(name: &str, agent: &str, disposition: Disposition) -> SkillPlan {
        SkillPlan {
            name: name.to_owned(),
            agent: Some(agent.to_owned()),
            disposition,
            ..Default::default()
        }
    }

    fn action(
        op: FsOp,
        source: Option<&str>,
        destination: Option<&str>,
        digest: Option<&str>,
    ) -> FsAction {
        FsAction {
            op,
            source: source.map(str::to_owned),
            destination: destination.map(str::to_owned),
            digest: digest.map(str::to_owned),
            ..Default::default()
        }
    }

    fn entry(name: &str, agent: Option<&str>) -> IndexEntry {
        IndexEntry {
            name: name.to_owned(),
            agent: agent.map(str::to_owned),
            ..Default::default()
        }
    }

    #[test]
    fn a_created_folder_named_by_an_agent_scope_is_a_scope_folder() {
        let agents = vec![AgentPlan {
            scope_folder: "/s/.claude".to_owned(),
            ..Default::default()
        }];
        let plan = MigratePlan {
            agents,
            ..Default::default()
        };
        let got = other_text(
            &plan,
            &action(FsOp::CreateDir, None, Some("/s/.claude"), None),
        );
        assert_eq!(got.as_deref(), Some("Create scope folder /s/.claude"));
    }

    #[test]
    fn any_other_created_folder_is_the_skills_root() {
        let got = other_text(
            &MigratePlan::default(),
            &action(FsOp::CreateDir, None, Some("/root"), None),
        );
        assert_eq!(got.as_deref(), Some("Create skills root /root"));
    }

    #[test]
    fn seeding_the_config_names_the_written_file() {
        let got = other_text(
            &MigratePlan::default(),
            &action(FsOp::SeedConfig, None, Some("/cfg.toml"), None),
        );
        assert_eq!(
            got.as_deref(),
            Some("Write the default agent list to /cfg.toml")
        );
    }

    #[test]
    fn a_bootstrap_install_without_a_backup_is_new() {
        let got = other_text(
            &MigratePlan::default(),
            &action(
                FsOp::InstallBootstrap,
                None,
                Some("/root/skill-finder"),
                None,
            ),
        );
        assert_eq!(
            got.as_deref(),
            Some("Install bootstrap in /root/skill-finder (new)")
        );
    }

    #[test]
    fn a_bootstrap_install_over_another_copy_names_the_backup() {
        let plan = MigratePlan {
            fs_actions: vec![action(
                FsOp::Backup,
                Some("/root/skill-finder"),
                Some("/bak"),
                None,
            )],
            ..Default::default()
        };
        let got = other_text(
            &plan,
            &action(
                FsOp::InstallBootstrap,
                None,
                Some("/root/skill-finder"),
                None,
            ),
        );
        assert_eq!(
            got.as_deref(),
            Some(
                "Install bootstrap in /root/skill-finder (replaces a different copy; backup in /bak)"
            )
        );
    }

    #[test]
    fn a_leftover_migrating_folder_without_a_digest_is_listed() {
        let got = other_text(
            &MigratePlan::default(),
            &action(FsOp::Remove, Some("/r/.migrating-1"), None, None),
        );
        assert_eq!(
            got.as_deref(),
            Some("Remove leftover temporary folder /r/.migrating-1")
        );
    }

    #[test]
    fn a_removal_with_a_digest_or_another_folder_is_not_listed() {
        let plan = MigratePlan::default();
        let with_digest = action(FsOp::Remove, Some("/r/.migrating-1"), None, Some("abc"));
        let other_folder = action(FsOp::Remove, Some("/r/x"), None, None);
        assert_eq!(other_text(&plan, &with_digest), None);
        assert_eq!(other_text(&plan, &other_folder), None);
    }

    #[test]
    fn other_operations_are_not_listed() {
        let plan = MigratePlan::default();
        assert_eq!(
            other_text(&plan, &action(FsOp::Copy, None, None, None)),
            None
        );
        assert_eq!(
            other_text(&plan, &action(FsOp::Verify, None, None, None)),
            None
        );
    }

    #[test]
    fn an_index_with_no_action_says_nothing_is_built_and_shows_the_path() {
        let plan = MigratePlan {
            index_path: "/idx.sqlite".to_owned(),
            ..Default::default()
        };
        let got = text_of(|out| stage_index(out, &plan));
        assert_eq!(
            got,
            "\nStage 7 of 7 - Index (no build; nothing moves)\n  none\n  Index missing: no\n  Index path: /idx.sqlite\n"
        );
    }

    #[test]
    fn an_incremental_index_lists_counts_entries_and_the_defaults() {
        let index = IndexPlan {
            action: IndexAction::IncrementalBuild,
            index_missing: true,
            add: vec![entry("skill-a", Some("claude")), entry("skill-c", None)],
            update: vec![entry("skill-b", None)],
            ..Default::default()
        };
        let plan = MigratePlan {
            index_path: "/idx.sqlite".to_owned(),
            index,
            ..Default::default()
        };
        let got = text_of(|out| stage_index(out, &plan));
        assert_eq!(
            got,
            "\nStage 7 of 7 - Index (incremental; no model download)\n  Add 2 (.claude 1, global 1)   Update 1 (global 1)   Remove 0\n  Index missing: yes\n  Index path: /idx.sqlite\n  Model: unknown\n    Add skill-a (.claude)\n    Add skill-c\n    Update skill-b\n"
        );
    }

    #[test]
    fn an_existing_corrupt_index_is_present_in_the_report() {
        let index = IndexPlan {
            action: IndexAction::IncrementalBuild,
            reason: Some(IndexReason::Other("index is corrupt".to_owned())),
            ..Default::default()
        };
        let plan = MigratePlan {
            index,
            ..Default::default()
        };
        let got = text_of(|out| stage_index(out, &plan));
        assert!(!got.contains("  Index missing: no\n"), "{got}");
        assert!(
            got.contains("Index file exists but cannot be used: index is corrupt"),
            "{got}"
        );
        assert!(got.contains("  Model: unknown\n"), "{got}");
    }

    #[test]
    fn copies_of_one_skill_in_several_agents_share_one_heading() {
        let mut copy_a = skill("x", "claude", Disposition::MoveScope);
        copy_a.reason = Some(SkillReason::Differs(vec!["SKILL.md".to_owned()]));
        copy_a.destination = Some("/a".to_owned());
        let mut copy_b = skill("x", "codex", Disposition::MoveScope);
        copy_b.reason = Some(SkillReason::Differs(vec!["SKILL.md".to_owned()]));
        copy_b.destination = Some("/b".to_owned());
        let plan = MigratePlan {
            skills: vec![
                copy_a,
                copy_b,
                skill("x", "zed", Disposition::MoveGlobal),
                skill("y", "zed", Disposition::MoveGlobal),
            ],
            ..Default::default()
        };
        let got = text_of(|out| stage_move_scope(out, &plan));
        assert_eq!(
            got,
            "\nStage 3 of 7 - Move to agent scopes (1 skill)\n  x: differs between claude and codex (SKILL.md)\n    claude -> /a\n    codex -> /b\n"
        );
    }

    #[test]
    fn with_no_scope_moves_stage_three_says_none() {
        let got = text_of(|out| stage_move_scope(out, &MigratePlan::default()));
        assert_eq!(
            got,
            "\nStage 3 of 7 - Move to agent scopes (0 skills)\n  none\n"
        );
    }

    #[test]
    fn each_agent_shows_its_counts_folder_and_redirect() {
        let claude = AgentPlan {
            name: "claude".to_owned(),
            found: true,
            candidates: 3,
            selected: 2,
            skipped: 1,
            skill_folder: ".claude/skills".to_owned(),
            ..Default::default()
        };
        let codex = AgentPlan {
            name: "codex".to_owned(),
            skill_folder: "/x/skills".to_owned(),
            redirect_variable: Some("CODEX_HOME".to_owned()),
            ..Default::default()
        };
        let plan = MigratePlan {
            selection: Selection {
                mode: SelectionMode::All,
                ..Default::default()
            },
            agents: vec![claude, codex],
            ..Default::default()
        };
        // The skipped note follows the counts with no space; this is the current output.
        let got = text_of(|out| stage_selection(out, &plan));
        assert_eq!(
            got,
            "\nStage 1 of 7 - Selection (all skills; no --regex)\n  claude  3 candidates, 2 selected, 1 skipped\n          skills .claude/skills\n  codex  0 candidates, 0 selected, 0 skippedhome folder redirected by\n      CODEX_HOME and missing; skipped\n          skills /x/skills\n          home redirected by CODEX_HOME\n"
        );
    }

    #[test]
    fn an_agent_without_a_redirect_and_not_found_gets_the_folder_not_usable_note() {
        let agent = AgentPlan {
            name: "zed".to_owned(),
            skill_folder: "/z".to_owned(),
            ..Default::default()
        };
        let plan = MigratePlan {
            agents: vec![agent],
            ..Default::default()
        };
        let got = text_of(|out| stage_selection(out, &plan));
        assert!(
            got.contains(
                "  zed  0 candidates, 0 selected, 0 skippedfolder not usable; skipped (see\n      warnings)\n"
            ),
            "{got}"
        );
    }

    #[test]
    fn with_no_agents_stage_one_says_none() {
        let got = text_of(|out| stage_selection(out, &MigratePlan::default()));
        assert_eq!(
            got,
            "\nStage 1 of 7 - Selection (all skills; no --regex)\n  none\n"
        );
    }

    #[test]
    fn a_link_shows_the_owner_it_points_at() {
        let mut link = skill("x", "claude", Disposition::SkipLink);
        link.owner = Some("/o".to_owned());
        link.reason = Some("owned elsewhere".to_owned().into());
        assert_eq!(not_moved_line(&link), "x -> /o (owned elsewhere)");
    }

    #[test]
    fn a_link_without_a_known_owner_shows_only_the_reason() {
        let mut link = skill("x", "claude", Disposition::SkipLink);
        link.reason = Some("already in the root".to_owned().into());
        assert_eq!(not_moved_line(&link), "x (already in the root)");
    }

    #[test]
    fn a_plugin_shows_its_name_and_the_agent_that_keeps_it() {
        let mut plugin = skill("x", "claude", Disposition::SkipPlugin);
        plugin.owner = Some("p".to_owned());
        assert_eq!(
            not_moved_line(&plugin),
            "x  (plugin: p; keep it registered in claude)"
        );
    }

    #[test]
    fn a_plugin_without_a_known_name_is_a_plugin_package() {
        let plugin = skill("x", "claude", Disposition::SkipPlugin);
        assert_eq!(
            not_moved_line(&plugin),
            "x  (plugin package; keep it registered in claude)"
        );
    }

    #[test]
    fn invalid_and_unselected_skills_show_their_reason() {
        let mut invalid = skill("x", "claude", Disposition::SkipInvalid);
        invalid.reason = Some("bad".to_owned().into());
        let mut unselected = skill("x", "claude", Disposition::SkipUnselected);
        unselected.reason = Some("not chosen".to_owned().into());
        assert_eq!(not_moved_line(&invalid), "x  (bad)");
        assert_eq!(not_moved_line(&unselected), "x  (not chosen)");
    }

    #[test]
    fn another_disposition_shows_only_the_name() {
        let plain = skill("x", "claude", Disposition::MoveGlobal);
        assert_eq!(not_moved_line(&plain), "x");
    }

    #[test]
    fn create_dir_text_names_a_scope_folder_or_the_skills_root() {
        let agents = vec![AgentPlan {
            scope_folder: "/s".to_owned(),
            ..Default::default()
        }];
        let plan = MigratePlan {
            agents,
            ..Default::default()
        };
        assert_eq!(create_dir_text(&plan, "/s"), "Create scope folder /s");
        assert_eq!(create_dir_text(&plan, "/t"), "Create skills root /t");
    }

    #[test]
    fn leftover_text_needs_no_digest_and_a_migrating_source() {
        let plain = action(FsOp::Remove, Some("/r/.migrating-1"), None, None);
        assert_eq!(
            leftover_text(&plain, "/r/.migrating-1"),
            Some("Remove leftover temporary folder /r/.migrating-1".to_owned())
        );
        assert_eq!(leftover_text(&plain, "/r/x"), None);
    }

    #[test]
    fn index_mode_is_incremental_only_for_an_incremental_build() {
        let build = IndexPlan {
            action: IndexAction::IncrementalBuild,
            ..Default::default()
        };
        assert_eq!(index_mode(&build), "incremental; no model download");
        assert_eq!(index_mode(&IndexPlan::default()), "no build; nothing moves");
    }

    #[test]
    fn index_counts_line_joins_add_update_and_remove() {
        let index = IndexPlan {
            add: vec![entry("a", None)],
            ..Default::default()
        };
        assert_eq!(
            index_counts_line(&index),
            "Add 1 (global 1)   Update 0   Remove 0"
        );
    }

    #[test]
    fn index_entry_lines_write_each_entry_with_its_label() {
        let index = IndexPlan {
            update: vec![entry("b", Some("codex"))],
            ..Default::default()
        };
        assert_eq!(
            text_of(|out| index_entry_lines(out, &index)),
            "    Update b (.codex)\n"
        );
    }

    #[test]
    fn scope_skill_names_are_distinct_and_in_order() {
        let plan = MigratePlan {
            skills: vec![
                skill("x", "a", Disposition::MoveScope),
                skill("y", "a", Disposition::MoveScope),
                skill("x", "b", Disposition::MoveScope),
                skill("z", "a", Disposition::MoveGlobal),
            ],
            ..Default::default()
        };
        assert_eq!(scope_skill_names(&plan), vec!["x", "y"]);
    }

    #[test]
    fn scope_group_lines_write_the_heading_and_each_copy() {
        let mut copy = skill("x", "claude", Disposition::MoveScope);
        copy.reason = Some(SkillReason::Differs(vec!["SKILL.md".to_owned()]));
        copy.destination = Some("/a".to_owned());
        let plan = MigratePlan {
            skills: vec![copy],
            ..Default::default()
        };
        assert_eq!(
            text_of(|out| scope_group_lines(out, &plan, "x")),
            "  x: differs between claude (SKILL.md)\n    claude -> /a\n"
        );
    }

    #[test]
    fn agent_selection_lines_write_counts_and_folder() {
        let agent = AgentPlan {
            name: "c".to_owned(),
            found: true,
            candidates: 1,
            selected: 1,
            skill_folder: "f".to_owned(),
            ..Default::default()
        };
        assert_eq!(
            text_of(|out| agent_selection_lines(out, &agent)),
            "  c  1 candidates, 1 selected, 0 skipped\n          skills f\n"
        );
    }

    #[test]
    fn link_line_and_plugin_line_follow_the_owner_and_agent() {
        let mut link = skill("x", "claude", Disposition::SkipLink);
        link.owner = Some("/o".to_owned());
        assert_eq!(link_line(&link, "why"), "x -> /o (why)");
        let plugin = skill("x", "claude", Disposition::SkipPlugin);
        assert_eq!(
            plugin_line(&plugin),
            "x  (plugin package; keep it registered in claude)"
        );
    }
}
