# AGENTS.md — android

Kotlin next to Hobel's own activity. `OpenTermApplication.kt`: `SessionBridge`, called from Rust (`../src/session_service_jni.rs`) with the text of the ongoing notification; empty title = nothing runs. `SessionService.kt`: the foreground service with wake and Wi-Fi lock and **Disconnect all**.

- Never `stopService` while a `startForegroundService` is on its way: Android kills the app (`ForegroundServiceDidNotStartInTimeException`). `SessionBridge.stop()` waits for `started()`.
- Update a running notification with `notify`, not by starting the service again; a background app may be refused.
- The service must survive the gap between a dropped connection and its next try, else the retry never runs in the background.
- `plainFocus` turns off Android's focus tint, which would cover the whole app after a hardware key.
- Back and Esc reach Rust as the same key; `../src/terminal_view/input.rs` tells them apart.
- Changed the service or the manifest -> check on an emulator: background session, server outage with the app in front and in the background, Disconnect all.
