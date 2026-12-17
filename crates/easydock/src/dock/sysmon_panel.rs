//! Hover-activated System Monitor flyout anchored below the Top-Center Pill:
//! displays live CPU, RAM, GPU VRAM, and Disk usage as smooth color-coded pie/ring gauges,
//! plus live System/GPU Temperature (°C) and Fan Speed pills.
//!
//! Uses a 100 ms Win32 pointer-bounds watcher while open (since GPUI's `on_hover(false)` does
//! not always fire when the pointer exits an unactivated `WS_POPUP` window onto the desktop),
//! guaranteeing the card hides cleanly and lets the Top Pill compact automatically.

use std::cell::RefCell;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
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
const CARD_H: f32 = 186.0;
const CLOSE_GRACE_MS: u64 = 240;
const CURSOR_WATCH_EVERY: Duration = Duration::from_millis(90);
const REFRESH_EVERY: Duration = Duration::from_secs(1);

struct SysMonHost {
    handle: Option<WindowHandle<SysMonView>>,
    hwnd: isize,
    mon: MonId,
    card_rect: Rect,
    shown: bool,
    last_inside_at: Instant,
    watch_task: Option<Task<()>>,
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
            mon: MonId::HOME,
            card_rect: Rect::new(0, 0, 0, 0),
            shown: false,
            last_inside_at: Instant::now(),
            watch_task: None,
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
        h.last_inside_at = Instant::now();
        show(mon, cx);
    }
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
    h.watch_task = None;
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

fn pointer_in_rect(px_x: i32, px_y: i32, r: Rect, pad_x: i32, pad_top: i32, pad_bottom: i32) -> bool {
    px_x >= r.left - pad_x && px_x <= r.right + pad_x && px_y >= r.top - pad_top && px_y <= r.bottom + pad_bottom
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
    {
        let st = host_mut(cx);
        st.shown = true;
        st.mon = mon;
        st.card_rect = target;
        st.last_inside_at = Instant::now();
    }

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
        // 90 ms Win32 cursor watcher: closes the flyout reliably when the pointer leaves both the Top Pill and the card.
        let watch = cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(CURSOR_WATCH_EVERY).await;
                let keep = cx.update(|cx| {
                    let Some((shown, mon, card_rect, last_inside)) =
                        cx.try_global::<SysMonHost>().map(|s| (s.shown, s.mon, s.card_rect, s.last_inside_at))
                    else {
                        return false;
                    };
                    if !shown {
                        return false;
                    }
                    let pill_rect = host::visible_glass_rect_on(mon, Kind::Right, cx);
                    let inside = geo::cursor().is_some_and(|(px_x, px_y)| {
                        let in_card = pointer_in_rect(px_x, px_y, card_rect, 12, 18, 12);
                        let in_pill = pill_rect.is_some_and(|pr| pointer_in_rect(px_x, px_y, pr, 12, 12, 18));
                        in_card || in_pill
                    });
                    if inside {
                        host_mut(cx).last_inside_at = Instant::now();
                        true
                    } else if last_inside.elapsed() >= Duration::from_millis(CLOSE_GRACE_MS) {
                        hide(cx);
                        false
                    } else {
                        true
                    }
                });
                if !keep {
                    break;
                }
            }
        });
        host_mut(cx).watch_task = Some(watch);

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
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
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
        let chip_bg: Hsla = if dark { rgba(0xFFFFFF12).into() } else { rgba(0x0000000E).into() };
        let fg = pal.text().hsla();

        let s = self.snap;
        let peak = s.peak_pct();
        let badge_rgb = sysmon::usage_color_rgb(peak);
        let mut badge_bg: Hsla = rgb(badge_rgb).into();
        badge_bg.a = 0.20;
        let badge_fg: Hsla = rgb(badge_rgb).into();

        let (temp_text, temp_color): (String, Hsla) = match s.temp_c {
            Some(c) => (format!("{:.0}°C", c.round()), rgb(sysmon::temp_color_rgb(c)).into()),
            None => ("N/A".into(), Hsla { a: 0.65, ..fg }),
        };
        let (fan_text, fan_color): (String, Hsla) = match s.fan_pct {
            Some(pct) => (format!("{pct}%"), rgb(sysmon::usage_color_rgb(pct)).into()),
            None => ("Auto".into(), Hsla { a: 0.75, ..fg }),
        };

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
            .gap(px(9.0))
            .rounded(px(16.0))
            .bg(bg)
            .border_1()
            .border_color(border)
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
            .child(
                h_flex()
                    .w_full()
                    .gap(px(8.0))
                    .child(
                        h_flex()
                            .flex_1()
                            .h(px(26.0))
                            .px(px(10.0))
                            .rounded(px(8.0))
                            .bg(chip_bg)
                            .items_center()
                            .justify_between()
                            .child(
                                h_flex()
                                    .gap(px(5.0))
                                    .items_center()
                                    .child(Icon::new(L::Thermometer).size(px(13.0)).text_color(temp_color))
                                    .child(div().text_size(px(11.0)).text_color(Hsla { a: 0.78, ..fg }).child("Temp")),
                            )
                            .child(div().text_size(px(11.5)).font_weight(FontWeight::BOLD).text_color(temp_color).child(temp_text)),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .h(px(26.0))
                            .px(px(10.0))
                            .rounded(px(8.0))
                            .bg(chip_bg)
                            .items_center()
                            .justify_between()
                            .child(
                                h_flex()
                                    .gap(px(5.0))
                                    .items_center()
                                    .child(Icon::new(L::Wind).size(px(13.0)).text_color(fan_color))
                                    .child(div().text_size(px(11.0)).text_color(Hsla { a: 0.78, ..fg }).child("Fan")),
                            )
                            .child(div().text_size(px(11.5)).font_weight(FontWeight::BOLD).text_color(fan_color).child(fan_text)),
                    ),
            )
    }
}
