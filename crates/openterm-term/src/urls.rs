//! Finding links in terminal text: which URL schemes count, where a plain URL starts and ends
//! in a line of characters, and which targets are safe to hand to the system.

/// Longest link, in characters, the scanner accepts; longer runs are not treated as links.
pub const MAX_URL_CHARS: usize = 2048;

/// Schemes written as `scheme://...`.
const AUTHORITY_SCHEMES: &[&str] = &["http", "https", "ssh", "sftp", "ftp", "file"];

/// Every scheme a link may open: the authority schemes and `mailto`.
const OPENABLE_SCHEMES: &[&str] = &["http", "https", "ssh", "sftp", "ftp", "file", "mailto"];

/// Punctuation that ends a sentence rather than a link.
const TRAILING_PUNCTUATION: &[char] = &['.', ',', ';', ':', '!', '?', '\'', '"', '*'];

/// Characters besides letters and digits a link may contain.
const URL_PUNCTUATION: &str = "-._~:/?#[]@!$&'()*+,;=%";

fn is_url_char(c: char) -> bool {
    c.is_alphanumeric() || URL_PUNCTUATION.contains(c)
}

fn is_scheme_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')
}

/// The scheme of `url` when it is one a link may open: `http`, `https`, `ssh`, `sftp`, `ftp`,
/// `file` or `mailto`, in any case.
pub fn openable_scheme(url: &str) -> Option<&'static str> {
    let (scheme, rest) = url.split_once(':')?;
    let scheme = OPENABLE_SCHEMES.iter().copied().find(|s| s.eq_ignore_ascii_case(scheme))?;
    let has_authority = rest.starts_with("//");
    let wants_authority = scheme != "mailto";
    (has_authority == wants_authority && rest.len() > usize::from(wants_authority) * 2 && url.chars().count() <= MAX_URL_CHARS)
        .then_some(scheme)
}

/// The character ranges `start..end` of the plain URLs in `chars`, in order. A trailing sentence
/// mark and a closing bracket nothing opened are left out of a URL.
pub fn find_urls(chars: &[char]) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_alphabetic() || (i > 0 && is_scheme_char(chars[i - 1])) {
            i += 1;
            continue;
        }
        let name_end = i + chars[i..].iter().take_while(|c| is_scheme_char(**c)).count();
        let name: String = chars[i..name_end].iter().collect();
        let authority = AUTHORITY_SCHEMES.iter().any(|s| s.eq_ignore_ascii_case(&name));
        let mailto = name.eq_ignore_ascii_case("mailto");
        let body_start = match (authority, mailto) {
            (true, _) if chars[name_end..].starts_with(&[':', '/', '/']) => name_end + 3,
            (_, true) if chars.get(name_end) == Some(&':') => name_end + 1,
            _ => {
                i = name_end.max(i + 1);
                continue;
            }
        };
        let end = trimmed_end(chars, body_start);
        if end > body_start && valid_body(&chars[body_start..end], mailto) && end - i <= MAX_URL_CHARS {
            found.push((i, end));
            i = end;
        } else {
            i = name_end.max(i + 1);
        }
    }
    found
}

fn valid_body(body: &[char], mailto: bool) -> bool {
    if mailto {
        return body.iter().position(|c| *c == '@').is_some_and(|at| at > 0 && at + 1 < body.len());
    }
    body.first().is_some_and(|c| c.is_alphanumeric() || matches!(c, '[' | '/' | '~' | '_' | '-'))
}

/// The end of the URL whose body starts at `from`, without trailing marks that belong to the
/// text around it.
fn trimmed_end(chars: &[char], from: usize) -> usize {
    let mut end = from + chars[from..].iter().take_while(|c| is_url_char(**c)).count();
    while end > from {
        let last = chars[end - 1];
        let unbalanced = |open: char| {
            let body = &chars[from..end];
            body.iter().filter(|c| **c == last).count() > body.iter().filter(|c| **c == open).count()
        };
        let trim = TRAILING_PUNCTUATION.contains(&last)
            || (last == ')' && unbalanced('('))
            || (last == ']' && unbalanced('['));
        if !trim {
            break;
        }
        end -= 1;
    }
    end
}
