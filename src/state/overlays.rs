//! The three questions a screen may ask on top of itself: confirm something, pick from a list,
//! or choose an action for a row. Every screen uses these; none builds its own modal.

use std::rc::Rc;

use hobel::{Icon, Key, TextEdit, Tx};

use super::State;

type Run = Rc<dyn Fn(&mut State, &mut Tx)>;
type Choose = Rc<dyn Fn(&mut State, &str, &mut Tx)>;

/// "Delete this for good?" with one action and Cancel.
#[derive(Clone)]
pub struct Confirm {
    pub title: String,
    pub body: String,
    pub confirm_label: String,
    pub danger: bool,
    run: Run,
}

impl Confirm {
    pub fn new(
        title: impl Into<String>,
        body: impl Into<String>,
        confirm_label: impl Into<String>,
        run: impl Fn(&mut State, &mut Tx) + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            confirm_label: confirm_label.into(),
            danger: false,
            run: Rc::new(run),
        }
    }

    /// Paints the action as destructive.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

type Submit = Rc<dyn Fn(&mut State, String, &mut Tx)>;

/// Asks for one line of text, such as a new name.
#[derive(Clone)]
pub struct Prompt {
    pub title: String,
    pub label: String,
    pub placeholder: String,
    pub confirm_label: String,
    initial: String,
    run: Submit,
}

impl Prompt {
    pub fn new(
        title: impl Into<String>,
        label: impl Into<String>,
        confirm_label: impl Into<String>,
        run: impl Fn(&mut State, String, &mut Tx) + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            label: label.into(),
            placeholder: String::new(),
            confirm_label: confirm_label.into(),
            initial: String::new(),
            run: Rc::new(run),
        }
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// The text to start from; it is selected, so typing replaces it.
    pub fn initial(mut self, text: impl Into<String>) -> Self {
        self.initial = text.into();
        self
    }
}

/// One row of a [`Picker`].
#[derive(Clone)]
pub struct PickItem {
    pub id: String,
    pub title: String,
    pub detail: Option<String>,
    pub icon: Option<&'static Icon>,
    /// Quiet text at the end of the row, such as a shortcut.
    pub hint: Option<String>,
}

impl PickItem {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            detail: None,
            icon: None,
            hint: None,
        }
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = Some(icon);
        self
    }
}

/// Lists longer than this get a search field.
const SEARCH_FROM: usize = 8;

/// A list of known values, searchable when it is long.
#[derive(Clone)]
pub struct Picker {
    pub title: String,
    pub items: Vec<PickItem>,
    pub selected: Option<String>,
    pub searchable: bool,
    /// Shown when `items` is empty.
    pub empty_hint: String,
    /// The row the arrow keys are on, counted among the matching ones.
    pub cursor: usize,
    /// Makes a first row out of the search text itself, such as an address to connect to.
    from_search: Option<fn(&str) -> Option<PickItem>>,
    choose: Choose,
}

impl Picker {
    pub fn new(
        title: impl Into<String>,
        items: Vec<PickItem>,
        choose: impl Fn(&mut State, &str, &mut Tx) + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            searchable: items.len() >= SEARCH_FROM,
            items,
            selected: None,
            empty_hint: "Nothing to choose from yet.".into(),
            cursor: 0,
            from_search: None,
            choose: Rc::new(choose),
        }
    }

    /// Marks the current value.
    pub fn selected(mut self, id: impl Into<String>) -> Self {
        self.selected = Some(id.into());
        self
    }

    pub fn empty_hint(mut self, hint: impl Into<String>) -> Self {
        self.empty_hint = hint.into();
        self
    }

    /// Always shows the search field, whatever the number of rows.
    pub fn searchable(mut self) -> Self {
        self.searchable = true;
        self
    }

    pub fn from_search(mut self, item: fn(&str) -> Option<PickItem>) -> Self {
        self.from_search = Some(item);
        self
    }

    /// The rows for `search`: those that contain every word of it, titles that start with it first.
    pub fn matching(&self, search: &str) -> Vec<PickItem> {
        let query = search.trim().to_lowercase();
        let mut found: Vec<(u8, &PickItem)> = self
            .items
            .iter()
            .filter_map(|item| {
                let title = item.title.to_lowercase();
                let detail = item.detail.as_deref().unwrap_or_default().to_lowercase();
                let all = query
                    .split_whitespace()
                    .all(|word| title.contains(word) || detail.contains(word));
                let rank = if title.starts_with(&query) {
                    0
                } else if title.contains(&query) {
                    1
                } else {
                    2
                };
                all.then_some((rank, item))
            })
            .collect();
        found.sort_by_key(|(rank, _)| *rank);
        self.from_search
            .and_then(|make| make(search.trim()))
            .into_iter()
            .chain(found.into_iter().map(|(_, item)| item.clone()))
            .collect()
    }
}

/// One entry of an [`ActionSheet`].
#[derive(Clone)]
pub struct ActionItem {
    pub label: String,
    pub icon: &'static Icon,
    pub danger: bool,
    run: Run,
}

/// What can be done with one row: opened by a long press, a right click or its "more" button.
#[derive(Clone)]
pub struct ActionSheet {
    pub title: String,
    pub detail: Option<String>,
    pub items: Vec<ActionItem>,
}

impl ActionSheet {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            detail: None,
            items: Vec::new(),
        }
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn item(
        mut self,
        icon: &'static Icon,
        label: impl Into<String>,
        run: impl Fn(&mut State, &mut Tx) + 'static,
    ) -> Self {
        self.items.push(ActionItem {
            label: label.into(),
            icon,
            danger: false,
            run: Rc::new(run),
        });
        self
    }

    /// An action that destroys something; keep it last.
    pub fn danger_item(
        mut self,
        icon: &'static Icon,
        label: impl Into<String>,
        run: impl Fn(&mut State, &mut Tx) + 'static,
    ) -> Self {
        self.items.push(ActionItem {
            label: label.into(),
            icon,
            danger: true,
            run: Rc::new(run),
        });
        self
    }
}

/// What is asked right now. One at a time: opening another replaces it.
#[derive(Clone, Default)]
pub enum Overlay {
    #[default]
    None,
    Confirm(Confirm),
    Prompt(Prompt),
    Picker(Picker),
    Actions(ActionSheet),
}

impl Overlay {
    pub fn is_open(&self) -> bool {
        !matches!(self, Self::None)
    }
}

impl State {
    pub fn ask_confirm(&mut self, confirm: Confirm) {
        self.overlay = Overlay::Confirm(confirm);
    }

    pub fn ask_text(&mut self, prompt: Prompt) {
        self.prompt_text = TextEdit::new(&prompt.initial);
        self.prompt_text.set_selection(0, prompt.initial.len());
        self.overlay = Overlay::Prompt(prompt);
    }

    /// Runs the prompt with the trimmed text; empty text keeps it open.
    pub(crate) fn overlay_submit(&mut self, tx: &mut Tx) {
        let text = self.prompt_text.text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        if let Overlay::Prompt(p) = std::mem::take(&mut self.overlay) {
            (p.run)(self, text, tx);
        }
    }

    /// Opens on the current value.
    pub fn open_picker(&mut self, mut picker: Picker) {
        if let Some(selected) = &picker.selected {
            picker.cursor = picker.items.iter().position(|i| &i.id == selected).unwrap_or(0);
        }
        self.picker_search = TextEdit::default();
        self.overlay = Overlay::Picker(picker);
    }

    pub fn open_actions(&mut self, sheet: ActionSheet) {
        self.overlay = Overlay::Actions(sheet);
    }

    pub fn close_overlay(&mut self) {
        self.overlay = Overlay::None;
    }

    pub(crate) fn overlay_confirm(&mut self, tx: &mut Tx) {
        if let Overlay::Confirm(c) = std::mem::take(&mut self.overlay) {
            (c.run)(self, tx);
        }
    }

    /// Arrow keys and Enter in an open picker; false leaves the key to the search field.
    pub(crate) fn picker_key(&mut self, key: &Key, tx: &mut Tx) -> bool {
        let Overlay::Picker(p) = &mut self.overlay else { return false };
        let rows = p.matching(&self.picker_search.text);
        let last = rows.len().saturating_sub(1);
        p.cursor = match key {
            Key::Down if p.cursor >= last => 0,
            Key::Down => p.cursor + 1,
            Key::Up if p.cursor == 0 => last,
            Key::Up => p.cursor.min(last) - 1,
            Key::PageDown => (p.cursor + 6).min(last),
            Key::PageUp => p.cursor.saturating_sub(6),
            Key::Enter => {
                if let Some(id) = rows.get(p.cursor).map(|item| item.id.clone()) {
                    self.overlay_pick(&id, tx);
                }
                return true;
            }
            _ => return false,
        };
        if let Some(item) = rows.get(p.cursor) {
            tx.scroll_into_view(format!("pick/{}", item.id));
        }
        true
    }

    pub(crate) fn picker_search_changed(&mut self) {
        if let Overlay::Picker(p) = &mut self.overlay {
            p.cursor = 0;
        }
    }

    pub(crate) fn overlay_pick(&mut self, id: &str, tx: &mut Tx) {
        if let Overlay::Picker(p) = std::mem::take(&mut self.overlay) {
            (p.choose)(self, id, tx);
        }
    }

    pub(crate) fn overlay_action(&mut self, index: usize, tx: &mut Tx) {
        if let Overlay::Actions(sheet) = std::mem::take(&mut self.overlay)
            && let Some(item) = sheet.items.get(index)
        {
            (item.run)(self, tx);
        }
    }
}
