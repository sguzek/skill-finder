use skill_finder::indexing as skill_indexer;

use std::fs;
use std::path::Path;
#[cfg(windows)]
use std::process::Command;

use skill_finder::migrate::classify::ValidationCode;
use skill_indexer::discovery::discover;
use tempfile::TempDir;

fn write_skill(root: &Path, dir: &str, name: &str, description: &str) {
    let folder = root.join(dir);
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {description}\n---\nbody\n"),
    )
    .unwrap();
}

#[cfg(windows)]
struct JunctionGuard {
    path: std::path::PathBuf,
}

#[cfg(windows)]
impl Drop for JunctionGuard {
    fn drop(&mut self) {
        fs::remove_dir(&self.path).expect("junction must be removed without traversing its target");
    }
}

#[cfg(windows)]
fn create_junction(link: &Path, target: &Path) -> JunctionGuard {
    let quote = |path: &Path| format!("'{}'", path.to_string_lossy().replace('\'', "''"));
    let script = format!(
        "$ErrorActionPreference = 'Stop'; New-Item -ItemType Junction -Path {} -Target {} | Out-Null",
        quote(link),
        quote(target)
    );
    let output = Command::new("pwsh.exe")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &script,
        ])
        .output()
        .expect("PowerShell must be available to create a Windows junction");
    assert!(
        output.status.success(),
        "junction creation failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    JunctionGuard {
        path: link.to_path_buf(),
    }
}

#[test]
fn discovers_valid_direct_child_and_keeps_raw_content() {
    // A direct child with matching frontmatter is available as a plain skill.
    let root = TempDir::new().unwrap();
    write_skill(root.path(), "alpha", "alpha", "A useful skill");

    let result = discover(root.path(), 1, &[], &[]).unwrap();

    assert_eq!(result.skills.len(), 1);
    let skill = &result.skills[0];
    assert_eq!(skill.name, "alpha");
    assert_eq!(skill.description, "A useful skill");
    assert_eq!(skill.file, "alpha/SKILL.md");
    assert!(skill.raw.contains("body"));
    assert!(!skill.nested);
    assert!(!skill.duplicate);
    assert_eq!(skill.canonical.as_deref(), Some("alpha/SKILL.md"));
}

#[test]
fn parsed_description_is_the_only_semantic_skill_input() {
    // YAML parsing selects the description while changes to name and body stay irrelevant.
    let root = TempDir::new().unwrap();
    let folder = root.path().join("alpha");
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("SKILL.md"),
        "---\nname: alpha\ndescription: >-\n  Review Rust code\n---\nPrivate body details\n",
    )
    .unwrap();

    let result = discover(root.path(), 1, &[], &[]).unwrap();
    let skill = &result.skills[0];

    assert_eq!(skill.description, "Review Rust code");
    assert_eq!(
        skill_indexer::preprocess::skill_text(&skill.name, &skill.description, &skill.raw),
        "review rust code"
    );
}

#[test]
fn nested_and_duplicate_skills_are_retained_and_canonicalized() {
    // Plain paths win duplicates, while nested valid records remain indexable.
    let root = TempDir::new().unwrap();
    write_skill(root.path(), "parent/same", "same", "nested later");
    write_skill(root.path(), "same", "same", "plain winner");

    let result = discover(root.path(), 0, &[], &[]).unwrap();

    assert_eq!(result.skills.len(), 2);
    let winner = result
        .skills
        .iter()
        .find(|s| s.file == "same/SKILL.md")
        .unwrap();
    let loser = result
        .skills
        .iter()
        .find(|s| s.file == "parent/same/SKILL.md")
        .unwrap();
    assert_eq!(winner.canonical.as_deref(), Some("same/SKILL.md"));
    assert!(!winner.duplicate);
    assert_eq!(loser.canonical.as_deref(), Some("same/SKILL.md"));
    assert!(loser.duplicate);
    assert!(!winner.nested);
    assert!(loser.nested);
    assert!(result.warnings.iter().any(|warning| {
        warning.file == "parent/same/SKILL.md" && warning.message.contains("same/SKILL.md")
    }));
}

#[test]
fn reports_all_validation_failures_in_one_broken_record() {
    // Invalid YAML and missing identity fields are accumulated together.
    let root = TempDir::new().unwrap();
    let folder = root.path().join("bad");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("SKILL.md"), "---\nname: [\n---\n").unwrap();

    let result = discover(root.path(), 1, &[], &[]).unwrap();

    assert_eq!(result.broken.len(), 1);
    assert!(
        result.broken[0]
            .codes
            .contains(&ValidationCode::InvalidYaml)
    );
    assert!(
        result.broken[0]
            .codes
            .contains(&ValidationCode::MissingName)
    );
    assert!(
        result.broken[0]
            .codes
            .contains(&ValidationCode::MissingDescription)
    );
    assert_eq!(result.broken[0].file, "bad/SKILL.md");
    assert_eq!(result.warnings.len(), 1);
}

#[test]
fn exclusion_prunes_and_include_directory_bypasses_depth() {
    // Exclusions win over inclusion, and an included out-of-depth folder is selected.
    let root = TempDir::new().unwrap();
    write_skill(root.path(), "outside/deep", "deep", "included");
    write_skill(root.path(), "blocked/deep", "blocked", "excluded");

    let result = discover(
        root.path(),
        1,
        &["blocked/**".into()],
        &["outside/deep".into()],
    )
    .unwrap();

    assert_eq!(result.skills.len(), 1);
    assert_eq!(result.skills[0].name, "deep");
}

#[test]
fn included_directory_is_a_leaf_even_when_it_is_inside_depth() {
    // Inclusion selects only that folder's own skill, not descendants.
    let root = TempDir::new().unwrap();
    write_skill(root.path(), "selected", "selected", "included");
    write_skill(root.path(), "selected/child", "child", "must not appear");

    let result = discover(root.path(), 3, &[], &["selected".into()]).unwrap();

    assert_eq!(result.skills.len(), 1);
    assert_eq!(result.skills[0].file, "selected/SKILL.md");
}

#[test]
fn included_directory_is_found_beyond_depth_even_when_its_parent_is_not_included() {
    // Include globs can select a deep folder without selecting intermediate skills.
    let root = TempDir::new().unwrap();
    write_skill(root.path(), "parent/selected", "selected", "included");

    let result = discover(root.path(), 1, &[], &["parent/selected".into()]).unwrap();

    assert_eq!(result.skills.len(), 1);
    assert_eq!(result.skills[0].file, "parent/selected/SKILL.md");
}

#[test]
fn default_style_exclusions_prune_root_and_nested_directories() {
    // Excluded directories and descendants are not discovered at any depth.
    let root = TempDir::new().unwrap();
    write_skill(root.path(), ".index", ".index", "root excluded");
    write_skill(root.path(), "parent/.system", ".system", "nested excluded");
    write_skill(root.path(), "parent/allowed", "allowed", "kept");

    let result = discover(
        root.path(),
        0,
        &["**/.index/**".into(), "**/.system/**".into()],
        &[],
    )
    .unwrap();

    assert_eq!(result.skills.len(), 1);
    assert_eq!(result.skills[0].name, "allowed");
}

#[test]
fn exclusion_can_target_a_skill_file_without_excluding_its_directory() {
    // File-specific exclusions omit only the matching SKILL.md candidate.
    let root = TempDir::new().unwrap();
    write_skill(root.path(), "excluded", "excluded", "omit");
    write_skill(root.path(), "kept", "kept", "include");

    let result = discover(root.path(), 1, &["excluded/SKILL.md".into()], &[]).unwrap();

    assert_eq!(result.skills.len(), 1);
    assert_eq!(result.skills[0].name, "kept");
}

#[cfg(windows)]
#[test]
fn junctions_preserve_alias_depth_stop_cycles_and_reject_outside_targets() {
    // Junction aliases count at their discovered depth, while cycles and outside targets are ignored.
    let fixture = TempDir::new().unwrap();
    let root = fixture.path().join("skills");
    let actual = root.join("actual");
    let outside = fixture.path().join("outside");
    fs::create_dir_all(root.join("parent")).unwrap();
    write_skill(&root, "actual", "alias", "in-root target");
    write_skill(&outside, "escape", "escape", "outside target");
    fs::create_dir_all(root.join("cycle")).unwrap();

    let mut links = vec![
        create_junction(&root.join("parent/alias"), &actual),
        create_junction(&root.join("cycle/back"), &root.join("cycle")),
        create_junction(&root.join("escape"), &outside.join("escape")),
    ];

    let result = discover(&root, 0, &["actual".into()], &[]).unwrap();

    assert_eq!(result.skills.len(), 1);
    assert!(result.broken.is_empty());
    assert_eq!(result.skills[0].file, "parent/alias/SKILL.md");
    assert!(result.skills[0].nested);

    while let Some(link) = links.pop() {
        drop(link);
    }
    assert!(outside.join("escape/SKILL.md").is_file());
}
