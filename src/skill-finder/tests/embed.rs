mod agent_support;

use agent_support::{MODEL, model_path};
use skill_finder::{embed, errors};
use std::{fs, path::Path};

#[test]
fn finder_reports_missing_model_without_creating_cache() {
    // The cache is resolved beside the selected index and remains absent.
    let root = tempfile::tempdir().unwrap();
    let error = embed::create(root.path()).err().expect("missing model");
    assert_eq!(
        error,
        errors::missing_model(MODEL, &model_path(root.path()))
    );
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
}

#[test]
fn finder_leaves_partial_cache_untouched() {
    // Search cannot remove a build's partial acquisition directory.
    let root = tempfile::tempdir().unwrap();
    let model = model_path(root.path());
    let partial = model.with_extension("partial");
    fs::create_dir_all(&partial).unwrap();
    let sentinel = partial.join("in-progress");
    fs::write(&sentinel, b"partial model bytes").unwrap();
    let error = embed::create(root.path()).err().expect("missing model");
    assert_eq!(error, errors::missing_model(MODEL, &model));
    assert_eq!(fs::read(sentinel).unwrap(), b"partial model bytes");
}

#[test]
fn finder_leaves_an_incomplete_cache_untouched() {
    // A cache without the model artifacts is unavailable and remains unchanged.
    let root = tempfile::tempdir().unwrap();
    let model = model_path(root.path());
    fs::create_dir_all(&model).unwrap();
    let sentinel = model.join("incomplete");
    fs::write(&sentinel, b"partial model bytes").unwrap();
    let error = embed::create(root.path()).err().expect("missing model");
    assert_eq!(error, errors::missing_model(MODEL, &model));
    assert_eq!(fs::read(sentinel).unwrap(), b"partial model bytes");
}

#[test]
#[ignore = "requires an explicit existing Granite cache"]
fn granite_query_and_document_vectors_agree_and_remain_raw() {
    // Both roles use the same input and graph, preserving raw 384-dimensional vectors.
    let root = std::env::var_os("SKILL_FINDER_GRANITE_SMOKE_ROOT")
        .expect("set SKILL_FINDER_GRANITE_SMOKE_ROOT to a directory containing models/");
    let root = Path::new(&root);
    let mut finder = embed::create(root).unwrap();
    let mut indexer = skill_finder::indexing::embed::create(root).unwrap();
    let query = "code review";
    let vector = finder.embed(query).unwrap();
    assert_eq!(vector.len(), 384);
    let norm = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    assert!(norm > 10.0, "unexpected vector norm {norm}");
    assert_eq!(vector, finder.embed(query).unwrap());
    assert_eq!(vector, indexer.embed(query).unwrap());
    let input = "code ".repeat(9_000);
    assert_eq!(finder.tokens(&input).unwrap().len(), 8_192);
}
