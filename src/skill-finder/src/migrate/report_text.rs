//! Text reports: the seven-stage dry-run report and the grouped output of a real run.

use super::plan::*;
use std::collections::BTreeMap;

const WIDTH: usize = 78;

struct Out {
    text: String,
}

impl Out {
    fn new() -> Self {
        Self {
            text: String::new(),
        }
    }

    /// One logical line. Long text wraps at a separator and never cuts a word or path.
    fn line(&mut self, indent: usize, text: &str) {
        let mut pad = indent;
        let mut rest: Vec<char> = text.chars().collect();
        while pad + rest.len() > WIDTH {
            let room = WIDTH.saturating_sub(pad).max(1);
            let cut = break_at(&rest, room);
            let Some(cut) = cut else { break };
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

    fn push(&mut self, pad: usize, text: &str) {
        self.text.push_str(&" ".repeat(pad));
        self.text.push_str(text);
        self.text.push('\n');
    }

    fn blank(&mut self) {
        self.text.push('\n');
    }
}

/// Position after which a line can break, within `room` characters.
fn break_at(chars: &[char], room: usize) -> Option<usize> {
    let limit = room.min(chars.len().saturating_sub(1));
    let is_break = |c: char| matches!(c, '\\' | '/' | ' ');
    if let Some(found) = (1..=limit).rev().find(|i| is_break(chars[*i - 1])) {
        return Some(found);
    }
    (limit + 1..chars.len()).find(|i| is_break(chars[*i - 1]))
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

fn skill_folder<'a>(plan: &'a MigratePlan, skill: &SkillPlan) -> &'a str {
    plan.agents
        .iter()
        .find(|a| a.name == skill.agent)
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

fn stage_title(out: &mut Out, number: usize, title: &str) {
    out.blank();
    out.line(0, &format!("Stage {number} of 7 - {title}"));
}

fn selection_text(selection: &Selection) -> String {
    let pattern = selection.regex.clone().unwrap_or_default();
    match selection.mode {
        SelectionMode::All => "all skills; no --regex".to_owned(),
        SelectionMode::Regex => format!("names matching \"{pattern}\""),
        SelectionMode::RegexExclude => format!("names not matching \"{pattern}\""),
    }
}

fn stage_selection(out: &mut Out, plan: &MigratePlan) {
    stage_title(
        out,
        1,
        &format!("Selection ({})", selection_text(&plan.selection)),
    );
    for agent in &plan.agents {
        let note = if agent.found {
            String::new()
        } else {
            skipped_note(agent)
        };
        let counts = format!(
            "{} candidates, {} selected, {} skipped",
            agent.candidates, agent.selected, agent.skipped
        );
        out.line(2, &format!("{}  {}{}", agent.name, counts, note));
        out.line(10, &format!("skills {}", agent.skill_folder));
        if let Some(variable) = &agent.redirect_variable {
            out.line(10, &format!("home redirected by {variable}"));
        }
    }
    if plan.agents.is_empty() {
        out.line(2, "none");
    }
}

fn skipped_note(agent: &AgentPlan) -> String {
    match &agent.redirect_variable {
        Some(variable) => format!("home folder redirected by {variable} and missing; skipped"),
        None => "folder not usable; skipped (see warnings)".to_owned(),
    }
}

fn stage_move_global(out: &mut Out, plan: &MigratePlan) {
    let groups = by_source(plan, &[Disposition::MoveGlobal]);
    let count: usize = groups.iter().map(|(_, l)| l.len()).sum();
    stage_title(
        out,
        2,
        &format!(
            "Move to the global root ({})",
            plural(count, "skill", "skills")
        ),
    );
    if groups.is_empty() {
        return out.line(2, "none");
    }
    for (folder, skills) in groups {
        out.line(2, &format!("From {folder}"));
        out.line(4, &format!("To {}", plan.skills_root));
        skills.iter().for_each(|s| out.line(6, &s.name));
    }
}

fn stage_move_scope(out: &mut Out, plan: &MigratePlan) {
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
    stage_title(
        out,
        3,
        &format!(
            "Move to agent scopes ({})",
            plural(names.len(), "skill", "skills")
        ),
    );
    if names.is_empty() {
        return out.line(2, "none");
    }
    for name in names {
        let copies: Vec<&SkillPlan> = plan
            .skills
            .iter()
            .filter(|s| s.name == name && s.disposition == Disposition::MoveScope)
            .collect();
        let agents: Vec<&str> = copies.iter().map(|s| s.agent.as_str()).collect();
        let files = copies[0]
            .reason
            .clone()
            .unwrap_or_default()
            .replace("differs: ", "");
        out.line(
            2,
            &format!("{name}: differs between {} ({files})", agents.join(" and ")),
        );
        for copy in copies {
            out.line(
                4,
                &format!(
                    "{} -> {}",
                    copy.agent,
                    copy.destination.clone().unwrap_or_default()
                ),
            );
        }
    }
}

fn stage_remove(out: &mut Out, plan: &MigratePlan) {
    let groups = by_source(plan, &[Disposition::RemoveDuplicate]);
    let count: usize = groups.iter().map(|(_, l)| l.len()).sum();
    stage_title(
        out,
        4,
        &format!("Remove ({})", plural(count, "skill", "skills")),
    );
    if groups.is_empty() {
        return out.line(2, "none");
    }
    out.line(
        2,
        "Identical copy kept in the root; the agent copy is removed after a verified match:",
    );
    for (folder, skills) in groups {
        out.line(4, &format!("From {folder}"));
        skills.iter().for_each(|s| out.line(6, &s.name));
    }
}

fn not_moved_groups() -> [(&'static str, &'static str, Disposition); 6] {
    [
        (
            "conflict (the root holds a different skill of this name; nothing is overwritten)",
            "conflict",
            Disposition::SkipConflict,
        ),
        (
            "link or junction (the agent keeps advertising it until its owner removes the link)",
            "link",
            Disposition::SkipLink,
        ),
        (
            "plugin-managed (registration belongs to the agent and the plugin)",
            "plugin",
            Disposition::SkipPlugin,
        ),
        ("invalid", "invalid", Disposition::SkipInvalid),
        ("bootstrap", "bootstrap", Disposition::SkipBootstrap),
        ("not selected", "unselected", Disposition::SkipUnselected),
    ]
}

fn not_moved_line(skill: &SkillPlan) -> String {
    let reason = skill.reason.clone().unwrap_or_default();
    match skill.disposition {
        Disposition::SkipLink => match &skill.owner {
            Some(owner) => format!("{} -> {owner} ({reason})", skill.name),
            None => format!("{} ({reason})", skill.name),
        },
        Disposition::SkipPlugin => match &skill.owner {
            Some(owner) => format!(
                "{}  (plugin: {owner}; keep it registered in {})",
                skill.name, skill.agent
            ),
            None => format!(
                "{}  (plugin package; keep it registered in {})",
                skill.name, skill.agent
            ),
        },
        Disposition::SkipInvalid | Disposition::SkipUnselected => {
            format!("{}  ({reason})", skill.name)
        }
        _ => skill.name.clone(),
    }
}

fn stage_not_moved(out: &mut Out, plan: &MigratePlan) {
    let count = plan.totals.not_moved;
    stage_title(
        out,
        5,
        &format!("Not moved ({})", plural(count, "skill", "skills")),
    );
    if count == 0 {
        return out.line(2, "none");
    }
    for (title, _, disposition) in not_moved_groups() {
        let groups = by_source(plan, &[disposition]);
        if groups.is_empty() {
            continue;
        }
        out.line(2, &format!("{title}:"));
        for (folder, skills) in groups {
            out.line(4, &format!("From {folder}"));
            skills.iter().for_each(|s| out.line(6, &not_moved_line(s)));
        }
    }
}

fn stage_other(out: &mut Out, plan: &MigratePlan) {
    stage_title(out, 6, "Other changes");
    let mut any = false;
    for action in &plan.fs_actions {
        if let Some(text) = other_text(plan, action) {
            out.line(2, &text);
            any = true;
        }
    }
    if !any {
        out.line(2, "none");
    }
}

fn other_text(plan: &MigratePlan, action: &FsAction) -> Option<String> {
    let dest = action.destination.clone().unwrap_or_default();
    let source = action.source.clone().unwrap_or_default();
    match action.op {
        FsOp::CreateDir if plan.agents.iter().any(|a| a.scope_folder == dest) => {
            Some(format!("Create scope folder {dest}"))
        }
        FsOp::CreateDir => Some(format!("Create skills root {dest}")),
        FsOp::SeedConfig => Some(format!("Write the default agent list to {dest}")),
        FsOp::InstallBootstrap => Some(install_text(plan, &dest)),
        FsOp::Remove if action.digest.is_none() && source.contains(".migrating-") => {
            Some(format!("Remove leftover temporary folder {source}"))
        }
        _ => None,
    }
}

fn install_text(plan: &MigratePlan, dest: &str) -> String {
    let backup = plan
        .fs_actions
        .iter()
        .find(|a| a.op == FsOp::Backup && a.source.as_deref() == Some(dest));
    match backup {
        Some(backup) => format!(
            "Install bootstrap in {dest} (replaces a different copy; backup in {})",
            backup.destination.clone().unwrap_or_default()
        ),
        None => format!("Install bootstrap in {dest} (new)"),
    }
}

fn scope_counts(entries: &[IndexEntry]) -> String {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for entry in entries {
        let key = entry
            .agent
            .as_ref()
            .map_or_else(|| "global".to_owned(), |a| format!(".{a}"));
        *counts.entry(key).or_default() += 1;
    }
    let parts: Vec<String> = counts.iter().map(|(k, v)| format!("{k} {v}")).collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!(" ({})", parts.join(", "))
    }
}

fn stage_index(out: &mut Out, plan: &MigratePlan) {
    let index = &plan.index;
    let mode = if index.action == IndexAction::IncrementalBuild {
        "incremental; no model download"
    } else {
        "no build; nothing moves"
    };
    stage_title(out, 7, &format!("Index ({mode})"));
    if index.action == IndexAction::None {
        out.line(2, "none");
        return out.line(2, &format!("Index path: {}", plan.index_path));
    }
    let add = format!("Add {}{}", index.add.len(), scope_counts(&index.add));
    let update = format!(
        "Update {}{}",
        index.update.len(),
        scope_counts(&index.update)
    );
    let remove = format!(
        "Remove {}{}",
        index.remove.len(),
        scope_counts(&index.remove)
    );
    out.line(2, &format!("{add}   {update}   {remove}"));
    let rebuild = if index.full_rebuild_needed {
        format!(
            "yes ({})",
            index
                .reason
                .clone()
                .unwrap_or_else(|| "index missing or older than schema 5".to_owned())
        )
    } else {
        "no (schema 5)".to_owned()
    };
    out.line(2, &format!("Full rebuild needed: {rebuild}"));
    out.line(2, &format!("Index path: {}", plan.index_path));
    out.line(
        2,
        &format!(
            "Model: {}",
            index.model.clone().unwrap_or_else(|| "unknown".to_owned())
        ),
    );
    for (label, entries) in [
        ("Add", &index.add),
        ("Update", &index.update),
        ("Remove", &index.remove),
    ] {
        entries.iter().for_each(|e| {
            out.line(
                4,
                &format!(
                    "{label} {}{}",
                    e.name,
                    e.agent
                        .as_ref()
                        .map(|a| format!(" (.{a})"))
                        .unwrap_or_default()
                ),
            )
        });
    }
}

fn summary(out: &mut Out, plan: &MigratePlan) {
    let t = &plan.totals;
    out.blank();
    out.line(
        0,
        &format!(
            "Summary: {} to global, {} to agent scopes, {}, {} not moved.",
            plural(t.move_global, "move", "moves"),
            t.move_scope,
            plural(t.remove_duplicate, "removal", "removals"),
            t.not_moved
        ),
    );
    if plan.warnings.is_empty() {
        out.line(0, "Warnings: none");
    } else {
        out.line(0, &format!("Warnings: {}", plan.warnings.len()));
        plan.warnings
            .iter()
            .for_each(|w| out.line(2, &format!("- {}", w.message)));
    }
    out.line(
        0,
        &format!("Exit code a real run aims for: {}", plan.exit_code),
    );
    out.line(0, &format!("Run for real: {}", plan.real_command));
}

/// The seven-stage dry-run report.
pub fn render_text(plan: &MigratePlan) -> String {
    let mut out = Out::new();
    out.line(
        0,
        if plan.dry_run {
            "DRY RUN - nothing will be changed."
        } else {
            "PLAN - nothing has been changed yet."
        },
    );
    out.line(0, &format!("Command: {}", plan.command));
    out.line(0, &format!("Skills root: {}", plan.skills_root));
    out.line(0, &format!("Index: {}", plan.index_path));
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
pub fn render_report(plan: &MigratePlan, report: &MigrateReport) -> String {
    let mut out = Out::new();
    out.line(0, &format!("Skills root: {}", plan.skills_root));
    let mut folders: Vec<String> = Vec::new();
    for skill in &plan.skills {
        let folder = skill_folder(plan, skill).to_owned();
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    for folder in folders {
        out.blank();
        out.line(0, &format!("From {folder}"));
        for skill in plan
            .skills
            .iter()
            .filter(|s| skill_folder(plan, s) == folder)
        {
            out.line(2, &outcome_line(skill, report));
        }
    }
    notes(&mut out, plan, report);
    let t = &report.totals;
    out.blank();
    out.line(
        0,
        &format!(
            "Totals: {} moved to global, {} to agent scopes, {} duplicates removed, {} not moved.",
            t.move_global, t.move_scope, t.remove_duplicate, t.not_moved
        ),
    );
    persistence_hints(&mut out, plan);
    out.line(0, &format!("Exit code: {}", report.exit_code));
    out.text
}

fn outcome_line(skill: &SkillPlan, report: &MigrateReport) -> String {
    let key = format!("{}@{}", skill.name, skill.agent);
    let outcome = report.outcomes.get(&key).map_or("skipped", String::as_str);
    match (outcome, &skill.reason) {
        ("skipped", Some(reason)) => format!("{}: skipped ({reason})", skill.name),
        _ => format!("{}: {outcome}", skill.name),
    }
}

fn notes(out: &mut Out, plan: &MigratePlan, report: &MigrateReport) {
    let keys: Vec<String> = plan
        .skills
        .iter()
        .map(|s| format!("{}@{}", s.name, s.agent))
        .collect();
    let extra: Vec<(&String, &String)> = report
        .outcomes
        .iter()
        .filter(|(k, _)| !keys.contains(k))
        .collect();
    if extra.is_empty() {
        return;
    }
    out.blank();
    for (key, value) in extra {
        out.line(0, &format!("{key}: {value}"));
    }
}

fn persistence_hints(out: &mut Out, plan: &MigratePlan) {
    if plan.command.contains("--skills-root") {
        out.line(0, &format!("To keep this root for search and build, set in the configuration: skills.root = '{}'", plan.skills_root));
    }
    for warning in plan
        .warnings
        .iter()
        .filter(|w| w.code == "agent_discovered")
    {
        out.line(0, &warning.message);
    }
}
