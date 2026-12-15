pub mod calc;
pub mod dock;
pub mod dock_page;
pub mod fluent_menu;
pub mod glass;
pub mod glass_watch;
pub mod i18n;
pub mod i18n_en;
pub mod image_cache;
pub mod liquid;
pub mod prompt;
pub mod look {
    pub mod window;
    pub mod config {
        #[derive(Clone, Default)]
        pub struct LookSettings;
    }
    #[derive(Clone, Default)]
    pub struct ShowOpts;
    pub mod ipc {
        pub enum Msg {
            Show(std::path::PathBuf, super::ShowOpts),
            Reload,
        }
        pub fn send(_msg: Msg, _start: bool) {}
    }
}
pub mod quick_search;
pub mod run_names;
pub mod seasonal;
pub mod select_box;
pub mod settings;
pub mod settings_app;
pub mod settings_merge;
pub mod settings_nav;
pub mod settings_rows;
pub mod settings_view;
pub mod shell;
pub mod shellless;
pub mod text_menu;
pub mod theme;

// Lightweight stubs for rustyfiles-only subsystems referenced by dock/shell/settings code.
pub mod addons {
    pub fn program(_name: &str) -> Option<std::path::PathBuf> {
        None
    }
}

pub mod background {
    use std::sync::atomic::AtomicBool;
    pub static DIRECTLOOK_PROCESS: AtomicBool = AtomicBool::new(false);
    pub static DOCK_PROCESS: AtomicBool = AtomicBool::new(true);
    pub fn side_process() -> bool {
        false
    }
    pub fn sync_tray(_: bool) {}
    pub fn sync_explorer_catch(_: bool) {}
}

pub mod search_pipe {
    use std::path::PathBuf;
    pub const START_ARG: &str = "--no-window";

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Request {
        pub id: u64,
        pub query: String,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Index {
        Ready,
        Building,
        Off,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Hit {
        pub score: i32,
        pub dir: bool,
        pub path: PathBuf,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Reply {
        pub id: u64,
        pub index: Index,
        pub hits: Vec<Hit>,
    }

    pub fn next_id() -> u64 {
        1
    }
    pub fn ask(_req: &Request) -> bool {
        false
    }
    pub fn ask_quit() -> bool {
        false
    }
    pub fn main_is_running() -> bool {
        false
    }
    pub fn is_reply(_line: &str) -> bool {
        false
    }
    pub fn decode_reply(_line: &str) -> Option<Reply> {
        None
    }
}

pub mod actions {
    pub const DIALOG_CTX: &str = "Dialog";
    #[derive(Clone, PartialEq, gpui_kit::Action)]
    pub struct DialogNext;
    #[derive(Clone, PartialEq, gpui_kit::Action)]
    pub struct DialogPrev;
}

pub mod hover_tip {
    pub fn dismiss(_cx: &mut gpui_kit::App) {}
}

pub mod snip {
    pub fn start(_cx: &mut gpui_kit::App) {}
    pub fn start_after(_delay: std::time::Duration, _cx: &mut gpui_kit::App) {}
    pub fn stop(_cx: &mut gpui_kit::App) {}
}

pub mod installer {
    pub const APP_ID: &str = "com.cooldock.app";
}

pub mod quick_commands {
    pub type QuickCommand = serde_json::Value;
    pub fn defaults() -> Vec<QuickCommand> {
        Vec::new()
    }
}

pub mod aliases {
    pub fn set(_aliases: std::collections::BTreeMap<String, std::path::PathBuf>) {}
}

pub mod themes {
    pub fn set(_folder: &str) {}
    pub fn apply(_p: &mut crate::theme::Palette) {}
}

pub mod places {
    pub static RECENT_ARRIVALS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    pub fn set_custom_places(_places: Vec<String>) {}
}

pub mod icon_theme {
    pub fn prewarm_known_folders() {}
    pub fn prewarm(_pack: &str) {}
    pub fn clear_caches() {}
    pub fn refresh_packs() {}
}

pub mod picker {
    pub fn mirror_windows_apps(_apps: Vec<String>) {}
}

pub mod state_api {
    pub fn apply(_on: bool, _cx: &mut gpui_kit::App) {}
}

pub mod ferry {
    pub fn apply(_cx: &mut gpui_kit::App) {}
}

pub mod workspace {
    pub const SELECT_HERE_PREFIX: &str = "--select-here:";
    pub const WIN_E_ARG: &str = "--win-e";
    pub fn route_ipc(_msg: String, _cx: &mut gpui_kit::App) {}
    pub fn route_ipc_shown(_msg: String, _cx: &mut gpui_kit::App) {}
    pub fn can_restore_win_e_session(_prefs: &crate::settings::Settings) -> bool {
        false
    }
    pub fn has_browser_window(_cx: &gpui_kit::App) -> bool {
        false
    }
}

pub fn open_main_window_in_front(_loc: Option<()>, _cx: &mut gpui_kit::App) -> Option<rf_win::switcher::activate::Outcome> {
    None
}

pub mod icons {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Category {
        Folder,
        Image,
        Video,
        Audio,
        Archive,
        Code,
        Document,
        Spreadsheet,
        Pdf,
        Executable,
        Text,
        Other,
    }

    pub fn windows_theme_icon_glyph(_icon: gpui_kit::assets::IconName) -> Option<&'static str> {
        None
    }

    pub fn windows_theme_glyph(_glyph: &str, _size: gpui_kit::Pixels) -> gpui_kit::AnyElement {
        gpui_kit::IntoElement::into_any_element(gpui_kit::div())
    }

    pub fn type_label_of(is_dir: bool, ext: &str) -> String {
        if is_dir {
            crate::t!("Klasör").to_string()
        } else if ext.is_empty() {
            crate::t!("Dosya").to_string()
        } else {
            ext.to_uppercase()
        }
    }
}

pub(crate) fn log_drive_holders(letter: char) {
    let _ = std::thread::Builder::new().name("drive-holders".into()).spawn(move || {
        let held = rf_win::holders::own_handles_on(letter);
        if held.is_empty() {
            log::warn!("{letter}: none of cool-dock's own processes holds a file open on it: another program does");
        }
        for line in held {
            log::warn!("{letter}: held open by {line}");
        }
    });
}

pub fn run_dock() {
    if std::env::args().nth(1).as_deref() == Some(rf_win::inputlang::SETTINGS_ARG) {
        let rest: Vec<String> = std::env::args().skip(2).collect();
        std::process::exit(rf_win::inputlang::settings_helper_main(&rest));
    }
    if std::env::args().nth(1).as_deref() == Some(shell::probe::ARG) {
        std::process::exit(shell::probe::run());
    }
    if std::env::args().nth(1).as_deref() == Some("--beside-guard") {
        std::process::exit(rf_shellguard::run_beside_cli(std::env::args_os().skip(1)));
    }
    if std::env::args().nth(1).as_deref().is_some_and(|a| a == "--hub" || a == "--settings" || a.starts_with("--settings=")) {
        if rf_win::single_instance::send_to(settings_app::SETTINGS_APP, "focus") {
            return;
        }
        if let Ok(exe) = std::env::current_exe() {
            let hub_exe = exe.with_file_name("EasyDockHub.exe");
            if hub_exe.is_file() && std::process::Command::new(hub_exe).spawn().is_ok() {
                return;
            }
        }
        if rf_win::single_instance::send_to(dock::control::APP, "settings") {
            return;
        }
        run_settings_app();
        return;
    }

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    rf_win::window::set_app_id("com.easydock.app");
    rf_win::shell::suppress_critical_error_dialogs();
    rf_win::thumbs::keep_gdiplus_alive();

    let Some((_dock_guard, dock_messages)) = dock::acquire() else {
        return;
    };

    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        rf_win::shell::mark_ui_thread();
        gpui_kit::init(cx);
        rf_win::ui_watch::start("cool-dock");

        cx.set_global({
            let mut s = settings::Settings::load();
            s.dock_enabled = true;
            dock::parts::hold_on_as_shell(&mut s);
            s
        });

        rf_core::sort::set_turkish_collation(rf_win::encoding::user_locale_is_turkish());
        rf_core::sort::set_char_collator(rf_win::collate::compare_chars);
        if !rf_win::encoding::user_locale_is_turkish() {
            rf_core::textload::set_locale_hint(None);
        }

        settings::apply_component_theme(cx);
        settings::prewarm_icon_pack(cx);
        theme::follow_system_accent(cx);

        dock::run(Some(dock_messages), cx);
        cx.set_quit_mode(gpui_kit::QuitMode::Explicit);
    });
}

pub fn run_settings_app() {
    settings_app::run_settings_app();
}
