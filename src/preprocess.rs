/// Version of the stable text normalization rules used for skill embeddings.
pub const PREPROCESSING_VERSION: u32 = 1;

/// Normalizes Markdown and plain text into stable lowercase prose.
pub fn normalize(input: &str) -> String {
    let source = remove_frontmatter(input);
    let lines = source
        .lines()
        .map(remove_heading_markers)
        .map(|line| remove_emphasis_markers(&line))
        .filter_map(filter_structural_line)
        .collect::<Vec<_>>()
        .join(" ");
    let text = remove_markdown_links(&lines);
    let text = remove_urls(&text);
    let text = remove_box_drawing(&text);
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Builds the embedding text from the normalized skill name, description, and body.
pub fn skill_text(name: &str, description: &str, raw: &str) -> String {
    [normalize(name), normalize(description), normalize(raw)]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(". ")
}

fn remove_frontmatter(input: &str) -> &str {
    let mut lines = input.split_inclusive('\n');
    if lines
        .next()
        .is_none_or(|line| line.trim_end_matches(['\r', '\n']) != "---")
    {
        return input;
    }
    let mut consumed = input.find('\n').map_or(input.len(), |index| index + 1);
    for line in lines.take(49) {
        consumed += line.len();
        let line = line.trim_end_matches(['\r', '\n']);
        if line == "---" || line == "..." {
            return &input[consumed..];
        }
    }
    input
}

fn filter_structural_line(line: String) -> Option<String> {
    let trimmed = line.trim();
    if (trimmed.starts_with('|') && trimmed.ends_with('|')) || is_table_separator(&line) {
        return None;
    }
    if line.starts_with("```") || is_decoration(trimmed) {
        return None;
    }
    Some(line)
}

fn is_table_separator(line: &str) -> bool {
    let mut chars = line.chars().peekable();
    if chars.peek() == Some(&'|') {
        chars.next();
    }
    while chars.peek().is_some_and(|ch| ch.is_whitespace()) {
        chars.next();
    }
    let mut prefix_len = 0;
    while chars.peek().is_some_and(|ch| matches!(ch, '-' | ':')) {
        chars.next();
        prefix_len += 1;
    }
    if prefix_len == 0 {
        return false;
    }
    while chars
        .peek()
        .is_some_and(|ch| matches!(ch, '-' | '|' | ' ' | ':'))
    {
        chars.next();
    }
    if chars.peek() == Some(&'|') {
        chars.next();
    }
    chars.next().is_none()
}

fn is_decoration(line: &str) -> bool {
    let mut chars = line.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let allowed = matches!(first, '-' | '=' | '~' | '*') && chars.clone().all(|c| c == first);
    let box_line = is_box_drawing(first) && chars.all(is_box_drawing);
    (allowed && line.chars().count() >= 3) || box_line
}

fn remove_heading_markers(line: &str) -> String {
    let indent = line.len() - line.trim_start().len();
    let heading = &line[indent..];
    let marker_len = heading.chars().take_while(|&c| c == '#').count();
    if (1..=6).contains(&marker_len) {
        format!("{}{}", &line[..indent], heading[marker_len..].trim_start())
    } else {
        line.to_owned()
    }
}

fn remove_emphasis_markers(line: &str) -> String {
    line.chars().filter(|&ch| ch != '*' && ch != '_').collect()
}

fn remove_markdown_links(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let Some(mid) = rest[open + 1..].find("](") else {
            out.push_str(&rest[open..]);
            return out;
        };
        let mid = open + 1 + mid;
        let Some(close) = rest[mid + 2..].find(')') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let close = mid + 2 + close;
        out.push_str(&rest[open + 1..mid]);
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

fn remove_urls(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest
        .find("http://")
        .into_iter()
        .chain(rest.find("https://"))
        .min()
    {
        out.push_str(&rest[..start]);
        let end = rest[start..]
            .find(char::is_whitespace)
            .map_or(rest.len(), |n| start + n);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn remove_box_drawing(input: &str) -> String {
    input
        .chars()
        .filter_map(|ch| {
            if is_box_drawing(ch) || is_zero_width(ch) || (ch.is_control() && !ch.is_whitespace()) {
                None
            } else if ch.is_control() {
                Some(' ')
            } else {
                Some(ch)
            }
        })
        .collect()
}

fn is_box_drawing(c: char) -> bool {
    ('\u{2500}'..='\u{257F}').contains(&c)
}
fn is_zero_width(c: char) -> bool {
    matches!(c, '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
}
