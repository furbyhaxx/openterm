use crate::model::ZellijSession;
use crate::parse::parse_list_sessions;

/// Script that lists sessions and counts the clients attached to each running one.
///
/// Prints the plain `list-sessions` lines, a `@@clients` marker, then `name<TAB>count` rows.
pub const SESSIONS_PROBE_SCRIPT: &str = r#"zellij list-sessions -n 2>/dev/null
echo '@@clients'
zellij list-sessions -n 2>/dev/null | while IFS= read -r line; do
  case "$line" in *EXITED*) continue ;; esac
  name=${line%% \[Created*}
  [ -n "$name" ] || continue
  count=$(zellij --session "$name" action list-clients 2>/dev/null | awk '/^CLIENT_ID/ { seen = 1; next } seen && NF { n++ } END { print n + 0 }')
  printf '%s\t%s\n' "$name" "$count"
done"#;

/// Script that finds the `zellij` client running in this connection's PTY.
///
/// A client is a `zellij` process whose environment carries this connection's `SSH_CONNECTION`
/// and an `SSH_TTY` (the exec channel running the script has no tty). The session it is
/// attached to comes from the server socket it holds open: the socket's file name is the
/// session id, and Zellij keeps `session_info/<id>/session-metadata.kdl` with the current
/// name in its first line. A client's command line would be wrong after `switch-session` or
/// the session manager moved it, so it is only reported as a fallback.
///
/// Prints `@@proc` when `/proc` is readable, then one `C<TAB>pid<TAB>id<TAB>name<TAB>args` row
/// per client with `args` separated by the unit separator (0x1f).
pub const ATTACH_PROBE_SCRIPT: &str = r#"[ -r /proc/self/environ ] || exit 0
echo '@@proc'
conn="$SSH_CONNECTION"
[ -n "$conn" ] || exit 0
cache="${XDG_CACHE_HOME:-$HOME/.cache}/zellij"
for d in /proc/[0-9]*; do
  [ "$(cat "$d/comm" 2>/dev/null)" = zellij ] || continue
  env=$(tr '\0' '\n' < "$d/environ" 2>/dev/null) || continue
  printf '%s\n' "$env" | grep -qxF "SSH_CONNECTION=$conn" || continue
  printf '%s\n' "$env" | grep -q '^SSH_TTY=' || continue
  args=$(tr '\0' '\037' < "$d/cmdline" 2>/dev/null)
  case "$args" in *--server*) continue ;; esac
  pid=${d#/proc/}
  sock=$(ss -xpnH 2>/dev/null | awk -v pid="$pid" '
    { addr[$6] = $5; if (index($0, "pid=" pid ",")) peer[$8] = 1 }
    END { for (p in peer) if (addr[p] ~ /\/zellij\//) { print addr[p]; exit } }')
  id=${sock##*/}
  name=
  if [ -n "$id" ]; then
    for meta in "$cache"/*/session_info/"$id"/session-metadata.kdl; do
      [ -f "$meta" ] || continue
      name=$(sed -n '1s/^name "\(.*\)"$/\1/p' "$meta")
      break
    done
  fi
  printf 'C\t%s\t%s\t%s\t%s\n' "$pid" "$id" "$name" "$args"
done"#;

const ARG_SEPARATOR: char = '\u{1f}';

/// Parses the output of [`SESSIONS_PROBE_SCRIPT`].
pub fn parse_sessions_probe(output: &str) -> Vec<ZellijSession> {
    let (list, counts) = output.split_once("@@clients").unwrap_or((output, ""));
    let mut sessions = parse_list_sessions(list);
    for line in counts.lines() {
        let Some((name, count)) = line.rsplit_once('\t') else {
            continue;
        };
        if let (Some(session), Ok(count)) = (
            sessions.iter_mut().find(|s| s.name == name),
            count.trim().parse::<u32>(),
        ) {
            session.clients = Some(count);
        }
    }
    sessions
}

/// A `zellij` client process found by [`ATTACH_PROBE_SCRIPT`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachedClient {
    /// Process id of the client.
    pub pid: u32,
    /// Name of the session whose server socket the client holds, when resolved.
    pub session: Option<String>,
    /// Command line of the client.
    pub args: Vec<String>,
}

/// Result of probing which session the PTY's `zellij` client is attached to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachProbe {
    /// The host offers no `/proc`, so the PTY cannot be inspected.
    Unsupported,
    /// No `zellij` client runs in the PTY.
    NoClient,
    /// A client runs but its session could not be told.
    Unresolved,
    /// The client is attached to this session.
    Attached {
        /// Session name.
        session: String,
        /// Process id of the client on the host.
        pid: u32,
        /// The name came from the client's command line, which is stale after a session switch.
        from_args: bool,
    },
}

/// Parses the output of [`ATTACH_PROBE_SCRIPT`].
pub fn parse_attach_probe(output: &str) -> AttachProbe {
    if !output.lines().any(|l| l == "@@proc") {
        return AttachProbe::Unsupported;
    }
    let mut clients: Vec<AttachedClient> = output
        .lines()
        .filter_map(|line| {
            let mut cols = line.splitn(5, '\t');
            if cols.next()? != "C" {
                return None;
            }
            let pid = cols.next()?.parse().ok()?;
            let _id = cols.next()?;
            let name = cols.next()?;
            let args = cols
                .next()
                .unwrap_or("")
                .split(ARG_SEPARATOR)
                .filter(|a| !a.is_empty())
                .map(str::to_owned)
                .collect();
            Some(AttachedClient {
                pid,
                session: (!name.is_empty()).then(|| name.to_owned()),
                args,
            })
        })
        .collect();
    clients.sort_by_key(|c| std::cmp::Reverse(c.pid));
    if let Some((session, pid)) = clients
        .iter()
        .find_map(|c| c.session.clone().map(|s| (s, c.pid)))
    {
        return AttachProbe::Attached {
            session,
            pid,
            from_args: false,
        };
    }
    if let Some((session, pid)) = clients
        .iter()
        .find_map(|c| session_from_args(&c.args).map(|s| (s, c.pid)))
    {
        return AttachProbe::Attached {
            session,
            pid,
            from_args: true,
        };
    }
    if clients.is_empty() {
        AttachProbe::NoClient
    } else {
        AttachProbe::Unresolved
    }
}

/// Reads the session name out of a `zellij attach <name>` or `zellij --session <name>` command line.
pub fn session_from_args(args: &[String]) -> Option<String> {
    const VALUE_FLAGS: &[&str] = &[
        "-l",
        "--layout",
        "-c",
        "--config",
        "--config-dir",
        "--data-dir",
        "--max-panes",
        "-n",
        "--new-session-with-layout",
        "--layout-string",
        "--index",
        "-t",
        "--token",
        "--ca-cert",
    ];
    let mut in_attach = false;
    let mut it = args.iter().skip(1);
    while let Some(arg) = it.next() {
        if arg == "--" {
            break;
        }
        if let Some(name) = arg.strip_prefix("--session=") {
            return Some(name.to_owned());
        }
        if arg == "-s" || arg == "--session" {
            return it.next().cloned();
        }
        if arg == "attach" || arg == "a" {
            in_attach = true;
            continue;
        }
        if arg.starts_with('-') {
            if VALUE_FLAGS.contains(&arg.as_str()) && !(in_attach && arg == "-c") {
                it.next();
            }
            continue;
        }
        return in_attach.then(|| arg.clone());
    }
    None
}

/// Extracts `0.46.1` style text from `zellij --version` output.
pub fn parse_version(output: &str) -> Option<String> {
    output
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("zellij "))
        .map(str::to_owned)
}

/// Why a Zellij command failed, when its output says it did.
///
/// Zellij exits with status 0 for a missing session and prints `Session 'x' not found` to
/// stderr, so the text decides as much as the exit status.
pub fn action_failure(stderr: &str, status: Option<u32>) -> Option<String> {
    let first = stderr
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_owned);
    let looks_failed = first.as_deref().is_some_and(|l| {
        let l = l.to_ascii_lowercase();
        l.starts_with("error") || l.contains("not found") || l.contains("no session")
    });
    match status {
        Some(code) if code != 0 => Some(first.unwrap_or_else(|| format!("exit status {code}"))),
        _ if looks_failed => first,
        _ => None,
    }
}
