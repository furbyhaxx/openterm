//! One command on its own exec channel, with its exit status and optional standard input.

use std::time::Duration;

use russh::ChannelMsg;
use russh::client::Handle;

use crate::SshError;
use crate::auth::HostKeyChecker;

/// What a finished remote command left behind.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecOutput {
    /// The exit code, `None` when the server closed the channel without sending one.
    pub status: Option<u32>,
    /// Everything the command wrote to standard output.
    pub stdout: String,
    /// Everything the command wrote to standard error.
    pub stderr: String,
}

impl ExecOutput {
    /// The command exited with code 0.
    pub fn success(&self) -> bool {
        self.status == Some(0)
    }
}

/// Runs `command` on a new channel of `session`, feeds it `stdin` (end of input follows at
/// once when there is none) and waits for it to finish. The server's shell parses `command`;
/// quote every value that came from outside.
pub async fn exec_collect(
    session: &Handle<HostKeyChecker>,
    command: &str,
    stdin: Option<&[u8]>,
    timeout: Duration,
) -> Result<ExecOutput, SshError> {
    let failed = |e: russh::Error| SshError::Ssh(e.to_string());
    let run = async {
        let mut channel = session.channel_open_session().await.map_err(failed)?;
        channel.exec(true, command).await.map_err(failed)?;
        if let Some(bytes) = stdin {
            channel.data(bytes).await.map_err(failed)?;
        }
        channel.eof().await.map_err(failed)?;
        let (mut out, mut err, mut status) = (Vec::new(), Vec::new(), None);
        while let Some(msg) = channel.wait().await {
            match msg {
                ChannelMsg::Data { ref data } => out.extend_from_slice(data),
                ChannelMsg::ExtendedData { ref data, .. } => err.extend_from_slice(data),
                ChannelMsg::ExitStatus { exit_status } => status = Some(exit_status),
                ChannelMsg::Close => break,
                _ => {}
            }
        }
        Ok(ExecOutput {
            status,
            stdout: String::from_utf8_lossy(&out).into_owned(),
            stderr: String::from_utf8_lossy(&err).into_owned(),
        })
    };
    tokio::time::timeout(timeout, run)
        .await
        .map_err(|_| SshError::Ssh("the command did not finish in time".into()))?
}
