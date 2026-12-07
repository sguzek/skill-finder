mod agent_support;

use agent_support::{MODEL, model_path};
use skill_finder::{embed, errors};
use std::{fs, path::Path};

#[test]
fn finder_reports_missing_model_without_creating_cache() {
    // The model is looked up in the given models folder. Neither it nor its parent is created.
    let root = tempfile::tempdir().unwrap();
    let models = root.path().join("shared").join("models");
    let error = embed::create(&models).err().expect("missing model");
    assert_eq!(error, errors::missing_model(MODEL, &model_path(&models)));
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
}

#[test]
fn finder_leaves_partial_cache_untouched() {
    // Search cannot remove a build's partial acquisition directory.
    let root = tempfile::tempdir().unwrap();
    let models = root.path().join("models");
    let model = model_path(&models);
    let partial = model.with_extension("partial");
    fs::create_dir_all(&partial).unwrap();
    let sentinel = partial.join("in-progress");
    fs::write(&sentinel, b"partial model bytes").unwrap();
    let error = embed::create(&models).err().expect("missing model");
    assert_eq!(error, errors::missing_model(MODEL, &model));
    assert_eq!(fs::read(sentinel).unwrap(), b"partial model bytes");
}

#[test]
fn finder_leaves_an_incomplete_cache_untouched() {
    // A cache without the model artifacts is unavailable and remains unchanged.
    let root = tempfile::tempdir().unwrap();
    let models = root.path().join("models");
    let model = model_path(&models);
    fs::create_dir_all(&model).unwrap();
    let sentinel = model.join("incomplete");
    fs::write(&sentinel, b"partial model bytes").unwrap();
    let error = embed::create(&models).err().expect("missing model");
    assert_eq!(error, errors::missing_model(MODEL, &model));
    assert_eq!(fs::read(sentinel).unwrap(), b"partial model bytes");
}

#[test]
#[ignore = "requires an explicit existing model cache"]
fn jina_query_and_document_vectors_have_768_values_and_rank_related_text_first() {
    // The finder embeds with the query prefix and the indexer with the document prefix, so the
    // same words give different vectors. Related text must still score higher than unrelated text.
    let root = std::env::var_os("SKILL_FINDER_ENCODER_SMOKE_ROOT")
        .expect("set SKILL_FINDER_ENCODER_SMOKE_ROOT to a directory containing models/");
    let root = Path::new(&root);
    let models = root.join("models");
    let mut finder = embed::create(&models).unwrap();
    let mut indexer = skill_finder::indexing::embed::create(&models).unwrap();
    let query = finder.embed("code review").unwrap();
    assert_eq!(query.len(), 768);
    assert!(query.iter().all(|value| value.is_finite()));
    assert_eq!(query, finder.embed("code review").unwrap());
    let related = indexer
        .embed("Review code changes for bugs and style problems")
        .unwrap();
    let unrelated = indexer
        .embed("Bake sourdough bread with a long cold rise")
        .unwrap();
    assert_eq!(related.len(), 768);
    assert_ne!(query, indexer.embed("code review").unwrap());
    assert!(cosine(&query, &related) > cosine(&query, &unrelated));
}

fn cosine(left: &[f32], right: &[f32]) -> f32 {
    let dot: f32 = left.iter().zip(right).map(|(a, b)| a * b).sum();
    let norm = |vector: &[f32]| vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    dot / (norm(left) * norm(right))
}
