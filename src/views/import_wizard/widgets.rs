//! Building blocks shared by the import wizard steps, on the app's own components.

use hobel::{col, el, row, text, El};
use hobel_icons as icons;

use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{self, icon_el, section_label, ts, BadgeTone};

pub(super) use crate::views::ui::Tone;

pub(super) fn button(key: &str, label: &str, tone: Tone, ui: &Ui) -> El {
    ui::button(key, label, tone, ui)
}

/// Gives a button its action, or greys it out and disables it.
pub(super) fn enable(button: El, on: bool, f: fn(&mut State)) -> El {
    ui::enabled(if on { button.on_press(f) } else { button }, on)
}

pub(super) fn chip(key: &str, label: &str, active: bool, ui: &Ui, f: fn(&mut State)) -> El {
    ui::chip(key, None, label, active, ui).on_press(f)
}

/// A padded surface for one topic of the form.
pub(super) fn card(ui: &Ui) -> El {
    ui::card(ui)
}

/// The small heading above a group of rows.
pub(super) fn section(title: &str, ui: &Ui) -> El {
    section_label(title, ui)
}

/// The title of a card.
pub(super) fn card_title(title: &str, ui: &Ui) -> El {
    text(title.to_owned()).font(ts(15.0, 700.0)).color(ui.text)
}

/// A tappable row with a check box, a title, and an optional detail line.
pub(crate) fn check_row(
    key: impl Into<String>,
    on: bool,
    title: &str,
    detail: Option<String>,
    ui: &Ui,
    toggle: impl Fn(&mut State) + 'static,
) -> El {
    let mark = el()
        .size(24.0, 24.0)
        .shrink()
        .radius(7.0)
        .fill(if on { ui.accent } else { ui.surface })
        .border(1.5, if on { ui.accent } else { ui.text_subtle })
        .center()
        .a11y_hidden()
        .child(if on { icon_el(&icons::CHECK, 15.0, ui.accent_text) } else { el() });
    let mut info = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(title.to_owned()).font(ts(15.0, 600.0)).color(ui.text).wrap());
    if let Some(d) = detail {
        info = info.child(text(d).font(ts(13.0, 400.0)).color(ui.text_muted).wrap());
    }
    ui::pressable(
        row()
            .key(key)
            .w_full()
            .min_h(48.0)
            .py(8.0)
            .gap(12.0)
            .items_center()
            .role("checkbox")
            .checked(on)
            .label(title.to_owned()),
        ui,
    )
    .on_press(toggle)
    .child(mark)
    .child(info)
}

pub(super) fn error_banner(msg: &str, ui: &Ui) -> El {
    ui::callout(&icons::ALERT_CIRCLE, msg, BadgeTone::Danger, ui).key("iw-error")
}

pub(super) fn inline_error(msg: &str, ui: &Ui) -> El {
    text(msg.to_owned()).font(ts(13.0, 500.0)).color(ui.danger).wrap()
}
