//! Draws what [`crate::state::overlays`] asks: a sheet at the bottom of phones, a centred dialog
//! on wide windows. Also the notices.

use hobel::{col, el, row, text, Cx, El, LiveRegion, TextEdit};
use hobel_kit::{Dialog, TextInput};

use crate::state::notify::{Notice, NoticeKind};
use crate::state::overlays::{ActionSheet, Confirm, Overlay, Picker, Prompt};
use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{button, enabled, form_field, icon_el, mono, pressable, ts, vscroll, Tone, CONTROL_H, GUTTER};

const SHEET_W: f32 = 440.0;
/// A picker list scrolls inside the sheet beyond this height.
const PICKER_LIST_H: f32 = 420.0;

pub fn mount(s: &State, ui: &Ui, cx: &mut Cx<State>) {
    // Hobel wraps the view in a new root once something is mounted here, and every scrolled list
    // behind it would start at the top again. With this it is always wrapped.
    cx.push_overlay(el().key("overlay-anchor"));
    let dialog = match &s.overlay {
        Overlay::None => return,
        Overlay::Confirm(c) => confirm(c, ui),
        Overlay::Prompt(p) => prompt(p, &s.prompt_text, ui),
        Overlay::Picker(p) => picker(p, &s.picker_search, ui),
        Overlay::Actions(a) => actions(a, ui),
    };
    let dialog = dialog
        .open(true)
        .fit()
        .width(SHEET_W)
        .close_button(false)
        .on_close(|s: &mut State| s.close_overlay());
    let dialog = if ui.wide { dialog } else { dialog.bottom_aligned() };
    dialog.mount(&ui.k, cx);
}

fn confirm(c: &Confirm, ui: &Ui) -> Dialog {
    let tone = if c.danger { Tone::Danger } else { Tone::Primary };
    let ok = button("confirm-ok", c.confirm_label.clone(), tone, ui)
        .on_press_tx(|s: &mut State, tx| s.overlay_confirm(tx));
    Dialog::new("confirm", c.title.clone())
        .description(c.body.clone())
        .footer(footer(
            if c.danger { ok } else { ok.default_button() },
            ui,
        ))
}

fn prompt(p: &Prompt, edit: &TextEdit, ui: &Ui) -> Dialog {
    let field = form_field("prompt-text", p.label.clone(), edit, ui, |s| &mut s.prompt_text)
        .placeholder(p.placeholder.clone())
        .autofocus()
        .input(|i| i.on_submit(|s: &mut State, tx| s.overlay_submit(tx)))
        .build();
    let ready = !edit.text.trim().is_empty();
    let save = button("prompt-ok", p.confirm_label.clone(), Tone::Primary, ui)
        .on_press_tx(|s: &mut State, tx| s.overlay_submit(tx));
    Dialog::new("prompt", p.title.clone())
        .child(col().w_full().px(20.0).pb(20.0).child(field))
        .footer(footer(enabled(save, ready), ui))
}

fn footer(action: El, ui: &Ui) -> El {
    row()
        .w_full()
        .px(20.0)
        .pb(20.0)
        .gap(10.0)
        .child(
            button("overlay-cancel", "Cancel", Tone::Neutral, ui)
                .grow(1.0)
                .on_press(|s: &mut State| s.close_overlay()),
        )
        .child(action.grow(1.0))
}

fn picker(p: &Picker, search: &TextEdit, ui: &Ui) -> Dialog {
    let rows = p.matching(&search.text);
    let mut dialog = Dialog::new("picker", p.title.clone());
    if p.searchable {
        let field = TextInput::new(search)
            .label("Search")
            .placeholder("Search")
            .width(None)
            .height(CONTROL_H)
            .text_style(ts(15.0, 400.0))
            .leading_icon(&hobel_icons::SEARCH)
            .on_edit(|s: &mut State| &mut s.picker_search)
            .on_change(|s: &mut State, _| s.picker_search_changed())
            .on_key(|s: &mut State, ev, tx| s.picker_key(&ev.key, tx))
            .active_descendant(rows.get(p.cursor).map(|i| format!("pick/{}", i.id)))
            .build(&ui.k)
            .key("picker-search");
        let field = if ui.touch { field } else { field.autofocus() };
        dialog = dialog.child(row().w_full().px(20.0).pb(10.0).child(field));
    }
    let mut list = col().w_full().px(8.0).pb(12.0).directional_focus();
    let any = !rows.is_empty();
    // By touch the focus goes to a row, since a focused search field opens the soft keyboard.
    let first = rows.iter().position(|i| p.selected.as_ref() == Some(&i.id)).unwrap_or(0);
    for (i, item) in rows.into_iter().enumerate() {
        let id = item.id.clone();
        let selected = p.selected.as_ref() == Some(&item.id);
        let mut copy = col().grow(1.0).min_w(0.0).gap(2.0).child(
            text(item.title.clone())
                .font(ts(15.0, if selected { 600.0 } else { 500.0 }))
                .color(ui.text)
                .truncate(),
        );
        if let Some(d) = &item.detail {
            copy = copy.child(text(d.clone()).font(ts(13.0, 400.0)).color(ui.text_muted).truncate());
        }
        let mut r = pressable(
            row()
                .key(format!("pick/{id}"))
                .w_full()
                .min_h(52.0)
                .px(12.0)
                .py(6.0)
                .gap(12.0)
                .radius(10.0)
                .items_center()
                .label(item.title.clone())
                .checked(selected),
            ui,
        )
        .focus_ring(2.0, -2.0, ui.accent)
        .on_press_tx(move |s: &mut State, tx| s.overlay_pick(&id, tx));
        if ui.touch && i == first {
            r = r.autofocus();
        }
        if p.searchable && !ui.touch && i == p.cursor {
            r = r.fill(ui.surface_pressed);
        }
        if let Some(glyph) = item.icon {
            r = r.child(icon_el(glyph, 20.0, if selected { ui.accent } else { ui.text_muted }));
        }
        r = r.child(copy);
        if let Some(hint) = item.hint {
            r = r.child(text(hint).font(mono(12.0, 500.0)).color(ui.text_muted).shrink());
        }
        if selected {
            r = r.child(icon_el(&hobel_icons::CHECK, 20.0, ui.accent));
        }
        list = list.child(r);
    }
    if !any {
        let hint = if p.items.is_empty() {
            p.empty_hint.clone()
        } else {
            "No match.".to_owned()
        };
        list = list.child(
            text(hint)
                .font(ts(14.0, 400.0))
                .color(ui.text_muted)
                .wrap()
                .px(12.0)
                .py(16.0),
        );
    }
    dialog.child(vscroll(col().key("picker-list").w_full().max_h(PICKER_LIST_H)).child(list))
}

fn actions(a: &ActionSheet, ui: &Ui) -> Dialog {
    let mut dialog = Dialog::new("actions", a.title.clone());
    if let Some(d) = &a.detail {
        dialog = dialog.description(d.clone());
    }
    let mut list = col().w_full().px(8.0).pb(12.0).directional_focus();
    for (i, item) in a.items.iter().enumerate() {
        let ink = if item.danger { ui.danger } else { ui.text };
        list = list.child(
            pressable(
                row()
                    .key(format!("action/{}", item.label))
                    .w_full()
                    .min_h(50.0)
                    .px(12.0)
                    .gap(14.0)
                    .radius(10.0)
                    .items_center()
                    .role("menuitem")
                    .label(item.label.clone()),
                ui,
            )
            .focus_ring(2.0, -2.0, ui.accent)
            .on_press_tx(move |s: &mut State, tx| s.overlay_action(i, tx))
            .child(icon_el(item.icon, 20.0, if item.danger { ui.danger } else { ui.text_muted }))
            .child(text(item.label.clone()).font(ts(15.0, 500.0)).color(ink).truncate()),
        );
    }
    dialog.child(list)
}

/// The notices, floating `bottom` points above the window's lower edge.
pub fn notices(s: &State, bottom: f32, ui: &Ui) -> Option<El> {
    let items = s.notices.items();
    if items.is_empty() {
        return None;
    }
    let mut stack = col().w_full().max_w(SHEET_W).gap(8.0);
    for n in items {
        stack = stack.child(notice(n, ui));
    }
    Some(
        col()
            .key("notices")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .justify_end()
            .items_center()
            .px(GUTTER)
            .pb(bottom + 12.0)
            .child(stack),
    )
}

fn notice(n: &Notice, ui: &Ui) -> El {
    let (glyph, tint) = match n.kind {
        NoticeKind::Info => (&hobel_icons::INFO, ui.accent),
        NoticeKind::Success => (&hobel_icons::CHECK_CIRCLE_2, ui.success),
        NoticeKind::Error => (&hobel_icons::ALERT_CIRCLE, ui.danger),
    };
    let id = n.id;
    let mut bar = row()
        .key(format!("notice/{id}"))
        .w_full()
        .min_h(CONTROL_H)
        .pl(14.0)
        .pr(6.0)
        .gap(10.0)
        .radius(14.0)
        .items_center()
        .fill(ui.surface_pressed)
        .shadow(6.0, 20.0, ui.scrim)
        .live_region(if n.kind == NoticeKind::Error {
            LiveRegion::Assertive
        } else {
            LiveRegion::Polite
        })
        .child(icon_el(glyph, 18.0, tint))
        .child(
            text(n.text.clone())
                .font(ts(14.0, 500.0))
                .color(ui.text)
                .wrap()
                .grow(1.0)
                .min_w(0.0)
                .py(12.0),
        );
    if let Some(action) = &n.action {
        bar = bar.child(
            pressable(
                el().key(format!("notice-action/{id}"))
                    .shrink()
                    .min_h(44.0)
                    .px(12.0)
                    .radius(10.0)
                    .center()
                    .label(action.label.clone()),
                ui,
            )
            .on_press_tx(move |s: &mut State, tx| s.run_notice_action(id, tx))
            .child(text(action.label.clone()).font(ts(14.0, 700.0)).color(ui.accent)),
        );
    } else {
        bar = bar.child(
            pressable(
                el().key(format!("notice-close/{id}"))
                    .size(44.0, 44.0)
                    .shrink()
                    .radius(10.0)
                    .center()
                    .label("Dismiss"),
                ui,
            )
            .on_press(move |s: &mut State| s.notices.dismiss(id))
            .child(icon_el(&hobel_icons::X, 16.0, ui.text_muted)),
        );
    }
    bar
}
