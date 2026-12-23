//! Folder listing helpers that need no connection: sorting, filtering, hidden files, pending
//! transfer rows, temporary names and name clashes.

use std::cmp::Ordering;

use uuid::Uuid;

use super::SftpEntry;

/// Longest part of a file name kept in a temporary sibling's name, so `.<name>.<id>.part` stays
/// under the 255 byte limit of common file systems.
const PART_NAME_KEEP: usize = 200;

/// Name of the hidden temporary sibling a transfer writes to before renaming it to `name`.
pub fn part_name(name: &str, id: &str) -> String {
    let mut end = name.len().min(PART_NAME_KEEP);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    format!(".{}.{id}.part", &name[..end])
}

/// Whether `name` is a temporary sibling written by [`part_name`].
pub fn is_part_name(name: &str) -> bool {
    let Some(inner) = name.strip_prefix('.').and_then(|n| n.strip_suffix(".part")) else {
        return false;
    };
    let Some((base, id)) = inner.rsplit_once('.') else {
        return false;
    };
    !base.is_empty() && id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A fresh eight character id for [`part_name`].
pub fn short_id() -> String {
    Uuid::new_v4().simple().to_string()[..8].to_owned()
}

/// What a listing is ordered by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortKey {
    /// Case-insensitive, numbers by value (`file2` before `file10`).
    #[default]
    Name,
    /// Bytes, folders by name.
    Size,
    /// Last modification time.
    Modified,
}

/// How a folder is shown: order, hidden files and a name filter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListingView {
    /// The sort column.
    pub sort: SortKey,
    /// Reverse the order inside folders and inside files; folders stay first.
    pub descending: bool,
    /// Show names that start with a dot.
    pub show_hidden: bool,
    /// Show only names containing this text, ignoring case. Empty shows all.
    pub filter: String,
}

/// One row of a folder: a confirmed entry, or a transfer's stand-in that is not on the server
/// yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The entry to draw. For a transfer that has not landed this is provisional.
    pub entry: SftpEntry,
    /// The transfer that is writing this name, if any.
    pub pending: Option<Uuid>,
}

/// A transfer's claim on a name in the folder being shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRow {
    /// The name the file or folder will have.
    pub name: String,
    /// The transfer moves a folder.
    pub is_dir: bool,
    /// Expected size in bytes, `0` when unknown.
    pub size: u64,
    /// The transfer.
    pub transfer: Uuid,
}

/// Builds the rows of the folder `parent`: confirmed entries plus the pending transfers, minus
/// hidden files and what the filter drops, in the order of `view`. A pending name that already
/// exists marks that row as being replaced instead of adding a second one. Temporary `.part`
/// files never show.
pub fn arrange(confirmed: &[SftpEntry], pending: &[PendingRow], parent: &str, view: &ListingView) -> Vec<Row> {
    let mut rows: Vec<Row> = confirmed
        .iter()
        .filter(|e| !is_part_name(&e.name))
        .map(|e| Row { entry: e.clone(), pending: None })
        .collect();
    for claim in pending {
        match rows.iter_mut().find(|r| r.entry.name == claim.name) {
            Some(row) => row.pending = Some(claim.transfer),
            None => rows.push(Row {
                entry: SftpEntry {
                    name: claim.name.clone(),
                    path: join_path(parent, &claim.name),
                    is_dir: claim.is_dir,
                    is_symlink: false,
                    link_broken: false,
                    size: claim.size,
                    permissions: 0,
                    modified: None,
                },
                pending: Some(claim.transfer),
            }),
        }
    }
    let needle = view.filter.trim().to_lowercase();
    rows.retain(|r| {
        let name = &r.entry.name;
        (view.show_hidden || !name.starts_with('.')) && (needle.is_empty() || name.to_lowercase().contains(&needle))
    });
    rows.sort_by(|a, b| compare(&a.entry, &b.entry, view));
    rows
}

fn compare(a: &SftpEntry, b: &SftpEntry, view: &ListingView) -> Ordering {
    let folders_first = b.is_dir.cmp(&a.is_dir);
    if folders_first != Ordering::Equal {
        return folders_first;
    }
    let by_name = natural_cmp(&a.name, &b.name);
    let primary = match view.sort {
        SortKey::Name => by_name,
        SortKey::Size if a.is_dir => by_name,
        SortKey::Size => a.size.cmp(&b.size).then(by_name),
        SortKey::Modified => a.modified.cmp(&b.modified).then(by_name),
    };
    if view.descending { primary.reverse() } else { primary }
}

/// Case-insensitive comparison that orders digit runs by value.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut ai, mut bi) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let (xs, ys) = (take_digits(&mut ai), take_digits(&mut bi));
                let (xt, yt) = (xs.trim_start_matches('0'), ys.trim_start_matches('0'));
                let order = xt.len().cmp(&yt.len()).then_with(|| xt.cmp(yt));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = x.to_lowercase().cmp(y.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                ai.next();
                bi.next();
            }
        }
    }
}

fn take_digits(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut out = String::new();
    while let Some(c) = it.next_if(char::is_ascii_digit) {
        out.push(c);
    }
    out
}

/// `parent` + `/` + `name` without doubling the slash.
pub fn join_path(parent: &str, name: &str) -> String {
    if parent.is_empty() || parent == "/" {
        format!("/{name}")
    } else {
        format!("{}/{name}", parent.trim_end_matches('/'))
    }
}

/// The folder part of `path` (`/` for a top-level name), without trailing slash.
pub fn parent_path(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rsplit_once('/') {
        Some(("", _)) | None => "/".into(),
        Some((parent, _)) => parent.to_owned(),
    }
}

/// The last component of `path`.
pub fn base_name(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path)
}

/// Splits `name` into stem and extension (with its dot). Dot files have no extension;
/// `.tar.gz` style compounds count as one.
pub fn split_extension(name: &str) -> (&str, &str) {
    let Some(dot) = name.rfind('.').filter(|&i| i > 0 && i + 1 < name.len()) else {
        return (name, "");
    };
    let (stem, ext) = name.split_at(dot);
    match stem.rfind('.') {
        Some(inner) if inner > 0 && stem[inner..].eq_ignore_ascii_case(".tar") => name.split_at(inner),
        _ => (stem, ext),
    }
}

/// A name for "keep both": `report.pdf` becomes `report (2).pdf`, then `report (3).pdf`, until
/// `taken` says the name is free.
pub fn keep_both_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let (stem, ext) = split_extension(name);
    (2u32..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| format!("{stem} ({}){ext}", short_id()))
}

/// A name for a duplicate: `report.pdf` becomes `report copy.pdf`, then `report copy 2.pdf`.
pub fn copy_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let (stem, ext) = split_extension(name);
    let first = format!("{stem} copy{ext}");
    if !taken(&first) {
        return first;
    }
    (2u32..)
        .map(|n| format!("{stem} copy {n}{ext}"))
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| format!("{stem} copy {}{ext}", short_id()))
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};

    use super::*;

    fn entry(name: &str, is_dir: bool, size: u64, day: u32) -> SftpEntry {
        SftpEntry {
            name: name.into(),
            path: format!("/srv/{name}"),
            is_dir,
            is_symlink: false,
            link_broken: false,
            size,
            permissions: 0o644,
            modified: Utc.with_ymd_and_hms(2026, 12, day, 10, 0, 0).single(),
        }
    }

    fn names(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.entry.name.as_str()).collect()
    }

    #[test]
    fn folders_stay_first_in_both_directions_and_numbers_sort_by_value() {
        let files = [
            entry("b.txt", false, 5, 1),
            entry("file10", false, 9, 3),
            entry("file2", false, 1, 2),
            entry("Zeta", true, 0, 4),
            entry("alpha", true, 0, 5),
        ];
        let asc = arrange(&files, &[], "/srv", &ListingView::default());
        assert_eq!(names(&asc), ["alpha", "Zeta", "b.txt", "file2", "file10"]);
        let desc = arrange(&files, &[], "/srv", &ListingView { descending: true, ..ListingView::default() });
        assert_eq!(names(&desc), ["Zeta", "alpha", "file10", "file2", "b.txt"]);
        let by_size = arrange(&files, &[], "/srv", &ListingView { sort: SortKey::Size, descending: true, ..ListingView::default() });
        assert_eq!(names(&by_size), ["Zeta", "alpha", "file10", "b.txt", "file2"]);
    }

    #[test]
    fn hidden_files_filter_and_our_part_files_stay_out_of_the_view() {
        let files = [
            entry(".bashrc", false, 1, 1),
            entry("notes.txt", false, 1, 1),
            entry(".notes.txt.0a1b2c3d.part", false, 10, 1),
            entry(".hidden.part", false, 1, 1),
        ];
        let plain = arrange(&files, &[], "/srv", &ListingView::default());
        assert_eq!(names(&plain), ["notes.txt"]);
        let hidden = arrange(&files, &[], "/srv", &ListingView { show_hidden: true, ..ListingView::default() });
        assert_eq!(names(&hidden), [".bashrc", ".hidden.part", "notes.txt"]);
        let filtered = arrange(&files, &[], "/srv", &ListingView { filter: " NOTE".into(), ..ListingView::default() });
        assert_eq!(names(&filtered), ["notes.txt"]);
    }

    #[test]
    fn pending_upload_shows_in_place_and_marks_a_replaced_file_instead_of_doubling_it() {
        let t_new = Uuid::new_v4();
        let t_replace = Uuid::new_v4();
        let confirmed = [entry("a.txt", false, 5, 1), entry("old.bin", false, 9, 2)];
        let pending = [
            PendingRow { name: "b.txt".into(), is_dir: false, size: 1000, transfer: t_new },
            PendingRow { name: "old.bin".into(), is_dir: false, size: 20, transfer: t_replace },
        ];
        let rows = arrange(&confirmed, &pending, "/srv/", &ListingView::default());
        assert_eq!(names(&rows), ["a.txt", "b.txt", "old.bin"]);
        assert_eq!(rows[0].pending, None);
        assert_eq!(rows[1].pending, Some(t_new));
        assert_eq!(rows[1].entry.path, "/srv/b.txt");
        assert_eq!(rows[1].entry.size, 1000);
        assert_eq!(rows[2].pending, Some(t_replace));
        assert_eq!(rows[2].entry.size, 9, "the replaced file keeps showing its current size");
    }

    #[test]
    fn part_names_round_trip_and_survive_long_names() {
        let name = part_name("report.pdf", "0a1b2c3d");
        assert_eq!(name, ".report.pdf.0a1b2c3d.part");
        assert!(is_part_name(&name));
        assert!(!is_part_name(".report.part"));
        assert!(!is_part_name("report.pdf.0a1b2c3d.part"));
        let long = part_name(&"é".repeat(200), "0a1b2c3d");
        assert!(long.len() <= 255 && is_part_name(&long));
    }

    #[test]
    fn keep_both_picks_the_first_free_number_and_keeps_compound_extensions() {
        let taken = |n: &str| ["report.pdf", "report (2).pdf", "a.tar.gz", ".env"].contains(&n);
        assert_eq!(keep_both_name("report.pdf", taken), "report (3).pdf");
        assert_eq!(keep_both_name("a.tar.gz", taken), "a (2).tar.gz");
        assert_eq!(keep_both_name(".env", taken), ".env (2)");
        assert_eq!(copy_name("report.pdf", |n| n == "report copy.pdf"), "report copy 2.pdf");
    }
}
