//! Global ranking across independently scoped snapshots.
use super::*;
use crate::settings::Target;
use std::collections::HashMap;
type Sources = Vec<(String, snapshot::Snapshot)>;
fn open(config: &Config, t: &Target) -> Result<(String, snapshot::Snapshot), String> {
    let path = &t.resolved.index_path;
    let s =
        snapshot::load_file(path).map_err(|e| format!("{} ({}): {e}", t.name, path.display()))?;
    if s.embedding_parameters != config.identity() {
        return Err(format!("{}: {}", t.name, errors::identity_mismatch(path)));
    }
    Ok((t.name.clone(), s))
}
pub(super) fn run(
    config: &Config,
    batch: protocol::RequestBatch,
    targets: &[Target],
    pretty: bool,
) -> Result<String, String> {
    let sources = targets
        .iter()
        .map(|t| open(config, t))
        .collect::<Result<Sources, _>>()?;
    let mut indexed = sources
        .iter()
        .flat_map(|(_, s)| search::agent_names(&s.records))
        .collect::<Vec<_>>();
    indexed.sort();
    indexed.dedup();
    for (i, r) in batch.requests.iter().enumerate() {
        if let Some(a) = effective_agent(config, r) {
            search::check_agent_among(a, &indexed, &config.known_agents)
                .map_err(|e| request_error(batch.batch, i + 1, e))?
        }
    }
    let response = rank_all(config, batch, &sources)?;
    if pretty {
        serde_json::to_string_pretty(&response)
    } else {
        serde_json::to_string(&response)
    }
    .map_err(|_| t!(msg::APP_RESULTS_NOT_SERIALIZABLE))
}
type Winners = HashMap<String, (usize, search::SearchResult)>;
#[allow(clippy::cognitive_complexity)] // Keep diagnostics with their query and rank each vector once.
fn rank_all(
    config: &Config,
    batch: protocol::RequestBatch,
    sources: &Sources,
) -> Result<SearchResponse, String> {
    let debug = debug_requested(&batch);
    let mut response = SearchResponse::default();
    if !debug && sources.iter().all(|(_, s)| s.records.is_empty()) {
        return Ok(response);
    }
    let mut encoder = embed::create(&config.models_folder)?;
    let mut owners = Winners::new();
    let mut groups = Vec::new();
    for (i, r) in batch.requests.into_iter().enumerate() {
        let vector = encoder
            .embed(&preprocess::normalize(&r.query))
            .map_err(|e| request_error(batch.batch, i + 1, e))?;
        let results = combine(config, &r, &vector, sources, &mut owners)?;
        groups.push((r.query.clone(), results));
        if r.debug {
            if batch.batch {
                response.queries.push(QueryDiagnostic {
                    request_index: i + 1,
                    query: r.query,
                    query_embedding_vector: vector,
                })
            } else {
                response.query = Some(r.query);
                response.query_embedding_vector = Some(vector)
            }
        }
    }
    if debug {
        response.index_description = Some(None)
    }
    for result in search::merge_results(groups) {
        let (owner, skill) = owners.remove(&result.file).unwrap();
        let (name, s) = &sources[owner];
        let skill_embedding_vector = debug.then(|| result_embedding(&skill, s)).transpose()?;
        response.results.push(ResultRecord {
            index_name: Some(name.clone()),
            skill,
            skill_embedding_vector,
        });
    }
    Ok(response)
}
fn combine(
    config: &Config,
    r: &protocol::Request,
    vector: &[f32],
    sources: &Sources,
    owners: &mut Winners,
) -> Result<Vec<search::SearchResult>, String> {
    let mut candidates = Winners::new();
    for (i, (_, s)) in sources.iter().enumerate() {
        for skill in search::rank_query_selected(
            &r.query,
            vector,
            &s.records,
            s.records.len(),
            config.root_only,
            effective_agent(config, r),
        )? {
            remember(&mut candidates, i, skill);
        }
    }
    let mut results = search::merge_results(vec![(
        r.query.clone(),
        candidates.values().map(|(_, s)| s.clone()).collect(),
    )]);
    results.truncate(r.top_n);
    for skill in &results {
        remember(owners, candidates[&skill.file].0, skill.clone())
    }
    Ok(results)
}
fn remember(map: &mut Winners, i: usize, skill: search::SearchResult) {
    if map
        .get(&skill.file)
        .is_none_or(|(old, s)| skill.score > s.score || skill.score == s.score && i < *old)
    {
        map.insert(skill.file.clone(), (i, skill));
    }
}
