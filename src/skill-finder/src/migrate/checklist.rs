//! Rows of the interactive checklist.
//!
//! Without `--regex` or `--dry-run`, the user chooses which skills move. This module decides how
//! the boxes look: one box for a skill that is unique or identical in every agent, and one box
//! per agent when the copies differ. A differing group needs one box per agent because the
//! number of ticked boxes decides the destination (see the migrate contract, "Selection").
//!
//! It only builds rows from what the scan found. It does not draw them, ask questions or write.

use super::classify::Status;
use super::plan::SkillClass;
use super::plan_build::Prepared;
use super::{ChecklistRow, MigrateError};
use crate::i18n::{msg, t};
use std::collections::BTreeMap;

/// One row per unique or identical group, one row per holder of a differing group.
///
/// Only skills that may move are listed. A link, a plugin skill or an invalid skill has no box,
/// because the user cannot choose to move it.
pub fn rows(prepared: &Prepared) -> Result<Vec<ChecklistRow>, MigrateError> {
    let mut by_name: BTreeMap<String, Vec<(String, Option<String>)>> = BTreeMap::new();
    for candidate in prepared.scans.iter().flatten() {
        if candidate.status == Status::Movable && prepared.selector.selects(&candidate.name)? {
            by_name
                .entry(candidate.name.clone())
                .or_default()
                .push((candidate.agent.clone(), candidate.digest.clone()));
        }
    }
    let mut rows = Vec::new();
    for (name, holders) in by_name {
        rows.extend(group_rows(&name, &holders, !prepared.sources.is_empty()));
    }
    Ok(rows)
}

/// The rows of one skill name. The shape depends on how the copies compare.
///
/// `explicit` is true for `--skill-source` runs, where a holder is a folder and not an agent,
/// so the label must say so.
fn group_rows(
    name: &str,
    holders: &[(String, Option<String>)],
    explicit: bool,
) -> Vec<ChecklistRow> {
    let agents: Vec<String> = holders.iter().map(|(a, _)| a.clone()).collect();
    if holders.len() == 1 {
        return vec![row(
            name,
            agents.clone(),
            SkillClass::Unique,
            t!(msg::MIGRATE_CHECKLIST_ONLY_IN, agent = agents[0].as_str()),
        )];
    }
    if holders.iter().all(|(_, d)| *d == holders[0].1) {
        let label = t!(
            msg::MIGRATE_CHECKLIST_IDENTICAL_IN,
            agents = agents.join(", ")
        );
        return vec![row(name, agents, SkillClass::Identical, label)];
    }
    agents
        .iter()
        .map(|agent| {
            let label = if explicit {
                t!(
                    msg::MIGRATE_CHECKLIST_DIFFERS_EXPLICIT,
                    agent = agent.as_str()
                )
            } else {
                t!(
                    msg::MIGRATE_CHECKLIST_DIFFERS_AGENTS,
                    agent = agent.as_str()
                )
            };
            row(name, vec![agent.clone()], SkillClass::Differing, label)
        })
        .collect()
}

/// Build one row.
fn row(name: &str, agents: Vec<String>, class: SkillClass, label: String) -> ChecklistRow {
    ChecklistRow {
        name: name.to_owned(),
        agents,
        class,
        label,
    }
}
