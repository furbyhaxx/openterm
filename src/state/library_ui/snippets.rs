use hobel::TextEdit;
use openterm_core::Snippet;
use uuid::Uuid;

/// Whether a snippet is sent with Enter or only typed in for the user to finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnippetMode {
    Run,
    Insert,
}

impl SnippetMode {
    pub fn verb(self) -> &'static str {
        match self {
            Self::Run => "Run",
            Self::Insert => "Insert",
        }
    }
}

/// The question a snippet with `{{variables}}` asks before it goes to its terminal.
pub struct SnippetPrompt {
    pub snippet_id: Uuid,
    /// The terminal picked when the question was opened; nothing goes anywhere else.
    pub session_id: Uuid,
    pub session_title: String,
    pub label: String,
    pub template: String,
    pub vars: Vec<String>,
    pub inputs: Vec<TextEdit>,
    pub mode: SnippetMode,
}

/// The page that makes or changes a snippet.
#[derive(Default)]
pub struct SnippetEditor {
    pub existing: Option<Uuid>,
    pub label: TextEdit,
    pub script: TextEdit,
    pub folder: Option<String>,
    pub tags: TextEdit,
    pub error: Option<String>,
    baseline: String,
}

impl SnippetEditor {
    pub fn new(existing: Option<&Snippet>) -> Self {
        let mut me = match existing {
            Some(s) => Self {
                existing: Some(s.id),
                label: TextEdit::new(&s.label),
                script: TextEdit::new(&s.script),
                folder: s.folder.clone(),
                tags: TextEdit::new(s.tags.join(", ")),
                ..Self::default()
            },
            None => Self::default(),
        };
        me.baseline = me.snapshot();
        me
    }

    fn snapshot(&self) -> String {
        format!(
            "{}\u{1}{}\u{1}{:?}\u{1}{}",
            self.label.text, self.script.text, self.folder, self.tags.text
        )
    }

    pub fn is_dirty(&self) -> bool {
        self.snapshot() != self.baseline
    }

    /// The tags as typed, split at commas.
    pub fn tag_list(&self) -> Vec<String> {
        self.tags
            .text
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

#[derive(Default)]
pub struct SnippetsUi {
    pub editor: SnippetEditor,
    pub search: TextEdit,
    pub prompt: Option<SnippetPrompt>,
    /// Takes the typing of a prompt field that closed between two frames.
    pub spare: TextEdit,
}

/// Lists longer than this get a search field.
pub const SNIPPET_SEARCH_FROM: usize = 8;

/// The first non-empty line of a script, for a list row.
pub fn first_line(script: &str) -> &str {
    script.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("")
}
