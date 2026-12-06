//! `migrate --persist-plan` through the real executable and a disposable site.

mod migrate_support;

use migrate_support::make_unwritable;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};
use tempfile::TempDir;

struct Site {
    _tmp: TempDir,
    exe: PathBuf,
    install: PathBuf,
    root: PathBuf,
    codex: PathBuf,
    work: PathBuf,
}

fn skill(parent: &Path, name: &str) {
    let dir = parent.join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {name} does one useful thing\n---\nbody\n"),
    )
    .unwrap();
}

fn site() -> Site {
    let tmp = TempDir::new().unwrap();
    let base = PathBuf::from(skill_finder::migrate::paths::display(
        &tmp.path().canonicalize().unwrap(),
    ));
    let install = base.join("install");
    let root = base.join("root");
    let codex = base.join("codex");
    let work = base.join("work");
    for folder in [&install, &root, &codex.join("skills"), &work] {
        fs::create_dir_all(folder).unwrap();
    }
    let exe = install.join(if cfg!(windows) {
        "skill-finder.exe"
    } else {
        "skill-finder"
    });
    fs::copy(env!("CARGO_BIN_EXE_skill-finder"), &exe).unwrap();
    fs::write(
        install.join("skill-finder.toml"),
        format!(
            "[skills]\nroot='{}'\ndiscovery_depth=-1\n[index]\npath='{}/skill-finder.index.sqlite'\n",
            root.display().to_string().replace('\\', "/"),
            root.display().to_string().replace('\\', "/")
        ),
    )
    .unwrap();
    skill(&install.join("skills"), "skill-finder");
    skill(&codex.join("skills"), "alpha");
    skill(&codex.join("skills"), "beta");
    Site {
        _tmp: tmp,
        exe,
        install,
        root,
        codex,
        work,
    }
}

impl Site {
    fn run(&self, args: &[&str]) -> Output {
        let mut process = Command::new(&self.exe)
            .env("SKILL_FINDER_LANG", "en")
            .args(args)
            .current_dir(&self.work)
            .env_remove("SKILL_ROOT")
            .env("CODEX_HOME", &self.codex)
            .env("USERPROFILE", self.work.join("profile"))
            .env("HOME", self.work.join("profile"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        process.stdin.take().unwrap().write_all(b"").unwrap();
        process.wait_with_output().unwrap()
    }

    /// Every file under the installation, root and agent folders, with its bytes.
    fn snapshot(&self) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        for base in [&self.install, &self.root, &self.codex] {
            collect(base, &mut out);
        }
        out.sort();
        out
    }
}

fn collect(dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.push((format!("{}/", path.display()), Vec::new()));
            collect(&path, out);
        } else {
            out.push((path.display().to_string(), fs::read(&path).unwrap()));
        }
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn saved_path(output: &Output) -> PathBuf {
    let text = stdout(output);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 1, "exactly one line expected: {text}");
    PathBuf::from(
        lines[0]
            .strip_prefix("Plan saved to ")
            .unwrap_or_else(|| panic!("unexpected line: {text}")),
    )
}

#[test]
fn a_dry_run_saves_the_json_plan_prints_one_line_and_changes_nothing_else() {
    let site = site();
    fs::create_dir(site.work.join("plans")).unwrap();
    let before = site.snapshot();
    let output = site.run(&[
        "migrate",
        "--agent",
        "codex",
        "--dry-run",
        "--persist-plan",
        "plans",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    assert!(output.stderr.is_empty());
    let file = saved_path(&output);
    assert_eq!(file, site.work.join("plans").join("skill-finder.plan.json"));
    let plan: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(plan["skills"].as_array().unwrap().len(), 2);
    assert_eq!(
        site.snapshot(),
        before,
        "a dry run changes only the plan file"
    );
}

#[test]
fn no_location_writes_the_default_file_in_the_current_folder() {
    let site = site();
    let output = site.run(&["migrate", "--agent", "codex", "--persist-plan", "--dry-run"]);
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    assert_eq!(
        saved_path(&output),
        site.work.join("skill-finder.plan.json")
    );
}

#[test]
fn a_bare_name_without_a_folder_writes_a_json_file_with_that_name() {
    let site = site();
    let output = site.run(&[
        "migrate",
        "--agent",
        "codex",
        "--dry-run",
        "--persist-plan",
        "plan",
    ]);
    assert_eq!(saved_path(&output), site.work.join("plan.json"));
}

#[test]
fn a_text_extension_saves_the_text_report() {
    let site = site();
    let output = site.run(&[
        "migrate",
        "--agent",
        "codex",
        "--dry-run",
        "--persist-plan",
        "out.txt",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    let text = fs::read_to_string(site.work.join("out.txt")).unwrap();
    assert!(
        text.starts_with("DRY RUN - nothing will be changed."),
        "{text}"
    );
}

#[test]
fn the_json_report_option_with_persist_plan_prints_no_report_only_the_saved_line() {
    let site = site();
    let output = site.run(&[
        "migrate",
        "--agent",
        "codex",
        "--dry-run-json-report",
        "--persist-plan",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    let file = saved_path(&output);
    let plan: serde_json::Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
    assert_eq!(plan["report_version"], 1);
}

#[test]
fn a_real_run_saves_the_plan_first_and_then_moves_the_skills() {
    let site = site();
    let output = site.run(&[
        "migrate",
        "--agent",
        "codex",
        "--regex",
        ".",
        "--no-confirm",
        "--persist-plan",
        "run.json",
    ]);
    let text = stdout(&output);
    assert!(text.starts_with("Plan saved to "), "{text}");
    let plan: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(site.work.join("run.json")).unwrap()).unwrap();
    assert!(
        plan["real_command"]
            .as_str()
            .unwrap()
            .contains("--no-confirm")
    );
    assert!(site.root.join("alpha").join("SKILL.md").is_file(), "{text}");
    assert!(site.root.join("beta").join("SKILL.md").is_file());
    assert!(!site.codex.join("skills").join("alpha").exists());
}

#[test]
fn a_missing_output_folder_stops_a_real_run_with_exit_two_and_changes_nothing() {
    let site = site();
    let before = site.snapshot();
    let output = site.run(&[
        "migrate",
        "--agent",
        "codex",
        "--regex",
        ".",
        "--no-confirm",
        "--persist-plan",
        "nodir/x.json",
    ]);
    assert_eq!(output.status.code(), Some(2), "{}", stdout(&output));
    let text = stdout(&output);
    assert!(text.contains("Output folder"), "{text}");
    assert!(
        text.contains(&site.work.join("nodir").display().to_string()),
        "{text}"
    );
    assert_eq!(site.snapshot(), before);
}

#[test]
fn an_unwritable_location_is_reported_before_settings_are_read_and_nothing_changes() {
    let site = site();
    let locked = site.work.join("locked");
    fs::create_dir(&locked).unwrap();
    let Some(_guard) = make_unwritable(&locked) else {
        eprintln!("skipped: this account cannot make a folder unwritable");
        return;
    };
    let before = site.snapshot();
    // The missing configuration would be a startup error if the location were checked later.
    let output = site.run(&[
        "migrate",
        "--agent",
        "codex",
        "--regex",
        ".",
        "--no-confirm",
        "--config",
        "missing.toml",
        "--persist-plan",
        "locked",
    ]);
    let text = stdout(&output);
    assert_eq!(output.status.code(), Some(1), "{text}");
    let expected = locked.join("skill-finder.plan.json");
    assert!(
        text.contains(&format!(
            "Output location {} is not writeable.",
            expected.display()
        )),
        "{text}"
    );
    assert_eq!(site.snapshot(), before);
}
