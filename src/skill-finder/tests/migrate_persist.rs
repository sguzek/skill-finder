//! `--persist-plan`: where the plan file goes, its format, and when it cannot be written.

mod migrate_support;

use migrate_support::*;
use skill_finder::migrate::{
    self, MigratePlan,
    persist::{self, Format},
};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

const DEFAULT_NAME: &str = "skill-finder.plan.json";

fn folder() -> (TempDir, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let path = PathBuf::from(migrate::paths::display(&tmp.path().canonicalize().unwrap()));
    (tmp, path)
}

fn resolved(arg: Option<&str>, cwd: &Path) -> Result<PathBuf, persist::PersistError> {
    persist::resolve(arg.map(Path::new), cwd)
}

fn sample_plan() -> (World, MigratePlan) {
    let world = World::new();
    world.failing_build();
    let claude = world.agent_skills(".claude");
    skill(&claude, "pdf-forms", "a", &[]);
    skill(&claude, "review", "b", &[]);
    let plan = migrate::plan(&world.dry(&["claude"]), &world.resolved(), &world.env).unwrap();
    (world, plan)
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn no_location_gives_the_default_file_in_the_current_folder() {
    let (_tmp, cwd) = folder();
    assert_eq!(resolved(None, &cwd).unwrap(), cwd.join(DEFAULT_NAME));
}

#[test]
fn an_existing_folder_gets_the_default_file_name_inside_it() {
    let (_tmp, cwd) = folder();
    fs::create_dir(cwd.join("plan")).unwrap();
    assert_eq!(
        resolved(Some("plan"), &cwd).unwrap(),
        cwd.join("plan").join(DEFAULT_NAME)
    );
}

#[test]
fn a_bare_name_without_a_matching_folder_becomes_a_json_file() {
    let (_tmp, cwd) = folder();
    assert_eq!(resolved(Some("plan"), &cwd).unwrap(), cwd.join("plan.json"));
}

#[test]
fn a_bare_name_inside_an_existing_folder_becomes_a_json_file_there() {
    let (_tmp, cwd) = folder();
    fs::create_dir(cwd.join("out")).unwrap();
    let got = resolved(Some("out/plan"), &cwd).unwrap();
    assert_eq!(got, cwd.join("out").join("plan.json"));
}

#[test]
fn a_name_with_an_extension_is_used_as_given() {
    let (_tmp, cwd) = folder();
    assert_eq!(
        resolved(Some("out.txt"), &cwd).unwrap(),
        cwd.join("out.txt")
    );
    assert_eq!(
        resolved(Some("a.plan.json"), &cwd).unwrap(),
        cwd.join("a.plan.json")
    );
    assert_eq!(resolved(Some("x.data"), &cwd).unwrap(), cwd.join("x.data"));
}

#[test]
fn an_absolute_location_ignores_the_current_folder() {
    let (_tmp, cwd) = folder();
    let (_other, elsewhere) = folder();
    let target = elsewhere.join("p.json");
    let got = persist::resolve(Some(&target), &cwd).unwrap();
    assert_eq!(got, target);
}

#[test]
fn a_trailing_separator_means_a_folder_and_a_missing_one_is_exit_two() {
    let (_tmp, cwd) = folder();
    for argument in ["nodir/", "nodir\\"] {
        let error = resolved(Some(argument), &cwd).unwrap_err();
        assert_eq!(error.exit_code, 2, "{argument}");
        assert!(
            error.message.contains("does not exist"),
            "{}",
            error.message
        );
    }
    fs::create_dir(cwd.join("yes")).unwrap();
    assert_eq!(
        resolved(Some("yes/"), &cwd).unwrap(),
        cwd.join("yes").join(DEFAULT_NAME)
    );
}

#[test]
fn a_missing_output_folder_is_exit_two_and_names_the_full_path_and_creates_nothing() {
    let (_tmp, cwd) = folder();
    let error = resolved(Some("nodir/x.json"), &cwd).unwrap_err();
    assert_eq!(error.exit_code, 2);
    let missing = cwd.join("nodir");
    assert_eq!(
        error.message,
        format!(
            "Output folder {} does not exist. Create it or choose another --persist-plan location.",
            missing.display()
        )
    );
    assert!(!missing.exists());
}

#[test]
fn the_format_follows_the_extension_and_defaults_to_json() {
    for name in ["a.json", "a.plan.json", "a", "a.dat", "a.JSON", "a."] {
        assert_eq!(persist::format_for(Path::new(name)), Format::Json, "{name}");
    }
    for name in ["a.txt", "a.TXT", "a.text", "a.md", "dir/a.Md"] {
        assert_eq!(persist::format_for(Path::new(name)), Format::Text, "{name}");
    }
}

#[test]
fn a_json_file_parses_back_to_an_equal_plan_with_every_field() {
    let (_world, plan) = sample_plan();
    let (_tmp, cwd) = folder();
    let file = cwd.join(DEFAULT_NAME);
    persist::write(&plan, &file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.lines().count() > 1, "indented for reading");
    let back: MigratePlan = serde_json::from_str(&text).unwrap();
    assert_eq!(back, plan);
    assert_eq!(migrate::render_text(&back), migrate::render_text(&plan));
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    for key in [
        "report_version",
        "dry_run",
        "command",
        "real_command",
        "skills_root",
        "index_path",
        "agents",
        "selection",
        "skills",
        "fs_actions",
        "index",
        "warnings",
        "totals",
        "exit_code",
    ] {
        assert!(value.get(key).is_some(), "missing {key}");
    }
}

#[test]
fn a_text_file_holds_the_same_report_as_render_text() {
    let (_world, plan) = sample_plan();
    let (_tmp, cwd) = folder();
    for name in ["plan.txt", "PLAN.TXT", "plan.md", "plan.text"] {
        let file = cwd.join(name);
        persist::write(&plan, &file).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            migrate::render_text(&plan)
        );
    }
}

#[test]
fn writing_replaces_an_existing_file_and_leaves_no_temporary_file() {
    let (_world, plan) = sample_plan();
    let (_tmp, cwd) = folder();
    let file = cwd.join(DEFAULT_NAME);
    fs::write(&file, "old content").unwrap();
    persist::write(&plan, &file).unwrap();
    assert_ne!(fs::read_to_string(&file).unwrap(), "old content");
    assert_eq!(names(&cwd), [DEFAULT_NAME]);
}

#[test]
fn an_ordinary_folder_is_writeable_and_the_check_leaves_nothing_behind() {
    let (_tmp, cwd) = folder();
    let file = cwd.join(DEFAULT_NAME);
    persist::check_writable(&file).unwrap();
    assert!(names(&cwd).is_empty());
    fs::write(&file, "keep me").unwrap();
    persist::check_writable(&file).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "keep me");
    assert_eq!(names(&cwd), [DEFAULT_NAME]);
}

#[test]
fn an_unwritable_folder_is_exit_one_with_the_location_in_the_message() {
    let (_tmp, cwd) = folder();
    let locked = cwd.join("locked");
    fs::create_dir(&locked).unwrap();
    let Some(_guard) = make_unwritable(&locked) else {
        eprintln!("skipped: this account cannot make a folder unwritable");
        return;
    };
    let file = locked.join(DEFAULT_NAME);
    let error = persist::check_writable(&file).unwrap_err();
    assert_eq!(error.exit_code, 1);
    assert_eq!(
        error.message,
        format!(
            "Output location {} is not writeable. Choose another location with --persist-plan PATH.",
            file.display()
        )
    );
    let (_world, plan) = sample_plan();
    let error = persist::write(&plan, &file).unwrap_err();
    assert_eq!(error.exit_code, 1);
    assert!(
        error.message.contains("is not writeable"),
        "{}",
        error.message
    );
}

#[test]
fn a_read_only_existing_file_is_not_writeable_and_stays_untouched() {
    let (_tmp, cwd) = folder();
    let file = cwd.join(DEFAULT_NAME);
    fs::write(&file, "protected").unwrap();
    let mut permissions = fs::metadata(&file).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&file, permissions).unwrap();
    let error = persist::check_writable(&file).unwrap_err();
    assert_eq!(error.exit_code, 1);
    assert!(
        error.message.contains("is not writeable"),
        "{}",
        error.message
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "protected");
    let mut permissions = fs::metadata(&file).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(&file, permissions).unwrap();
}
