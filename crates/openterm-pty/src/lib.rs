//! Linux local terminals speaking the same protocol as OpenTerm's SSH transport.
#![cfg(target_os = "linux")]

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::BorrowedFd;
use std::path::PathBuf;
use std::process::Stdio;

use openterm_ssh::{SshCommand, SshEvent};
use rustix::pty::{self, OpenptFlags};
use rustix::termios::{Winsize, tcsetwinsize};
use tokio::io::{Interest, unix::AsyncFd};
use tokio::process::Command;
use tokio::sync::mpsc::{Receiver, Sender};

/// Login shell, initial grid and process environment.
#[derive(Debug)]
pub struct LocalShellSpec {
    /// Executable, normally `$SHELL`.
    pub shell: PathBuf,
    /// Initial directory; `None` inherits the application's directory.
    pub cwd: Option<PathBuf>,
    /// Initial columns.
    pub cols: u16,
    /// Initial rows.
    pub rows: u16,
    /// Overrides on top of the inherited environment.
    pub env: Vec<(OsString, OsString)>,
}

impl Default for LocalShellSpec {
    fn default() -> Self {
        Self {
            shell: std::env::var_os("SHELL")
                .filter(|s| !s.is_empty())
                .map_or_else(|| "/bin/sh".into(), PathBuf::from),
            cwd: std::env::var_os("HOME").map(PathBuf::from),
            cols: 80,
            rows: 28,
            env: Vec::new(),
        }
    }
}

/// Run until the shell exits or the terminal is closed. The last event reports the exit reason.
pub async fn spawn_local_shell(
    spec: LocalShellSpec,
    cmd_rx: Receiver<SshCommand>,
    ev_tx: Sender<SshEvent>,
) {
    let mut command = Command::new(&spec.shell);
    let mut login = OsString::from("-");
    login.push(spec.shell.file_name().unwrap_or_default());
    command.arg0(login);
    run(command, spec, cmd_rx, ev_tx).await;
}

async fn run(
    command: Command,
    spec: LocalShellSpec,
    cmd_rx: Receiver<SshCommand>,
    ev_tx: Sender<SshEvent>,
) {
    let (reason, user_initiated) = match drive(command, spec, cmd_rx, &ev_tx).await {
        Ok(result) => result,
        Err(error) => {
            let reason = error.to_string();
            let _ = ev_tx.send(SshEvent::Error(reason.clone())).await;
            (reason, false)
        }
    };
    let _ = ev_tx
        .send(SshEvent::Closed {
            reason,
            user_initiated,
        })
        .await;
}

fn size(cols: u32, rows: u32) -> Winsize {
    Winsize {
        ws_col: cols.clamp(1, u16::MAX.into()) as u16,
        ws_row: rows.clamp(1, u16::MAX.into()) as u16,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

fn read_output(mut file: &File, buf: &mut [u8]) -> io::Result<usize> {
    match file.read(buf) {
        // Linux signals the last slave closing with EIO rather than EOF.
        Err(e) if e.raw_os_error() == Some(rustix::io::Errno::IO.raw_os_error()) => Ok(0),
        result => result,
    }
}

async fn drive(
    mut command: Command,
    spec: LocalShellSpec,
    mut commands: Receiver<SshCommand>,
    events: &Sender<SshEvent>,
) -> io::Result<(String, bool)> {
    let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC;
    let master = pty::openpt(flags)?;
    pty::grantpt(&master)?;
    pty::unlockpt(&master)?;
    let slave = pty::ioctl_tiocgptpeer(&master, flags)?;
    tcsetwinsize(&slave, size(spec.cols.into(), spec.rows.into()))?;
    rustix::io::ioctl_fionbio(&master, true)?;
    // SAFETY: File owns this descriptor until AsyncFd deregisters it; it is never replaced.
    let terminal = unsafe { AsyncFd::register(File::from(master)) }?;
    if let Some(cwd) = spec.cwd {
        command.current_dir(cwd);
    }
    command
        .env("TERM", "xterm-256color")
        .env("COLORTERM", "truecolor")
        .env("TERM_PROGRAM", "OpenTerm")
        .envs(spec.env)
        .stdin(Stdio::from(slave.try_clone()?))
        .stdout(Stdio::from(slave.try_clone()?))
        .stderr(Stdio::from(slave))
        .kill_on_drop(true);
    // SAFETY: stdin has been duped to the slave. Only async-signal-safe syscalls run before exec.
    unsafe {
        command.pre_exec(|| {
            rustix::process::setsid()?;
            rustix::process::ioctl_tiocsctty(BorrowedFd::borrow_raw(0))?;
            Ok(())
        });
    }
    let mut child = command.spawn()?;
    drop(command);
    let _ = events
        .send(SshEvent::Connected {
            server_addr: "localhost".into(),
        })
        .await;
    let mut buf = [0; 16384];
    let mut input = Vec::new();
    let mut offset = 0;
    let mut eof = false;
    let status = loop {
        tokio::select! {
            _ = events.closed() => break None,
            result = child.wait() => break Some(result?),
            cmd = commands.recv(), if offset == input.len() => match cmd {
                Some(SshCommand::Input(bytes)) => { input = bytes; offset = 0; }
                Some(SshCommand::Resize { cols, rows }) => tcsetwinsize(terminal.get_ref(), size(cols, rows))?,
                Some(SshCommand::Close) | None => break None,
                Some(_) => {}
            },
            written = terminal.async_io(Interest::WRITABLE, |mut file| file.write(&input[offset..])), if offset < input.len() => {
                offset += written?;
            }
            read = terminal.async_io(Interest::READABLE, |file| read_output(file, &mut buf)), if !eof => {
                let n = read?;
                eof = n == 0;
                if !eof && events.send(SshEvent::Data(buf[..n].to_vec())).await.is_err() { break None; }
            }
        }
    };
    let Some(status) = status else {
        drop(terminal);
        child.kill().await?;
        return Ok(("closed".into(), true));
    };
    // The process can exit before Tokio delivers the final readable edge.
    if !eof {
        loop {
            match read_output(terminal.get_ref(), &mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if events
                        .send(SshEvent::Data(buf[..n].to_vec()))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
    }
    Ok((
        status
            .code()
            .map_or_else(|| status.to_string(), |code| format!("exit {code}")),
        false,
    ))
}

#[cfg(test)]
mod tests;
