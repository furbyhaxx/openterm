//! The three questions a screen may ask on top of itself: confirm something, pick from a list,
//! or choose an action for a row. Every screen uses these; none builds its own modal.

use std::rc::Rc;

use hobel::{Icon, TextEdit, Tx};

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

/// One row of a [`Picker`].
#[derive(Clone)]
pub struct PickItem {
    pub id: String,
    pub title: String,
    pub detail: Option<String>,
    pub icon: Option<&'static Icon>,
}

impl PickItem {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            detail: None,
            icon: None,
        }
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

    /// The rows that match `search`.
    pub fn matching(&self, search: &str) -> impl Iterator<Item = &PickItem> {
        let query = search.trim().to_lowercase();
        self.items.iter().filter(move |item| {
            query.is_empty()
                || item.title.to_lowercase().contains(&query)
                || item
                    .detail
                    .as_ref()
                    .is_some_and(|d| d.to_lowercase().contains(&query))
        })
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

    pub fn open_picker(&mut self, picker: Picker) {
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
