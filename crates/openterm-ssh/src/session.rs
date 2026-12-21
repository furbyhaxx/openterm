use std::sync::Arc;
use std::time::Duration;

use openterm_core::KnownHostEntry;
use openterm_zellij::{
    attach_command, detect_command, events_command, list_sessions_command, parse_event_line,
    parse_list_sessions, ZellijEvent, ZellijSession,
};
use russh::client::{self, Config, Handle};
use russh::{ChannelMsg, Disconnect};
use tokio::sync::{mpsc, oneshot};

use crate::auth::{load_ssh_key, HostKeyChecker, HostKeyPromptInfo, HostKeyVerdict};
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
    pub forward_agent: bool,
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

#[derive(Debug)]
pub enum SshCommand {
    Input(Vec<u8>),
    Resize { cols: u32, rows: u32 },
    ExecDetached(String),
    StartZellijEvents(String),
    RefreshZellijSessions,
    Close,
}

#[derive(Debug)]
pub enum SshEvent {
    Banner(String),
    Connected { server_addr: String },
    Data(Vec<u8>),
    HostKeyPrompt {
        info: HostKeyPromptInfo,
        reply: oneshot::Sender<HostKeyVerdict>,
    },
    ZellijDetected { version: String },
    ZellijSessions(Vec<ZellijSession>),
    ZellijEvent(ZellijEvent),
    ExecOutput { command: String, output: String },
    Error(String),
    Closed { reason: String, user_initiated: bool },
}

pub async fn open_authenticated_session(
    spec: &SshConnectSpec,
    event_tx: Option<&mpsc::Sender<SshEvent>>,
) -> Result<Handle<HostKeyChecker>, SshError> {
    let mut cfg = Config::default();
    cfg.nodelay = true;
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
        let addr = format!("{}:{}", spec.host, spec.port);
        let timed_out = || SshError::Ssh(format!("connection timed out to {}:{}", spec.host, spec.port));
        let socket = tokio::time::timeout(TCP_CONNECT_TIMEOUT, tokio::net::TcpStream::connect(&addr))
            .await
            .map_err(|_| timed_out())?
            .map_err(|e| SshError::Ssh(e.to_string()))?;
        let _ = socket.set_nodelay(true);
        tokio::time::timeout(HANDSHAKE_TIMEOUT, client::connect_stream(config, socket, handler))
            .await
            .map_err(|_| timed_out())?
            .map_err(|e| SshError::Ssh(e.to_string()))?
    };

    let mut authenticated = false;
    for method in &spec.auth {
        match method {
            SshAuthMethod::KeyPem { pem, passphrase } => {
                if let Ok(key) = load_ssh_key(pem, passphrase.as_deref(), false) {
                    if session
                        .authenticate_publickey(&spec.user, key)
                        .await
                        .map(|r| r.success())
                        .unwrap_or(false)
                    {
                        authenticated = true;
                        break;
                    }
                }
            }
            SshAuthMethod::KeyFile { path, passphrase } => {
                if let Ok(key) = load_ssh_key(path, passphrase.as_deref(), true) {
                    if session
                        .authenticate_publickey(&spec.user, key)
                        .await
                        .map(|r| r.success())
                        .unwrap_or(false)
                    {
                        authenticated = true;
                        break;
                    }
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
                for name in ["id_ed25519", "id_ecdsa", "id_rsa"] {
                    let path = format!("~/.ssh/{name}");
                    if let Ok(key) = load_ssh_key(&path, None, true) {
                        if session
                            .authenticate_publickey(&spec.user, key)
                            .await
                            .map(|r| r.success())
                            .unwrap_or(false)
                        {
                            authenticated = true;
                            break;
                        }
                    }
                }
                if authenticated {
                    break;
                }
            }
        }
    }

    if !authenticated {
        return Err(SshError::AuthFailed {
            user: spec.user.clone(),
            host: spec.host.clone(),
        });
    }

    Ok(session)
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

pub async fn run_zellij_events(
    session: Arc<Handle<HostKeyChecker>>,
    zellij_session: String,
    event_tx: mpsc::Sender<SshEvent>,
) -> Result<(), SshError> {
    let mut channel = session
        .channel_open_session()
        .await
        .map_err(|e| SshError::Ssh(e.to_string()))?;
    channel
        .exec(true, events_command(&zellij_session))
        .await
        .map_err(|e| SshError::Ssh(e.to_string()))?;

    let mut line_buf = Vec::new();
    while let Some(msg) = channel.wait().await {
        match msg {
            ChannelMsg::Data { ref data } => {
                line_buf.extend_from_slice(data);
                while let Some(pos) = line_buf.iter().position(|&b| b == b'\n') {
                    let raw = line_buf.drain(..=pos).collect::<Vec<u8>>();
                    let line = String::from_utf8_lossy(&raw);
                    if let Ok(Some(ev)) = parse_event_line(&line) {
                        let _ = event_tx.send(SshEvent::ZellijEvent(ev)).await;
                    }
                }
            }
            ChannelMsg::Eof | ChannelMsg::Close => break,
            _ => {}
        }
    }
    Ok(())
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
            let _ = event_tx.send(SshEvent::Error(msg.clone())).await;
            let _ = event_tx.send(SshEvent::Closed { reason: msg, user_initiated: false }).await;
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
            let _ = event_tx.send(SshEvent::Error(msg.clone())).await;
            let _ = event_tx.send(SshEvent::Closed { reason: msg, user_initiated: false }).await;
            return;
        }
    };

    let _ = channel
        .request_pty(true, "xterm-256color", spec.cols, spec.rows, 0, 0, &[])
        .await;
    let _ = channel.set_env(true, "COLORTERM", "truecolor").await;
    let _ = channel.set_env(true, "TERM_PROGRAM", "openterm").await;
    for (k, v) in &spec.env_vars {
        let _ = channel.set_env(true, k, v).await;
    }

    if let Err(e) = channel.request_shell(true).await {
        let msg = e.to_string();
        let _ = event_tx.send(SshEvent::Error(msg.clone())).await;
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

    let mut zellij_events_abort: Option<tokio::task::AbortHandle> = None;
    let mut zellij_probe_abort: Option<tokio::task::AbortHandle> = None;

    if spec.zellij_detect {
        let sess_probe = Arc::clone(&session);
        let ev_tx_probe = event_tx.clone();
        let auto_session = spec.zellij_auto_attach.clone();
        let jh = tokio::spawn(async move {
            if let Ok(ver) = exec_on_handle(&sess_probe, detect_command()).await {
                let ver = ver.trim().to_owned();
                if ver.contains("zellij") {
                    let _ = ev_tx_probe
                        .send(SshEvent::ZellijDetected { version: ver })
                        .await;
                    if let Ok(list_raw) = exec_on_handle(&sess_probe, list_sessions_command()).await
                    {
                        let sessions = parse_list_sessions(&list_raw);
                        let _ = ev_tx_probe
                            .send(SshEvent::ZellijSessions(sessions))
                            .await;
                    }
                    if let Some(target) = auto_session {
                        tokio::time::sleep(Duration::from_millis(900)).await;
                        let tabs_cmd = openterm_zellij::list_tabs_command(&target);
                        if let Ok(out) = exec_on_handle(&sess_probe, &tabs_cmd).await {
                            let _ = ev_tx_probe
                                .send(SshEvent::ExecOutput {
                                    command: tabs_cmd,
                                    output: out,
                                })
                                .await;
                        }
                        let panes_cmd = openterm_zellij::list_panes_command(&target);
                        if let Ok(out) = exec_on_handle(&sess_probe, &panes_cmd).await {
                            let _ = ev_tx_probe
                                .send(SshEvent::ExecOutput {
                                    command: panes_cmd,
                                    output: out,
                                })
                                .await;
                        }
                        let _ = run_zellij_events(sess_probe, target, ev_tx_probe).await;
                    }
                }
            }
        });
        zellij_probe_abort = Some(jh.abort_handle());
    }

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
                    Some(SshCommand::ExecDetached(command)) => {
                        let sess = Arc::clone(&session);
                        let ev_tx = event_tx.clone();
                        tokio::spawn(async move {
                            if let Ok(output) = exec_on_handle(&sess, &command).await {
                                let _ = ev_tx.send(SshEvent::ExecOutput { command, output }).await;
                            }
                        });
                    }
                    Some(SshCommand::StartZellijEvents(name)) => {
                        if let Some(h) = zellij_events_abort.take() {
                            h.abort();
                        }
                        let sess = Arc::clone(&session);
                        let ev_tx = event_tx.clone();
                        let jh = tokio::spawn(async move {
                            let _ = run_zellij_events(sess, name, ev_tx).await;
                        });
                        zellij_events_abort = Some(jh.abort_handle());
                    }
                    Some(SshCommand::RefreshZellijSessions) => {
                        let sess = Arc::clone(&session);
                        let ev_tx = event_tx.clone();
                        tokio::spawn(async move {
                            if let Ok(raw) = exec_on_handle(&sess, list_sessions_command()).await {
                                let _ = ev_tx
                                    .send(SshEvent::ZellijSessions(parse_list_sessions(&raw)))
                                    .await;
                            }
                        });
                    }
                    Some(SshCommand::Close) | None => {
                        user_initiated = true;
                        close_reason = "closed by user".into();
                        let _ = channel.eof().await;
                        let _ = channel.close().await;
                        break;
                    }
                }
            }
        }
    }

    if let Some(h) = zellij_probe_abort {
        h.abort();
    }
    if let Some(h) = zellij_events_abort {
        h.abort();
    }
    let _ = session.disconnect(Disconnect::ByApplication, "", "en").await;
    let _ = event_tx
        .send(SshEvent::Closed {
            reason: close_reason,
            user_initiated,
        })
        .await;
}
