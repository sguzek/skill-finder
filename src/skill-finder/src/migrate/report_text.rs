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
    (1..=limit).rev().find(|i| is_break(chars[*i - 1]))
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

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
        agent_selection_lines(out, agent);
    }
    for source in &plan.sources {
        out.line(
            2,
            &format!(
                "{} candidates, {} selected, {} skipped",
                source.candidates, source.selected, source.skipped
            ),
        );
        out.line(10, &format!("skills {}", source.skill_folder));
    }
    if plan.agents.is_empty() && plan.sources.is_empty() {
        out.line(2, "none");
    }
}

/// The count line of one agent, its skills folder, and its redirect when one is set.
fn agent_selection_lines(out: &mut Out, agent: &AgentPlan) {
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
    let names = scope_skill_names(plan);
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

/// The heading for one skill that differs between agents, then one line per agent copy.
fn scope_group_lines(out: &mut Out, plan: &MigratePlan, name: &str) {
    let copies: Vec<&SkillPlan> = plan
        .skills
        .iter()
        .filter(|s| s.name == name && s.disposition == Disposition::MoveScope)
        .collect();
    let agents: Vec<&str> = copies.iter().map(|s| s.holder()).collect();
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
                copy.holder(),
                copy.destination.clone().unwrap_or_default()
            ),
        );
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
    let text = if plan.sources.is_empty() {
        "Identical copy kept in the root; the agent copy is removed after a verified match:"
    } else {
        "Identical copy kept in the root; the source copy is removed after a verified match:"
    };
    out.line(2, text);
    for (folder, skills) in groups {
        out.line(4, &format!("From {folder}"));
        skills.iter().for_each(|s| out.line(6, &s.name));
    }
}

fn not_moved_groups(explicit: bool) -> [(&'static str, &'static str, Disposition); 6] {
    let conflict = if explicit {
        "conflict (different copies of the same name)"
    } else {
        "conflict (the root holds a different skill of this name; nothing is overwritten)"
    };
    [
        (conflict, "conflict", Disposition::SkipConflict),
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
        Disposition::SkipLink => link_line(skill, &reason),
        Disposition::SkipPlugin => plugin_line(skill),
        Disposition::SkipInvalid | Disposition::SkipUnselected => {
            format!("{}  ({reason})", skill.name)
        }
        Disposition::SkipBootstrap if skill.name != "skill-finder" => reason,
        Disposition::SkipConflict if skill.agent.is_none() => format!("{}  ({reason})", skill.name),
        _ => skill.name.clone(),
    }
}

/// A link line: the owner the link points at, when it is known.
fn link_line(skill: &SkillPlan, reason: &str) -> String {
    match &skill.owner {
        Some(owner) => format!("{} -> {owner} ({reason})", skill.name),
        None => format!("{} ({reason})", skill.name),
    }
}

/// A plugin line: the plugin name when known, and the agent that keeps it registered.
fn plugin_line(skill: &SkillPlan) -> String {
    let keeper = skill.agent.as_deref().unwrap_or("its owning application");
    match &skill.owner {
        Some(owner) => format!(
            "{}  (plugin: {owner}; keep it registered in {})",
            skill.name, keeper
        ),
        None => format!(
            "{}  (plugin package; keep it registered in {})",
            skill.name, keeper
        ),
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
    for (title, _, disposition) in not_moved_groups(!plan.sources.is_empty()) {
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
        FsOp::CreateDir => Some(create_dir_text(plan, &dest)),
        FsOp::SeedConfig => Some(format!("Write the default agent list to {dest}")),
        FsOp::InstallBootstrap => Some(install_text(plan, &dest)),
        FsOp::Remove => leftover_text(action, &source),
        _ => None,
    }
}

/// A created folder is a scope folder when an agent names it; otherwise it is the skills root.
fn create_dir_text(plan: &MigratePlan, dest: &str) -> String {
    if plan.agents.iter().any(|a| a.scope_folder == dest) {
        format!("Create scope folder {dest}")
    } else {
        format!("Create skills root {dest}")
    }
}

/// A removal without a digest of a `.migrating-` folder is a leftover from an earlier run.
fn leftover_text(action: &FsAction, source: &str) -> Option<String> {
    if action.digest.is_none() && source.contains(".migrating-") {
        Some(format!("Remove leftover temporary folder {source}"))
    } else {
        None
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
    stage_title(out, 7, &format!("Index ({})", index_mode(index)));
    if index.action == IndexAction::None {
        out.line(2, "none");
        index_status_line(out, index);
        return out.line(2, &format!("Index path: {}", plan.index_path));
    }
    out.line(2, &index_counts_line(index));
    index_status_line(out, index);
    out.line(2, &format!("Index path: {}", plan.index_path));
    let model = index.model.clone().unwrap_or_else(|| "unknown".to_owned());
    out.line(2, &format!("Model: {model}"));
    index_entry_lines(out, index);
}

fn index_status_line(out: &mut Out, index: &IndexPlan) {
    match index.availability() {
        IndexAvailability::Missing => out.line(2, "Index missing: yes"),
        IndexAvailability::Ready => out.line(2, "Index missing: no"),
        IndexAvailability::Unusable => {
            let reason = index.reason.as_deref().unwrap_or_default();
            out.line(2, &format!(
                "Index file exists but cannot be used: {reason} The build will create a new one from all skills."
            ));
        }
    }
    if index.rebuild_first {
        out.line(2, &format!(
            "{DIFFERENT_ENCODER} A real run will ask to rebuild it first, or rebuild it at once with --force-rebuild."
        ));
    }
}

/// The mode shown in the stage heading.
fn index_mode(index: &IndexPlan) -> &'static str {
    if index.action == IndexAction::IncrementalBuild {
        "incremental; no model download"
    } else {
        "no build; nothing moves"
    }
}

/// The add, update and remove counts, each with its split by agent scope.
fn index_counts_line(index: &IndexPlan) -> String {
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
    format!("{add}   {update}   {remove}")
}

/// One indented line per planned index entry, labelled Add, Update or Remove.
fn index_entry_lines(out: &mut Out, index: &IndexPlan) {
    for (label, entries) in [
        ("Add", &index.add),
        ("Update", &index.update),
        ("Remove", &index.remove),
    ] {
        entries.iter().for_each(|e| {
            let agent = e
                .agent
                .as_ref()
                .map(|a| format!(" (.{a})"))
                .unwrap_or_default();
            out.line(4, &format!("{label} {}{agent}", e.name));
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
    let key = skill.outcome_key();
    let outcome = report.outcomes.get(&key).map_or("skipped", String::as_str);
    match (outcome, &skill.reason) {
        ("skipped", Some(reason))
            if skill.disposition == Disposition::SkipBootstrap && skill.name != "skill-finder" =>
        {
            reason.clone()
        }
        ("skipped", Some(reason)) => format!("{}: skipped ({reason})", skill.name),
        _ => format!("{}: {outcome}", skill.name),
    }
}

fn notes(out: &mut Out, plan: &MigratePlan, report: &MigrateReport) {
    let keys: Vec<String> = plan.skills.iter().map(SkillPlan::outcome_key).collect();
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
            reason: Some("index is corrupt".to_owned()),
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
        copy_a.reason = Some("differs: SKILL.md".to_owned());
        copy_a.destination = Some("/a".to_owned());
        let mut copy_b = skill("x", "codex", Disposition::MoveScope);
        copy_b.reason = Some("differs: SKILL.md".to_owned());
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
        link.reason = Some("owned elsewhere".to_owned());
        assert_eq!(not_moved_line(&link), "x -> /o (owned elsewhere)");
    }

    #[test]
    fn a_link_without_a_known_owner_shows_only_the_reason() {
        let mut link = skill("x", "claude", Disposition::SkipLink);
        link.reason = Some("already in the root".to_owned());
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
        invalid.reason = Some("bad".to_owned());
        let mut unselected = skill("x", "claude", Disposition::SkipUnselected);
        unselected.reason = Some("not chosen".to_owned());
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
        copy.reason = Some("differs: SKILL.md".to_owned());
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
