//! Golden tests: the exact English text of the migrate states that used to be strings, and the
//! stable text that the persisted plan keeps for them.

use skill_finder::migrate::{
    self, IndexReason, MigratePlan, MigrateReport, Note, NoteKind, NoteStatus, Outcome, SkillPlan,
    SkillReason,
};
use std::path::Path;

#[test]
fn index_reasons_read_in_english() {
    let rows = [
        (
            IndexReason::missing(Path::new("/x/index.sqlite")),
            "No index exists at /x/index.sqlite.",
        ),
        (
            IndexReason::NoIndexOrSkills,
            "No index exists and there are no skills to index.",
        ),
        (
            IndexReason::DifferentEncoder,
            "The index was made by a different encoder.",
        ),
        (IndexReason::Other("broken".to_owned()), "broken"),
    ];
    for (reason, english) in rows {
        assert_eq!(reason.to_string(), english);
    }
}

#[test]
fn a_differing_skill_reason_reads_in_english() {
    let reason = SkillReason::Differs(vec!["SKILL.md".to_owned(), "b.txt".to_owned()]);
    assert_eq!(reason.to_string(), "differs: SKILL.md, b.txt");
}

#[test]
fn reasons_are_persisted_as_their_english_text_and_read_back() {
    let index = [
        IndexReason::missing(Path::new("/x/index.sqlite")),
        IndexReason::NoIndexOrSkills,
        IndexReason::DifferentEncoder,
        IndexReason::Other("schema version 4".to_owned()),
    ];
    for reason in index {
        let text = serde_json::to_string(&reason).unwrap();
        assert_eq!(serde_json::from_str::<IndexReason>(&text).unwrap(), reason);
    }
    assert_eq!(
        serde_json::to_string(&IndexReason::missing(Path::new("/x/i.sqlite"))).unwrap(),
        r#""No index exists at /x/i.sqlite.""#
    );
    let differs = SkillReason::Differs(vec!["SKILL.md".to_owned(), "b.txt".to_owned()]);
    let text = serde_json::to_string(&differs).unwrap();
    assert_eq!(text, r#""differs: SKILL.md, b.txt""#);
    assert_eq!(serde_json::from_str::<SkillReason>(&text).unwrap(), differs);
    let plain = SkillReason::Text("already in the root".to_owned());
    let text = serde_json::to_string(&plain).unwrap();
    assert_eq!(text, r#""already in the root""#);
    assert_eq!(serde_json::from_str::<SkillReason>(&text).unwrap(), plain);
}

fn skill(name: &str, agent: &str) -> SkillPlan {
    SkillPlan {
        name: name.to_owned(),
        agent: Some(agent.to_owned()),
        ..SkillPlan::default()
    }
}

fn report_with(outcome: Outcome, notes: Vec<Note>) -> String {
    let plan = MigratePlan {
        skills: vec![skill("a", "b")],
        ..MigratePlan::default()
    };
    let mut report = MigrateReport::default();
    report.outcomes.insert("a@b".to_owned(), outcome);
    report.notes = notes;
    migrate::render_report(&plan, &report)
}

#[test]
fn outcome_words_read_in_english() {
    let rows = [
        (Outcome::Moved, "a: moved"),
        (Outcome::RemovedDuplicate, "a: removed duplicate"),
        (Outcome::Skipped, "a: skipped"),
        (Outcome::Failed, "a: failed"),
    ];
    for (outcome, line) in rows {
        let text = report_with(outcome, Vec::new());
        assert!(text.lines().any(|l| l.trim() == line), "{line}\n{text}");
    }
}

fn note(kind: NoteKind, status: NoteStatus) -> Note {
    Note { kind, status }
}

#[test]
fn notes_read_in_english_in_the_order_of_their_subject_text() {
    let notes = vec![
        note(
            NoteKind::SkillReason("a@b".to_owned()),
            NoteStatus::Reason("copy failed: e".to_owned()),
        ),
        note(
            NoteKind::Leftover("/l".to_owned()),
            NoteStatus::Failed("l".to_owned()),
        ),
        note(
            NoteKind::CreateFolder("/d".to_owned()),
            NoteStatus::Failed("c".to_owned()),
        ),
        note(NoteKind::ConfigSeed, NoteStatus::Failed("s".to_owned())),
        note(NoteKind::ClosingBuild, NoteStatus::FailedExitCode(3)),
        note(
            NoteKind::BootstrapBackup,
            NoteStatus::Failed("k".to_owned()),
        ),
        note(
            NoteKind::Bootstrap("/b".to_owned()),
            NoteStatus::Failed("x".to_owned()),
        ),
    ];
    let text = report_with(Outcome::Failed, notes);
    let expected = "\n(bootstrap /b): failed: x\n(bootstrap backup): failed: k\n\
(closing build): failed: exit code 3\n(configuration seed): failed: s\n\
(create folder /d): failed: c\n(leftover /l): failed: l\n\
a@b (reason): copy failed: e\n";
    assert!(text.contains(expected), "{text}");
}

#[test]
fn a_failed_closing_build_with_a_message_reads_in_english() {
    let notes = vec![note(
        NoteKind::ClosingBuild,
        NoteStatus::Failed("no model".to_owned()),
    )];
    let text = report_with(Outcome::Moved, notes);
    assert!(
        text.contains("\n(closing build): failed: no model\n"),
        "{text}"
    );
}
