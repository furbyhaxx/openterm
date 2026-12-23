use std::time::{Duration, Instant};

use hobel::Tx;

use crate::updater::{
    apply_staged_update, check_latest_release, close_install_supported, discard_staged,
    download_and_stage, load_staged_update, ApplyOutcome, ReleaseCheck, StagedUpdate,
    UpdateStatus, CURRENT_VERSION,
};

use super::State;

/// How often the download's progress reaches the screen.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

impl State {
    pub fn restore_staged_update(&mut self) {
        if let Some((release, path)) = load_staged_update() {
            let skipped = self.updater.skipped_version.as_deref() == Some(release.version.as_str());
            if !skipped {
                self.updater.status = UpdateStatus::Ready {
                    version: release.version.clone(),
                };
                self.updater.staged = Some(StagedUpdate {
                    release,
                    path,
                    permission_needed: false,
                });
            }
        }
    }

    pub fn check_for_updates(&mut self, manual: bool, tx: &mut Tx) {
        if self.updater.is_busy() {
            return;
        }
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.updater.status = UpdateStatus::Checking;
        self.updater.progress = None;
        let skipped = if manual {
            None
        } else {
            self.updater.skipped_version.clone()
        };
        hobel::task::spawn("update-check", move || {
            let result = check_latest_release(CURRENT_VERSION);
            match result {
                Ok(ReleaseCheck::Available(rel))
                    if skipped.as_deref() != Some(rel.version.as_str()) =>
                {
                    let version = rel.version.clone();
                    let total = rel.asset_size;
                    let h = handle.clone();
                    h.update_if(move |s, _| {
                        s.updater.status = UpdateStatus::Downloading { version };
                        s.updater.progress = Some((0, total));
                        true
                    });
                    let mut last = Instant::now();
                    let reporter = handle.clone();
                    let downloaded = download_and_stage(&rel, move |got| {
                        if last.elapsed() >= PROGRESS_EVERY {
                            last = Instant::now();
                            reporter.update_if(move |s, _| {
                                s.updater.progress = Some((got, total));
                                true
                            });
                        }
                    });
                    match downloaded {
                        Ok(path) => {
                            let path_str = path.to_string_lossy().into_owned();
                            handle.update_if(move |s, _| {
                                s.updater.progress = None;
                                s.updater.status = UpdateStatus::Ready {
                                    version: rel.version.clone(),
                                };
                                s.updater.staged = Some(StagedUpdate {
                                    release: rel,
                                    path: path_str,
                                    permission_needed: false,
                                });
                                true
                            });
                        }
                        Err(err) => {
                            handle.update_if(move |s, _| {
                                s.updater.progress = None;
                                s.updater.status = UpdateStatus::Failed(err);
                                true
                            });
                        }
                    }
                }
                Ok(ReleaseCheck::Available(_) | ReleaseCheck::UpToDate) => {
                    handle.update_if(move |s, _| {
                        s.updater.status = UpdateStatus::UpToDate;
                        true
                    });
                }
                Ok(ReleaseCheck::NoCompatibleBuild { version }) => {
                    handle.update_if(move |s, _| {
                        s.updater.status = UpdateStatus::NoCompatibleBuild { version };
                        true
                    });
                }
                Err(err) => {
                    handle.update_if(move |s, _| {
                        s.updater.status = UpdateStatus::Failed(err);
                        true
                    });
                }
            }
        })
        .ok();
        tx.instant();
    }

    pub fn install_staged_update(&mut self) {
        let Some(staged) = self.updater.staged.clone() else {
            return;
        };
        match apply_staged_update(&staged.path) {
            Ok(ApplyOutcome::LaunchedInstaller) => {
                self.notify("Opening the Android installer.");
            }
            Ok(ApplyOutcome::ReplacedBinary) => {
                self.updater.staged = None;
                self.updater.status = UpdateStatus::Installed {
                    version: staged.release.version,
                };
                self.notify_success("OpenTerm was updated. Restart it to use the new version.");
            }
            Ok(ApplyOutcome::PermissionNeeded) => {
                if let Some(s) = &mut self.updater.staged {
                    s.permission_needed = true;
                }
                self.notify_error(
                    "Android needs your OK first. Allow installs from OpenTerm in its settings, then tap Update again.",
                );
            }
            Err(err) => {
                self.notify_error(format!("The update could not be installed: {err}"));
            }
        }
    }

    pub fn skip_staged_update(&mut self) {
        if let Some(staged) = self.updater.staged.take() {
            self.updater.skipped_version = Some(staged.release.version);
            discard_staged(&staged.path);
            self.updater.status = UpdateStatus::Idle;
        }
    }

    pub fn apply_update_on_close(&mut self) {
        if !close_install_supported() || !self.vault.settings.auto_update_enabled {
            return;
        }
        if let Some(staged) = self.updater.staged.as_ref() {
            let _ = apply_staged_update(&staged.path);
        }
    }

    pub fn schedule_initial_update_check(&mut self) {
        if !self.updater.enabled || self.updater.is_busy() {
            return;
        }
        // Skip unconfigured debug startup checks so local dev stays quiet.
        if cfg!(debug_assertions) && std::env::var_os("OPENTERM_UPDATE_API_URL").is_none() {
            return;
        }
        let Some(handle) = self.handle.clone() else {
            return;
        };
        hobel::task::spawn_after("update-check-init", Duration::from_secs(3), move || {
            handle.update_if(|st, tx| {
                st.check_for_updates(false, tx);
                true
            });
        })
        .ok();
    }
}
