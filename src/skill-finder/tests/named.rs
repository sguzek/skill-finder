use std::{fs, process::Command};
/// Unknown selectors must fail before even the first index is opened.
#[test]
fn validate_all_names() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("cfg");
    fs::write(
        &file,
        format!("[[index]]\nroots=['{}']", d.path().join("work").display()),
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_skill-finder"))
            .args(args)
            .arg("--config")
            .arg(&file)
            .env_remove("SKILL_ROOT")
            .output()
            .unwrap()
    };
    assert_eq!(
        run(&["build", "--index-name=work,bad"]).status.code(),
        Some(2)
    );
    let out = run(&["stats", "--index-name=work"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("index: work"));
}
/// Two names cannot designate different links to the same database.
#[test]
fn rejects_hard_links() {
    let d = tempfile::tempdir().unwrap();
    let a = d.path().join("a.sqlite");
    fs::write(&a, "").unwrap();
    fs::hard_link(a, d.path().join("b.sqlite")).unwrap();
    let file = d.path().join("skill-finder.toml");
    fs::write(&file,format!("[[index]]\nroots=['{0}/a']\npath='a.sqlite'\n[[index]]\nroots=['{0}/b']\npath='b.sqlite'",d.path().display())).unwrap();
    assert!(skill_finder::settings::load(&d.path().join("finder"), None, None, None).is_err());
}
/// Unregistered direct discovery needs one configured definition or an explicit override.
#[test]
fn unregistered_path_requires_unique_roots() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("config.toml");
    fs::write(
        &file,
        format!(
            "[[index]]\nroots=['{0}/a']\n[[index]]\nroots=['{0}/b']",
            d.path().display()
        ),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_skill-finder"))
        .args(["build", "--config"])
        .arg(file)
        .arg("--index-path")
        .arg(d.path().join("new.sqlite"))
        .env_remove("SKILL_ROOT")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}
