use gpui_kit::{App, WindowId};

pub fn refresh_dock_windows(_cx: &mut App) {}
pub fn layout_changed(_cx: &mut App) {}
pub fn on_settings(_cx: &mut App) {}
pub fn stop(_cx: &mut App) {}
pub fn shell_changed(_cx: &mut App) {}
pub fn only_these_left(_open: &[WindowId], _mine: &[WindowId], _extra: &[WindowId]) -> bool {
    true
}
pub fn window_ids(_cx: &App) -> Vec<WindowId> {
    Vec::new()
}
