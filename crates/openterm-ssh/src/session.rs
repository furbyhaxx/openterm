use std::sync::Arc;
use std::time::Duration;

use openterm_core::KnownHostEntry;
use openterm_zellij::attach_command;
use russh::client::{self, Config, Handle};
use russh::{ChannelMsg, Disconnect};
use tokio::sync::{mpsc, oneshot};

use crate::auth::{load_ssh_key, HostKeyChecker, HostKeyPromptInfo, HostKeyVerdict};
use crate::zellij::{self, ZellijNotice};
use crate::SshError;

/// How long the server gets to accept the TCP connection.
const TCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
/// Key exchange, including the time the user takes to decide on an unknown host key.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Clone, Debug)]
pub enum SshAuthMethod {
    KeyPem {
        pem: String,
        passphrase: Option<String>,
    },
    KeyFile {
        path: String,
        passphrase: Option<String>,
    },
    Password(String),
    AutoLocalKeys,
}

#[derive(Clone, Debug)]
pub struct SshConnectSpec {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub auth: Vec<SshAuthMethod>,
    pub known_hosts: Vec<KnownHostEntry>,
    pub keepalive_secs: u16,
    /// Lets the server use the agent behind `$SSH_AUTH_SOCK` on this device. Only an interactive
    /// terminal asks for it.
    pub forward_agent: bool,
    /// `host:port` of a SOCKS5 proxy the TCP connection goes through.
    pub socks5_proxy: Option<String>,
    pub env_vars: Vec<(String, String)>,
    pub cols: u32,
    pub rows: u32,
    pub startup_command: Option<String>,
    pub zellij_auto_attach: Option<String>,
    pub zellij_detect: bool,
    pub jump_host: Option<Box<SshConnectSpec>>,
    pub auto_trust_unknown: bool,
}

impl Default for SshConnectSpec {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: 22,
            user: "root".into(),
            auth: Vec::new(),
            known_hosts: Vec::new(),
            keepalive_secs: 15,
            forward_agent: false,
            socks5_proxy: None,
            env_vars: Vec::new(),
            cols: 80,
            rows: 24,
            startup_command: None,
            zellij_auto_attach: None,
            zellij_detect: true,
            jump_host: None,
            auto_trust_unknown: false,
        }
    }
}

/// The TCP connection to the server: direct, or through the SOCKS5 proxy of the spec.
async fn connect_tcp(spec: &SshConnectSpec) -> Result<tokio::net::TcpStream, SshError> {
    let Some(raw) = spec.socks5_proxy.as_deref().map(str::trim).filter(|p| !p.is_empty()) else {
        return tokio::net::TcpStream::connect((spec.host.as_str(), spec.port))
            .await
            .map_err(|e| SshError::Ssh(e.to_string()));
    };
    let (proxy_host, proxy_port) = crate::socks5::parse_proxy_address(raw)
        .ok_or_else(|| SshError::Ssh(format!("SOCKS5 proxy {raw:?} is not host:port")))?;
    let mut socket = tokio::net::TcpStream::connect((proxy_host.as_str(), proxy_port))
        .await
        .map_err(|e| SshError::Ssh(format!("SOCKS5 proxy {proxy_host}:{proxy_port}: {e}")))?;
    crate::socks5::connect(&mut socket, &spec.host, spec.port)
        .await
        .map_err(|e| SshError::Ssh(format!("SOCKS5 proxy {proxy_host}:{proxy_port}: {e}")))?;
    Ok(socket)
}

/// Instructions for a running PTY session.
#[derive(Debug)]
pub enum SshCommand {
    /// Keystrokes or pasted text for the PTY.
    Input(Vec<u8>),
    /// The terminal grid changed size.
    Resize { cols: u32, rows: u32 },
    /// Runs a Zellij shell script on its own exec channel next to the PTY; its outcome comes
    /// back as [`ZellijNotice::ActionDone`] carrying `label`.
    ExecDetached { script: String, label: String },
    /// Streams a session's events; `expect_creation` waits for a session the PTY is creating.
    StartZellijEvents {
        session: String,
        expect_creation: bool,
    },
    /// Stops the events stream.
    StopZellijEvents,
    /// Lists sessions with their client counts.
    ProbeZellijSessions,
    /// Finds the session the PTY's `zellij` client is attached to after `delay_ms`.
    ProbeZellijAttachment { delay_ms: u64 },
    /// Re-reads tabs and panes of a session with the list commands.
    ResyncZellij { session: String },
    /// Closes the connection.
    Close,
}

/// What a running PTY session reports.
#[derive(Debug)]
pub enum SshEvent {
    Banner(String),
    Connected { server_addr: String },
    Data(Vec<u8>),
    HostKeyPrompt {
        info: HostKeyPromptInfo,
        reply: oneshot::Sender<HostKeyVerdict>,
    },
    /// No stored credential worked: ask the user for the account password. Dropping `reply` or
    /// answering `None` cancels the connection.
    PasswordPrompt {
        info: PasswordPromptInfo,
        reply: oneshot::Sender<Option<String>>,
    },
    /// Something from the Zellij side of the connection.
    Zellij(ZellijNotice),
    /// The session could not start; [`SshEvent::Closed`] follows.
    Error(SshError),
    Closed { reason: String, user_initiated: bool },
}

pub async fn open_authenticated_session(
    spec: &SshConnectSpec,
    event_tx: Option<&mpsc::Sender<SshEvent>>,
) -> Result<Handle<HostKeyChecker>, SshError> {
    open_session(spec, event_tx, None).await
}

pub(crate) async fn open_session(
    spec: &SshConnectSpec,
    event_tx: Option<&mpsc::Sender<SshEvent>>,
    remote: Option<crate::forward::RemoteListener>,
) -> Result<Handle<HostKeyChecker>, SshError> {
    let mut cfg = Config {
        nodelay: true,
        ..Config::default()
    };
    if spec.keepalive_secs > 0 {
        cfg.keepalive_interval = Some(Duration::from_secs(u64::from(spec.keepalive_secs)));
        cfg.keepalive_max = 4;
    }
    let config = Arc::new(cfg);

    let (prompt_tx, mut prompt_rx) =
        mpsc::channel::<(HostKeyPromptInfo, oneshot::Sender<HostKeyVerdict>)>(4);
    let (banner_tx, mut banner_rx) = mpsc::channel::<String>(8);

    if let Some(ev_tx) = event_tx {
        let ev_tx_p = ev_tx.clone();
        tokio::spawn(async move {
            while let Some((info, reply)) = prompt_rx.recv().await {
                let _ = ev_tx_p.send(SshEvent::HostKeyPrompt { info, reply }).await;
            }
        });
        let ev_tx_b = ev_tx.clone();
        tokio::spawn(async move {
            while let Some(banner) = banner_rx.recv().await {
                let _ = ev_tx_b.send(SshEvent::Banner(banner)).await;
            }
        });
    }

    let handler = HostKeyChecker {
        host: spec.host.clone(),
        port: spec.port,
        known_hosts: spec.known_hosts.clone(),
        prompt_tx: event_tx.map(|_| prompt_tx),
        banner_tx: event_tx.map(|_| banner_tx),
        auto_trust_unknown: spec.auto_trust_unknown,
        remote,
        forward_agent: spec.forward_agent,
    };

    let mut session = if let Some(jump) = &spec.jump_host {
        let jump_handle = Box::pin(open_authenticated_session(jump, event_tx)).await?;
        let channel = jump_handle
            .channel_open_direct_tcpip(&spec.host, u32::from(spec.port), "127.0.0.1", 0)
            .await
            .map_err(|e| SshError::Ssh(format!("ProxyJump failed: {e}")))?;
        let stream = channel.into_stream();
        client::connect_stream(config, stream, handler)
            .await
            .map_err(|e| SshError::Ssh(e.to_string()))?
    } else {
        let timed_out = || SshError::Ssh(format!("connection timed out to {}:{}", spec.host, spec.port));
        let socket = tokio::time::timeout(TCP_CONNECT_TIMEOUT, connect_tcp(spec))
            .await
            .map_err(|_| timed_out())??;
        let _ = socket.set_nodelay(true);
        tokio::time::timeout(HANDSHAKE_TIMEOUT, client::connect_stream(config, socket, handler))
            .await
            .map_err(|_| timed_out())?
            .map_err(|e| SshError::Ssh(e.to_string()))?
    };

    let mut authenticated = false;
    let mut keys_tried = 0;
    for method in &spec.auth {
        if matches!(method, SshAuthMethod::KeyPem { .. } | SshAuthMethod::KeyFile { .. }) {
            keys_tried += 1;
        }
        match method {
            SshAuthMethod::KeyPem { pem, passphrase } => {
                if let Ok(key) = load_ssh_key(pem, passphrase.as_deref(), false)
                    && session
                        .authenticate_publickey(&spec.user, key)
                        .await
                        .map(|r| r.success())
                        .unwrap_or(false)
                    {
                        authenticated = true;
                        break;
                    }
            }
            SshAuthMethod::KeyFile { path, passphrase } => {
                if let Ok(key) = load_ssh_key(path, passphrase.as_deref(), true)
                    && session
                        .authenticate_publickey(&spec.user, key)
                        .await
                        .map(|r| r.success())
                        .unwrap_or(false)
                    {
                        authenticated = true;
                        break;
                    }
            }
            SshAuthMethod::Password(pw) => {
                if session
                    .authenticate_password(&spec.user, pw)
                    .await
                    .map(|r| r.success())
                    .unwrap_or(false)
                {
                    authenticated = true;
                    break;
                }
            }
            SshAuthMethod::AutoLocalKeys => {
                for name in ["id_ed25519", "id_ecdsa", "id_rsa"].into_iter().take(MAX_KEYS - keys_tried.min(MAX_KEYS)) {
                    let path = format!("~/.ssh/{name}");
                    if let Ok(key) = load_ssh_key(&path, None, true)
                        && session
                            .authenticate_publickey(&spec.user, key)
                            .await
                            .map(|r| r.success())
                            .unwrap_or(false)
                        {
                            authenticated = true;
                            break;
                        }
                }
                if authenticated {
                    break;
                }
            }
        }
    }
    if !authenticated && let Some(events) = event_tx {
        authenticated = prompt_for_password(&mut session, spec, events).await?;
    }

    if !authenticated {
        return Err(SshError::AuthFailed {
            user: spec.user.clone(),
            host: spec.host.clone(),
        });
    }

    Ok(session)
}

/// Keys tried before the password: servers hang up after six failed attempts by default.
const MAX_KEYS: usize = 3;

/// How many passwords the user may try before the connection gives up.
const PASSWORD_ATTEMPTS: u32 = 3;

/// What the password prompt shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PasswordPromptInfo {
    pub user: String,
    pub host: String,
    pub port: u16,
    /// 1 for the first ask; higher after a wrong password.
    pub attempt: u32,
}

async fn prompt_for_password(
    session: &mut Handle<HostKeyChecker>,
    spec: &SshConnectSpec,
    events: &mpsc::Sender<SshEvent>,
) -> Result<bool, SshError> {
    for attempt in 1..=PASSWORD_ATTEMPTS {
        let (reply, answer) = oneshot::channel();
        let info = PasswordPromptInfo {
            user: spec.user.clone(),
            host: spec.host.clone(),
            port: spec.port,
            attempt,
        };
        if events.send(SshEvent::PasswordPrompt { info, reply }).await.is_err() {
            return Ok(false);
        }
        // A listener that drops the prompt cannot ask anyone: fail as plain wrong credentials.
        let password = match answer.await {
            Err(_) => return Ok(false),
            Ok(None) => return Err(SshError::SignInCancelled),
            Ok(Some(password)) => password,
        };
        if try_password(session, &spec.user, &password).await {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Password auth, then keyboard-interactive answering every prompt with the password (servers
/// with `PasswordAuthentication no` often still take it that way).
async fn try_password(session: &mut Handle<HostKeyChecker>, user: &str, password: &str) -> bool {
    if session
        .authenticate_password(user, password)
        .await
        .is_ok_and(|r| r.success())
    {
        return true;
    }
    let mut step = session.authenticate_keyboard_interactive_start(user, None).await;
    for _ in 0..4 {
        match step {
            Ok(russh::client::KeyboardInteractiveAuthResponse::Success) => return true,
            Ok(russh::client::KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. }) => {
                let answers = prompts.iter().map(|_| password.to_owned()).collect();
                step = session.authenticate_keyboard_interactive_respond(answers).await;
            }
            _ => return false,
        }
    }
    false
}

pub async fn exec_once(spec: &SshConnectSpec, command: &str) -> Result<String, SshError> {
    let session = open_authenticated_session(spec, None).await?;
    let out = exec_on_handle(&session, command).await?;
    let _ = session.disconnect(Disconnect::ByApplication, "", "en").await;
    Ok(out)
}

pub async fn exec_on_handle(
    session: &Handle<HostKeyChecker>,
    command: &str,
) -> Result<String, SshError> {
    let mut channel = session
        .channel_open_session()
        .await
        .map_err(|e| SshError::Ssh(e.to_string()))?;
    channel
        .exec(true, command)
        .await
        .map_err(|e| SshError::Ssh(e.to_string()))?;
    let mut buf = Vec::new();
    while let Some(msg) = channel.wait().await {
        match msg {
            ChannelMsg::Data { ref data } => buf.extend_from_slice(data),
            ChannelMsg::ExtendedData { ref data, .. } => buf.extend_from_slice(data),
            ChannelMsg::ExitStatus { .. } | ChannelMsg::Eof | ChannelMsg::Close => break,
            _ => {}
        }
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// Connects an interactive SSH PTY session and bridges bytes/resizes/Zellij events over channels.
pub async fn connect_and_run_pty(
    spec: SshConnectSpec,
    mut cmd_rx: mpsc::Receiver<SshCommand>,
    event_tx: mpsc::Sender<SshEvent>,
) {
    let session = match open_authenticated_session(&spec, Some(&event_tx)).await {
        Ok(s) => Arc::new(s),
        Err(err) => {
            let msg = err.to_string();
            let user_initiated = matches!(err, SshError::SignInCancelled);
            let _ = event_tx.send(SshEvent::Error(err)).await;
            let _ = event_tx.send(SshEvent::Closed { reason: msg, user_initiated }).await;
            return;
        }
    };

    let _ = event_tx
        .send(SshEvent::Connected {
            server_addr: format!("{}:{}", spec.host, spec.port),
        })
        .await;

    let mut channel = match session.channel_open_session().await {
        Ok(c) => c,
        Err(e) => {
            let msg = e.to_string();
            let _ = event_tx.send(SshEvent::Error(SshError::Ssh(msg.clone()))).await;
            let _ = event_tx.send(SshEvent::Closed { reason: msg, user_initiated: false }).await;
            return;
        }
    };

    let _ = channel
        .request_pty(true, "xterm-256color", spec.cols, spec.rows, 0, 0, &[])
        .await;
    if spec.forward_agent {
        let _ = channel.agent_forward(false).await;
    }
    let _ = channel.set_env(true, "COLORTERM", "truecolor").await;
    let _ = channel.set_env(true, "TERM_PROGRAM", "openterm").await;
    for (k, v) in &spec.env_vars {
        let _ = channel.set_env(true, k, v).await;
    }

    if let Err(e) = channel.request_shell(true).await {
        let msg = e.to_string();
        let _ = event_tx.send(SshEvent::Error(SshError::Ssh(msg.clone()))).await;
        let _ = event_tx.send(SshEvent::Closed { reason: msg, user_initiated: false }).await;
        return;
    }

    if let Some(cmd) = &spec.startup_command {
        let line = format!("{cmd}\n");
        let _ = channel.data(line.as_bytes()).await;
    } else if let Some(zellij_name) = &spec.zellij_auto_attach {
        let line = format!("{}\n", attach_command(zellij_name, true));
        let _ = channel.data(line.as_bytes()).await;
    }

    let mut zellij_events: Option<tokio::task::AbortHandle> = None;
    let zellij_bootstrap = spec.zellij_detect.then(|| {
        let (sess, tx) = (Arc::clone(&session), event_tx.clone());
        tokio::spawn(async move { zellij::detect(&sess, &tx).await }).abort_handle()
    });

    let mut close_reason = "disconnected".to_owned();
    let mut user_initiated = false;
    loop {
        tokio::select! {
            msg = channel.wait() => {
                match msg {
                    Some(ChannelMsg::Data { ref data }) => {
                        let _ = event_tx.send(SshEvent::Data(data.to_vec())).await;
                    }
                    Some(ChannelMsg::ExtendedData { ref data, .. }) => {
                        let _ = event_tx.send(SshEvent::Data(data.to_vec())).await;
                    }
                    Some(ChannelMsg::ExitStatus { exit_status }) => {
                        close_reason = format!("exit {exit_status}");
                        break;
                    }
                    Some(ChannelMsg::Eof | ChannelMsg::Close) | None => break,
                    _ => {}
                }
            }
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(SshCommand::Input(bytes)) => {
                        if let Err(e) = channel.data(bytes.as_slice()).await {
                            close_reason = e.to_string();
                            break;
                        }
                    }
                    Some(SshCommand::Resize { cols, rows }) => {
                        let _ = channel.window_change(cols, rows, 0, 0).await;
                    }
                    Some(SshCommand::ExecDetached { script, label }) => {
                        let (sess, tx) = (Arc::clone(&session), event_tx.clone());
                        tokio::spawn(async move { zellij::run_action(&sess, &tx, &script, label).await });
                    }
                    Some(SshCommand::StartZellijEvents { session: name, expect_creation }) => {
                        if let Some(task) = zellij_events.take() {
                            task.abort();
                        }
                        let (sess, tx) = (Arc::clone(&session), event_tx.clone());
                        zellij_events = Some(
                            tokio::spawn(async move {
                                zellij::run_events(&sess, &tx, name, expect_creation).await
                            })
                            .abort_handle(),
                        );
                    }
                    Some(SshCommand::StopZellijEvents) => {
                        if let Some(task) = zellij_events.take() {
                            task.abort();
                        }
                    }
                    Some(SshCommand::ProbeZellijSessions) => {
                        let (sess, tx) = (Arc::clone(&session), event_tx.clone());
                        tokio::spawn(async move { zellij::probe_sessions(&sess, &tx).await });
                    }
                    Some(SshCommand::ProbeZellijAttachment { delay_ms }) => {
                        let (sess, tx) = (Arc::clone(&session), event_tx.clone());
                        tokio::spawn(async move {
                            zellij::probe_attachment(&sess, &tx, Duration::from_millis(delay_ms)).await
                        });
                    }
                    Some(SshCommand::ResyncZellij { session: name }) => {
                        let (sess, tx) = (Arc::clone(&session), event_tx.clone());
                        tokio::spawn(async move { zellij::resync(&sess, &tx, name).await });
                    }
                    Some(SshCommand::Close) | None => {
                        user_initiated = true;
                        close_reason = "you disconnected".into();
                        let _ = channel.eof().await;
                        let _ = channel.close().await;
                        break;
                    }
                }
            }
        }
    }

    for task in [zellij_bootstrap, zellij_events].into_iter().flatten() {
        task.abort();
    }
    let _ = session.disconnect(Disconnect::ByApplication, "", "en").await;
    let _ = event_tx
        .send(SshEvent::Closed {
            reason: close_reason,
            user_initiated,
        })
        .await;
}
