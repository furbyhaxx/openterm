use std::sync::Arc;

use hobel::TextEdit;
use uuid::Uuid;

/// The text a terminal showed, without the control codes that drew it: colours, cursor moves and
/// window titles are dropped, a carriage return rewrites the line and Backspace erases.
pub fn clean_terminal_text(raw: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.next() {
                Some('[') => {
                    for n in chars.by_ref() {
                        if ('\x40'..='\x7e').contains(&n) {
                            break;
                        }
                    }
                }
                Some(']' | 'P' | '_' | '^' | 'X') => {
                    while let Some(n) = chars.next() {
                        if n == '\x07' {
                            break;
                        }
                        if n == '\x1b' {
                            chars.next();
                            break;
                        }
                    }
                }
                Some('(' | ')' | '*' | '+' | '#') => {
                    chars.next();
                }
                _ => {}
            },
            '\n' => lines.push(std::mem::take(&mut line)),
            '\r' => {
                if chars.peek() != Some(&'\n') {
                    line.clear();
                }
            }
            '\x08' => {
                line.pop();
            }
            c if c.is_control() && c != '\t' => {}
            c => line.push(c),
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

/// Whether the text of the open log has arrived.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum LogLoad {
    #[default]
    Idle,
    Loading,
    Ready,
    Failed(String),
}

/// The log page: its text, what is searched in it and the note on it.
#[derive(Default)]
pub struct LogView {
    pub id: Option<Uuid>,
    pub load: LogLoad,
    pub lines: Arc<Vec<String>>,
    pub search: TextEdit,
    pub comment: TextEdit,
    hits: Vec<usize>,
    query: String,
}

impl LogView {
    pub fn open(id: Uuid, comment: &str) -> Self {
        Self {
            id: Some(id),
            load: LogLoad::Loading,
            comment: TextEdit::new(comment),
            ..Self::default()
        }
    }

    pub fn set_lines(&mut self, lines: Vec<String>) {
        self.lines = Arc::new(lines);
        self.load = LogLoad::Ready;
        self.refilter();
    }

    /// Searches again after the search text changed.
    pub fn refilter(&mut self) {
        let query = self.search.text.trim().to_lowercase();
        self.hits = if query.is_empty() {
            Vec::new()
        } else {
            self.lines
                .iter()
                .enumerate()
                .filter(|(_, l)| l.to_lowercase().contains(&query))
                .map(|(i, _)| i)
                .collect()
        };
        self.query = query;
    }

    pub fn searching(&self) -> bool {
        !self.query.is_empty()
    }

    /// How many lines the page lists.
    pub fn shown(&self) -> usize {
        if self.searching() { self.hits.len() } else { self.lines.len() }
    }

    /// The line at row `row` of the list and its number in the whole text.
    pub fn shown_line(&self, row: usize) -> Option<(usize, &str)> {
        let index = if self.searching() { *self.hits.get(row)? } else { row };
        self.lines.get(index).map(|l| (index, l.as_str()))
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }
}

#[derive(Default)]
pub struct LogsUi {
    pub search: TextEdit,
    pub bookmarked_only: bool,
    pub view: LogView,
}

/// Lists longer than this get a search field.
pub const LOG_SEARCH_FROM: usize = 8;
