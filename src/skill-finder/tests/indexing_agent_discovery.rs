use skill_finder::indexing as skill_indexer;

use std::fs;
use std::path::Path;

use skill_indexer::discovery::discover;
use tempfile::TempDir;

fn write_skill(root: &Path, dir: &str, name: &str) {
    let folder = root.join(dir);
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {name} description\n---\nbody\n"),
    )
    .unwrap();
}

fn excludes() -> Vec<String> {
    ["**/.archive/**", "**/.system/**", "**/.git/**"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

#[test]
fn a_skill_in_a_scope_folder_carries_the_agent_name_and_is_plain() {
    let root = TempDir::new().unwrap();
    write_skill(root.path(), ".claude/review", "review");

    let result = discover(root.path(), 1, &excludes(), &[]).unwrap();

    assert_eq!(result.skills.len(), 1);
    let skill = &result.skills[0];
    assert_eq!(skill.agent.as_deref(), Some("claude"));
    assert_eq!(skill.file, ".claude/review/SKILL.md");
    assert!(!skill.nested);
    assert!(!skill.duplicate);
}

#[test]
fn a_global_skill_has_no_agent() {
    let root = TempDir::new().unwrap();
    write_skill(root.path(), "review", "review");

    let result = discover(root.path(), 1, &excludes(), &[]).unwrap();

    assert_eq!(result.skills[0].agent, None);
}

#[test]
fn the_same_name_in_global_and_scope_gives_two_records_and_no_duplicate_warning() {
    let root = TempDir::new().unwrap();
    write_skill(root.path(), "review", "review");
    write_skill(root.path(), ".claude/review", "review");

    let result = discover(root.path(), 1, &excludes(), &[]).unwrap();

    assert_eq!(result.skills.len(), 2);
    assert!(result.skills.iter().all(|skill| !skill.duplicate));
    assert!(result.warnings.is_empty());
}

#[test]
fn duplicates_are_classified_inside_one_scope_only() {
    let root = TempDir::new().unwrap();
    write_skill(root.path(), ".claude/b/same", "same");
    write_skill(root.path(), ".claude/same", "same");
    write_skill(root.path(), ".claude/other", "other");
    write_skill(root.path(), "same", "same");

    let result = discover(root.path(), 2, &excludes(), &[]).unwrap();

    let loser = result
        .skills
        .iter()
        .find(|skill| skill.file == ".claude/b/same/SKILL.md")
        .unwrap();
    assert!(loser.duplicate);
    assert!(loser.nested);
    assert_eq!(loser.canonical.as_deref(), Some(".claude/same/SKILL.md"));
    let global = result
        .skills
        .iter()
        .find(|skill| skill.file == "same/SKILL.md")
        .unwrap();
    assert!(!global.duplicate);
    assert_eq!(global.agent, None);
    assert!(result.warnings.iter().any(|warning| {
        warning.file == ".claude/b/same/SKILL.md" && warning.message.contains("scope claude")
    }));
}

#[test]
fn a_deeper_skill_in_a_scope_is_found_only_with_depth_two() {
    let root = TempDir::new().unwrap();
    write_skill(root.path(), ".claude/review", "review");
    write_skill(root.path(), ".claude/a/b", "b");

    let shallow = discover(root.path(), 1, &excludes(), &[]).unwrap();
    let deep = discover(root.path(), 2, &excludes(), &[]).unwrap();

    assert_eq!(shallow.skills.len(), 1);
    let nested = deep.skills.iter().find(|skill| skill.name == "b").unwrap();
    assert!(nested.nested);
    assert_eq!(nested.agent.as_deref(), Some("claude"));
    assert!(deep.warnings.iter().any(|warning| {
        warning.file == ".claude/a/b/SKILL.md" && warning.message == "nested skill in scope claude"
    }));
}

#[test]
fn default_excluded_dotted_folders_are_not_scopes() {
    let root = TempDir::new().unwrap();
    write_skill(root.path(), ".archive/old", "old");
    write_skill(root.path(), ".system/core", "core");

    let result = discover(root.path(), 1, &excludes(), &[]).unwrap();

    assert!(result.skills.is_empty());
}

#[test]
fn a_user_exclude_pattern_removes_a_whole_scope() {
    let root = TempDir::new().unwrap();
    write_skill(root.path(), ".claude/review", "review");
    let mut patterns = excludes();
    patterns.push(".claude".into());

    let result = discover(root.path(), 1, &patterns, &[]).unwrap();

    assert!(result.skills.is_empty());
}

#[test]
fn a_dotted_folder_with_an_invalid_agent_name_is_not_a_scope() {
    let root = TempDir::new().unwrap();
    write_skill(root.path(), ".Claude/review", "review");
    write_skill(root.path(), ".-bad/review", "review");

    let result = discover(root.path(), 1, &excludes(), &[]).unwrap();

    assert!(result.skills.is_empty());
}

#[test]
fn a_scope_folder_below_a_skill_folder_is_an_ordinary_path() {
    let root = TempDir::new().unwrap();
    write_skill(root.path(), "outer", "outer");
    write_skill(root.path(), "outer/.claude/inner", "inner");

    let result = discover(root.path(), 0, &excludes(), &[]).unwrap();

    let inner = result
        .skills
        .iter()
        .find(|skill| skill.name == "inner")
        .unwrap();
    assert_eq!(inner.agent, None);
    assert!(inner.nested);
}

#[test]
fn an_empty_scope_folder_publishes_nothing_and_warns_nothing() {
    let root = TempDir::new().unwrap();
    fs::create_dir_all(root.path().join(".codex")).unwrap();
    write_skill(root.path(), "alpha", "alpha");

    let result = discover(root.path(), 1, &excludes(), &[]).unwrap();

    assert_eq!(result.skills.len(), 1);
    assert!(result.warnings.is_empty());
    assert!(result.broken.is_empty());
}

#[test]
fn an_include_glob_for_a_scoped_skill_starts_with_the_scope_folder() {
    let root = TempDir::new().unwrap();
    write_skill(root.path(), ".claude/a/deep", "deep");
    write_skill(root.path(), ".claude/top", "top");

    let result = discover(root.path(), 1, &excludes(), &[".claude/a/deep".into()]).unwrap();

    assert!(
        result
            .skills
            .iter()
            .any(|skill| skill.file == ".claude/a/deep/SKILL.md"
                && skill.agent.as_deref() == Some("claude"))
    );
}

#[test]
fn a_broken_skill_in_a_scope_is_reported_with_its_scope_path() {
    let root = TempDir::new().unwrap();
    write_skill(root.path(), ".claude/good", "good");
    let bad = root.path().join(".claude/bad");
    fs::create_dir_all(&bad).unwrap();
    fs::write(bad.join("SKILL.md"), "no frontmatter").unwrap();

    let result = discover(root.path(), 1, &excludes(), &[]).unwrap();

    assert_eq!(result.broken.len(), 1);
    assert_eq!(result.broken[0].file, ".claude/bad/SKILL.md");
}
