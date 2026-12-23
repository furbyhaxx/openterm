//! The parts the connection and snippet dialogs share: the dimmed backdrop and the dialog card.

use hobel::{col, El};

use crate::theme::Ui;
use crate::views::ui::vscroll;

/// Dims the screen and centres `inner`; the dialog sits above the soft keyboard because the
/// frame reserves its height.
pub(crate) fn scrim(inner: El, ui: &Ui) -> El {
    col()
        .key("modal-backdrop")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(ui.scrim)
        .center()
        .padding(16.0)
        .child(inner)
}

/// The card of a dialog: a surface with a title area and room for content. While it is up,
/// nothing behind it takes a tap, a key or focus. It scrolls where the screen is lower than it is,
/// as on a phone held sideways.
pub(crate) fn card(key: &'static str, label: impl Into<String>, ui: &Ui) -> El {
    vscroll(col().key(key))
        .w_full()
        .max_w(440.0)
        .min_h(0.0)
        .shrink()
        .padding(20.0)
        .radius(18.0)
        .fill(ui.surface)
        .gap(14.0)
        .role("dialog")
        .label(label.into())
        .modal_trap()
}
