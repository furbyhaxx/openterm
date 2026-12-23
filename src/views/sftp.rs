use hobel::{col, el, row, text, El};
use openterm_ssh::{TransferDirection, TransferStatus};

use crate::state::{SftpViewMode, State};
use crate::theme::Palette;
use crate::views::ui::{mono, single_input, ts, vscroll};

pub fn sftp_screen(s: &State, p: &Palette) -> El {
    let mut wrap = col()
        .key("sftp-screen")
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(14.0)
        .gap(10.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .items_center()
                .child(text("SFTP").font(ts(22.0, 700.0)).color(p.text))
                .child(
                    row()
                        .gap(6.0)
                        .child(mode_chip("Browser", SftpViewMode::Browser, s.sftp_view_mode, p))
                        .child(mode_chip(
                            &format!("Transfers ({})", s.transfers.len()),
                            SftpViewMode::Transfers,
                            s.sftp_view_mode,
                            p,
                        )),
                ),
        );

    if s.sftp_view_mode == SftpViewMode::Transfers {
        let mut list = vscroll(col().w_full().grow(1.0).min_h(0.0)).gap(8.0);
        if s.transfers.is_empty() {
            list = list.child(
                el().w_full()
                    .padding(18.0)
                    .radius(12.0)
                    .fill(p.surface)
                    .child(
                        text("No active or recent transfers.")
                            .font(ts(13.0, 400.0))
                            .color(p.text_muted),
                    ),
            );
        } else {
            for tr in &s.transfers {
                let arrow = match tr.direction {
                    TransferDirection::Upload => "↑",
                    TransferDirection::Download => "↓",
                };
                let (status_lbl, status_color) = match &tr.status {
                    TransferStatus::Queued => ("Queued".into(), p.text_muted),
                    TransferStatus::Running => ("Running".into(), p.accent),
                    TransferStatus::Done => ("Done".into(), p.badge_zellij),
                    TransferStatus::Failed(e) => (format!("Failed: {e}"), p.danger),
                    TransferStatus::Cancelled => ("Cancelled".into(), p.text_subtle),
                };
                let pct = if tr.total_bytes > 0 {
                    ((tr.bytes_done as f32 / tr.total_bytes as f32) * 100.0).clamp(0.0, 100.0)
                } else if matches!(tr.status, TransferStatus::Done) {
                    100.0
                } else {
                    0.0
                };
                list = list.child(
                    col()
                        .key(format!("xfer/{}", tr.id))
                        .w_full()
                        .padding(12.0)
                        .radius(12.0)
                        .fill(p.surface)
                        .border(1.0, p.border_subtle)
                        .gap(5.0)
                        .child(
                            row()
                                .w_full()
                                .justify_between()
                                .items_center()
                                .child(
                                    text(format!("{arrow} {} ({})", tr.file_name, tr.host_label))
                                        .font(ts(13.5, 600.0))
                                        .color(p.text),
                                )
                                .child(text(status_lbl).font(ts(11.5, 600.0)).color(status_color)),
                        )
                        .child(
                            text(format!(
                                "{} / {} ({:.0}%)",
                                format_size(tr.bytes_done),
                                format_size(tr.total_bytes),
                                pct
                            ))
                            .font(mono(11.0, 500.0))
                            .color(p.text_muted),
                        ),
                );
            }
        }
        return wrap.child(list);
    }

    if !s.sftp_tabs.is_empty() {
        let mut tabs_row = row().w_full().gap(6.0).scroll_x().items_center();
        for (idx, t) in s.sftp_tabs.iter().enumerate() {
            let tid = t.id;
            let active = idx == s.active_sftp_tab;
            tabs_row = tabs_row.child(
                row()
                    .key(format!("sftp-tab/{tid}"))
                    .shrink()
                    .px(10.0)
                    .py(6.0)
                    .gap(6.0)
                    .radius(8.0)
                    .fill(if active { p.accent_soft } else { p.surface })
                    .border(1.0, if active { p.accent } else { p.border_subtle })
                    .items_center()
                    .on_press(move |st: &mut State| st.active_sftp_tab = idx)
                    .child(
                        text(t.title.clone())
                            .font(ts(12.0, 600.0))
                            .color(if active { p.accent } else { p.text_muted }),
                    )
                    .child(
                        el().px(3.0)
                            .on_press(move |st: &mut State| st.close_sftp_tab(tid))
                            .child(text("×").font(ts(13.0, 600.0)).color(p.text_muted)),
                    ),
            );
        }
        wrap = wrap.child(tabs_row);
    }

    let Some(tab) = s.sftp_tabs.get(s.active_sftp_tab) else {
        let mut picker = col().w_full().gap(8.0).child(
            text("Choose a host to open SFTP:")
                .font(ts(13.0, 500.0))
                .color(p.text_muted),
        );
        for h in &s.vault.hosts {
            let hid = h.id;
            picker = picker.child(
                row()
                    .w_full()
                    .padding(12.0)
                    .radius(12.0)
                    .fill(p.surface)
                    .border(1.0, p.border_subtle)
                    .justify_between()
                    .on_press(move |st: &mut State| st.open_sftp_for_host(hid))
                    .child(text(h.label.clone()).font(ts(14.0, 600.0)).color(p.text))
                    .child(text("Open →").font(ts(12.0, 600.0)).color(p.badge_sftp)),
            );
        }
        return wrap.child(picker);
    };

    let tab_id = tab.id;
    let host_id = tab.host_id;
    let cur_path = tab.current_path.clone();
    let cur_path_retry = cur_path.clone();
    let parent = parent_dir(&cur_path);

    wrap = wrap.child(
        row()
            .w_full()
            .px(8.0)
            .py(7.0)
            .gap(6.0)
            .radius(10.0)
            .fill(p.surface)
            .border(1.0, p.border_subtle)
            .items_center()
            .child(
                el().key("sftp-up")
                    .px(8.0)
                    .py(5.0)
                    .radius(6.0)
                    .fill(p.surface_elevated)
                    .label("Parent directory")
                    .on_press(move |st: &mut State| st.load_sftp_dir(tab_id, parent.clone()))
                    .child(text("↑").font(ts(13.0, 700.0)).color(p.text)),
            )
            .child(
                text(cur_path.clone())
                    .font(mono(11.5, 500.0))
                    .color(p.text)
                    .grow(1.0),
            )
            .child(
                el().key("sftp-refresh")
                    .px(8.0)
                    .py(5.0)
                    .radius(6.0)
                    .fill(p.surface_elevated)
                    .label("Refresh")
                    .on_press(move |st: &mut State| st.load_sftp_dir(tab_id, cur_path.clone()))
                    .child(text("↻").font(ts(13.0, 700.0)).color(p.text)),
            )
            .child(
                el().key("sftp-mkdir-toggle")
                    .px(8.0)
                    .py(5.0)
                    .radius(6.0)
                    .fill(p.surface_elevated)
                    .label("New folder")
                    .on_press(move |st: &mut State| {
                        if let Some(t) = st.sftp_tabs.iter_mut().find(|x| x.id == tab_id) {
                            t.new_dir_open = !t.new_dir_open;
                        }
                    })
                    .child(text("+Dir").font(ts(11.5, 600.0)).color(p.badge_sftp)),
            )
            .child(
                el().key("sftp-upload")
                    .px(8.0)
                    .py(5.0)
                    .radius(6.0)
                    .fill(p.surface_elevated)
                    .label("Upload file")
                    .on_press_tx(move |st: &mut State, tx| {
                        let _ = st;
                        tx.pick_file(
                            hobel::FileDialogOptions::default(),
                            move |state: &mut State, res, _| {
                                if let Ok(Some(handle)) = res {
                                    if let Some(path) = handle.path() {
                                        let name = path
                                            .file_name()
                                            .and_then(|n| n.to_str())
                                            .unwrap_or("upload.bin")
                                            .to_owned();
                                        state.upload_sftp_file(
                                            tab_id,
                                            path.to_string_lossy().into_owned(),
                                            name,
                                        );
                                    } else if let Ok(bytes) = handle.read_bytes() {
                                        let name = if handle.name().is_empty() {
                                            "upload.bin".into()
                                        } else {
                                            handle.name().to_owned()
                                        };
                                        state.upload_sftp_bytes(tab_id, name, bytes);
                                    } else {
                                        state.toast = Some("Selected file could not be read.".into());
                                    }
                                }
                            },
                        );
                    })
                    .child(text("↑Up").font(ts(11.5, 600.0)).color(p.accent)),
            )
            .child(
                el().key("sftp-to-term")
                    .px(8.0)
                    .py(5.0)
                    .radius(6.0)
                    .fill(p.accent_soft)
                    .label("Open terminal")
                    .on_press_tx(move |st: &mut State, tx| st.connect_host(host_id, tx))
                    .child(text(">_").font(mono(11.5, 700.0)).color(p.accent)),
            ),
    );

    if tab.new_dir_open {
        wrap = wrap.child(
            row()
                .w_full()
                .gap(6.0)
                .items_center()
                .child(
                    el().grow(1.0)
                        .px(10.0)
                        .py(7.0)
                        .radius(8.0)
                        .fill(p.surface)
                        .border(1.0, p.border)
                        .child(single_input(
                            "sftp-mkdir-input",
                            &s.edits.sftp_new_dir,
                            "New folder name",
                            p,
                            false,
                            |st| &mut st.edits.sftp_new_dir,
                        )),
                )
                .child(
                    el().px(12.0)
                        .py(7.0)
                        .radius(8.0)
                        .fill(p.accent)
                        .on_press(move |st: &mut State| {
                            let name = st.edits.sftp_new_dir.text.clone();
                            st.create_sftp_dir(tab_id, name);
                        })
                        .child(text("Create").font(ts(12.0, 700.0)).color(p.accent_text)),
                ),
        );
    }

    if let Some(old_path) = tab.rename_target.clone() {
        wrap = wrap.child(
            row()
                .w_full()
                .gap(6.0)
                .items_center()
                .child(
                    el().grow(1.0)
                        .px(10.0)
                        .py(7.0)
                        .radius(8.0)
                        .fill(p.surface)
                        .border(1.0, p.accent)
                        .child(single_input(
                            "sftp-rename-input",
                            &s.edits.sftp_rename,
                            "New name",
                            p,
                            false,
                            |st| &mut st.edits.sftp_rename,
                        )),
                )
                .child(
                    el().px(10.0)
                        .py(7.0)
                        .radius(8.0)
                        .fill(p.accent)
                        .on_press(move |st: &mut State| {
                            let name = st.edits.sftp_rename.text.clone();
                            st.rename_sftp_entry(tab_id, old_path.clone(), name);
                        })
                        .child(text("Rename").font(ts(12.0, 700.0)).color(p.accent_text)),
                )
                .child(
                    el().px(8.0)
                        .py(7.0)
                        .radius(8.0)
                        .fill(p.surface_elevated)
                        .on_press(move |st: &mut State| {
                            if let Some(t) = st.sftp_tabs.iter_mut().find(|x| x.id == tab_id) {
                                t.rename_target = None;
                            }
                        })
                        .child(text("Cancel").font(ts(11.5, 600.0)).color(p.text_muted)),
                ),
        );
    }

    if let Some(preview_path) = &tab.preview_path {
        let pp_save = preview_path.clone();
        let pp_copy = tab.preview_text.clone();
        let is_editing = tab.editing;
        let truncated = tab.preview_truncated;
        return wrap.child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .padding(12.0)
                .radius(12.0)
                .fill(p.surface)
                .border(1.0, p.border)
                .gap(8.0)
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .justify_between()
                        .items_center()
                        .child(
                            text(preview_path.clone())
                                .font(mono(11.5, 600.0))
                                .color(p.text)
                                .grow(1.0),
                        )
                        .child(
                            el().px(8.0)
                                .py(4.0)
                                .radius(6.0)
                                .fill(p.surface_elevated)
                                .on_press_tx(move |st: &mut State, tx| {
                                    tx.copy(&pp_copy);
                                    st.toast = Some("File content copied.".into());
                                })
                                .child(text("Copy").font(ts(11.5, 600.0)).color(p.text)),
                        )
                        .child(if !truncated {
                            el().px(8.0)
                                .py(4.0)
                                .radius(6.0)
                                .fill(if is_editing { p.accent } else { p.surface_elevated })
                                .on_press(move |st: &mut State| {
                                    if is_editing {
                                        let content = st.edits.sftp_editor.text.clone();
                                        st.save_sftp_file(tab_id, pp_save.clone(), content);
                                    } else if let Some(t) = st.sftp_tabs.iter_mut().find(|x| x.id == tab_id) {
                                        t.editing = true;
                                        st.edits.sftp_editor = hobel::TextEdit::new(&t.preview_text);
                                    }
                                })
                                .child(
                                    text(if is_editing { "Save" } else { "Edit" })
                                        .font(ts(11.5, 700.0))
                                        .color(if is_editing { p.accent_text } else { p.accent }),
                                )
                        } else {
                            text("512KB cap").font(ts(10.5, 600.0)).color(p.warning)
                        })
                        .child(
                            el().px(8.0)
                                .py(4.0)
                                .radius(6.0)
                                .fill(p.surface_elevated)
                                .on_press(move |st: &mut State| {
                                    if let Some(t) = st.sftp_tabs.iter_mut().find(|x| x.id == tab_id) {
                                        t.preview_path = None;
                                        t.editing = false;
                                    }
                                })
                                .child(text("Close").font(ts(11.5, 600.0)).color(p.text)),
                        ),
                )
                .child(if is_editing {
                    vscroll(col().w_full().grow(1.0).min_h(0.0)).child(
                        el().w_full()
                            .padding(8.0)
                            .radius(8.0)
                            .fill(p.bg)
                            .border(1.0, p.border)
                            .child(single_input(
                                "sftp-file-editor",
                                &s.edits.sftp_editor,
                                "File contents",
                                p,
                                false,
                                |st| &mut st.edits.sftp_editor,
                            )),
                    )
                } else {
                    vscroll(col().w_full().grow(1.0).min_h(0.0)).child(
                        text(tab.preview_text.clone())
                            .font(mono(12.0, 400.0))
                            .color(p.text),
                    )
                }),
        );
    }

    wrap = wrap.child(
        el().w_full()
            .px(10.0)
            .py(6.0)
            .radius(8.0)
            .fill(p.surface)
            .border(1.0, p.border_subtle)
            .child(single_input(
                "sftp-filter-input",
                &s.edits.sftp_filter,
                "Filter files...",
                p,
                false,
                |st| &mut st.edits.sftp_filter,
            )),
    );

    let filter = s.edits.sftp_filter.text.trim().to_ascii_lowercase();
    let mut list = vscroll(col().w_full().grow(1.0).min_h(0.0)).gap(6.0);
    if tab.loading {
        list = list.child(text("Loading directory...").color(p.text_muted));
    }
    if let Some(err) = &tab.error {
        list = list.child(
            row()
                .w_full()
                .padding(10.0)
                .radius(10.0)
                .fill(p.surface)
                .border(1.0, p.danger)
                .justify_between()
                .items_center()
                .child(text(err.clone()).font(ts(12.0, 500.0)).color(p.danger).wrap())
                .child(
                    el().px(10.0)
                        .py(5.0)
                        .radius(6.0)
                        .fill(p.accent_soft)
                        .on_press(move |st: &mut State| {
                            st.load_sftp_dir(tab_id, cur_path_retry.clone())
                        })
                        .child(text("Retry").font(ts(11.5, 700.0)).color(p.accent)),
                ),
        );
    }
    for entry in &tab.entries {
        if !filter.is_empty() && !entry.name.to_ascii_lowercase().contains(&filter) {
            continue;
        }
        let ep = entry.path.clone();
        let ep_ren = ep.clone();
        let ep_del = ep.clone();
        let ep_dl = ep.clone();
        let ename_ren = entry.name.clone();
        let ename_dl = entry.name.clone();
        let is_dir = entry.is_dir;
        list = list.child(
            row()
                .key(format!("sftp-ent/{ep}"))
                .w_full()
                .px(10.0)
                .py(9.0)
                .radius(10.0)
                .fill(p.surface)
                .border(1.0, p.border_subtle)
                .gap(8.0)
                .items_center()
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(8.0)
                        .items_center()
                        .on_press(move |st: &mut State| {
                            if is_dir {
                                st.load_sftp_dir(tab_id, ep.clone());
                            } else {
                                st.preview_sftp_file(tab_id, ep.clone());
                            }
                        })
                        .child(
                            text(if is_dir { "▸" } else { "·" })
                                .font(ts(14.0, 700.0))
                                .color(if is_dir { p.badge_sftp } else { p.text_subtle }),
                        )
                        .child(
                            text(entry.name.clone())
                                .font(ts(13.0, if is_dir { 600.0 } else { 400.0 }))
                                .color(p.text)
                                .grow(1.0),
                        )
                        .child(
                            text(if is_dir {
                                "DIR".into()
                            } else {
                                format_size(entry.size)
                            })
                            .font(mono(10.5, 500.0))
                            .color(p.text_muted),
                        ),
                )
                .child(if !is_dir {
                    el().px(6.0)
                        .py(4.0)
                        .radius(5.0)
                        .fill(p.surface_elevated)
                        .label("Download")
                        .on_press_tx(move |st: &mut State, tx| {
                            let _ = st;
                            let rp = ep_dl.clone();
                            let fnm = ename_dl.clone();
                            tx.pick_save_file(
                                hobel::FileDialogOptions::default(),
                                move |state: &mut State, res, _| {
                                    if let Ok(Some(handle)) = res
                                        && let Some(local) = handle.path() {
                                            state.download_sftp_file(
                                                tab_id,
                                                rp,
                                                fnm,
                                                local.to_string_lossy().into_owned(),
                                            );
                                        }
                                },
                            );
                        })
                        .child(text("↓").font(ts(11.5, 700.0)).color(p.accent))
                } else {
                    el()
                })
                .child(
                    el().px(6.0)
                        .py(4.0)
                        .radius(5.0)
                        .fill(p.surface_elevated)
                        .label("Rename")
                        .on_press(move |st: &mut State| {
                            if let Some(t) = st.sftp_tabs.iter_mut().find(|x| x.id == tab_id) {
                                t.rename_target = Some(ep_ren.clone());
                            }
                            st.edits.sftp_rename = hobel::TextEdit::new(&ename_ren);
                        })
                        .child(text("✎").font(ts(11.0, 600.0)).color(p.text_muted)),
                )
                .child(
                    el().px(6.0)
                        .py(4.0)
                        .radius(5.0)
                        .fill(p.surface_elevated)
                        .label("Delete")
                        .on_press(move |st: &mut State| {
                            st.delete_sftp_entry(tab_id, ep_del.clone(), is_dir);
                        })
                        .child(text("×").font(ts(12.5, 700.0)).color(p.danger)),
                ),
        );
    }
    wrap.child(list)
}

fn mode_chip(label: &str, mode: SftpViewMode, cur: SftpViewMode, p: &Palette) -> El {
    let active = mode == cur;
    el().px(12.0)
        .py(6.0)
        .radius(7.0)
        .fill(if active { p.accent } else { p.surface })
        .on_press(move |st: &mut State| st.sftp_view_mode = mode)
        .child(
            text(label.to_owned())
                .font(ts(12.0, 600.0))
                .color(if active { p.accent_text } else { p.text_muted }),
        )
}

fn parent_dir(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rsplit_once('/') {
        Some(("", _)) | None => "/".into(),
        Some((p, _)) => p.to_owned(),
    }
}

fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// The pages this feature owns.
pub fn page(_s: &State, _page: crate::state::pages::Page, _ui: &crate::theme::Ui) -> El {
    el()
}
