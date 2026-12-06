use skill_finder::indexing as skill_indexer;

use std::fs;
use std::path::Path;

use skill_indexer::discovery::discover;
use tempfile::TempDir;

fn skill_text(name: &str, description: &str) -> String {
    format!("---\nname: {name}\ndescription: {description}\n---\nbody\n")
}

fn put(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn put_bytes(root: &Path, rel: &str, bytes: &[u8]) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn broken_codes(root: &Path, file: &str) -> Vec<String> {
    let result = discover(root, 0, &[], &[]).unwrap();
    result
        .broken
        .iter()
        .find(|broken| broken.file == file)
        .map(|broken| {
            broken
                .codes
                .iter()
                .map(|code| code.as_str().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn frontmatter_codes(content: &str) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "x/SKILL.md", content);
    broken_codes(dir.path(), "x/SKILL.md")
}

#[test]
fn discovery_reports_an_error_naming_a_missing_skills_root() {
    let dir = TempDir::new().unwrap();
    let missing = dir.path().join("none");
    let error = discover(&missing, 0, &[], &[]).unwrap_err();
    assert!(error.starts_with("Cannot read skills root"), "{error}");
}

#[test]
fn discovery_rejects_an_invalid_exclude_glob_and_names_it() {
    let dir = TempDir::new().unwrap();
    let error = discover(dir.path(), 0, &["[".to_string()], &[]).unwrap_err();
    assert!(error.starts_with("Invalid discovery glob ["), "{error}");
}

#[test]
fn discovery_rejects_an_invalid_include_glob_and_names_it() {
    let dir = TempDir::new().unwrap();
    let error = discover(dir.path(), 0, &[], &["[".to_string()]).unwrap_err();
    assert!(error.starts_with("Invalid discovery glob ["), "{error}");
}

#[test]
fn discovery_reports_an_unreadable_directory_when_the_root_is_a_file() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "plain.txt", "text");
    let error = discover(&dir.path().join("plain.txt"), 0, &[], &[]).unwrap_err();
    assert!(
        error.starts_with("Cannot read discovery directory"),
        "{error}"
    );
}

#[test]
fn a_skill_path_that_is_a_folder_is_broken_with_not_a_file() {
    let dir = TempDir::new().unwrap();
    fs::create_dir_all(dir.path().join("x/SKILL.md")).unwrap();
    assert_eq!(broken_codes(dir.path(), "x/SKILL.md"), ["not_a_file"]);
}

#[test]
fn a_skill_path_that_is_a_folder_gives_the_not_a_file_warning_text() {
    let dir = TempDir::new().unwrap();
    fs::create_dir_all(dir.path().join("x/SKILL.md")).unwrap();
    let result = discover(dir.path(), 0, &[], &[]).unwrap();
    assert_eq!(result.warnings.len(), 1);
    assert_eq!(result.warnings[0].file, "x/SKILL.md");
    assert_eq!(result.warnings[0].message, "not_a_file");
}

#[test]
fn a_skill_file_that_is_not_utf8_is_broken_with_not_utf8() {
    let dir = TempDir::new().unwrap();
    put_bytes(dir.path(), "x/SKILL.md", &[0xff, 0xfe, 0x00]);
    assert_eq!(broken_codes(dir.path(), "x/SKILL.md"), ["not_utf8"]);
}

#[test]
fn a_folder_without_a_skill_file_gives_no_record_and_no_warning() {
    let dir = TempDir::new().unwrap();
    fs::create_dir_all(dir.path().join("empty")).unwrap();
    let result = discover(dir.path(), 0, &[], &[]).unwrap();
    assert!(result.skills.is_empty());
    assert!(result.broken.is_empty());
    assert!(result.warnings.is_empty());
}

#[test]
fn a_skill_file_without_an_opening_fence_reports_no_frontmatter() {
    assert_eq!(
        frontmatter_codes("name: x\ndescription: d\n"),
        ["no_frontmatter"]
    );
}

#[test]
fn a_skill_file_whose_frontmatter_never_closes_reports_unclosed_frontmatter() {
    assert_eq!(
        frontmatter_codes("---\nname: x\ndescription: d\n"),
        ["unclosed_frontmatter"]
    );
}

#[test]
fn a_frontmatter_closed_by_three_dots_is_valid() {
    let dir = TempDir::new().unwrap();
    put(
        dir.path(),
        "x/SKILL.md",
        "---\nname: x\ndescription: d\n...\nbody\n",
    );
    let result = discover(dir.path(), 0, &[], &[]).unwrap();
    assert_eq!(result.skills.len(), 1);
    assert_eq!(result.skills[0].name, "x");
}

#[test]
fn a_frontmatter_with_windows_line_endings_is_valid() {
    let dir = TempDir::new().unwrap();
    put(
        dir.path(),
        "x/SKILL.md",
        "---\r\nname: x\r\ndescription: d\r\n---\r\nbody\r\n",
    );
    let result = discover(dir.path(), 0, &[], &[]).unwrap();
    assert_eq!(result.skills.len(), 1);
    assert_eq!(result.skills[0].description, "d");
}

#[test]
fn a_frontmatter_that_is_a_plain_text_scalar_reports_missing_name_and_description() {
    assert_eq!(
        frontmatter_codes("---\njust text\n---\n"),
        ["missing_name", "missing_description"]
    );
}

#[test]
fn a_name_that_is_not_text_reports_missing_name() {
    assert_eq!(
        frontmatter_codes("---\nname: [a]\ndescription: d\n---\n"),
        ["missing_name"]
    );
}

#[test]
fn an_empty_name_reports_missing_name() {
    let codes = frontmatter_codes("---\nname: \"\"\ndescription: d\n---\n");
    assert!(codes.contains(&"missing_name".to_string()), "{codes:?}");
}

#[test]
fn an_empty_description_reports_missing_description() {
    assert_eq!(
        frontmatter_codes("---\nname: x\ndescription: \"\"\n---\n"),
        ["missing_description"]
    );
}

#[test]
fn a_name_that_differs_from_the_folder_reports_name_mismatch() {
    assert_eq!(
        frontmatter_codes("---\nname: y\ndescription: d\n---\n"),
        ["name_mismatch"]
    );
}

#[test]
fn a_name_in_another_unicode_form_than_the_folder_is_not_a_mismatch() {
    let dir = TempDir::new().unwrap();
    let decomposed_folder = "cafe\u{301}";
    let composed_name = "caf\u{e9}";
    put(
        dir.path(),
        &format!("{decomposed_folder}/SKILL.md"),
        &skill_text(composed_name, "d"),
    );
    let result = discover(dir.path(), 0, &[], &[]).unwrap();
    assert_eq!(result.skills.len(), 1);
    assert!(result.broken.is_empty());
}

#[test]
fn a_skill_file_directly_in_the_root_is_not_a_skill() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "SKILL.md", &skill_text("root", "d"));
    let result = discover(dir.path(), 0, &[], &[]).unwrap();
    assert!(result.skills.is_empty());
    assert!(result.broken.is_empty());
    assert!(result.warnings.is_empty());
}

#[test]
fn a_direct_child_skill_is_not_nested_and_gives_no_warning() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "a/SKILL.md", &skill_text("a", "d"));
    let result = discover(dir.path(), 0, &[], &[]).unwrap();
    assert_eq!(result.skills.len(), 1);
    assert!(!result.skills[0].nested);
    assert!(result.warnings.is_empty());
}

#[test]
fn an_include_two_folders_below_the_depth_limit_is_found() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "a/b/c/SKILL.md", &skill_text("c", "d"));
    let includes = vec!["a/b/c".to_string()];
    let result = discover(dir.path(), 1, &[], &includes).unwrap();
    let files: Vec<&str> = result.skills.iter().map(|s| s.file.as_str()).collect();
    assert_eq!(files, ["a/b/c/SKILL.md"]);
}

#[cfg(windows)]
struct JunctionGuard {
    path: std::path::PathBuf,
}

#[cfg(windows)]
impl JunctionGuard {
    fn new(link: &Path, target: &Path) -> JunctionGuard {
        let quote = |path: &Path| format!("'{}'", path.to_string_lossy().replace('\'', "''"));
        let script = format!(
            "$ErrorActionPreference = 'Stop'; New-Item -ItemType Junction -Path {} -Target {} | Out-Null",
            quote(link),
            quote(target)
        );
        let output = std::process::Command::new("pwsh.exe")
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
}

#[cfg(windows)]
impl Drop for JunctionGuard {
    fn drop(&mut self) {
        fs::remove_dir(&self.path).expect("junction must be removed without traversing its target");
    }
}

#[cfg(windows)]
#[test]
fn an_included_junction_back_to_a_folder_on_the_walk_stack_is_not_a_skill() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "a/SKILL.md", &skill_text("a", "d"));
    let _link = JunctionGuard::new(&dir.path().join("a/loop"), &dir.path().join("a"));
    let includes = vec!["a/loop".to_string()];
    let result = discover(dir.path(), 0, &[], &includes).unwrap();
    let files: Vec<&str> = result.skills.iter().map(|s| s.file.as_str()).collect();
    assert_eq!(files, ["a/SKILL.md"]);
    assert!(result.broken.is_empty());
}

#[cfg(windows)]
#[test]
fn a_symlink_to_a_plain_file_is_ignored_without_an_error() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "target.txt", "text");
    let link = dir.path().join("link.txt");
    if std::os::windows::fs::symlink_file(dir.path().join("target.txt"), &link).is_err() {
        return;
    }
    let result = discover(dir.path(), 0, &[], &[]).unwrap();
    assert!(result.skills.is_empty());
    assert!(result.broken.is_empty());
    assert!(result.warnings.is_empty());
}

#[cfg(windows)]
#[test]
fn an_included_junction_to_a_folder_outside_the_root_is_not_a_skill() {
    let dir = TempDir::new().unwrap();
    let outside = TempDir::new().unwrap();
    put(outside.path(), "SKILL.md", &skill_text("link", "d"));
    let _link = JunctionGuard::new(&dir.path().join("link"), outside.path());
    let includes = vec!["link".to_string()];
    let result = discover(dir.path(), 0, &[], &includes).unwrap();
    assert!(result.skills.is_empty());
    assert!(result.broken.is_empty());
}

#[test]
fn a_skill_two_folders_deep_is_nested_and_warns_nested_skill() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "a/b/SKILL.md", &skill_text("b", "d"));
    let result = discover(dir.path(), 0, &[], &[]).unwrap();
    assert_eq!(result.skills.len(), 1);
    assert!(result.skills[0].nested);
    assert_eq!(result.warnings.len(), 1);
    assert_eq!(result.warnings[0].file, "a/b/SKILL.md");
    assert_eq!(result.warnings[0].message, "nested skill");
}

#[test]
fn a_depth_limit_of_one_finds_direct_children_but_not_grandchildren() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "a/SKILL.md", &skill_text("a", "d"));
    put(dir.path(), "a/b/SKILL.md", &skill_text("b", "d"));
    let result = discover(dir.path(), 1, &[], &[]).unwrap();
    let files: Vec<&str> = result.skills.iter().map(|s| s.file.as_str()).collect();
    assert_eq!(files, ["a/SKILL.md"]);
}

#[test]
fn a_depth_limit_of_two_finds_grandchildren() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "a/b/SKILL.md", &skill_text("b", "d"));
    let result = discover(dir.path(), 2, &[], &[]).unwrap();
    assert_eq!(result.skills.len(), 1);
}

#[test]
fn a_nested_duplicate_loses_to_the_direct_skill_and_gets_the_duplicate_text() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "x/SKILL.md", &skill_text("x", "d"));
    put(dir.path(), "a/x/SKILL.md", &skill_text("x", "d"));
    let result = discover(dir.path(), 0, &[], &[]).unwrap();
    let loser = result
        .skills
        .iter()
        .find(|s| s.file == "a/x/SKILL.md")
        .unwrap();
    assert!(loser.duplicate);
    assert_eq!(loser.canonical.as_deref(), Some("x/SKILL.md"));
    let messages: Vec<&str> = result.warnings.iter().map(|w| w.message.as_str()).collect();
    assert!(messages.contains(&"duplicate of x/SKILL.md; losing path a/x/SKILL.md"));
}

#[test]
fn among_equally_nested_duplicates_the_smaller_path_wins() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "b/x/SKILL.md", &skill_text("x", "d"));
    put(dir.path(), "a/x/SKILL.md", &skill_text("x", "d"));
    let result = discover(dir.path(), 0, &[], &[]).unwrap();
    let winner = result
        .skills
        .iter()
        .find(|s| s.file == "a/x/SKILL.md")
        .unwrap();
    let loser = result
        .skills
        .iter()
        .find(|s| s.file == "b/x/SKILL.md")
        .unwrap();
    assert!(!winner.duplicate);
    assert!(loser.duplicate);
    assert_eq!(loser.canonical.as_deref(), Some("a/x/SKILL.md"));
}

#[test]
fn a_scope_folder_inside_another_scope_is_an_ordinary_folder() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), ".claude/ok/SKILL.md", &skill_text("ok", "d"));
    put(
        dir.path(),
        ".claude/.codex/x/SKILL.md",
        &skill_text("x", "d"),
    );
    let result = discover(dir.path(), 3, &[], &[]).unwrap();
    let inner = result
        .skills
        .iter()
        .find(|s| s.file == ".claude/.codex/x/SKILL.md")
        .unwrap();
    assert_eq!(inner.agent.as_deref(), Some("claude"));
}

#[test]
fn agent_scope_names_follow_the_lowercase_rule() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), ".good-1/ok/SKILL.md", &skill_text("ok", "d"));
    put(dir.path(), ".2fast/ok/SKILL.md", &skill_text("ok", "d"));
    put(dir.path(), ".Bad/ok/SKILL.md", &skill_text("ok", "d"));
    put(dir.path(), ".-bad/ok/SKILL.md", &skill_text("ok", "d"));
    put(dir.path(), ".bad_x/ok/SKILL.md", &skill_text("ok", "d"));
    let result = discover(dir.path(), 0, &[], &[]).unwrap();
    let agent_of = |file: &str| {
        result
            .skills
            .iter()
            .find(|s| s.file == file)
            .unwrap()
            .agent
            .clone()
    };
    assert_eq!(agent_of(".good-1/ok/SKILL.md").as_deref(), Some("good-1"));
    assert_eq!(agent_of(".2fast/ok/SKILL.md").as_deref(), Some("2fast"));
    assert_eq!(agent_of(".Bad/ok/SKILL.md"), None);
    assert_eq!(agent_of(".-bad/ok/SKILL.md"), None);
    assert_eq!(agent_of(".bad_x/ok/SKILL.md"), None);
}

#[test]
fn a_scope_whose_only_child_skill_is_broken_is_an_ordinary_folder() {
    let dir = TempDir::new().unwrap();
    put(
        dir.path(),
        ".claude/bad/SKILL.md",
        &skill_text("other", "d"),
    );
    put(
        dir.path(),
        ".claude/bad/deep/SKILL.md",
        &skill_text("deep", "d"),
    );
    let result = discover(dir.path(), 0, &[], &[]).unwrap();
    let deep = result
        .skills
        .iter()
        .find(|s| s.file == ".claude/bad/deep/SKILL.md")
        .unwrap();
    assert_eq!(deep.agent, None);
}

#[test]
fn a_scope_candidate_whose_child_folder_has_no_skill_file_is_an_ordinary_folder() {
    let dir = TempDir::new().unwrap();
    fs::create_dir_all(dir.path().join(".claude/sub")).unwrap();
    put(
        dir.path(),
        ".claude/sub/deep/SKILL.md",
        &skill_text("deep", "d"),
    );
    let result = discover(dir.path(), 0, &[], &[]).unwrap();
    let deep = result
        .skills
        .iter()
        .find(|s| s.file == ".claude/sub/deep/SKILL.md")
        .unwrap();
    assert_eq!(deep.agent, None);
}

#[test]
fn a_scope_whose_only_valid_child_folder_is_excluded_is_an_ordinary_folder() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), ".claude/ex/SKILL.md", &skill_text("ex", "d"));
    put(
        dir.path(),
        ".claude/other/deep/SKILL.md",
        &skill_text("deep", "d"),
    );
    let excludes = vec![".claude/ex".to_string()];
    let result = discover(dir.path(), 0, &excludes, &[]).unwrap();
    let deep = result
        .skills
        .iter()
        .find(|s| s.file == ".claude/other/deep/SKILL.md")
        .unwrap();
    assert_eq!(deep.agent, None);
}

#[test]
fn duplicates_of_two_different_names_are_both_classified() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "x/SKILL.md", &skill_text("x", "d"));
    put(dir.path(), "a/x/SKILL.md", &skill_text("x", "d"));
    put(dir.path(), "y/SKILL.md", &skill_text("y", "d"));
    put(dir.path(), "c/y/SKILL.md", &skill_text("y", "d"));
    let result = discover(dir.path(), 0, &[], &[]).unwrap();
    let mut duplicates: Vec<&str> = result
        .skills
        .iter()
        .filter(|s| s.duplicate)
        .map(|s| s.file.as_str())
        .collect();
    duplicates.sort();
    assert_eq!(duplicates, ["a/x/SKILL.md", "c/y/SKILL.md"]);
}

#[test]
fn three_same_name_skills_mark_both_losers_as_duplicates() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), "x/SKILL.md", &skill_text("x", "d"));
    put(dir.path(), "a/x/SKILL.md", &skill_text("x", "d"));
    put(dir.path(), "b/x/SKILL.md", &skill_text("x", "d"));
    let result = discover(dir.path(), 0, &[], &[]).unwrap();
    let duplicates: Vec<&str> = result
        .skills
        .iter()
        .filter(|s| s.duplicate)
        .map(|s| s.file.as_str())
        .collect();
    assert_eq!(duplicates, ["a/x/SKILL.md", "b/x/SKILL.md"]);
    let duplicate_warnings = result
        .warnings
        .iter()
        .filter(|w| w.message.starts_with("duplicate of x/SKILL.md"))
        .count();
    assert_eq!(duplicate_warnings, 2);
}

#[test]
fn a_scope_whose_only_valid_skill_is_excluded_by_file_is_an_ordinary_folder() {
    let dir = TempDir::new().unwrap();
    put(dir.path(), ".claude/ok/SKILL.md", &skill_text("ok", "d"));
    put(
        dir.path(),
        ".claude/ok/deep/SKILL.md",
        &skill_text("deep", "d"),
    );
    let excludes = vec![".claude/ok/SKILL.md".to_string()];
    let result = discover(dir.path(), 0, &excludes, &[]).unwrap();
    let deep = result
        .skills
        .iter()
        .find(|s| s.file == ".claude/ok/deep/SKILL.md")
        .unwrap();
    assert_eq!(deep.agent, None);
}
