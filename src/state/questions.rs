//! What a connection asks while it signs in: is this the right server, and what is the password.
//! One question shows at a time; the others wait, so several connections can start together.

use hobel::Tx;
use openterm_ssh::{HostKeyPromptInfo, HostKeyVerdict, PasswordPromptInfo, SshEvent};
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

use super::ssh_actions::PASSWORD_FIELD_KEY;
use super::types::{make_known_host, PendingHostKeyPrompt, PendingPasswordPrompt, SubmittedPassword};
use super::State;

/// A question that waits for the one on screen.
pub enum Question {
    HostKey(PendingHostKeyPrompt),
    Password(PendingPasswordPrompt),
}

impl State {
    /// Where a connection to `host_id` that is no terminal sends its questions. `conn_id` names
    /// the connection for [`State::accept_submitted_password`].
    pub(super) fn connection_questions(&self, host_id: Uuid, conn_id: Uuid) -> Option<mpsc::Sender<SshEvent>> {
        let (rt, handle) = (self.rt.as_ref()?, self.handle.clone()?);
        let (events, mut questions) = mpsc::channel::<SshEvent>(8);
        rt.spawn(async move {
            while let Some(event) = questions.recv().await {
                handle.update(move |state, tx| match event {
                    SshEvent::HostKeyPrompt { info, reply } => state.ask_host_key(conn_id, info, reply),
                    SshEvent::PasswordPrompt { info, reply } => {
                        state.open_password_prompt(conn_id, Some(host_id), info, reply, tx);
                    }
                    _ => {}
                });
            }
        });
        Some(events)
    }

    fn asking(&self) -> bool {
        self.host_key_prompt.is_some() || self.password_prompt.is_some()
    }

    /// Asks whether the server's key is right.
    pub fn ask_host_key(
        &mut self,
        session_id: Uuid,
        info: HostKeyPromptInfo,
        reply: oneshot::Sender<HostKeyVerdict>,
    ) {
        self.questions.push_back(Question::HostKey(PendingHostKeyPrompt {
            session_id,
            info,
            reply: Some(reply),
        }));
        self.next_question();
    }

    /// Asks for the password or passphrase of connection `conn_id`.
    pub fn open_password_prompt(
        &mut self,
        conn_id: Uuid,
        host_id: Option<Uuid>,
        info: PasswordPromptInfo,
        reply: oneshot::Sender<Option<String>>,
        tx: &mut Tx,
    ) {
        let save = self
            .submitted_password
            .as_ref()
            .is_some_and(|p| p.conn_id == conn_id && p.save);
        self.questions.push_back(Question::Password(PendingPasswordPrompt {
            conn_id,
            host_id,
            info,
            save,
            reply: Some(reply),
        }));
        self.next_question();
        tx.focus(PASSWORD_FIELD_KEY, false);
    }

    /// Shows the next question once the current one is answered. Connections that gave up
    /// meanwhile are skipped, and a key the user just trusted is not asked about again.
    fn next_question(&mut self) {
        while !self.asking() {
            match self.questions.pop_front() {
                None => return,
                Some(Question::HostKey(mut q)) => {
                    let known = self.vault.known_hosts.iter().any(|k| {
                        k.fingerprint_sha256 == q.info.fingerprint_sha256
                            && k.host_pattern == make_known_host(&q.info).host_pattern
                    });
                    if known {
                        if let Some(reply) = q.reply.take() {
                            let _ = reply.send(HostKeyVerdict::TrustOnce);
                        }
                    } else if q.reply.as_ref().is_none_or(|r| !r.is_closed()) {
                        self.host_key_prompt = Some(q);
                    }
                }
                Some(Question::Password(q)) => {
                    if q.reply.as_ref().is_none_or(|r| !r.is_closed()) {
                        self.edits.password_prompt = hobel::TextEdit::default();
                        self.password_prompt = Some(q);
                    }
                }
            }
        }
    }

    pub fn resolve_host_key_prompt(&mut self, verdict: HostKeyVerdict) {
        let Some(mut prompt) = self.host_key_prompt.take() else {
            return;
        };
        if verdict == HostKeyVerdict::TrustAndRemember {
            let entry = make_known_host(&prompt.info);
            self.vault
                .known_hosts
                .retain(|k| !(k.host_pattern == entry.host_pattern && k.algorithm == entry.algorithm));
            self.vault.known_hosts.push(entry);
            self.persist_vault();
        }
        if let Some(reply) = prompt.reply.take() {
            let _ = reply.send(verdict);
        }
        self.next_question();
    }

    /// Sends the typed password (`Some`) or a cancel (`None`) back to the waiting connection.
    /// An empty field sends nothing.
    pub fn resolve_password_prompt(&mut self, submit: bool) {
        if submit && self.edits.password_prompt.text.is_empty() {
            return;
        }
        let Some(mut prompt) = self.password_prompt.take() else {
            return;
        };
        let password = std::mem::take(&mut self.edits.password_prompt.text);
        self.edits.password_prompt = hobel::TextEdit::default();
        let answer = (submit && !password.is_empty()).then_some(password);
        if let Some(pw) = &answer {
            self.submitted_password = Some(SubmittedPassword {
                conn_id: prompt.conn_id,
                host_id: prompt.host_id,
                password: pw.clone(),
                save: prompt.save,
            });
        }
        if let Some(reply) = prompt.reply.take() {
            let _ = reply.send(answer);
        }
        self.next_question();
    }

    /// Connection `conn_id` signed in: remember the password it was given for this run, and in
    /// the vault when the user asked to save it.
    pub fn accept_submitted_password(&mut self, conn_id: Uuid) {
        let Some(sub) = self.submitted_password.take_if(|s| s.conn_id == conn_id) else {
            return;
        };
        let Some(host_id) = sub.host_id else { return };
        if sub.save
            && let Some(host) = self.vault.hosts.iter_mut().find(|h| h.id == host_id)
        {
            host.password = Some(sub.password.clone());
            self.persist_vault();
        }
        self.session_passwords.insert(host_id, sub.password);
    }
}

#[cfg(test)]
#[path = "questions_tests.rs"]
mod tests;
