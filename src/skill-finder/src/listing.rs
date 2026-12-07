//! Read-only enumeration and name filtering for published skill records.

use crate::i18n::{msg, t};
use crate::{settings::Resolved, snapshot};
use fancy_regex::{Regex, RegexBuilder};
use globset::{GlobBuilder, GlobMatcher};

const REGEX_BACKTRACK_LIMIT: usize = 1_000_000;

enum NameFilter {
    Any,
    Wildcard(GlobMatcher),
    Regex(Regex),
}

impl NameFilter {
    fn new(pattern: Option<&str>, regex: Option<&str>) -> Result<Self, String> {
        match (pattern, regex) {
            (Some(_), Some(_)) => Err(t!(msg::LISTING_TWO_FILTERS)),
            (Some(pattern), None) => GlobBuilder::new(pattern)
                .case_insensitive(true)
                .build()
                .map(|glob| Self::Wildcard(glob.compile_matcher()))
                .map_err(|_| t!(msg::LISTING_WILDCARD_INVALID)),
            (None, Some(pattern)) => RegexBuilder::new(pattern)
                .case_insensitive(true)
                .backtrack_limit(REGEX_BACKTRACK_LIMIT)
                .build()
                .map(Self::Regex)
                .map_err(|_| t!(msg::LISTING_REGEX_INVALID)),
            (None, None) => Ok(Self::Any),
        }
    }

    fn matches(&self, name: &str) -> Result<bool, String> {
        match self {
            Self::Any => Ok(true),
            Self::Wildcard(glob) => Ok(glob.is_match(name)),
            Self::Regex(regex) => regex
                .is_match(name)
                .map_err(|_| t!(msg::LISTING_REGEX_LIMIT)),
        }
    }
}

/// Validate name filters before configuration or index access.
pub fn validate_filter(pattern: Option<&str>, regex: Option<&str>) -> Result<(), String> {
    NameFilter::new(pattern, regex).map(|_| ())
}

/// List selected index records without source discovery, inference or filesystem mutation.
pub fn list(
    resolved: &Resolved,
    root_only: bool,
    verbose: bool,
    pattern: Option<&str>,
    regex: Option<&str>,
    agent: Option<&str>,
) -> Result<i32, String> {
    let filter = NameFilter::new(pattern, regex)?;
    let snapshot = load_snapshot(resolved)?;
    if snapshot.embedding_parameters != crate::granite::identity() {
        return Err(crate::errors::identity_mismatch(&snapshot.index_path));
    }
    let known = crate::config::configured_agents(&resolved.values);
    let text = render(
        &snapshot.records,
        root_only,
        verbose,
        &filter,
        (agent, &known),
    )?;
    print!("{text}");
    Ok(0)
}

/// Render the listing of `records` as text, one line per selected record.
///
/// The root/all filter applies first, then the agent selection, then the name filter.
pub fn render_list(
    records: &[snapshot::SkillRecord],
    root_only: bool,
    verbose: bool,
    pattern: Option<&str>,
    regex: Option<&str>,
    agent: Option<&str>,
) -> Result<String, String> {
    let filter = NameFilter::new(pattern, regex)?;
    render(records, root_only, verbose, &filter, (agent, &[]))
}

/// The agent selection and the configured agent names it is checked against.
type AgentSelection<'a> = (Option<&'a str>, &'a [String]);

fn render(
    records: &[snapshot::SkillRecord],
    root_only: bool,
    verbose: bool,
    filter: &NameFilter,
    (agent, known): AgentSelection<'_>,
) -> Result<String, String> {
    if let Some(agent) = agent {
        crate::search::check_agent(agent, records, known)?;
    }
    let mut selected = selected_records(records, root_only, agent, filter)?;
    selected.sort_by(|a, b| (&a.name, &a.file).cmp(&(&b.name, &b.file)));
    let mut out = String::new();
    if verbose {
        out.push_str(
            "skill	description	type	file	agent
",
        );
    }
    for record in selected {
        out.push_str(&record_line(record, verbose));
    }
    Ok(out)
}

fn selected_records<'a>(
    records: &'a [snapshot::SkillRecord],
    root_only: bool,
    agent: Option<&str>,
    filter: &NameFilter,
) -> Result<Vec<&'a snapshot::SkillRecord>, String> {
    let mut selected = Vec::new();
    for record in crate::search::select_records(records, root_only, agent) {
        if filter.matches(&record.name)? {
            selected.push(record);
        }
    }
    Ok(selected)
}

fn load_snapshot(resolved: &Resolved) -> Result<snapshot::Snapshot, String> {
    if resolved.explicit_index {
        return snapshot::load_file(&resolved.index_path);
    }
    snapshot::load_default(&resolved.root)
}

fn record_line(record: &snapshot::SkillRecord, verbose: bool) -> String {
    let name = field(&record.name);
    if !verbose {
        return format!(
            "{name}
"
        );
    }
    let kind = if record.nested { "nested" } else { "root" };
    format!(
        "{name}	{}	{kind}	{}	{}
",
        field(&record.description),
        field(&record.file),
        field(record.agent.as_deref().unwrap_or("global"))
    )
}

fn field(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluation_failure_does_not_return_partial_matches() {
        // A later backtracking failure rejects the selection instead of silently omitting that name.
        let regex = RegexBuilder::new(r"(?i)(a|b|ab)*(?>c)")
            .backtrack_limit(1_000)
            .seek(false)
            .build()
            .unwrap();
        let filter = NameFilter::Regex(regex);
        assert!(filter.matches("c").unwrap());
        let records = ["c".into(), "ab".repeat(32)].map(|name| snapshot::SkillRecord {
            name,
            description: String::new(),
            file: String::new(),
            embedding_text: String::new(),
            embedding: vec![1.0],
            nested: false,
            duplicate: false,
            agent: None,
        });
        let error = selected_records(&records, false, None, &filter).unwrap_err();
        assert!(error.contains("matching limit"), "{error}");
        assert!(error.contains("Simplify"), "{error}");
    }
}
