//! The questions of the file browser: what to do with a row, which host, which folder, how to
//! sort, which permissions.

use hobel::ShareRequest;
use hobel_icons as icons;
use openterm_ssh::sftp::{SortKey, base_name};
use uuid::Uuid;

use super::overlays::{ActionSheet, PickItem, Picker};
use super::pages::Page;
use super::sftp_format::{date_label, is_probably_text, mode_string, octal, size_label};
use super::State;

/// Permission sets worth a tap, with what they mean.
const FILE_MODES: [(u32, &str); 5] = [
    (0o644, "You edit, everyone reads"),
    (0o600, "Only you"),
    (0o664, "You and your group edit"),
    (0o755, "You edit and run, everyone reads and runs"),
    (0o700, "Only you, and you can run it"),
];
const FOLDER_MODES: [(u32, &str); 4] = [
    (0o755, "You edit, everyone enters and reads"),
    (0o700, "Only you"),
    (0o775, "You and your group edit"),
    (0o750, "You edit, your group enters and reads"),
];

fn sort_id(key: SortKey) -> &'static str {
    match key {
        SortKey::Name => "name",
        SortKey::Size => "size",
        SortKey::Modified => "modified",
    }
}

fn octal_item(text: &str) -> Option<PickItem> {
    let valid = (3..=4).contains(&text.len()) && text.bytes().all(|b| (b'0'..=b'7').contains(&b));
    valid.then(|| PickItem::new(text, format!("Set {text}")).detail("Typed permissions").icon(&icons::LOCK))
}

fn typed_path_item(text: &str) -> Option<PickItem> {
    (text.starts_with('/') || text.starts_with('~'))
        .then(|| PickItem::new(format!("p:{text}"), format!("Go to {text}")).icon(&icons::FOLDER_OPEN))
}

impl State {
    /// What can be done with the row at `path`.
    pub fn sftp_entry_actions(&mut self, tab_id: Uuid, path: String) {
        let Some(tab) = self.sftp_tab(tab_id) else {
            return;
        };
        let Some(entry) = tab.entry(&path).cloned() else {
            return;
        };
        let detail = [
            mode_string(entry.permissions, entry.is_dir, entry.is_symlink),
            if entry.is_dir { String::new() } else { size_label(entry.size) },
            date_label(entry.modified),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        let mut sheet = ActionSheet::new(entry.name.clone()).detail(detail);
        let open_path = path.clone();
        sheet = if entry.is_dir {
            sheet.item(&icons::FOLDER_OPEN, "Open", move |s, _| s.sftp_open_dir(tab_id, open_path.clone()))
        } else {
            let label = if is_probably_text(&entry.name) { "Edit text" } else { "Open" };
            sheet.item(&icons::FILE_TEXT, label, move |s, _| s.sftp_open_file(tab_id, open_path.clone()))
        };
        let p = path.clone();
        sheet = sheet.item(&icons::DOWNLOAD, "Download", move |s, tx| {
            s.sftp_download_paths(tab_id, vec![p.clone()], tx);
        });
        if !entry.is_dir && ShareRequest::is_supported() {
            let p = path.clone();
            sheet = sheet.item(&icons::SHARE_2, "Share", move |s, tx| s.sftp_share(tab_id, p.clone(), tx));
        }
        let (p_rename, p_cut, p_copy, p_path, p_mode, p_select, p_delete) = (
            path.clone(),
            path.clone(),
            path.clone(),
            path.clone(),
            path.clone(),
            path.clone(),
            path,
        );
        self.open_actions(
            sheet
                .item(&icons::PENCIL, "Rename", move |s, _| s.sftp_ask_rename(tab_id, p_rename.clone()))
                .item(&icons::SCISSORS, "Move", move |s, _| s.sftp_cut(tab_id, vec![p_cut.clone()]))
                .item(&icons::COPY, "Copy", move |s, _| s.sftp_copy(tab_id, vec![p_copy.clone()]))
                .item(&icons::LINK, "Copy path", move |s, tx| s.sftp_copy_path(p_path.clone(), tx))
                .item(&icons::LOCK, "Permissions", move |s, _| s.sftp_permissions_picker(tab_id, p_mode.clone()))
                .item(&icons::CHECK_SQUARE, "Select", move |s, _| s.sftp_start_select(tab_id, &p_select))
                .danger_item(&icons::TRASH_2, "Delete", move |s, _| s.sftp_ask_delete(tab_id, vec![p_delete.clone()])),
        );
    }

    /// What can be done with the folder on screen.
    pub fn sftp_folder_actions(&mut self, tab_id: Uuid) {
        let Some(tab) = self.sftp_tab(tab_id) else {
            return;
        };
        let (host_id, path) = (tab.host_id, tab.current_path.clone());
        let starred = self.sftp_is_bookmarked(tab);
        let can_paste = self.files.clipboard.as_ref().is_some_and(|c| c.host_id == host_id);
        let title = if base_name(&path).is_empty() { "/" } else { base_name(&path) };
        let mut sheet = ActionSheet::new(title)
        .detail(path.clone())
        .item(&icons::FOLDER_PLUS, "New folder", move |s, _| s.sftp_ask_new_folder(tab_id))
        .item(&icons::UPLOAD, "Upload files", move |s, tx| s.pick_and_upload(host_id, None, tx))
        .item(&icons::FOLDER_OPEN, "Upload a folder", move |s, tx| s.pick_and_upload_folder(host_id, None, tx));
        if can_paste {
            sheet = sheet.item(&icons::CLIPBOARD, "Paste here", move |s, _| s.sftp_paste(tab_id));
        }
        let p = path.clone();
        self.open_actions(
            sheet
                .item(&icons::CHECK_SQUARE, "Select", move |s, _| s.sftp_select_all(tab_id))
                .item(
                    if starred { &icons::STAR } else { &icons::BOOKMARK },
                    if starred { "Remove star" } else { "Star this folder" },
                    move |s, _| s.sftp_toggle_bookmark(tab_id),
                )
                .item(&icons::LINK, "Copy path", move |s, tx| s.sftp_copy_path(p.clone(), tx))
                .item(&icons::ARROW_UP_DOWN, "Transfers", |s, _| s.open_page(Page::Transfers))
                .item(&icons::X, "Close these files", move |s, _| s.close_sftp_tab(tab_id)),
        );
    }

    /// The hosts to browse, with the one on screen marked.
    pub fn sftp_host_picker(&mut self) {
        let current = self.active_sftp().map(|t| t.host_id);
        let items: Vec<PickItem> = self
            .vault
            .hosts
            .iter()
            .map(|h| {
                PickItem::new(h.id.to_string(), h.label.clone())
                    .detail(format!("{}@{}", h.username, h.hostname))
                    .icon(&icons::SERVER)
            })
            .collect();
        let mut picker = Picker::new("Browse files on", items, |s, id, _| {
            if let Ok(host_id) = id.parse::<Uuid>() {
                s.open_files_at(host_id, None);
            }
        })
        .empty_hint("Add a host in Vaults first.");
        if let Some(current) = current {
            picker = picker.selected(current.to_string());
        }
        self.open_picker(picker);
    }

    /// The folders to jump to: home, starred ones, recent ones, or a typed path.
    pub fn sftp_places_picker(&mut self, tab_id: Uuid) {
        let Some(tab) = self.sftp_tab(tab_id) else {
            return;
        };
        let host_id = tab.host_id;
        let mut items = vec![PickItem::new("h:.", "Home folder").icon(&icons::HOME)];
        let starred = self.local.files.bookmarks.get(&host_id).cloned().unwrap_or_default();
        items.extend(
            starred
                .iter()
                .map(|p| PickItem::new(format!("b:{p}"), base_name(p).to_owned()).detail(p.clone()).icon(&icons::STAR)),
        );
        items.extend(
            self.local
                .files
                .recent
                .get(&host_id)
                .into_iter()
                .flatten()
                .filter(|p| !starred.contains(p))
                .map(|p| PickItem::new(format!("r:{p}"), base_name(p).to_owned()).detail(p.clone()).icon(&icons::HISTORY)),
        );
        let picker = Picker::new("Go to", items, move |s, id, _| {
            if let Some((_, path)) = id.split_once(':') {
                s.sftp_open_dir(tab_id, path.to_owned());
            }
        })
        .searchable()
        .from_search(typed_path_item);
        self.open_picker(picker);
    }

    /// How the folder is ordered.
    pub fn sftp_sort_picker(&mut self, tab_id: Uuid) {
        let Some(tab) = self.sftp_tab(tab_id) else {
            return;
        };
        let view = tab.view.clone();
        let item = |id: &str, title: &str| {
            let mut item = PickItem::new(id, title);
            if sort_id(view.sort) == id {
                item = item.detail(if view.descending { "Descending, tap to reverse" } else { "Ascending, tap to reverse" });
            }
            item
        };
        let picker = Picker::new(
            "Sort by",
            vec![item("name", "Name"), item("size", "Size"), item("modified", "Modified")],
            move |s, id, _| {
                let key = match id {
                    "size" => SortKey::Size,
                    "modified" => SortKey::Modified,
                    _ => SortKey::Name,
                };
                s.sftp_sort_by(tab_id, key);
            },
        )
        .selected(sort_id(view.sort));
        self.open_picker(picker);
    }

    /// The permissions an entry can be given, or any octal number typed in.
    pub fn sftp_permissions_picker(&mut self, tab_id: Uuid, path: String) {
        let Some(entry) = self.sftp_tab(tab_id).and_then(|t| t.entry(&path)).cloned() else {
            return;
        };
        let current = octal(entry.permissions);
        let sets: &[(u32, &str)] = if entry.is_dir { &FOLDER_MODES } else { &FILE_MODES };
        let mut items: Vec<PickItem> = sets
            .iter()
            .map(|(mode, what)| {
                PickItem::new(octal(*mode), format!("{} {}", octal(*mode), mode_string(*mode, entry.is_dir, false)))
                    .detail(*what)
            })
            .collect();
        if !items.iter().any(|i| i.id == current) {
            items.insert(
                0,
                PickItem::new(current.clone(), format!("{current} {}", mode_string(entry.permissions, entry.is_dir, false)))
                    .detail("As it is now"),
            );
        }
        let picker = Picker::new(format!("Permissions of {}", entry.name), items, move |s, id, _| {
            if let Ok(mode) = u32::from_str_radix(id, 8) {
                s.sftp_chmod(tab_id, path.clone(), mode);
            }
        })
        .selected(current)
        .searchable()
        .from_search(octal_item);
        self.open_picker(picker);
    }
}

impl State {
    /// What can be done with the file on the preview page.
    pub fn preview_actions(&mut self) {
        let Some(p) = self.files.preview.clone() else {
            return;
        };
        let (host_id, tab_id, size) = (p.host_id, p.tab_id, p.stamp.as_ref().map_or(0, |s| s.size));
        let (download, share, copy) = (p.path.clone(), p.path.clone(), p.path.clone());
        let mut sheet = ActionSheet::new(p.name.clone()).detail(p.path.clone()).item(
            &icons::DOWNLOAD,
            "Download",
            move |s, tx| s.sftp_download_file_to_dialog(host_id, &download, tx),
        );
        if ShareRequest::is_supported() {
            sheet = sheet.item(&icons::SHARE_2, "Share", move |s, tx| {
                s.sftp_share_path(host_id, tab_id, share.clone(), size, tx);
            });
        }
        self.open_actions(
            sheet
                .item(&icons::LINK, "Copy path", move |s, tx| s.sftp_copy_path(copy.clone(), tx))
                .item(&icons::REFRESH_CW, "Reload from the server", |s, _| s.preview_reload()),
        );
    }
}
