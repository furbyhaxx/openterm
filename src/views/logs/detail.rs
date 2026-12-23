use std::borrow::Cow;

use chrono::Local;
use hobel::{col, el, row, text, El};
use hobel_icons as icons;
use hobel_kit::ListView;

use super::{log_duration, more_button};
use crate::state::library_ui::LogLoad;
use crate::state::pages::Page;
use crate::state::State;
use crate::theme::{Palette, Ui};
use crate::views::library_parts::search_input;
use crate::views::ui::{
    button, callout, form_field, icon_button, icon_button_colored, mono, page, page_header, spinner, ts,
    BadgeTone, Tone, GUTTER, PAGE_MAX_W,
};

pub fn log_detail_page(s: &State, page_id: Page, ui: &Ui) -> El {
    let Page::LogDetail(id) = page_id else {
        return el();
    };
    let Some(log) = s.vault.session_logs.iter().find(|l| l.id == id) else {
        return page(
            "log-gone",
            page_header("Log", None, Vec::new(), ui),
            [callout(&icons::ALERT_TRIANGLE, "This log does not exist any more.", BadgeTone::Warning, ui)],
            ui,
        );
    };
    let view = &s.library.logs.view;
    let local = log.started_at.with_timezone(&Local);
    let sub = local.format("%-d %b %Y, %H:%M").to_string();
    let marked = log.bookmarked;
    let ready = view.load == LogLoad::Ready;
    let actions = vec![
        icon_button_colored(
            "log-bookmark",
            if marked { &icons::BOOKMARK_CHECK } else { &icons::BOOKMARK },
            if marked { "Remove bookmark" } else { "Bookmark" },
            if marked { ui.warning } else { ui.text_muted },
            ui,
        )
        .on_press(move |s: &mut State| s.toggle_log_bookmark(id)),
        super::super::ui::enabled(
            icon_button("log-copy", &icons::COPY, "Copy all text", ui).on_press_tx(|s: &mut State, tx| {
                let text = s.library.logs.view.text();
                s.copy_text(text, "Log copied.", tx);
            }),
            ready && !view.lines.is_empty(),
        ),
        more_button("log-more", "More", ui).on_press(move |s: &mut State| s.log_more_actions(id)),
    ];
    let header = page_header(log.host_label.clone(), Some(sub), actions, ui);

    let mut top = col().w_full().gap(12.0).child(
        form_field("log-comment", "Note", &view.comment, ui, |s| &mut s.library.logs.view.comment)
            .placeholder("Add a note")
            .input(|i| {
                i.on_submit(|s: &mut State, _| s.save_log_comment())
                    .on_blur(|s: &mut State, _| s.save_log_comment())
            })
            .build(),
    );
    if ready && !view.lines.is_empty() {
        top = top.child(
            search_input("Search this log", &view.search, ui, |s| &mut s.library.logs.view.search)
                .on_change(|s: &mut State, _| s.library.logs.view.refilter())
                .build(&ui.k)
                .key("log-search")
                .w_full(),
        );
        let caption = if view.searching() {
            match view.shown() {
                0 => "No line matches.".to_owned(),
                1 => format!("1 of {} lines matches.", view.lines.len()),
                n => format!("{n} of {} lines match.", view.lines.len()),
            }
        } else {
            let lines = view.lines.len();
            let count = if lines == 1 { "1 line".to_owned() } else { format!("{lines} lines") };
            log_duration(log).map_or_else(|| count.clone(), |len| format!("{count} · {len}"))
        };
        top = top.child(text(caption).key("log-hits").font(ts(12.5, 400.0)).color(ui.text_muted).px(4.0));
    }

    col()
        .key("page-log-detail")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(ui.bg)
        .items_center()
        .child(col().w_full().max_w(PAGE_MAX_W).shrink().child(header))
        .child(
            col()
                .w_full()
                .max_w(PAGE_MAX_W)
                .grow(1.0)
                .min_h(0.0)
                .px(GUTTER)
                .pt(4.0)
                .pb(GUTTER)
                .gap(12.0)
                .child(top)
                .child(viewer(s, id, ui)),
        )
}

fn viewer(s: &State, id: uuid::Uuid, ui: &Ui) -> El {
    let view = &s.library.logs.view;
    let surface = || col().key("log-viewer").w_full().grow(1.0).min_h(0.0).radius(14.0).fill(ui.surface);
    match &view.load {
        LogLoad::Idle | LogLoad::Loading => surface()
            .center()
            .gap(12.0)
            .child(spinner(24.0, ui))
            .child(text("Opening the log…").font(ts(14.0, 400.0)).color(ui.text_muted)),
        LogLoad::Failed(why) => col()
            .key("log-viewer")
            .w_full()
            .gap(12.0)
            .child(callout(
                &icons::ALERT_CIRCLE,
                format!("The log could not be read: {why}. It may have been removed from this device."),
                BadgeTone::Danger,
                ui,
            ))
            .child(
                button("log-delete", "Delete this log", Tone::Danger, ui).on_press(move |s: &mut State| s.delete_log(id)),
            ),
        LogLoad::Ready if view.lines.is_empty() => surface()
            .center()
            .child(text("This session showed no text.").font(ts(14.0, 400.0)).color(ui.text_muted)),
        LogLoad::Ready if view.shown() == 0 => surface().center().child(
            text(format!("No line contains “{}”.", view.search.text.trim()))
                .font(ts(14.0, 400.0))
                .color(ui.text_muted),
        ),
        LogLoad::Ready => {
            let p = ui.p;
            surface().clip_soft(0.0).child(
                ListView::<State>::builder(
                    "log-lines",
                    view.shown(),
                    20.0,
                    |s, i| {
                        let n = s.library.logs.view.shown_line(i).map_or(i, |(n, _)| n);
                        Cow::Owned(format!("ln/{n}"))
                    },
                    move |s, i| line(s, i, &p),
                )
                .padding_xy(12.0, 10.0)
                .build()
                .selection_group(true),
            )
        }
    }
}

fn line(s: &State, row_index: usize, p: &Palette) -> El {
    let Some((n, content)) = s.library.logs.view.shown_line(row_index) else {
        return el().h(0.0);
    };
    row()
        .w_full()
        .gap(10.0)
        .items_start()
        .child(
            text((n + 1).to_string())
                .font(mono(11.0, 400.0))
                .color(p.text_subtle)
                .w(38.0)
                .shrink()
                .a11y_hidden(),
        )
        .child(
            text(if content.is_empty() { "\u{a0}".to_owned() } else { content.to_owned() })
                .font(mono(12.5, 400.0))
                .color(p.text)
                .selectable(true)
                .wrap_anywhere()
                .grow(1.0)
                .min_w(0.0),
        )
}
