//! "Import from a server": a full-screen wizard that connects to a server (or reads this device),
//! shows what it found, lets the user tick what to bring over, and imports it on confirmation.

mod connect;
mod review;
mod select;
pub(crate) mod widgets;

#[cfg(test)]
mod import_wizard_tests;

use hobel::{col, el, row, text, El};
use hobel_icons as icons;

use crate::state::import_wizard::WizardStep;
use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{border_top, icon_button, ts, vscroll};

/// On a tablet the wizard stays a phone-width column instead of stretching across the screen.
const MAX_WIDTH: f32 = 560.0;

pub fn import_wizard_screen(s: &State, ui: &Ui) -> El {
    let w = &s.import_wizard;
    let (title, step_no) = match w.step {
        WizardStep::Connect => ("Import hosts and keys".to_owned(), 1),
        WizardStep::Select => (format!("Found on {}", w.server_label), 2),
        WizardStep::Review => ("Review import".to_owned(), 3),
        WizardStep::Done => ("Import complete".to_owned(), 3),
    };
    let (body, footer) = match w.step {
        WizardStep::Connect => connect::connect_step(w, ui),
        WizardStep::Select => select::select_step(w, ui),
        WizardStep::Review => review::review_step(s, w, ui),
        WizardStep::Done => review::done_step(w, ui),
    };

    let mut screen = col()
        .key("import-wizard")
        .on_escape(|s: &mut State, _| s.wizard_back())
        .w_full()
        .max_w(MAX_WIDTH)
        .h_full()
        .min_h(0.0)
        .fill(ui.bg)
        .child(header(&title, step_no, w.step == WizardStep::Done, ui))
        .child(progress(step_no, w.step == WizardStep::Done, ui))
        .child(
            vscroll(col().key("import-wizard-body").w_full().grow(1.0).min_h(0.0))
                .px(16.0)
                .py(12.0)
                .gap(12.0)
                .child(body)
                .child(el().h(16.0)),
        );
    if let Some(footer) = footer {
        screen = screen.child(border_top(
            row()
                .key("import-wizard-footer")
                .w_full()
                .px(16.0)
                .py(12.0)
                .gap(10.0)
                .items_center()
                .fill(ui.bg),
            1.0,
            ui.border_subtle,
        )
        .child(footer));
    }
    col()
        .key("import-wizard-root")
        .w_full()
        .h_full()
        .min_h(0.0)
        .items_center()
        .fill(ui.bg)
        .child(screen)
}

fn header(title: &str, step_no: u8, done: bool, ui: &Ui) -> El {
    let subtitle = if done {
        "All done".to_owned()
    } else {
        format!("Step {step_no} of 3")
    };
    row()
        .key("import-wizard-header")
        .w_full()
        .px(8.0)
        .py(8.0)
        .gap(4.0)
        .items_center()
        .child(icon_button("iw-back", &icons::ARROW_LEFT, "Back", ui).on_press(|s: &mut State| s.wizard_back()))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(title.to_owned()).font(ts(18.0, 700.0)).color(ui.text).wrap())
                .child(text(subtitle).font(ts(13.0, 400.0)).color(ui.text_muted)),
        )
        .child(
            icon_button("iw-close", &icons::X, "Close import", ui).on_press(|s: &mut State| s.close_import_wizard()),
        )
}

fn progress(step_no: u8, done: bool, ui: &Ui) -> El {
    let mut bar = row().key("iw-progress").w_full().px(16.0).gap(6.0);
    for n in 1..=3u8 {
        let filled = done || n <= step_no;
        bar = bar.child(
            el().grow(1.0)
                .h(4.0)
                .radius(2.0)
                .fill(if filled { ui.accent } else { ui.border }),
        );
    }
    bar
}
