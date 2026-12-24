//! Read-only enumeration and name filtering for published skill records.
//!
//! Implements the command that prints the skills in the index, optionally filtered by a
//! wildcard or a regular expression on the name. It reads only the index. It must not scan
//! the skills folder, guess missing data or change any file: the list shows what is
//! published, nothing else. The output is plain text that other programs may parse (one line
//! per skill, tab-separated columns in verbose mode).

use crate::i18n::{msg, t};
use crate::{settings::Resolved, snapshot};
use fancy_regex::{Regex, RegexBuilder};
use globset::{GlobBuilder, GlobMatcher};

/// Upper bound on matching work for one name. A user-written regex can take exponential time
/// on some input; the limit turns that into an error (`LISTING_REGEX_LIMIT`), so the run
/// never hangs.
const REGEX_BACKTRACK_LIMIT: usize = 1_000_000;

/// The name filter chosen by the user. A wildcard and a regex are exclusive, and both ignore
/// case, because skill names are compared by people who do not know the exact case.
pub(crate) enum NameFilter {
    Any,
    Wildcard(GlobMatcher),
    Regex(Regex),
}

impl NameFilter {
    /// Builds the filter and so checks the patterns. At most one of the two may be given.
    pub(crate) fn new(pattern: Option<&str>, regex: Option<&str>) -> Result<Self, String> {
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

    /// Whether `name` passes the filter. An error (not `false`) is returned when the regex
    /// hits its limit, so that a name is never left out of the list without telling the user.
    pub(crate) fn matches(&self, name: &str) -> Result<bool, String> {
        match self {
            Self::Any => Ok(true),
            Self::Wildcard(glob) => Ok(glob.is_match(name)),
            Self::Regex(regex) => regex
                .is_match(name)
                .map_err(|_| t!(msg::LISTING_REGEX_LIMIT)),
        }
    }
}

/// Validate name filters before configuration or index access, so a typing mistake in a
/// pattern is reported first and quickly.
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
    if snapshot.embedding_parameters != crate::encoder::identity() {
        return Err(crate::errors::identity_mismatch(&snapshot.index_path));
    }
    // The index is only used when it was built with the current model identity. Otherwise the
    // printed list could not be trusted to match what a search would use.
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

/// Builds the full output text. Sorting by name, then file, keeps the output stable between
/// runs. The first line of the verbose output is a header.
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

/// The records that pass the scope rules and then the name filter.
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

/// An explicitly selected index file is used as given. Otherwise the default index inside the
/// skills root is used.
fn load_snapshot(resolved: &Resolved) -> Result<snapshot::Snapshot, String> {
    if resolved.explicit_index {
        return snapshot::load_file(&resolved.index_path);
    }
    snapshot::load_default(&resolved.root)
}

/// One output line. The tab-separated columns are the published format of verbose output.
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
        field(
            &record
                .description
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        ),
        field(&record.file),
        field(record.agent.as_deref().unwrap_or("global"))
    )
}

/// Escapes backslash, tab and line breaks so that one record is always exactly one line and
/// the columns cannot be confused by text inside a field.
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
        // A later backtracking failure rejects the whole selection and reports the failure.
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
