//! Interactive checklist of `migrate`: a pure state machine plus a thin terminal layer.
//!
//! The user sees one row per skill and unticks the rows to leave out. The logic (cursor,
//! ticks, scrolling window, screen lines) is kept free of terminal calls, so tests can check
//! it with plain key events. Only [`run`], `interact` and `draw` touch the terminal. This file
//! must not decide what a row means or what happens after confirmation. The `migrate` module
//! does that and only receives the list of unticked pairs.

use console::Term;
use skill_finder::i18n::{msg, t};
use skill_finder::migrate::ChecklistRow;
use std::io;
use std::ops::Range;

/// A key event that the state machine understands. The terminal layer maps raw keys to these.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    Up,
    Down,
    Toggle,
    ToggleAll,
    Confirm,
    Cancel,
}

/// What a key event does to the checklist session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Step {
    Continue,
    Confirmed,
    Cancelled,
}

/// Rows, cursor and ticked boxes. Every box starts ticked.
#[derive(Clone, Debug)]
pub struct Checklist {
    rows: Vec<ChecklistRow>,
    ticked: Vec<bool>,
    cursor: usize,
}

impl Checklist {
    /// Creates a checklist with every row ticked, so confirming at once keeps the default.
    pub fn new(rows: Vec<ChecklistRow>) -> Self {
        let ticked = vec![true; rows.len()];
        Self {
            rows,
            ticked,
            cursor: 0,
        }
    }

    #[cfg(test)]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    #[cfg(test)]
    pub fn is_ticked(&self, index: usize) -> bool {
        self.ticked.get(index).copied().unwrap_or(false)
    }

    /// Apply one key event.
    pub fn press(&mut self, key: Key) -> Step {
        match key {
            Key::Confirm => return Step::Confirmed,
            Key::Cancel => return Step::Cancelled,
            Key::Up => self.step_cursor(false),
            Key::Down => self.step_cursor(true),
            Key::Toggle => self.toggle_current(),
            Key::ToggleAll => self.toggle_all(),
        }
        Step::Continue
    }

    /// Moves the cursor one row and wraps at both ends. An empty list has no cursor to move.
    fn step_cursor(&mut self, forward: bool) {
        let count = self.rows.len();
        if count == 0 {
            return;
        }
        self.cursor = if forward {
            (self.cursor + 1) % count
        } else {
            (self.cursor + count - 1) % count
        };
    }

    /// Flips the tick of the row under the cursor.
    fn toggle_current(&mut self) {
        if let Some(box_) = self.ticked.get_mut(self.cursor) {
            *box_ = !*box_;
        }
    }

    /// Untick everything when every box is ticked; otherwise tick everything.
    fn toggle_all(&mut self) {
        let target = !self.ticked.iter().all(|ticked| *ticked);
        self.ticked.iter_mut().for_each(|ticked| *ticked = target);
    }

    /// The `(skill name, agent)` pairs of every unticked row, one pair per agent of the row.
    pub fn unselected(&self) -> Vec<(String, String)> {
        let mut pairs = Vec::new();
        for (row, ticked) in self.rows.iter().zip(&self.ticked) {
            if *ticked {
                continue;
            }
            pairs.extend(
                row.agents
                    .iter()
                    .map(|agent| (row.name.clone(), agent.clone())),
            );
        }
        pairs
    }

    /// The rows that fit in `height` lines while keeping the cursor visible.
    /// The window scrolls only when the cursor would leave it, so the list does not jump.
    pub fn window(&self, height: usize) -> Range<usize> {
        let height = height.max(1);
        let start = if self.cursor < height {
            0
        } else {
            self.cursor + 1 - height
        };
        start..self.rows.len().min(start + height)
    }

    /// Screen lines: a help line, the visible rows and a count line.
    pub fn lines(&self, height: usize) -> Vec<String> {
        let mut lines = vec![t!(msg::CHECKLIST_HELP)];
        for index in self.window(height) {
            let row = &self.rows[index];
            let pointer = if index == self.cursor { '>' } else { ' ' };
            let mark = if self.ticked[index] { 'x' } else { ' ' };
            lines.push(format!("{pointer} [{mark}] {}  ({})", row.name, row.label));
        }
        let count = self.ticked.iter().filter(|ticked| **ticked).count();
        lines.push(t!(
            msg::CHECKLIST_TICKED_COUNT,
            ticked = count,
            total = self.rows.len()
        ));
        lines
    }
}

/// Translate a terminal key into a checklist key; other keys are ignored.
pub fn map_key(key: console::Key) -> Option<Key> {
    match key {
        console::Key::ArrowUp => Some(Key::Up),
        console::Key::ArrowDown => Some(Key::Down),
        console::Key::Enter => Some(Key::Confirm),
        console::Key::Escape => Some(Key::Cancel),
        console::Key::Char(' ') => Some(Key::Toggle),
        console::Key::Char('a' | 'A') => Some(Key::ToggleAll),
        console::Key::Char('q' | 'Q') => Some(Key::Cancel),
        _ => None,
    }
}

/// Run the checklist on the terminal. `None` means the user cancelled.
/// The cursor is hidden while the list is shown and always shown again, even after an error.
pub fn run(rows: Vec<ChecklistRow>) -> io::Result<Option<Vec<(String, String)>>> {
    let term = Term::stdout();
    let mut list = Checklist::new(rows);
    let mut drawn = 0;
    term.hide_cursor()?;
    let step = interact(&term, &mut list, &mut drawn);
    term.show_cursor()?;
    Ok(match step? {
        Step::Confirmed => Some(list.unselected()),
        _ => None,
    })
}

/// The input loop: draw, read one key, apply it, until the user confirms or cancels.
/// An interrupted read (for example `Ctrl+C`) counts as cancel, so the terminal is still restored.
fn interact(term: &Term, list: &mut Checklist, drawn: &mut usize) -> io::Result<Step> {
    loop {
        draw(term, list, drawn)?;
        let key = match term.read_key() {
            Ok(key) => key,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => return Ok(Step::Cancelled),
            Err(error) => return Err(error),
        };
        let step = map_key(key).map_or(Step::Continue, |key| list.press(key));
        if step != Step::Continue {
            return Ok(step);
        }
    }
}

/// Redraws the checklist in place. The previous lines are erased first. Long lines are cut
/// to the terminal width so that they do not wrap and break the line count.
fn draw(term: &Term, list: &Checklist, drawn: &mut usize) -> io::Result<()> {
    let (rows, columns) = term.size();
    let height = usize::from(rows).saturating_sub(3).max(3);
    let width = usize::from(columns).saturating_sub(1).max(20);
    term.clear_last_lines(*drawn)?;
    let lines = list.lines(height);
    for line in &lines {
        term.write_line(&console::truncate_str(line, width, "..."))?;
    }
    *drawn = lines.len();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use skill_finder::migrate::SkillClass;

    fn row(name: &str, agents: &[&str]) -> ChecklistRow {
        ChecklistRow {
            name: name.into(),
            agents: agents.iter().map(|agent| (*agent).into()).collect(),
            class: SkillClass::Unique,
            label: "label".into(),
        }
    }

    fn sample() -> Checklist {
        Checklist::new(vec![
            row("alpha", &["claude"]),
            row("beta", &["claude", "codex"]),
            row("gamma", &["codex"]),
        ])
    }

    #[test]
    fn every_box_starts_ticked_and_nothing_is_unselected() {
        let list = sample();
        assert!((0..3).all(|index| list.is_ticked(index)));
        assert!(list.unselected().is_empty());
        assert_eq!(list.cursor(), 0);
    }

    #[test]
    fn arrow_keys_move_the_cursor_and_wrap_around() {
        let mut list = sample();
        list.press(Key::Down);
        assert_eq!(list.cursor(), 1);
        list.press(Key::Up);
        list.press(Key::Up);
        assert_eq!(list.cursor(), 2);
        list.press(Key::Down);
        assert_eq!(list.cursor(), 0);
    }

    #[test]
    fn space_toggles_only_the_current_box() {
        let mut list = sample();
        list.press(Key::Down);
        list.press(Key::Toggle);
        assert!(list.is_ticked(0) && !list.is_ticked(1) && list.is_ticked(2));
        list.press(Key::Toggle);
        assert!(list.is_ticked(1));
    }

    #[test]
    fn a_unticks_all_when_all_are_ticked_and_ticks_all_otherwise() {
        let mut list = sample();
        list.press(Key::ToggleAll);
        assert!((0..3).all(|index| !list.is_ticked(index)));
        list.press(Key::ToggleAll);
        assert!((0..3).all(|index| list.is_ticked(index)));
        list.press(Key::Toggle);
        list.press(Key::ToggleAll);
        assert!((0..3).all(|index| list.is_ticked(index)));
    }

    #[test]
    fn unticked_rows_give_one_pair_for_each_agent_of_the_row() {
        let mut list = sample();
        list.press(Key::Down);
        list.press(Key::Toggle);
        list.press(Key::Down);
        list.press(Key::Toggle);
        assert_eq!(
            list.unselected(),
            [
                ("beta".to_owned(), "claude".to_owned()),
                ("beta".to_owned(), "codex".to_owned()),
                ("gamma".to_owned(), "codex".to_owned()),
            ]
        );
    }

    #[test]
    fn enter_confirms_and_escape_or_q_cancel() {
        assert_eq!(sample().press(Key::Confirm), Step::Confirmed);
        assert_eq!(sample().press(Key::Cancel), Step::Cancelled);
        assert_eq!(sample().press(Key::Toggle), Step::Continue);
    }

    #[test]
    fn an_empty_checklist_ignores_movement_and_toggles() {
        let mut list = Checklist::new(Vec::new());
        for key in [Key::Up, Key::Down, Key::Toggle, Key::ToggleAll] {
            assert_eq!(list.press(key), Step::Continue);
        }
        assert!(list.unselected().is_empty());
        assert_eq!(list.window(5), 0..0);
    }

    #[test]
    fn the_window_follows_the_cursor_through_a_long_list() {
        let rows = (0..10)
            .map(|n| row(&format!("s{n}"), &["claude"]))
            .collect();
        let mut list = Checklist::new(rows);
        assert_eq!(list.window(4), 0..4);
        for _ in 0..5 {
            list.press(Key::Down);
        }
        assert_eq!(list.window(4), 2..6);
        list.press(Key::Up);
        assert_eq!(list.window(4), 1..5);
    }

    #[test]
    fn lines_mark_the_cursor_and_ticks_and_count_ticked_rows() {
        let mut list = sample();
        list.press(Key::Toggle);
        let lines = list.lines(10);
        assert!(lines[1].starts_with("> [ ] alpha"), "{}", lines[1]);
        assert!(lines[2].starts_with("  [x] beta"), "{}", lines[2]);
        assert_eq!(lines.last().unwrap(), "2 of 3 ticked");
    }

    #[test]
    fn terminal_keys_map_to_checklist_keys() {
        assert_eq!(map_key(console::Key::ArrowUp), Some(Key::Up));
        assert_eq!(map_key(console::Key::ArrowDown), Some(Key::Down));
        assert_eq!(map_key(console::Key::Char(' ')), Some(Key::Toggle));
        assert_eq!(map_key(console::Key::Char('a')), Some(Key::ToggleAll));
        assert_eq!(map_key(console::Key::Enter), Some(Key::Confirm));
        assert_eq!(map_key(console::Key::Escape), Some(Key::Cancel));
        assert_eq!(map_key(console::Key::Char('q')), Some(Key::Cancel));
        assert_eq!(map_key(console::Key::Char('x')), None);
    }
}
