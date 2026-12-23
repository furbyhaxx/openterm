//! The parts every screen is built from: buttons, rows, groups, fields, bars and empty states.
//! They take the frame's [`Ui`] and return an `El`; the caller adds the handler.

use hobel::{
    col, el, icon, row, text, text_input, Align, Color, Cursor, El, Icon, ScrollSpec, TextEdit, TextStyle, Tx,
};
use hobel_icons as icons;
use hobel_kit::{Field, SegmentedControl, Spinner, Switch, TextArea, TextInput};

use crate::state::State;
use crate::theme::{Palette, Ui};

/// Smallest side of anything a finger taps.
pub const TOUCH: f32 = 44.0;
/// Height of buttons and one-line fields.
pub const CONTROL_H: f32 = 48.0;
/// Pages and lists stop growing at this width and stay centred.
pub const PAGE_MAX_W: f32 = 720.0;
/// Space between the window edge and content.
pub const GUTTER: f32 = 16.0;

pub const fn ts(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

pub fn mono(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).mono()
}

pub fn border_top(el: El, w: f32, c: Color) -> El {
    el.border_sides([w, 0.0, 0.0, 0.0], c)
}

pub fn border_bottom(el: El, w: f32, c: Color) -> El {
    el.border_sides([0.0, 0.0, w, 0.0], c)
}

pub fn pad_edges(el: El, t: f32, r: f32, b: f32, l: f32) -> El {
    el.pt(t).pr(r).pb(b).pl(l)
}

/// A scrolling column. A field that takes focus stops with its help line above the keyboard.
pub fn vscroll(el: El) -> El {
    el.scroll(ScrollSpec::default()).scroll_margin(44.0)
}

/// A bare one-line editor for places that draw their own box.
pub fn single_input(
    key: impl Into<String>,
    edit: &TextEdit,
    placeholder: impl Into<String>,
    p: &Palette,
    secure: bool,
    access: impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit + 'static,
) -> El {
    let ph = placeholder.into();
    let mut e = hobel::text_input(edit, ts(13.5, 400.0))
        .key(key)
        .w_full()
        .color(p.text)
        .label(ph.clone())
        .placeholder(ph, p.text_subtle)
        .single_line()
        .on_edit(access);
    if secure {
        e = e.secure();
    }
    e
}

/// A search field with a magnifier and, once something is typed, a clear button.
///
/// Built from the bare editor, with room to tap above and below it, because the kit's text input
/// draws its editor and clear button smaller than a finger.
pub struct SearchField<'a> {
    key: &'a str,
    label: &'a str,
    edit: &'a TextEdit,
    access: fn(&mut State) -> &mut TextEdit,
    changed: Option<fn(&mut State)>,
    submit: Option<fn(&mut State, &mut Tx)>,
}

impl<'a> SearchField<'a> {
    /// `label` is what the empty field says and what a screen reader calls it.
    pub fn new(key: &'a str, label: &'a str, edit: &'a TextEdit, access: fn(&mut State) -> &mut TextEdit) -> Self {
        Self { key, label, edit, access, changed: None, submit: None }
    }

    /// Runs after every change of the text, also when it is cleared.
    pub fn changed(mut self, f: fn(&mut State)) -> Self {
        self.changed = Some(f);
        self
    }

    /// Runs on Enter.
    pub fn submit(mut self, f: fn(&mut State, &mut Tx)) -> Self {
        self.submit = Some(f);
        self
    }

    pub fn build(self, ui: &Ui) -> El {
        let Self { key, label, edit, access, changed, submit } = self;
        let mut input = text_input(edit, ts(15.0, 400.0))
            .key(key.to_owned())
            .grow(1.0)
            .min_w(0.0)
            .color(ui.text)
            .label(label.to_owned())
            .placeholder(label.to_owned(), ui.text_subtle)
            .single_line()
            .hit_outset_sides(0.0, 14.0, 0.0, 14.0)
            .on_edit(access);
        if let Some(f) = changed {
            input = input.on_input_change(move |s: &mut State, _| f(s));
        }
        if let Some(f) = submit {
            input = input.on_submit(f);
        }
        let clear = (!edit.text.is_empty()).then(|| {
            icon_button(format!("{key}-clear"), &icons::X, "Clear search", ui).on_press(move |s: &mut State| {
                *access(s) = TextEdit::default();
                if let Some(f) = changed {
                    f(s);
                }
            })
        });
        row()
            .key(format!("{key}-field"))
            .w_full()
            .h(CONTROL_H)
            .shrink()
            .pl(14.0)
            .pr(4.0)
            .gap(10.0)
            .items_center()
            .radius(12.0)
            .fill(ui.surface)
            .border(1.0, ui.border_subtle)
            .child(icon_el(&icons::SEARCH, 18.0, ui.text_subtle))
            .child(input)
            .children(clear)
    }
}

/// Hover, press and keyboard-focus looks for anything that can be pressed. For an element with a
/// colour of its own use [`pressable_on`].
pub fn pressable(e: El, p: &Palette) -> El {
    e.hover_fill(p.hover)
        .press_fill(p.surface_pressed)
        .focus_ring(2.0, 1.0, p.accent)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
}

/// [`pressable`] on a filled element: hover and press shade the fill instead of replacing it.
pub fn pressable_on(fill: Color, e: El, p: &Palette) -> El {
    pressable(e.fill(fill), p)
        .hover_fill(p.shaded(fill, 0.06))
        .press_fill(p.shaded(fill, 0.12))
}

/// The look of the chosen one among pressable rows and tabs; it stays while the pointer is on it.
pub fn chosen(e: El, p: &Palette) -> El {
    e.fill(p.accent_soft).hover_fill(p.shaded(p.accent_soft, 0.06))
}

pub fn icon_el(glyph: &'static Icon, size: f32, color: Color) -> El {
    icon(glyph, size).color(color).shrink().a11y_hidden()
}

/// A square icon button with a full touch target.
pub fn icon_button(key: impl Into<String>, glyph: &'static Icon, label: impl Into<String>, ui: &Ui) -> El {
    icon_button_colored(key, glyph, label, ui.text_muted, ui)
}

pub fn icon_button_colored(
    key: impl Into<String>,
    glyph: &'static Icon,
    label: impl Into<String>,
    color: Color,
    ui: &Ui,
) -> El {
    let label = label.into();
    pressable(
        el().key(key)
            .size(TOUCH, TOUCH)
            .shrink()
            .radius(12.0)
            .center()
            .label(label.clone())
            .help(label),
        ui,
    )
    .child(icon_el(glyph, 20.0, color))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// The one main action of a screen.
    Primary,
    Neutral,
    /// Text only, for the quiet alternative.
    Quiet,
    /// Destroys something.
    Danger,
}

pub fn button(key: impl Into<String>, label: impl Into<String>, tone: Tone, ui: &Ui) -> El {
    button_with(key, None, label, tone, ui)
}

pub fn icon_text_button(
    key: impl Into<String>,
    glyph: &'static Icon,
    label: impl Into<String>,
    tone: Tone,
    ui: &Ui,
) -> El {
    button_with(key, Some(glyph), label, tone, ui)
}

fn button_with(
    key: impl Into<String>,
    glyph: Option<&'static Icon>,
    label: impl Into<String>,
    tone: Tone,
    ui: &Ui,
) -> El {
    let label = label.into();
    let (fill, ink) = match tone {
        Tone::Primary => (Some(ui.accent_fill), ui.accent_text),
        Tone::Neutral => (Some(ui.control), ui.text),
        Tone::Quiet => (None, ui.accent),
        Tone::Danger => (Some(ui.danger_fill), ui.accent_text),
    };
    let mut b = row()
        .key(key)
        .min_h(CONTROL_H)
        .px(18.0)
        .gap(8.0)
        .radius(12.0)
        .items_center()
        .justify_center()
        .label(label.clone())
        .hover_fill(ui.hover)
        .press_scale(0.98)
        .focus_ring(2.0, 2.0, ui.accent)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer);
    if let Some(fill) = fill {
        // White labels need the darker shade, dark and light text the one towards the ink.
        let shade = if ink == ui.accent_text { fill.mix(Color::BLACK, 0.2) } else { ui.shaded(fill, 0.06) };
        b = b.fill(fill).hover_fill(shade);
    }
    if let Some(glyph) = glyph {
        b = b.child(icon_el(glyph, 18.0, ink));
    }
    b.child(text(label).font(ts(15.0, 600.0)).color(ink).truncate())
}

/// Greys a control out and stops it from reacting.
pub fn enabled(e: El, on: bool) -> El {
    if on {
        e
    } else {
        e.opacity(0.6).disabled(true)
    }
}

/// A filter or a mode in a row of choices.
pub fn chip(key: impl Into<String>, glyph: Option<&'static Icon>, label: impl Into<String>, active: bool, ui: &Ui) -> El {
    let label = label.into();
    let ink = if active { ui.text } else { ui.text_muted };
    let mut c = pressable_on(
            if active { ui.accent_soft } else { ui.surface },
        row()
            .key(key)
            .shrink()
            .min_h(TOUCH)
            .px(14.0)
            .gap(7.0)
            .radius(22.0)
            .items_center()
            .label(label.clone())
            .checked(active),
        ui,
    );
    if let Some(glyph) = glyph {
        c = c.child(icon_el(glyph, 16.0, if active { ui.accent } else { ui.text_muted }));
    }
    c.child(text(label).font(ts(13.5, 600.0)).color(ink))
}

/// Colour of a [`badge`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeTone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

/// A short state or type: glyph and word on a soft fill.
pub fn badge(glyph: Option<&'static Icon>, label: impl Into<String>, tone: BadgeTone, ui: &Ui) -> El {
    let (fill, ink) = match tone {
        BadgeTone::Neutral => (ui.surface_elevated, ui.text_muted),
        BadgeTone::Accent => (ui.accent_soft, ui.accent),
        BadgeTone::Success => (ui.success_soft, ui.success),
        BadgeTone::Warning => (ui.warning_soft, ui.warning),
        BadgeTone::Danger => (ui.danger_soft, ui.danger),
    };
    let mut b = row()
        .shrink()
        .px(8.0)
        .py(3.0)
        .gap(5.0)
        .radius(8.0)
        .items_center()
        .fill(fill);
    if let Some(glyph) = glyph {
        b = b.child(icon_el(glyph, 12.0, ink));
    }
    b.child(text(label.into()).font(ts(12.0, 600.0)).color(ink))
}

pub fn spinner(size: f32, ui: &Ui) -> El {
    Spinner::new().size(size).build(&ui.k)
}

/// The small heading above a [`group`].
pub fn section_label(label: impl Into<String>, ui: &Ui) -> El {
    text(label.into())
        .font(ts(13.0, 600.0))
        .color(ui.text_muted)
        .px(4.0)
        .role("heading")
}

/// A surface holding related rows, split by hairlines.
pub fn group(rows: impl IntoIterator<Item = El>, ui: &Ui) -> El {
    let mut g = col().w_full().radius(14.0).fill(ui.surface).clip_soft(0.0);
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            g = g.child(
                row()
                    .w_full()
                    .pl(GUTTER)
                    .child(el().w_full().h(1.0).fill(ui.border_subtle))
                    .a11y_hidden(),
            );
        }
        g = g.child(r);
    }
    g
}

/// A padded surface for free-form content.
pub fn card(ui: &Ui) -> El {
    col().w_full().padding(GUTTER).gap(12.0).radius(14.0).fill(ui.surface)
}

/// One row of a list: leading picture, title, one line of detail, trailing controls.
pub struct ListRow<'a> {
    ui: &'a Ui,
    key: String,
    title: String,
    leading: Option<El>,
    detail: Option<El>,
    trailing: Vec<El>,
    title_color: Color,
    title_badges: Vec<El>,
    selected: bool,
}

pub fn list_row(key: impl Into<String>, title: impl Into<String>, ui: &Ui) -> ListRow<'_> {
    ListRow {
        ui,
        key: key.into(),
        title: title.into(),
        leading: None,
        detail: None,
        trailing: Vec::new(),
        title_color: ui.text,
        title_badges: Vec::new(),
        selected: false,
    }
}

impl ListRow<'_> {
    pub fn leading(mut self, e: El) -> Self {
        self.leading = Some(e);
        self
    }

    /// A glyph in a soft square.
    pub fn icon(self, glyph: &'static Icon) -> Self {
        let tile = icon_tile(glyph, self.ui.accent, self.ui);
        self.leading(tile)
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(
            text(detail.into())
                .font(ts(13.0, 400.0))
                .color(self.ui.text_muted)
                .truncate(),
        );
        self
    }

    /// A second line that explains and may take several lines.
    pub fn wrapped_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(text(detail.into()).font(ts(13.0, 400.0)).color(self.ui.text_muted).wrap());
        self
    }

    /// Detail that is an address, a path or a command.
    pub fn mono_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(
            text(detail.into())
                .font(mono(12.5, 400.0))
                .color(self.ui.text_muted)
                .truncate(),
        );
        self
    }

    pub fn detail_el(mut self, e: El) -> Self {
        self.detail = Some(e);
        self
    }

    /// Something small right after the title.
    pub fn badge(mut self, e: El) -> Self {
        self.title_badges.push(e);
        self
    }

    pub fn trailing(mut self, e: El) -> Self {
        self.trailing.push(e);
        self
    }

    /// The current value of a setting.
    pub fn value(self, value: impl Into<String>) -> Self {
        let v = text(value.into())
            .font(ts(14.0, 400.0))
            .color(self.ui.text_muted)
            .truncate();
        self.trailing(v)
    }

    /// Shows that the row opens something.
    pub fn chevron(self) -> Self {
        let c = icon_el(&hobel_icons::CHEVRON_RIGHT, 18.0, self.ui.text_subtle);
        self.trailing(c)
    }

    pub fn danger(mut self) -> Self {
        self.title_color = self.ui.danger;
        self
    }

    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }

    /// The row as an element that reacts to the pointer; add `.on_press`.
    pub fn build(self) -> El {
        let ui = self.ui;
        let selected = self.selected;
        let r = pressable(self.build_static(), ui);
        if selected { chosen(r, ui) } else { r }
    }

    /// The row without hover and press looks, for rows that only show something.
    pub fn build_static(self) -> El {
        let mut head = row().w_full().gap(8.0).items_center().child(
            text(self.title.clone())
                .font(ts(15.0, 600.0))
                .color(self.title_color)
                .truncate()
                .shrink(),
        );
        for b in self.title_badges {
            head = head.child(b);
        }
        let mut copy = col().grow(1.0).min_w(0.0).gap(3.0).child(head);
        if let Some(d) = self.detail {
            copy = copy.child(d);
        }
        let mut r = row()
            .key(self.key)
            .w_full()
            .min_h(60.0)
            .pl(GUTTER)
            .pr(if self.trailing.is_empty() { GUTTER } else { 8.0 })
            .py(8.0)
            .gap(12.0)
            .items_center()
            .label(self.title);
        if self.selected {
            r = r.fill(self.ui.accent_soft);
        }
        if let Some(l) = self.leading {
            r = r.child(l);
        }
        r = r.child(copy);
        let last = self.trailing.len();
        for (i, t) in self.trailing.into_iter().enumerate() {
            r = r.child(if i + 1 == last { t.mr(2.0) } else { t });
        }
        r
    }
}

/// A glyph in a soft 40 pt square, the usual start of a row.
pub fn icon_tile(glyph: &'static Icon, color: Color, ui: &Ui) -> El {
    el().size(40.0, 40.0)
        .shrink()
        .radius(11.0)
        .fill(ui.surface_elevated)
        .center()
        .child(icon_el(glyph, 20.0, color))
}

/// A setting that is on or off. The whole row flips it.
pub fn switch_row(
    key: impl Into<String>,
    title: impl Into<String>,
    detail: Option<&str>,
    on: bool,
    ui: &Ui,
    toggle: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let title = title.into();
    let mut copy = col().grow(1.0).min_w(0.0).gap(3.0).child(
        text(title.clone())
            .font(ts(15.0, 600.0))
            .color(ui.text)
            .wrap(),
    );
    if let Some(d) = detail {
        copy = copy.child(text(d.to_owned()).font(ts(13.0, 400.0)).color(ui.text_muted).wrap());
    }
    pressable(
        row()
            .key(key)
            .w_full()
            .min_h(60.0)
            .px(GUTTER)
            .py(10.0)
            .gap(14.0)
            .items_center()
            .role("switch")
            .checked(on)
            .label(title),
        ui,
    )
    .on_press_tx(toggle)
    .child(copy)
    .child(Switch::new(on).flat().build(&ui.k).focusable(false).a11y_hidden().shrink())
}

/// A setting with two to four short values, shown side by side.
pub fn choice_row(
    title: impl Into<String>,
    detail: Option<&str>,
    labels: &[&str],
    selected: usize,
    ui: &Ui,
    pick: impl Fn(&mut State, usize, &mut Tx) + Clone + 'static,
) -> El {
    let title = title.into();
    let mut c = col()
        .w_full()
        .px(GUTTER)
        .py(12.0)
        .gap(10.0)
        .child(text(title.clone()).font(ts(15.0, 600.0)).color(ui.text));
    if let Some(d) = detail {
        c = c.child(text(d.to_owned()).font(ts(13.0, 400.0)).color(ui.text_muted).wrap());
    }
    c.child(
        SegmentedControl::new(labels, Some(selected))
            .label(title)
            .width(None)
            .on_pick(pick)
            .build(&ui.k),
    )
}

/// A labelled one-line field, 48 pt tall, with room for help or an error under it.
pub struct FormField<'a> {
    ui: &'a Ui,
    key: String,
    label: String,
    input: TextInput,
    help: Option<String>,
    error: Option<String>,
    autofocus: bool,
}

pub fn form_field<'a>(
    key: impl Into<String>,
    label: impl Into<String>,
    edit: &TextEdit,
    ui: &'a Ui,
    access: impl for<'b> Fn(&'b mut State) -> &'b mut TextEdit + 'static,
) -> FormField<'a> {
    let (key, label) = (key.into(), label.into());
    FormField {
        ui,
        input: TextInput::new(edit)
            .label(label.clone())
            .width(None)
            .text_style(ts(15.0, 400.0))
            .height(CONTROL_H)
            .on_edit(access),
        key,
        label,
        help: None,
        error: None,
        autofocus: false,
    }
}

impl FormField<'_> {
    pub fn placeholder(mut self, p: impl Into<String>) -> Self {
        self.input = self.input.placeholder(p);
        self
    }

    /// Addresses, paths and commands.
    pub fn mono(mut self) -> Self {
        self.input = self.input.text_style(mono(14.0, 400.0));
        self
    }

    /// Changes the kit input itself: `secure`, `on_submit`, `clear_button`, `leading_icon`.
    pub fn input(mut self, f: impl FnOnce(TextInput) -> TextInput) -> Self {
        self.input = f(self.input);
        self
    }

    /// Hides the text and adds a button that shows it.
    pub fn secret(mut self, access: impl for<'b> Fn(&'b mut State) -> &'b mut TextEdit + 'static) -> Self {
        let show = icon_button(
            format!("{}-reveal", self.key),
            &hobel_icons::EYE,
            "Show or hide",
            self.ui,
        );
        self.input = self
            .input
            .password_reveal(self.key.clone(), "Show or hide", show, access);
        self
    }

    pub fn help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// Takes the keyboard when the field first shows.
    pub fn autofocus(mut self) -> Self {
        self.autofocus = true;
        self
    }

    /// Marks the field and says what is wrong; `None` clears it.
    pub fn error(mut self, error: Option<impl Into<String>>) -> Self {
        self.error = error.map(Into::into);
        self
    }

    pub fn build(self) -> El {
        let ui = self.ui;
        let invalid = self.error.is_some();
        let mut input = self.input.invalid(invalid).build(&ui.k).key(self.key.clone()).w_full();
        if self.autofocus {
            input = input.autofocus();
        }
        let mut c = col()
            .key(format!("{}-field", self.key))
            .w_full()
            .gap(6.0)
            .child(
                text(self.label)
                    .font(ts(13.0, 600.0))
                    .color(ui.text_muted)
                    .a11y_hidden(),
            )
            .child(input);
        if let Some((line, color)) = self
            .error
            .map(|e| (e, ui.danger))
            .or(self.help.map(|h| (h, ui.text_subtle)))
        {
            c = c.child(text(line).font(ts(12.5, 400.0)).color(color).wrap());
        }
        c
    }
}

/// A labelled multi-line field for scripts, notes and pasted keys.
pub fn form_area(
    key: impl Into<String>,
    label: impl Into<String>,
    placeholder: impl Into<String>,
    edit: &TextEdit,
    rows: usize,
    ui: &Ui,
    access: impl for<'b> Fn(&'b mut State) -> &'b mut TextEdit + 'static,
) -> El {
    let (key, label) = (key.into(), label.into());
    col()
        .key(format!("{key}-field"))
        .w_full()
        .gap(6.0)
        .child(
            text(label.clone())
                .font(ts(13.0, 600.0))
                .color(ui.text_muted)
                .a11y_hidden(),
        )
        .child(
            TextArea::new(edit)
                .label(label)
                .placeholder(placeholder)
                .width(None)
                .rows(rows)
                .on_edit(access)
                .build(&ui.k)
                .key(key),
        )
}

/// A field-shaped button that opens a picker for a known set of values.
pub fn pick_field(
    key: impl Into<String>,
    label: impl Into<String>,
    value: impl Into<String>,
    glyph: Option<&'static Icon>,
    ui: &Ui,
) -> PickField {
    let (label, value) = (label.into(), value.into());
    let mut b = pressable_on(
            ui.surface_elevated,
        row()
            .key(key)
            .w_full()
            .min_h(CONTROL_H)
            .px(12.0)
            .gap(10.0)
            .radius(10.0)
            .items_center()
            .border(1.0, ui.border)
            .label(format!("{label}: {value}")),
        ui,
    );
    if let Some(glyph) = glyph {
        b = b.child(icon_el(glyph, 18.0, ui.text_muted));
    }
    PickField {
        label: text(label)
            .font(ts(13.0, 600.0))
            .color(ui.text_muted)
            .a11y_hidden(),
        button: b
            .child(
                text(value)
                    .font(ts(15.0, 400.0))
                    .color(ui.text)
                    .truncate()
                    .grow(1.0),
            )
            .child(icon_el(&hobel_icons::CHEVRONS_UP_DOWN, 16.0, ui.text_subtle)),
    }
}

pub struct PickField {
    label: El,
    button: El,
}

impl PickField {
    pub fn on_press(self, f: impl Fn(&mut State) + 'static) -> El {
        col()
            .w_full()
            .gap(6.0)
            .child(self.label)
            .child(self.button.on_press(f))
    }
}

/// Bar of a main screen: large title, one quiet line, actions on the right.
pub fn screen_header(title: impl Into<String>, detail: Option<String>, actions: Vec<El>, ui: &Ui) -> El {
    let mut copy = col().grow(1.0).min_w(0.0).gap(2.0).child(
        text(title.into())
            .font(ts(24.0, 700.0))
            .color(ui.text)
            .truncate()
            .role("heading"),
    );
    if let Some(d) = detail {
        copy = copy.child(text(d).font(ts(13.0, 400.0)).color(ui.text_muted).truncate());
    }
    row()
        .w_full()
        .min_h(60.0)
        .pl(GUTTER)
        .pr(8.0)
        .py(8.0)
        .gap(4.0)
        .items_center()
        .child(copy)
        .children(actions)
}

/// Bar of a page: back arrow, title, actions such as Save.
pub fn page_header(title: impl Into<String>, detail: Option<String>, actions: Vec<El>, ui: &Ui) -> El {
    let mut copy = col().grow(1.0).min_w(0.0).gap(1.0).child(
        text(title.into())
            .font(ts(18.0, 700.0))
            .color(ui.text)
            .truncate()
            .role("heading"),
    );
    if let Some(d) = detail {
        copy = copy.child(text(d).font(ts(13.0, 400.0)).color(ui.text_muted).truncate());
    }
    row()
        .key("page-header")
        .w_full()
        .min_h(60.0)
        .px(8.0)
        .py(6.0)
        .gap(6.0)
        .items_center()
        .child(
            icon_button_colored("page-back", &hobel_icons::ARROW_LEFT, "Back", ui.text, ui)
                .on_press_tx(|s: &mut State, tx| s.go_back(tx)),
        )
        .child(copy)
        .children(actions)
}

/// Bar of an editor page. Its solid button ends where the cards below it end.
pub fn editor_header(title: impl Into<String>, detail: Option<String>, save: El, ui: &Ui) -> El {
    page_header(title, detail, vec![save], ui).pr(GUTTER)
}

/// Page body: bar on top, scrolling content under it, one centred column on wide windows.
pub fn page(key: impl Into<String>, header: El, body: impl IntoIterator<Item = El>, ui: &Ui) -> El {
    let key = key.into();
    col()
        .key(format!("page-{key}"))
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(ui.bg)
        .items_center()
        .child(col().w_full().max_w(PAGE_MAX_W).shrink().child(header))
        .child(
            vscroll(col().key(format!("page-{key}-scroll")).w_full().grow(1.0).min_h(0.0)).child(
                row().w_full().justify_center().child(
                    col()
                        .w_full()
                        .max_w(PAGE_MAX_W)
                        .px(GUTTER)
                        .pt(4.0)
                        .pb(32.0)
                        .gap(16.0)
                        .children(body),
                ),
            ),
        )
}

/// What a list shows when there is nothing in it: what belongs here and how to add it.
pub fn empty_state(
    key: impl Into<String>,
    glyph: &'static Icon,
    title: impl Into<String>,
    body: impl Into<String>,
    actions: Vec<El>,
    ui: &Ui,
) -> El {
    let mut c = col()
        .key(key)
        .w_full()
        .px(24.0)
        .py(40.0)
        .gap(10.0)
        .items_center()
        .child(
            el().size(64.0, 64.0)
                .radius(20.0)
                .fill(ui.surface)
                .center()
                .child(icon_el(glyph, 28.0, ui.accent)),
        )
        .child(
            text(title.into())
                .font(ts(18.0, 700.0))
                .color(ui.text)
                .wrap()
                .align(Align::Center)
                .mt(6.0),
        )
        .child(
            text(body.into())
                .font(ts(14.0, 400.0))
                .color(ui.text_muted)
                .wrap()
                .align(Align::Center)
                .max_w(380.0),
        );
    if !actions.is_empty() {
        c = c.child(
            col()
                .w_full()
                .max_w(320.0)
                .pt(10.0)
                .gap(10.0)
                .children(actions),
        );
    }
    c
}

/// A hint, warning or error inside a page.
pub fn callout(glyph: &'static Icon, body: impl Into<String>, tone: BadgeTone, ui: &Ui) -> El {
    let (fill, ink) = match tone {
        BadgeTone::Neutral => (ui.surface, ui.text_muted),
        BadgeTone::Accent => (ui.accent_soft, ui.accent),
        BadgeTone::Success => (ui.success_soft, ui.success),
        BadgeTone::Warning => (ui.warning_soft, ui.warning),
        BadgeTone::Danger => (ui.danger_soft, ui.danger),
    };
    row()
        .w_full()
        .padding(14.0)
        .gap(12.0)
        .radius(12.0)
        .items_start()
        .fill(fill)
        .child(icon_el(glyph, 18.0, ink).mt(1.0))
        .child(
            text(body.into())
                .font(ts(13.5, 400.0))
                .color(ui.text)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
}

/// A labelled fact on a detail page.
pub fn fact(label: impl Into<String>, value: impl Into<String>, is_mono: bool, ui: &Ui) -> El {
    let style = if is_mono { mono(13.0, 400.0) } else { ts(14.5, 400.0) };
    col()
        .w_full()
        .px(GUTTER)
        .py(10.0)
        .gap(3.0)
        .child(text(label.into()).font(ts(12.5, 600.0)).color(ui.text_muted))
        .child(text(value.into()).font(style).color(ui.text).wrap_anywhere())
}

/// A caption above any control, for controls that bring no label of their own.
pub fn labeled(label: impl Into<String>, control: El, ui: &Ui) -> El {
    Field::new().label(label).control(control).build(&ui.k)
}
