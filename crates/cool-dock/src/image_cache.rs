use gpui_kit::{App, Context, RenderImage};
use std::sync::Arc;

pub const ICON_PX: u32 = 32;

pub struct ImageCache;

impl ImageCache {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self
    }

    pub fn shell_icon(&mut self, _parsing: &str, _px: u32, _cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        None
    }

    pub fn icon(&mut self, _parent: &std::path::Path, _entry: &rf_core::Entry, _cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        None
    }
}

pub fn clear_for_pack_change(_cx: &mut App) {}
