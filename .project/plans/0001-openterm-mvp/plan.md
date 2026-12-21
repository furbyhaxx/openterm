---
document:
  type: "plan"
  id: "PLAN-0001"
  title: "OpenTerm MVP End-to-End Implementation"
  description: "Phased plan to implement openterm-core, openterm-zellij, openterm-term, openterm-ssh, Hobel UI matching Termius 8.x, auto-updater, and Android emulator verification"
  status: "draft"
  revision: 1
  created_at: "2026-12-21T16:57:13+01:00"
  updated_at: "2026-12-21T16:57:13+01:00"
  created_by: "orchestrator"
  updated_by: "orchestrator"
  changelog:
    - revision: 1
      reason: "Initial executable plan"
      changes: ["Scoped parallel crates, UI shell, terminal renderer, updater, and emulator QA"]
---

# PLAN-0001: OpenTerm MVP

## Done
- Inspected `open-audible` remotes, `Hobel.toml`, `AndroidManifest.xml`, `src/updater.rs`.
- Checked `hobel 0.0.26`, Android SDK/NDK toolchain, `zellij 0.46.1`, and crates.io versions.
- Spawned `TermiusScreenshots` analyst to capture latest Termius Android UI/UX on emulator.
- Scaffolded `Cargo.toml`, `Hobel.toml`, `AndroidManifest.xml`, `Justfile`, icons, `.project/`, git remotes.

## Now
- Build `crates/openterm-core`, `crates/openterm-zellij`, `crates/openterm-term`, and `crates/openterm-ssh` in parallel.

## Next
- Apply exact Termius visual tokens/layout from `TermiusScreenshots` into `src/theme.rs` and `src/views/`.
- Build GPU `terminal_view.rs` with Kitty/Sixel/iTerm2 pixel overlays, touch gestures, extra-key bar, keyboard add-on, and Zellij overlay bar.
- Wire `src/state*`, `src/updater*`, `src/platform.rs`, and all screens end to end.
- Verify with unit tests, `hobel audit --strict`, headless `--snap` phone & tablet PNGs, and Android emulator APK run against live SSH + images + Zellij.
