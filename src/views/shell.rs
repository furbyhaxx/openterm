//! The frame around every screen. Phones: bottom bar with three tabs, terminals full screen.
//! Tablets and desktop: session tabs on top, a navigation rail on the left.

use hobel::{col, el, row, text, Cx, El, Icon, Transition, Tx};
use hobel_icons as icons;

use crate::state::pages::Page;
use crate::state::{ConnectionStatus, KeyboardAddonTab, MainTab, State, VaultSection};
use crate::theme::{Palette, Ui};
use crate::views::ui::{icon_el, pad_edges, ts, vscroll, TOUCH};

/// Windows at least this wide get the rail and the session tabs.
const WIDE_FROM: f32 = 720.0;
const BOTTOM_NAV_H: f32 = 64.0;
/// Session strip and key bar at the bottom of a phone's terminal.
const PHONE_TERMINAL_BARS_H: f32 = 56.0;
const RAIL_W: f32 = 84.0;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let wide = cx.window_size().0 >= WIDE_FROM;
    let ui = Ui::new(&s.vault.settings, wide, cx);
    let [safe_top, safe_right, safe_bottom, safe_left] = cx.safe_area();
    let keyboard = cx.keyboard_inset();
    let bottom_inset = safe_bottom.max(keyboard);

    let gate = super::lock::gate_screen(s, &ui);
    let locked = gate.is_some();
    let terminal = !locked && s.page().is_none() && s.active_session.is_some();
    let (content, bars) = match gate {
        Some(gate) => (gate, 0.0),
        None if wide => (wide_shell(s, cx, &ui), 0.0),
        None if terminal => (
            super::terminal_screen::phone_terminal_screen(s, cx, &ui),
            PHONE_TERMINAL_BARS_H,
        ),
        None => (phone_shell(s, &ui), 0.0),
    };
    // The bar's surface reaches the screen's edge; it makes way for the soft keyboard.
    let nav = !locked && !wide && !terminal && s.page().is_none() && keyboard <= 0.0;
    let (content, bars) = if nav {
        (content.child(bottom_nav(s, safe_bottom, &ui)), BOTTOM_NAV_H)
    } else {
        (content, bars)
    };

    let mut root = pad_edges(
        col().key("root-shell").w_full().h_full(),
        safe_top,
        safe_right,
        if nav { 0.0 } else { bottom_inset },
        safe_left,
    )
    .fill(if locked {
        ui.bg
    } else if wide || terminal {
        ui.nav_bg
    } else {
        ui.bg
    })
    .child(content);
    if !locked
        && let Some(modal) = super::modals::active_modal(s, &ui)
    {
        root = root.child(modal.pb(16.0 + keyboard));
    }
    let leaves_terminal = cfg!(target_os = "android") || !terminal || s.overlay.is_open();
    if !locked && s.can_go_back() && leaves_terminal {
        root = root.on_escape(|s: &mut State, tx| s.go_back(tx));
    }
    super::overlays::mount(s, &ui, cx);
    let mut window = el().key("window").w_full().h_full().child(root);
    if let Some(notices) = super::overlays::notices(s, bottom_inset + bars, &ui) {
        window = window.child(notices);
    }
    window
}

fn tab_screen(s: &State, ui: &Ui) -> El {
    match s.main_tab {
        MainTab::Vault => super::vault::vault_screen(s, ui),
        MainTab::Connections => super::connections::connections_screen(s, ui),
        MainTab::Sftp => super::sftp::sftp_screen(s, ui),
        MainTab::Settings => super::settings::settings_screen(s, ui),
    }
}

fn page_screen(s: &State, page: Page, ui: &Ui) -> El {
    match page {
        Page::HostEditor | Page::GroupEditor | Page::Discovery => super::vault::page(s, page, ui),
        Page::KeyDetail(_) | Page::KeyEditor | Page::LoginEditor(_) | Page::KnownHosts => {
            super::keychain::page(s, page, ui)
        }
        Page::SnippetEditor => super::snippets::page(s, page, ui),
        Page::ForwardEditor => super::forwarding::page(s, page, ui),
        Page::LogDetail(_) => super::logs::page(s, page, ui),
        Page::FilePreview | Page::Transfers => super::sftp::page(s, page, ui),
        Page::Settings(_) => super::settings::page(s, page, ui),
        Page::ImportWizard => super::import_wizard::import_wizard_screen(s, ui),
    }
}

/// The open page or the current tab. A page slides in from the right.
fn main_content(s: &State, ui: &Ui) -> El {
    let (key, screen, enter) = match s.page() {
        Some(page) => (
            format!("page/{page:?}"),
            page_screen(s, page, ui),
            Transition::offset(28.0, 0.0),
        ),
        None => (
            format!("tab/{:?}", s.main_tab),
            tab_screen(s, ui),
            Transition::opacity(),
        ),
    };
    el().w_full().grow(1.0).min_h(0.0).clip_soft(0.0).child(
        el().key(key)
            .w_full()
            .h_full()
            .min_h(0.0)
            .transition(enter)
            .child(screen),
    )
}

fn phone_shell(s: &State, ui: &Ui) -> El {
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .children(super::modals::update_banner(s, ui))
        .child(main_content(s, ui))
}

struct NavItem {
    key: &'static str,
    label: &'static str,
    icon: &'static Icon,
    active: bool,
    count: usize,
}

fn nav_item(item: &NavItem, ui: &Ui) -> El {
    let ink = if item.active { ui.text } else { ui.text_muted };
    let mut pill = el()
        .w(56.0)
        .h(30.0)
        .radius(15.0)
        .center()
        .child(icon_el(item.icon, 21.0, if item.active { ui.accent } else { ui.text_muted }));
    if item.active {
        pill = pill.fill(ui.nav_pill);
    }
    if item.count > 0 {
        pill = pill.child(
            el().absolute(34.0, -3.0)
                .min_w(17.0)
                .h(17.0)
                .px(4.0)
                .radius(9.0)
                .fill(ui.accent_fill)
                .center()
                .a11y_hidden()
                .child(text(item.count.to_string()).font(ts(10.5, 700.0)).color(ui.accent_text)),
        );
    }
    let label = match item.count {
        0 => item.label.to_owned(),
        n => format!("{}, {n} open", item.label),
    };
    col()
        .key(item.key)
        .center()
        .gap(3.0)
        .label(label)
        .role("tab")
        .checked(item.active)
        .hover_fill(ui.hover)
        .press_fill(ui.surface_pressed)
        .focus_ring(2.0, -3.0, ui.accent)
        .focusable(true)
        .press_on_return()
        .cursor(hobel::Cursor::Pointer)
        .child(pill)
        .child(
            text(item.label)
                .font(ts(11.5, if item.active { 700.0 } else { 500.0 }))
                .color(ink)
                .a11y_hidden(),
        )
}

fn bottom_nav(s: &State, safe_bottom: f32, ui: &Ui) -> El {
    let on_connections = matches!(s.main_tab, MainTab::Connections | MainTab::Sftp);
    let items = [
        (MainTab::Vault, "bottom-tab/Vaults", "Vaults", &icons::SERVER, s.main_tab == MainTab::Vault, 0),
        (
            MainTab::Connections,
            "bottom-tab/Connections",
            "Connections",
            &icons::TERMINAL,
            on_connections,
            s.open_connections(),
        ),
        (
            MainTab::Settings,
            "bottom-tab/Settings",
            "Settings",
            &icons::SETTINGS,
            s.main_tab == MainTab::Settings,
            0,
        ),
    ];
    let mut bar = row()
        .key("bottom-nav-bar")
        .w_full()
        .h(BOTTOM_NAV_H + safe_bottom)
        .pb(safe_bottom)
        .shrink()
        .fill(ui.nav_bg)
        .items_stretch();
    for (tab, key, label, icon, active, count) in items {
        bar = bar.child(
            nav_item(&NavItem { key, label, icon, active, count }, ui)
                .grow(1.0)
                .on_press_tx(move |s: &mut State, tx: &mut Tx| s.leaving(tx, move |s, _| s.go_to_tab(tab))),
        );
    }
    bar
}

fn wide_shell(s: &State, cx: &mut Cx<State>, ui: &Ui) -> El {
    let mut shell = col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .children((!ui.tight).then(|| session_tabs(s, ui)))
        .children(super::modals::update_banner(s, ui).filter(|_| !ui.tight));
    if s.page().is_none() && s.active_session.is_some() {
        shell = shell.child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(super::terminal_screen::tablet_terminal_screen(s, cx, ui)),
        );
    } else {
        shell = shell.child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .fill(ui.bg)
                .child(rail(s, ui))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .h_full()
                        .min_h(0.0)
                        .child(main_content(s, ui)),
                ),
        );
    }
    shell
}

fn bar_button(key: &'static str, icon: &'static Icon, label: &'static str, on: bool, p: &Palette) -> El {
    el().key(key)
        .size(TOUCH, TOUCH)
        .shrink()
        .radius(10.0)
        .center()
        .label(label)
        .help(label)
        .fill(if on { p.accent_soft } else { p.nav_bg })
        .hover_fill(if on { p.shaded(p.accent_soft, 0.06) } else { p.surface_elevated })
        .press_fill(p.surface_pressed)
        .focus_ring(2.0, -2.0, p.accent)
        .focusable(true)
        .press_on_return()
        .cursor(hobel::Cursor::Pointer)
        .child(icon_el(icon, 20.0, if on { p.accent } else { p.text }))
}

/// Glyph and colour of a session's state, used wherever sessions are listed.
pub fn status_mark(status: ConnectionStatus, size: f32, p: &Palette) -> El {
    let (glyph, color) = match status {
        ConnectionStatus::Connected => (&icons::CHECK_CIRCLE_2, p.success),
        ConnectionStatus::Connecting => (&icons::LOADER_2, p.warning),
        ConnectionStatus::Closed => (&icons::UNLINK, p.text_muted),
        ConnectionStatus::Error => (&icons::ALERT_CIRCLE, p.danger),
    };
    icon_el(glyph, size, color)
}

/// Top bar of wide windows: the vault, one tab per terminal, tools.
fn session_tabs(s: &State, ui: &Ui) -> El {
    let in_app = s.active_session.is_none() || s.page().is_some();
    let ink = |on: bool| if on { ui.text } else { ui.text_muted };
    let mut tabs = row()
        .key("session-tabs")
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .items_center()
        .scroll_x();
    for sess in &s.sessions {
        let id = sess.id;
        let active = !in_app && s.active_session == Some(id);
        tabs = tabs.child(
            row()
                .key(format!("ttab/{id}"))
                .shrink()
                .h(TOUCH)
                .max_w(240.0)
                .pl(12.0)
                .gap(8.0)
                .radius(10.0)
                .items_center()
                .fill(if active { ui.accent_soft } else { ui.nav_bg })
                .hover_fill(if active { ui.shaded(ui.accent_soft, 0.06) } else { ui.surface_elevated })
                .focus_ring(2.0, -2.0, ui.accent)
                .focusable(true)
                .press_on_return()
                .cursor(hobel::Cursor::Pointer)
                .role("tab")
                .checked(active)
                .label(sess.title.clone())
                .on_press_tx(move |s: &mut State, tx: &mut Tx| s.leaving(tx, move |s, _| s.show_session(id)))
                .child(status_mark(sess.status, 15.0, ui))
                .child(
                    text(sess.title.clone())
                        .font(ts(13.5, if active { 600.0 } else { 500.0 }))
                        .color(ink(active))
                        .truncate(),
                )
                .child(
                    el().key(format!("ttab-close/{id}"))
                        .size(TOUCH, TOUCH)
                        .shrink()
                        .radius(8.0)
                        .center()
                        .label(format!("Close {}", sess.title))
                        .hover_fill(ui.surface_pressed)
                        .focus_ring(2.0, -4.0, ui.accent)
                        .focusable(true)
                        .press_on_return()
                        .on_press(move |s: &mut State| s.ask_close_session(id))
                        .child(icon_el(&icons::X, 15.0, ui.text_muted)),
                ),
        );
    }
    let mut bar = row()
        .key("tablet-top-tabs")
        .w_full()
        .h(52.0)
        .shrink()
        .px(10.0)
        .gap(6.0)
        .items_center()
        .fill(ui.nav_bg)
        .child(
            row()
                .key("ttab-vault")
                .shrink()
                .h(TOUCH)
                .px(16.0)
                .gap(8.0)
                .radius(10.0)
                .items_center()
                .fill(if in_app { ui.surface_elevated } else { ui.nav_bg })
                .hover_fill(ui.surface_elevated)
                .focus_ring(2.0, -2.0, ui.accent)
                .focusable(true)
                .press_on_return()
                .cursor(hobel::Cursor::Pointer)
                .role("tab")
                .checked(in_app)
                .label("Vaults")
                .on_press(|s: &mut State| s.active_session = None)
                .child(icon_el(&icons::SERVER, 17.0, ink(in_app)))
                .child(text("Vaults").font(ts(13.5, 600.0)).color(ink(in_app))),
        )
        .child(tabs);
    if !in_app
        && let Some(sess) = s.active_session_ref()
    {
        let open = sess.addon != KeyboardAddonTab::None;
        bar = bar.child(
            bar_button("ttab-sidebar-toggle", &icons::PANEL_RIGHT, "Terminal tools", open, ui).on_press(
                |s: &mut State| {
                    if let Some(sess) = s.active_session_mut() {
                        sess.addon = match sess.addon {
                            KeyboardAddonTab::None => KeyboardAddonTab::Keys,
                            _ => KeyboardAddonTab::None,
                        };
                    }
                },
            ),
        );
    }
    bar.child(
        bar_button("ttab-search", &icons::SEARCH, "Search everything", false, ui).on_press(State::open_palette),
    )
    .child(
        bar_button("ttab-new", &icons::PLUS, "Connect to a host", false, ui)
            .on_press(State::open_host_palette),
    )
}

fn rail(s: &State, ui: &Ui) -> El {
    let section = |v| s.main_tab == MainTab::Vault && s.vault_section == v;
    let sections = [
        (VaultSection::Hosts, "rail/Hosts", "Hosts", &icons::SERVER),
        (VaultSection::Keychain, "rail/Keychain", "Keychain", &icons::KEY),
        (VaultSection::PortForwards, "rail/Forwards", "Forwards", &icons::ARROW_UP_DOWN),
        (VaultSection::Snippets, "rail/Snippets", "Snippets", &icons::CODE),
        (VaultSection::Logs, "rail/Logs", "Logs", &icons::HISTORY),
    ];
    let tabs = [
        (MainTab::Connections, "rail/Connections", "Connect", &icons::TERMINAL, s.open_connections()),
        (MainTab::Sftp, "rail/SFTP", "Files", &icons::FOLDER, 0),
        (MainTab::Settings, "rail/Settings", "Settings", &icons::SETTINGS, 0),
    ];
    let mut rail = vscroll(col().key("tablet-rail").w(RAIL_W).shrink().h_full().fill(ui.nav_bg))
        .py(10.0)
        .gap(4.0)
        .items_center();
    let slot = |e: El| e.w(RAIL_W - 12.0).h(58.0).shrink().radius(12.0);
    for (v, key, label, icon) in sections {
        let item = NavItem { key, label, icon, active: section(v), count: 0 };
        rail = rail.child(slot(nav_item(&item, ui)).on_press_tx(move |s: &mut State, tx: &mut Tx| s.leaving(tx, move |s, _| s.go_to_section(v))));
    }
    for (tab, key, label, icon, count) in tabs {
        let item = NavItem { key, label, icon, active: s.main_tab == tab, count };
        rail = rail.child(slot(nav_item(&item, ui)).on_press_tx(move |s: &mut State, tx: &mut Tx| s.leaving(tx, move |s, _| s.go_to_tab(tab))));
    }
    rail
}
