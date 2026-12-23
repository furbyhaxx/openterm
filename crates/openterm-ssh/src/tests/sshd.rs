//! A throwaway `sshd` on a loopback port for live tests: its own host key, its own authorized
//! key, no root, nothing of the account's real `~/.ssh` involved.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::{SshAuthMethod, SshConnectSpec, generate_key, KeySpec};

/// A running server. Dropping it stops the process and removes its directory.
pub(super) struct TestSshd {
    child: Option<Child>,
    config: PathBuf,
    /// The directory that holds its keys and config.
    pub dir: PathBuf,
    /// The loopback port it listens on.
    pub port: u16,
    spec: SshConnectSpec,
}

/// Where scratch files of live tests go: `OPENTERM_TEST_SCRATCH` or the system temp dir.
pub(super) fn scratch_root() -> PathBuf {
    std::env::var_os("OPENTERM_TEST_SCRATCH").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

fn find_sshd() -> PathBuf {
    for dir in ["/usr/bin", "/usr/sbin", "/usr/local/bin", "/usr/local/sbin"] {
        let candidate = Path::new(dir).join("sshd");
        if candidate.is_file() {
            return candidate;
        }
    }
    panic!("no sshd found: these live tests need OpenSSH's server installed");
}

fn free_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port()
}

impl TestSshd {
    /// Starts a server that allows one generated key. `sftp_only` forces every session into
    /// the SFTP server, so exec requests do nothing useful, like a restricted account.
    pub(super) fn start(sftp_only: bool) -> Self {
        let dir = scratch_root().join(format!("openterm-sshd-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let host_key = dir.join("host_ed25519");
        let host = generate_key("host", "", KeySpec::Ed25519).unwrap().record;
        write_private(&host_key, host.private_key_pem.as_deref().unwrap());

        let client = generate_key("client", "test", KeySpec::Ed25519).unwrap().record;
        let authorized = dir.join("authorized_keys");
        std::fs::write(&authorized, format!("{}\n", client.public_key_openssh)).unwrap();

        let port = free_port();
        let force = if sftp_only { "ForceCommand internal-sftp\n" } else { "" };
        let config = dir.join("sshd_config");
        std::fs::write(
            &config,
            format!(
                "Port {port}\nListenAddress 127.0.0.1\nHostKey {host_key}\nPidFile none\n\
                 AuthorizedKeysFile {authorized}\nStrictModes no\nUsePAM no\nPasswordAuthentication no\n\
                 PubkeyAuthentication yes\nLogLevel ERROR\nSubsystem sftp internal-sftp\n{force}",
                host_key = host_key.display(),
                authorized = authorized.display(),
            ),
        )
        .unwrap();

        let user = std::env::var("USER").unwrap_or_else(|_| "furbyhaxx".into());
        let spec = SshConnectSpec {
            host: "127.0.0.1".into(),
            port,
            user,
            auth: vec![SshAuthMethod::KeyPem { pem: client.private_key_pem.unwrap(), passphrase: None }],
            auto_trust_unknown: true,
            ..SshConnectSpec::default()
        };
        let mut sshd = Self { child: None, config, dir, port, spec };
        sshd.spawn();
        sshd
    }

    fn spawn(&mut self) {
        let log = std::fs::File::create(self.dir.join("sshd.log")).unwrap();
        let child = Command::new(find_sshd())
            .arg("-D")
            .arg("-e")
            .arg("-f")
            .arg(&self.config)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .expect("start sshd");
        self.child = Some(child);
        let deadline = Instant::now() + Duration::from_secs(10);
        while std::net::TcpStream::connect(("127.0.0.1", self.port)).is_err() {
            assert!(Instant::now() < deadline, "sshd did not start: {}", self.log());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("sshd.log")).unwrap_or_default()
    }

    /// How to sign in to this server.
    pub(super) fn spec(&self) -> SshConnectSpec {
        self.spec.clone()
    }

    /// Stops the server and drops every connection to it, session processes included: they
    /// outlive the listener, so the whole process tree goes.
    pub(super) fn stop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        let mut victims = descendants(child.id());
        victims.push(child.id());
        for pid in victims {
            let _ = Command::new("kill").arg("-KILL").arg(pid.to_string()).stderr(Stdio::null()).status();
        }
        let _ = child.wait();
    }

    /// Starts the server again on the same port after [`TestSshd::stop`].
    pub(super) fn restart(&mut self) {
        self.stop();
        self.spawn();
    }

    /// A fresh directory under this server's own that both the server and the test can use.
    pub(super) fn workdir(&self, name: &str) -> PathBuf {
        let path = self.dir.join(name);
        std::fs::create_dir_all(&path).unwrap();
        path
    }
}

impl Drop for TestSshd {
    fn drop(&mut self) {
        self.stop();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Every process below `root`, found through `/proc`.
fn descendants(root: u32) -> Vec<u32> {
    let parents: Vec<(u32, u32)> = std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u32>().ok())
        .filter_map(|pid| {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            // The command name is in parentheses and may contain spaces; the parent follows it.
            let after = stat.rsplit_once(')')?.1;
            Some((pid, after.split_whitespace().nth(1)?.parse().ok()?))
        })
        .collect();
    let mut found = Vec::new();
    let mut frontier = vec![root];
    while let Some(parent) = frontier.pop() {
        for (pid, ppid) in &parents {
            if *ppid == parent {
                found.push(*pid);
                frontier.push(*pid);
            }
        }
    }
    found
}

fn write_private(path: &Path, text: &str) {
    use std::os::unix::fs::OpenOptionsExt;
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path).unwrap();
    file.write_all(text.as_bytes()).unwrap();
}
