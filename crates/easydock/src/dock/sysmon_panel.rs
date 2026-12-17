//! Hover-activated System Monitor flyout anchored below the Top-Center Pill:
//! displays live CPU, RAM, GPU VRAM, and Disk usage as smooth color-coded pie/ring gauges.
//!
//! Lazily creates a single never-activated glass popup window on first hover and stops
//! its 1-second telemetry sampler immediately when hidden (0% CPU when closed).

use std::cell::RefCell;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use rf_win::dock::island;
use rf_win::dock::layout::Rect;
use rf_win::dock::panel as geo;
use rf_win::dock::sysmon::{self, Sampler, Snapshot};

use super::backdrop::IslandGlass;
use super::host::{self, Kind, MonId};
use super::popup_win;
use crate::glass_watch::PopupGlass;

const CARD_W: f32 = 340.0;
const CARD_H: f32 = 154.0;
const CLOSE_GRACE_MS: u64 = 260;
const REFRESH_EVERY: Duration = Duration::from_secs(1);

struct SysMonHost {
    handle: Option<WindowHandle<SysMonView>>,
    hwnd: isize,
    shown: bool,
    hovered_trigger: bool,
    hovered_card: bool,
    close_gen: u64,
    poll_task: Option<Task<()>>,
    sampler: Sampler,
    snap: Snapshot,
}

impl Global for SysMonHost {}

fn host_mut(cx: &mut App) -> &mut SysMonHost {
    if !cx.has_global::<SysMonHost>() {
        cx.set_global(SysMonHost {
            handle: None,
            hwnd: 0,
            shown: false,
            hovered_trigger: false,
            hovered_card: false,
            close_gen: 0,
            poll_task: None,
            sampler: Sampler::new(),
            snap: Snapshot::default(),
        });
    }
    cx.global_mut::<SysMonHost>()
}

pub fn is_shown(cx: &App) -> bool {
    cx.try_global::<SysMonHost>().is_some_and(|h| h.shown)
}

pub fn hover_trigger(mon: MonId, on: bool, cx: &mut App) {
    if on {
        let h = host_mut(cx);
        h.hovered_trigger = true;
        h.close_gen = h.close_gen.wrapping_add(1);
        show(mon, cx);
    } else {
        let h = host_mut(cx);
        h.hovered_trigger = false;
        schedule_hide(cx);
    }
}

fn hover_card(on: bool, cx: &mut App) {
    let h = host_mut(cx);
    h.hovered_card = on;
    if on {
        h.close_gen = h.close_gen.wrapping_add(1);
    } else {
        schedule_hide(cx);
    }
}

fn schedule_hide(cx: &mut App) {
    let close_gen = {
        let h = host_mut(cx);
        if h.hovered_trigger || h.hovered_card || !h.shown {
            return;
        }
        h.close_gen = h.close_gen.wrapping_add(1);
        h.close_gen
    };
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(CLOSE_GRACE_MS)).await;
        let _ = cx.update(|cx| {
            let should_hide = cx.try_global::<SysMonHost>().is_some_and(|h| h.close_gen == close_gen && !h.hovered_trigger && !h.hovered_card);
            if should_hide {
                hide(cx);
            }
        });
    })
    .detach();
}

pub fn hide(cx: &mut App) {
    let Some(h) = cx.try_global::<SysMonHost>() else { return };
    if !h.shown {
        return;
    }
    let hwnd = h.hwnd;
    let handle = h.handle;
    let h = host_mut(cx);
    h.shown = false;
    h.hovered_trigger = false;
    h.hovered_card = false;
    h.poll_task = None;
    if let Some(handle) = handle {
        let _ = handle.update(cx, |v, _, _| {
            v.glass = None;
        });
    }
    if hwnd != 0 {
        host::on_message_loop(cx, move || {
            geo::hide(hwnd);
        });
    }
}

fn show(mon: MonId, cx: &mut App) {
    let Some(glass_rect) = host::visible_glass_rect_on(mon, Kind::Right, cx) else { return };
    let Some((scale, work)) = host::home_work(cx) else { return };
    let island_glass = host::island_glass(Kind::Right, cx).unwrap_or_else(|| Rc::new(RefCell::new(IslandGlass::new())));

    let snap = host_mut(cx).sampler.sample();
    host_mut(cx).snap = snap;

    let w_px = (CARD_W * scale).round() as i32;
    let h_px = (CARD_H * scale).round() as i32;
    let gap = (8.0 * scale).round() as i32;
    let center_x = glass_rect.left + glass_rect.width() / 2;
    let left = (center_x - w_px / 2).clamp(work.left + gap, (work.right - gap - w_px).max(work.left));
    let top = (glass_rect.bottom + gap).min((work.bottom - gap - h_px).max(work.top));
    let target = Rect::from_xywh(left, top, w_px.max(1), h_px.max(1));

    let existing = host_mut(cx).handle;
    let handle = match existing {
        Some(h) => h,
        None => {
            let display = cx.primary_display().map(|d| d.id());
            let ig = island_glass.clone();
            let Some(h) = popup_win::open_hidden(
                (CARD_W, CARD_H),
                display,
                target,
                scale,
                hide,
                move |window, _cx| {
                    let hwnd = crate::look::window::hwnd_of(window);
                    let _ = island::make_popup(hwnd);
                    SysMonView {
                        hwnd,
                        glass: None,
                        island: ig,
                        snap,
                    }
                },
                cx,
            ) else {
                return;
            };
            let hwnd = h.update(cx, |v, _, _| v.hwnd).unwrap_or(0);
            let st = host_mut(cx);
            st.handle = Some(h);
            st.hwnd = hwnd;
            h
        }
    };

    let hwnd = host_mut(cx).hwnd;
    let was_shown = host_mut(cx).shown;
    host_mut(cx).shown = true;

    let _ = handle.update(cx, |v, _, cx| {
        v.snap = snap;
        v.island = island_glass;
        if !was_shown && v.hwnd != 0 {
            v.glass = Some(PopupGlass::start_dock_panel(v.hwnd, v.island.borrow().dark()));
        }
        cx.notify();
    });

    if hwnd != 0 {
        host::on_message_loop(cx, move || {
            island::place(hwnd, target);
            island::set_visible(hwnd, true);
            island::raise(hwnd);
        });
    }

    if !was_shown {
        let task = cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(REFRESH_EVERY).await;
                let keep = cx.update(|cx| {
                    let Some(st) = cx.try_global::<SysMonHost>() else { return false };
                    if !st.shown {
                        return false;
                    }
                    let handle = st.handle;
                    let next_snap = host_mut(cx).sampler.sample();
                    host_mut(cx).snap = next_snap;
                    if let Some(h) = handle {
                        let _ = h.update(cx, |v, _, cx| {
                            v.snap = next_snap;
                            cx.notify();
                        });
                    }
                    true
                });
                if !keep {
                    break;
                }
            }
        });
        host_mut(cx).poll_task = Some(task);
    }
}

struct SysMonView {
    hwnd: isize,
    glass: Option<PopupGlass>,
    island: Rc<RefCell<IslandGlass>>,
    snap: Snapshot,
}

fn pie_ring(pct: u8, color_rgb: u32, track_rgba: Hsla, text_color: Hsla, label: &'static str, detail: String) -> impl IntoElement {
    let frac = (f32::from(pct.min(100)) / 100.0).clamp(0.0, 1.0);
    let ring_color: Hsla = rgb(color_rgb).into();
    let ring_size = 54.0_f32;

    let ring = div()
        .relative()
        .w(px(ring_size))
        .h(px(ring_size))
        .child(
            canvas(
                move |_bounds, _window, _cx| {},
                move |bounds, _, window, _cx| {
                    let cx_p = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
                    let cy_p = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
                    let outer_r = (f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.5) - 2.0;
                    let stroke = 5.5_f32;
                    let mid_r = (outer_r - stroke * 0.5).max(4.0);

                    // Background track ring (36-segment smooth loop)
                    let mut track = PathBuilder::stroke(px(stroke));
                    let segs = 36usize;
                    for i in 0..=segs {
                        let a = -FRAC_PI_2 + TAU * (i as f32 / segs as f32);
                        let pt = point(px(cx_p + mid_r * a.cos()), px(cy_p + mid_r * a.sin()));
                        if i == 0 {
                            track.move_to(pt);
                        } else {
                            track.line_to(pt);
                        }
                    }
                    if let Ok(path) = track.build() {
                        window.paint_path(path, track_rgba);
                    }

                    // Active colored pie/donut arc proportional to usage %
                    if frac > 0.005 {
                        let arc_segs = ((frac * 40.0).ceil() as usize).max(2);
                        let mut arc = PathBuilder::stroke(px(stroke));
                        for i in 0..=arc_segs {
                            let a = -FRAC_PI_2 + TAU * frac * (i as f32 / arc_segs as f32);
                            let pt = point(px(cx_p + mid_r * a.cos()), px(cy_p + mid_r * a.sin()));
                            if i == 0 {
                                arc.move_to(pt);
                            } else {
                                arc.line_to(pt);
                            }
                        }
                        if let Ok(path) = arc.build() {
                            window.paint_path(path, ring_color);
                        }
                    }
                },
            )
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.5))
                .font_weight(FontWeight::BOLD)
                .text_color(text_color)
                .child(format!("{pct}%")),
        );

    v_flex()
        .flex_1()
        .items_center()
        .gap(px(4.0))
        .child(ring)
        .child(div().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(text_color).child(label))
        .child(div().text_size(px(10.0)).text_color(Hsla { a: 0.70, ..text_color }).child(detail))
}

impl Render for SysMonView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (pal, _) = host::frame_palette(&self.island, window);
        let fallback = self.glass.as_ref().is_none_or(|g| g.fallback());
        let dark = pal.mix < 0.5;
        let bg: Hsla = if fallback {
            pal.fallback_fill().hsla()
        } else if dark {
            rgba(0x121418C8).into()
        } else {
            rgba(0xF8FAFCC8).into()
        };
        let border: Hsla = if dark { rgba(0xFFFFFF26).into() } else { rgba(0x0000001E).into() };
        let track: Hsla = if dark { rgba(0xFFFFFF1F).into() } else { rgba(0x0000001A).into() };
        let fg = pal.text().hsla();

        let s = self.snap;
        let peak = s.peak_pct();
        let badge_rgb = sysmon::usage_color_rgb(peak);
        let mut badge_bg: Hsla = rgb(badge_rgb).into();
        badge_bg.a = 0.20;
        let badge_fg: Hsla = rgb(badge_rgb).into();

        let ram_detail = if s.ram_total_gb > 0.0 {
            format!("{:.1}/{:.0}G", s.ram_used_gb, s.ram_total_gb)
        } else {
            "RAM".into()
        };
        let gpu_detail = if s.gpu_total_gb > 0.0 {
            format!("{:.1}/{:.0}G", s.gpu_used_gb, s.gpu_total_gb)
        } else {
            "VRAM".into()
        };
        let disk_detail = if s.disk_total_gb > 0.0 {
            format!("{:.0}/{:.0}G", s.disk_used_gb, s.disk_total_gb)
        } else {
            "C:".into()
        };

        v_flex()
            .id("sysmon-hover-card")
            .size_full()
            .p(px(12.0))
            .gap(px(10.0))
            .rounded(px(16.0))
            .bg(bg)
            .border_1()
            .border_color(border)
            .on_hover(cx.listener(|_, on: &bool, _, cx| hover_card(*on, cx)))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .gap(px(6.0))
                            .items_center()
                            .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(badge_fg))
                            .child(div().text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(fg).child("System Monitor")),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded_full()
                            .bg(badge_bg)
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(badge_fg)
                            .child(sysmon::usage_level_label(peak)),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_1()
                    .items_center()
                    .gap(px(4.0))
                    .child(pie_ring(s.cpu_pct, sysmon::usage_color_rgb(s.cpu_pct), track, fg, "CPU", sysmon::usage_level_label(s.cpu_pct).into()))
                    .child(pie_ring(s.ram_pct, sysmon::usage_color_rgb(s.ram_pct), track, fg, "RAM", ram_detail))
                    .child(pie_ring(s.gpu_pct, sysmon::usage_color_rgb(s.gpu_pct), track, fg, "GPU", gpu_detail))
                    .child(pie_ring(s.disk_pct, sysmon::usage_color_rgb(s.disk_pct), track, fg, "Disk", disk_detail)),
            )
    }
}
