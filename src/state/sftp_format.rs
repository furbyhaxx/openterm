//! Words and numbers of the file browser: sizes, permissions, dates, speeds.

use chrono::{DateTime, Datelike, Local, Utc};

/// A size such as `812 B`, `12.4 KB` or `3.2 GB`.
pub fn size_label(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Permission bits as `ls -l` writes them, such as `drwxr-xr-x`.
pub fn mode_string(mode: u32, is_dir: bool, is_link: bool) -> String {
    let kind = if is_link {
        'l'
    } else if is_dir {
        'd'
    } else {
        '-'
    };
    let mut out = String::with_capacity(10);
    out.push(kind);
    for (shift, specials) in [(6, mode & 0o4000 != 0), (3, mode & 0o2000 != 0), (0, mode & 0o1000 != 0)] {
        let bits = (mode >> shift) & 0o7;
        out.push(if bits & 4 != 0 { 'r' } else { '-' });
        out.push(if bits & 2 != 0 { 'w' } else { '-' });
        let exec = bits & 1 != 0;
        out.push(match (exec, specials, shift) {
            (true, true, 0) => 't',
            (false, true, 0) => 'T',
            (true, true, _) => 's',
            (false, true, _) => 'S',
            (true, false, _) => 'x',
            (false, false, _) => '-',
        });
    }
    out
}

/// The permission bits in octal, such as `755`.
pub fn octal(mode: u32) -> String {
    format!("{:o}", mode & 0o7777)
}

/// A modification time for a list: the time of day within the last day, otherwise the date.
pub fn date_label(time: Option<DateTime<Utc>>) -> String {
    let Some(time) = time else {
        return String::new();
    };
    let local = time.with_timezone(&Local);
    let now = Local::now();
    if now.signed_duration_since(local).num_hours().abs() < 24 && local.day() == now.day() {
        local.format("Today, %H:%M").to_string()
    } else if local.year() == now.year() {
        local.format("%b %-d, %H:%M").to_string()
    } else {
        local.format("%b %-d, %Y").to_string()
    }
}

/// A speed such as `3.1 MB/s`.
pub fn rate_label(bytes_per_second: u64) -> String {
    format!("{}/s", size_label(bytes_per_second))
}

/// Time left such as `12 s left` or `3 min left`.
pub fn eta_label(secs: u64) -> String {
    match secs {
        0..=59 => format!("{} s left", secs.max(1)),
        60..=3599 => format!("{} min left", secs.div_ceil(60)),
        _ => format!("{} h {} min left", secs / 3600, (secs % 3600).div_ceil(60) % 60),
    }
}

/// Names of files that are text far more often than not.
pub fn is_probably_text(name: &str) -> bool {
    const NAMES: [&str; 12] = [
        "readme", "makefile", "dockerfile", "license", "authors", "changelog", "todo", "justfile",
        "hosts", "fstab", "crontab", "sudoers",
    ];
    const EXTENSIONS: [&str; 44] = [
        "txt", "md", "log", "conf", "cfg", "ini", "toml", "yaml", "yml", "json", "xml", "csv", "tsv",
        "sh", "bash", "zsh", "fish", "py", "rs", "js", "ts", "tsx", "jsx", "c", "h", "cpp", "hpp",
        "go", "java", "kt", "rb", "php", "html", "css", "sql", "service", "timer", "env", "lock",
        "properties", "tf", "nix", "vim", "pl",
    ];
    let lower = name.to_lowercase();
    if NAMES.contains(&lower.as_str()) || lower.starts_with('.') && !lower[1..].contains('.') {
        return true;
    }
    lower
        .rsplit_once('.')
        .is_some_and(|(_, ext)| EXTENSIONS.contains(&ext))
}

/// A media type for the share sheet, from the file name.
pub fn mime_of(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "json" => "application/json",
        "html" => "text/html",
        "csv" => "text/csv",
        "txt" | "md" | "log" | "conf" | "cfg" | "ini" | "toml" | "yaml" | "yml" | "sh" | "rs" | "py" => "text/plain",
        _ => "application/octet-stream",
    }
}

/// Whether `name` is something a folder can hold under one path component.
pub fn is_valid_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && name != "." && name != ".." && !name.contains('/') && !name.contains('\0')
}

/// `1 item`, `3 items`.
pub fn items_label(count: usize) -> String {
    if count == 1 { "1 item".to_owned() } else { format!("{count} items") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_read_like_ls() {
        assert_eq!(mode_string(0o755, true, false), "drwxr-xr-x");
        assert_eq!(mode_string(0o644, false, false), "-rw-r--r--");
        assert_eq!(mode_string(0o4755, false, false), "-rwsr-xr-x");
        assert_eq!(mode_string(0o1777, true, false), "drwxrwxrwt");
        assert_eq!(mode_string(0o1776, true, false), "drwxrwxrwT");
        assert_eq!(octal(0o100644), "644");
    }

    #[test]
    fn sizes_round_to_what_a_person_reads() {
        assert_eq!(size_label(0), "0 B");
        assert_eq!(size_label(1023), "1023 B");
        assert_eq!(size_label(1536), "1.5 KB");
        assert_eq!(size_label(250 * 1024 * 1024), "250 MB");
    }

    #[test]
    fn time_left_counts_up_to_the_next_unit() {
        assert_eq!(eta_label(0), "1 s left");
        assert_eq!(eta_label(61), "2 min left");
        assert_eq!(eta_label(3600), "1 h 0 min left");
    }

    #[test]
    fn names_that_cannot_be_one_path_component_are_refused() {
        for bad in ["", "  ", ".", "..", "a/b", "a\0b"] {
            assert!(!is_valid_name(bad), "{bad:?}");
        }
        assert!(is_valid_name("report (2).pdf"));
    }
}
