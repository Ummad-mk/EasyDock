//! EasyStats Menus — macOS iStat Menus + AlDente-inspired performance, sensor,
//! memory, and Lenovo Conservation/Bypass Charging dialog anchored below the Top-Center Pill.
//!
//! - Uses `PopupGlass::start_dock_panel` + full-window `dock_panel_fill` so its edges, corners,
//!   and frosted glass match Control Center, Calendar, and Notifications identically (no close `X`).
//! - 4 interactive views via the bottom iStat-style bar:
//!   1. CPU & GPU: stacked User/System history graph, per-core circular rings, Top 5 CPU processes,
//!      4 GPU rings, Load average, and Uptime.
//!   2. Memory: Pressure & multi-segment Memory rings, App/Wired/Cached/Free breakdown, Top 5 RAM
//!      processes, Swap, and Disk C:.
//!   3. Sensors: CPU/GPU/Fans top rings, Temperature list with mini ring gauges, Power, Voltage/Amperage,
//!      and Frequency readouts.
//!   4. Battery & Conservation: Interactive Lenovo Conservation Mode (80% Bypass Charging) & Rapid
//!      Charge toggles via `\\.\EnergyDrv`, charge bar with 80% limit marker, Power Flow card,
//!      Battery Health/Cycles/Voltage/Capacity, and Using Significant Energy processes.
//! - Zero CPU when closed (polling & click-outside tasks drop on hide).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_win::dock::island;
use rf_win::dock::layout::Rect;
use rf_win::dock::panel as geo;
use rf_win::dock::spring::Spring;
use rf_win::dock::sysmon::{self, ConservationState, Sampler, Snapshot};

use super::backdrop::IslandGlass;
use super::host::{self, Kind, MonId};
use super::popup_win;
use crate::glass_watch::{self, PopupGlass};

const CARD_W: f32 = 344.0;
const CARD_H: f32 = 548.0;
const HISTORY_LEN: usize = 48;
const CLICK_WATCH_EVERY: Duration = Duration::from_millis(45);
const REFRESH_EVERY: Duration = Duration::from_secs(1);

// Signature iStat Menus accent palette
const CYAN_RGB: u32 = 0x22D3EE;
const RED_RGB: u32 = 0xF43F5E;
const BLUE_RGB: u32 = 0x3B82F6;
const GREEN_RGB: u32 = 0x22C55E;
const AMBER_RGB: u32 = 0xF59E0B;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Cpu,
    Memory,
    Sensors,
    Battery,
}

struct AnimSpring {
    spring: Spring,
    value: f32,
    vel: f32,
    target: f32,
    last: Instant,
}

impl AnimSpring {
    fn new(duration_ms: f32, initial: f32) -> Self {
        Self {
            spring: Spring::smooth(duration_ms),
            value: initial,
            vel: 0.0,
            target: initial,
            last: Instant::now(),
        }
    }

    fn reset(&mut self, value: f32, target: f32) {
        self.value = value;
        self.vel = 0.0;
        self.target = target;
        self.last = Instant::now();
    }

    fn advance(&mut self, now: Instant) -> bool {
        let dt_ms = now.saturating_duration_since(self.last).as_secs_f32() * 1000.0;
        self.last = now;
        if dt_ms > 0.0 {
            let (e, v) = self.spring.at(self.value - self.target, self.vel, dt_ms.min(64.0));
            self.value = self.target + e;
            self.vel = v;
        }
        let settled = (self.value - self.target).abs() < 0.0015 && self.vel.abs() < 0.0005;
        if settled {
            self.value = self.target;
            self.vel = 0.0;
        }
        !settled
    }
}

struct SysMonHost {
    handle: Option<WindowHandle<SysMonView>>,
    hwnd: isize,
    mon: MonId,
    card_rect: Rect,
    shown: bool,
    watch_task: Option<Task<()>>,
    poll_task: Option<Task<()>>,
    sampler: Sampler,
    snap: Snapshot,
    cpu_history: VecDeque<(u8, u8)>,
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
            watch_task: None,
            poll_task: None,
            sampler: Sampler::new(),
            snap: Snapshot::default(),
            cpu_history: VecDeque::from(vec![(0u8, 0u8); HISTORY_LEN]),
        });
    }
    cx.global_mut::<SysMonHost>()
}

fn push_history(hist: &mut VecDeque<(u8, u8)>, user: u8, sys: u8) {
    if hist.len() >= HISTORY_LEN {
        hist.pop_front();
    }
    hist.push_back((user, sys));
}

pub fn is_shown(cx: &App) -> bool {
    cx.try_global::<SysMonHost>().is_some_and(|h| h.shown)
}

/// Click-to-open / click-to-close toggle for EasyStats Menus.
pub fn toggle(mon: MonId, cx: &mut App) {
    if is_shown(cx) {
        hide(cx);
    } else {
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
            v.glass_task = None;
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
    let history = {
        let st = host_mut(cx);
        st.snap = snap.clone();
        push_history(&mut st.cpu_history, snap.cpu_user_pct, snap.cpu_system_pct);
        st.cpu_history.clone()
    };

    let max_h = ((work.bottom - work.top) as f32 / scale - 24.0).max(360.0);
    let card_h = CARD_H.min(max_h);
    let w_px = (CARD_W * scale).round() as i32;
    let h_px = (card_h * scale).round() as i32;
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
            let init_snap = snap.clone();
            let init_hist = history.clone();
            let Some(h) = popup_win::open_hidden(
                (CARD_W, card_h),
                display,
                target,
                scale,
                hide,
                move |window, _cx| {
                    let hwnd = crate::look::window::hwnd_of(window);
                    let _ = island::make_popup(hwnd);
                    SysMonView::new(hwnd, ig, init_snap, init_hist)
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
    }

    let _ = handle.update(cx, |v, _, cx| {
        v.island = island_glass;
        v.snap = snap;
        v.cpu_history = history;
        if !was_shown && v.hwnd != 0 {
            v.open_spring.reset(0.0, 1.0);
            v.glass = Some(PopupGlass::start_dock_panel(v.hwnd, v.island.borrow().dark()));
            v.glass_task = Some(glass_watch::watch(cx, |v: &mut SysMonView| v.glass.as_mut()));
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
        let watch = cx.spawn(async move |cx| {
            let mut was_down = geo::any_button_down();
            loop {
                cx.background_executor().timer(CLICK_WATCH_EVERY).await;
                let keep = cx.update(|cx| {
                    let Some((shown, mon, card_rect)) =
                        cx.try_global::<SysMonHost>().map(|s| (s.shown, s.mon, s.card_rect))
                    else {
                        return false;
                    };
                    if !shown {
                        return false;
                    }
                    let down = geo::any_button_down();
                    let pill_rect = host::visible_glass_rect_on(mon, Kind::Right, cx).unwrap_or(card_rect);
                    let clicked_outside = geo::cursor()
                        .is_some_and(|cursor| geo::outside_click(was_down, down, cursor, card_rect, pill_rect));
                    was_down = down;
                    if clicked_outside {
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
                    let next_hist = {
                        let hm = host_mut(cx);
                        hm.snap = next_snap.clone();
                        push_history(&mut hm.cpu_history, next_snap.cpu_user_pct, next_snap.cpu_system_pct);
                        hm.cpu_history.clone()
                    };
                    if let Some(h) = handle {
                        let _ = h.update(cx, |v, _, cx| {
                            v.snap = next_snap;
                            v.cpu_history = next_hist;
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
    glass_task: Option<Task<()>>,
    island: Rc<RefCell<IslandGlass>>,
    snap: Snapshot,
    cpu_history: VecDeque<(u8, u8)>,
    tab: Tab,
    status_note: Option<String>,
    open_spring: AnimSpring,
}

impl SysMonView {
    fn new(hwnd: isize, island: Rc<RefCell<IslandGlass>>, snap: Snapshot, cpu_history: VecDeque<(u8, u8)>) -> Self {
        Self {
            hwnd,
            glass: None,
            glass_task: None,
            island,
            snap,
            cpu_history,
            tab: Tab::Cpu,
            status_note: None,
            open_spring: AnimSpring::new(220.0, 0.0),
        }
    }

    fn toggle_conservation(&mut self, cx: &mut Context<Self>) {
        let target = !self.snap.conservation.conservation_on;
        match sysmon::set_conservation(target) {
            Ok(next) => {
                self.snap.conservation = next;
                self.status_note = Some(if next.conservation_on {
                    "Conservation Mode enabled (~80% bypass limit)".into()
                } else {
                    "Conservation Mode disabled (full 100% charge)".into()
                });
            }
            Err(err) => {
                self.status_note = Some(err);
            }
        }
        cx.notify();
    }

    fn toggle_rapid_charge(&mut self, cx: &mut Context<Self>) {
        let target = !self.snap.conservation.rapid_charge_on;
        match sysmon::set_rapid_charge(target) {
            Ok(next) => {
                self.snap.conservation = next;
                self.status_note = Some(if next.rapid_charge_on {
                    "Rapid Charge enabled".into()
                } else {
                    "Rapid Charge disabled".into()
                });
            }
            Err(err) => {
                self.status_note = Some(err);
            }
        }
        cx.notify();
    }
}

// ---------------------------------------------------------------- Canvas primitives (rings & history bars)

fn paint_arc(window: &mut Window, cx_p: f32, cy_p: f32, r: f32, stroke: f32, start_frac: f32, span_frac: f32, color: Hsla) {
    if span_frac <= 0.002 {
        return;
    }
    let segs = ((span_frac * 48.0).ceil() as usize).max(3);
    let mut pb = PathBuilder::stroke(px(stroke));
    for i in 0..=segs {
        let a = -FRAC_PI_2 + TAU * (start_frac + span_frac * (i as f32 / segs as f32));
        let pt = point(px(cx_p + r * a.cos()), px(cy_p + r * a.sin()));
        if i == 0 {
            pb.move_to(pt);
        } else {
            pb.line_to(pt);
        }
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn ring_gauge(
    size: f32,
    stroke: f32,
    segments: Vec<(f32, u32)>,
    track: Hsla,
    center_top: String,
    center_sub: Option<String>,
    fg: Hsla,
    top_size: f32,
    sub_size: f32,
) -> impl IntoElement {
    div()
        .relative()
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .child(
            canvas(
                move |_, _, _| {},
                move |bounds, _, window, _| {
                    let cx_p = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
                    let cy_p = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
                    let r = (f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.5 - stroke * 0.5 - 1.5).max(3.0);
                    paint_arc(window, cx_p, cy_p, r, stroke, 0.0, 1.0, track);
                    let mut cursor = 0.0_f32;
                    for &(frac, col_rgb) in &segments {
                        let span = frac.clamp(0.0, 1.0 - cursor);
                        if span > 0.002 {
                            let col: Hsla = rgb(col_rgb).into();
                            paint_arc(window, cx_p, cy_p, r, stroke, cursor, span, col);
                            cursor += span;
                        }
                    }
                },
            )
            .size_full(),
        )
        .child(
            v_flex()
                .absolute()
                .inset_0()
                .items_center()
                .justify_center()
                .child(div().text_size(px(top_size)).font_weight(FontWeight::BOLD).text_color(fg).line_height(px(top_size + 2.0)).child(center_top))
                .when_some(center_sub, |d, sub| {
                    d.child(
                        div()
                            .text_size(px(sub_size))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(Hsla { a: 0.68, ..fg })
                            .line_height(px(sub_size + 2.0))
                            .child(sub),
                    )
                }),
        )
}

fn mini_ring(size: f32, stroke: f32, frac: f32, color_rgb: u32, track: Hsla) -> impl IntoElement {
    let frac = frac.clamp(0.0, 1.0);
    div()
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .child(
            canvas(
                move |_, _, _| {},
                move |bounds, _, window, _| {
                    let cx_p = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
                    let cy_p = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
                    let r = (f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.5 - stroke * 0.5 - 1.0).max(2.0);
                    paint_arc(window, cx_p, cy_p, r, stroke, 0.0, 1.0, track);
                    if frac > 0.005 {
                        let col: Hsla = rgb(color_rgb).into();
                        paint_arc(window, cx_p, cy_p, r, stroke, 0.0, frac, col);
                    }
                },
            )
            .size_full(),
        )
}

fn cpu_history_chart(history: Vec<(u8, u8)>, track: Hsla) -> impl IntoElement {
    let user_col: Hsla = rgb(CYAN_RGB).into();
    let sys_col: Hsla = rgb(RED_RGB).into();
    div()
        .w_full()
        .h(px(62.0))
        .rounded(px(6.0))
        .child(
            canvas(
                move |_, _, _| {},
                move |bounds, _, window, _| {
                    let w = f32::from(bounds.size.width);
                    let h = f32::from(bounds.size.height);
                    let x0 = f32::from(bounds.origin.x);
                    let y0 = f32::from(bounds.origin.y);
                    let n = history.len().max(1);
                    let slot = w / n as f32;
                    let bar_w = (slot - 1.5).max(2.0);

                    // Subtle baseline
                    window.paint_quad(fill(
                        Bounds::new(point(px(x0), px(y0 + h - 1.0)), size(px(w), px(1.0))),
                        track,
                    ));

                    for (i, &(u_pct, s_pct)) in history.iter().enumerate() {
                        let u_h = ((f32::from(u_pct.min(100)) / 100.0) * (h - 2.0)).max(0.0);
                        let s_h = ((f32::from(s_pct.min(100)) / 100.0) * (h - 2.0)).min((h - 2.0 - u_h).max(0.0));
                        let bx = x0 + i as f32 * slot;

                        if u_h > 0.5 {
                            window.paint_quad(fill(
                                Bounds::new(point(px(bx), px(y0 + h - u_h)), size(px(bar_w), px(u_h))),
                                user_col,
                            ));
                        }
                        if s_h > 0.5 {
                            window.paint_quad(fill(
                                Bounds::new(point(px(bx), px(y0 + h - u_h - s_h)), size(px(bar_w), px(s_h))),
                                sys_col,
                            ));
                        }
                        if u_h <= 0.5 && s_h <= 0.5 {
                            window.paint_quad(fill(
                                Bounds::new(point(px(bx), px(y0 + h - 2.0)), size(px(bar_w), px(2.0))),
                                track,
                            ));
                        }
                    }
                },
            )
            .size_full(),
        )
}

fn section_divider(sep: Hsla) -> impl IntoElement {
    div().w_full().h(px(1.0)).bg(sep).flex_shrink_0()
}

fn kv_row(label: impl Into<SharedString>, value: impl Into<SharedString>, fg: Hsla) -> impl IntoElement {
    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .child(div().text_size(px(11.0)).text_color(Hsla { a: 0.78, ..fg }).child(label.into()))
        .child(div().text_size(px(11.0)).font_weight(FontWeight::MEDIUM).text_color(fg).child(value.into()))
}

fn dot_kv_row(dot_rgb: u32, label: &'static str, value: String, fg: Hsla) -> impl IntoElement {
    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .child(
            h_flex()
                .gap(px(6.0))
                .items_center()
                .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(rgb(dot_rgb)).flex_shrink_0())
                .child(div().text_size(px(11.5)).text_color(Hsla { a: 0.85, ..fg }).child(label)),
        )
        .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(fg).child(value))
}

fn compact_core_rings(cores: &[u8]) -> Vec<u8> {
    if cores.is_empty() {
        return vec![0; 8];
    }
    if cores.len() <= 10 {
        return cores.to_vec();
    }
    // Group logical cores into 10 crisp rings so every core is represented cleanly.
    let mut out = Vec::with_capacity(10);
    let chunk = (cores.len() + 9) / 10;
    for group in cores.chunks(chunk) {
        let sum: u32 = group.iter().map(|&v| u32::from(v)).sum();
        out.push((sum / group.len() as u32) as u8);
    }
    out
}

// ---------------------------------------------------------------- Tab Views

fn render_cpu_tab(s: &Snapshot, hist: &VecDeque<(u8, u8)>, fg: Hsla, track: Hsla, sep: Hsla) -> AnyElement {
    let cpu_right = match (s.cpu_ghz, s.cpu_temp_c) {
        (Some(g), Some(t)) => format!("{g:.2} GHz, {:.0}°", t),
        (Some(g), None) => format!("{g:.2} GHz"),
        (None, Some(t)) => format!("{:.0}°", t),
        (None, None) => format!("{}%", s.cpu_pct),
    };

    let rings = compact_core_rings(&s.core_pcts);
    let half = (rings.len() / 2).max(1);
    let first_avg = rings[..half].iter().map(|&v| u32::from(v)).sum::<u32>() / half as u32;
    let second_slice = &rings[half..];
    let second_avg = if second_slice.is_empty() {
        first_avg
    } else {
        second_slice.iter().map(|&v| u32::from(v)).sum::<u32>() / second_slice.len() as u32
    };

    let gpu_util = s.gpu_util_pct.unwrap_or(s.gpu_pct);
    let gpu_tmp_str = s.gpu_temp_c.map_or_else(|| "--".into(), |t| format!("{:.0}°", t));
    let gpu_tmp_frac = s.gpu_temp_c.map_or(0.0, |t| (t / 100.0).clamp(0.0, 1.0));
    let (fourth_val, fourth_lbl, fourth_frac) = if let Some(ghz) = s.gpu_ghz {
        (format!("{ghz:.2}"), "GHZ", (ghz / 2.5).clamp(0.0, 1.0))
    } else {
        (format!("{}%", s.disk_pct), "DISK", f32::from(s.disk_pct) / 100.0)
    };

    v_flex()
        .w_full()
        .flex_1()
        .gap(px(8.0))
        // CPU Header + History Chart
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(div().text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD).text_color(Hsla { a: 0.72, ..fg }).child("CPU"))
                .child(div().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(fg).child(cpu_right)),
        )
        .child(cpu_history_chart(hist.iter().copied().collect(), track))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .gap(px(6.0))
                        .items_center()
                        .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(rgb(CYAN_RGB)))
                        .child(div().text_size(px(11.0)).text_color(Hsla { a: 0.80, ..fg }).child("User"))
                        .child(div().text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD).text_color(fg).child(format!("{}%", s.cpu_user_pct))),
                )
                .child(
                    h_flex()
                        .gap(px(6.0))
                        .items_center()
                        .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(rgb(RED_RGB)))
                        .child(div().text_size(px(11.0)).text_color(Hsla { a: 0.80, ..fg }).child("System"))
                        .child(div().text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD).text_color(fg).child(format!("{}%", s.cpu_system_pct))),
                ),
        )
        .child(section_divider(sep))
        // Per-core circular rings row
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .children(rings.iter().enumerate().map(|(i, &pct)| {
                    let col = if pct >= 70 { RED_RGB } else if i < 2 && pct >= 45 { RED_RGB } else { CYAN_RGB };
                    mini_ring(25.0, 3.2, f32::from(pct) / 100.0, col, track)
                })),
        )
        .child(
            v_flex()
                .w_full()
                .gap(px(2.0))
                .child(dot_kv_row(RED_RGB, "Primary Cores", format!("{first_avg}%"), fg))
                .child(dot_kv_row(CYAN_RGB, "Secondary Cores", format!("{second_avg}%"), fg)),
        )
        .child(section_divider(sep))
        // Top 5 CPU Processes
        .child(
            v_flex()
                .w_full()
                .gap(px(3.0))
                .child(div().text_size(px(10.0)).font_weight(FontWeight::SEMIBOLD).text_color(Hsla { a: 0.62, ..fg }).child("PROCESSES"))
                .children(s.top_cpu_procs.iter().take(5).map(|p| {
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex_1()
                                .overflow_hidden()
                                .text_size(px(11.0))
                                .text_color(Hsla { a: 0.90, ..fg })
                                .child(p.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(Hsla { a: 0.85, ..fg })
                                .child(format!("{:.1}%", p.cpu_pct)),
                        )
                })),
        )
        .child(section_divider(sep))
        // GPU 4 Rings
        .child(
            v_flex()
                .w_full()
                .gap(px(5.0))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(10.0)).font_weight(FontWeight::SEMIBOLD).text_color(Hsla { a: 0.62, ..fg }).child("GPU"))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(Hsla { a: 0.72, ..fg })
                                .child(if s.gpu_name.is_empty() { "Integrated".into() } else { s.gpu_name.chars().take(24).collect::<String>() }),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(ring_gauge(64.0, 4.5, vec![(f32::from(gpu_util) / 100.0, CYAN_RGB)], track, format!("{gpu_util}%"), Some("GPU".into()), fg, 12.5, 8.5))
                        .child(ring_gauge(64.0, 4.5, vec![(f32::from(s.gpu_pct) / 100.0, CYAN_RGB)], track, format!("{}%", s.gpu_pct), Some("MEM".into()), fg, 12.5, 8.5))
                        .child(ring_gauge(64.0, 4.5, vec![(gpu_tmp_frac, CYAN_RGB)], track, gpu_tmp_str, Some("TMP".into()), fg, 12.5, 8.5))
                        .child(ring_gauge(64.0, 4.5, vec![(fourth_frac, CYAN_RGB)], track, fourth_val, Some(fourth_lbl.into()), fg, 12.0, 8.5)),
                ),
        )
        .child(section_divider(sep))
        // LOAD & UPTIME
        .child(
            v_flex()
                .w_full()
                .gap(px(3.0))
                .child(kv_row("LOAD", format!("{:.2}  {:.2}  {:.2}", s.load_avg[0], s.load_avg[1], s.load_avg[2]), fg))
                .child(kv_row("UPTIME", sysmon::format_uptime(s.uptime_secs), fg)),
        )
        .into_any_element()
}

fn render_memory_tab(s: &Snapshot, fg: Hsla, track: Hsla, sep: Hsla) -> AnyElement {
    let total = s.ram_total_gb.max(0.1);
    let app_f = (s.ram_app_gb / total).clamp(0.0, 1.0);
    let kern_f = (s.ram_kernel_gb / total).clamp(0.0, 1.0);
    let cache_f = (s.ram_cached_gb / total).clamp(0.0, 1.0);

    let pressure_col = if s.ram_pressure_pct >= 80 { RED_RGB } else if s.ram_pressure_pct >= 60 { AMBER_RGB } else { CYAN_RGB };

    v_flex()
        .w_full()
        .flex_1()
        .gap(px(10.0))
        // Top 2 large rings (PRESSURE & multi-segment MEMORY)
        .child(
            h_flex()
                .w_full()
                .justify_around()
                .items_center()
                .py(px(4.0))
                .child(ring_gauge(
                    110.0,
                    8.0,
                    vec![(f32::from(s.ram_pressure_pct) / 100.0, pressure_col)],
                    track,
                    format!("{}%", s.ram_pressure_pct),
                    Some("PRESSURE".into()),
                    fg,
                    22.0,
                    9.5,
                ))
                .child(ring_gauge(
                    110.0,
                    8.0,
                    vec![(app_f, CYAN_RGB), (kern_f, RED_RGB), (cache_f, BLUE_RGB)],
                    track,
                    format!("{}%", s.ram_pct),
                    Some("MEMORY".into()),
                    fg,
                    22.0,
                    9.5,
                )),
        )
        .child(section_divider(sep))
        // Memory Breakdown
        .child(
            v_flex()
                .w_full()
                .gap(px(5.0))
                .child(dot_kv_row(CYAN_RGB, "App", format!("{:.1} GB", s.ram_app_gb), fg))
                .child(dot_kv_row(RED_RGB, "Wired (Kernel)", format!("{:.1} GB", s.ram_kernel_gb), fg))
                .child(dot_kv_row(BLUE_RGB, "Cached", format!("{:.1} GB", s.ram_cached_gb), fg))
                .child(dot_kv_row(0x6B7280, "Free", format!("{:.1} GB", s.ram_free_gb), fg)),
        )
        .child(section_divider(sep))
        // Top 5 Memory Processes
        .child(
            v_flex()
                .w_full()
                .gap(px(4.0))
                .child(div().text_size(px(10.0)).font_weight(FontWeight::SEMIBOLD).text_color(Hsla { a: 0.62, ..fg }).child("PROCESSES"))
                .children(s.top_mem_procs.iter().take(5).map(|p| {
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex_1()
                                .overflow_hidden()
                                .text_size(px(11.5))
                                .text_color(Hsla { a: 0.90, ..fg })
                                .child(p.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(fg)
                                .child(sysmon::format_bytes(p.mem_bytes)),
                        )
                })),
        )
        .child(section_divider(sep))
        // Swap & Disk C:
        .child(
            v_flex()
                .w_full()
                .gap(px(5.0))
                .child(kv_row("SWAP / PAGEFILE", format!("{:.1} / {:.1} GB", s.swap_used_gb, s.swap_total_gb), fg))
                .child(kv_row("DISK C:", format!("{:.0} / {:.0} GB ({}%)", s.disk_used_gb, s.disk_total_gb, s.disk_pct), fg)),
        )
        .into_any_element()
}

fn render_sensors_tab(s: &Snapshot, fg: Hsla, track: Hsla, sep: Hsla) -> AnyElement {
    let cpu_t = s.cpu_temp_c.map_or_else(|| "--".into(), |t| format!("{:.0}°", t));
    let cpu_f = s.cpu_temp_c.map_or(0.0, |t| (t / 100.0).clamp(0.0, 1.0));
    let cpu_sub = s.cpu_ghz.map_or_else(|| "CPU".into(), |g| format!("{g:.2}GHz"));

    let gpu_t = s.gpu_temp_c.map_or_else(|| "--".into(), |t| format!("{:.0}°", t));
    let gpu_f = s.gpu_temp_c.map_or(0.0, |t| (t / 100.0).clamp(0.0, 1.0));
    let gpu_sub = s.gpu_ghz.map_or_else(|| format!("{}% MEM", s.gpu_pct), |g| format!("{g:.2}GHz"));

    let (fan_txt, fan_f) = match s.gpu_fan_pct {
        Some(p) if p > 0 => (format!("{p}%"), f32::from(p) / 100.0),
        _ => ("OFF".into(), 0.0),
    };

    let b = &s.battery;

    v_flex()
        .w_full()
        .flex_1()
        .gap(px(8.0))
        // Top 3 Rings (CPU / GPU / FANS)
        .child(
            h_flex()
                .w_full()
                .justify_around()
                .items_center()
                .child(ring_gauge(78.0, 5.0, vec![(cpu_f, CYAN_RGB)], track, cpu_t, Some(cpu_sub), fg, 15.0, 9.0))
                .child(ring_gauge(78.0, 5.0, vec![(gpu_f, CYAN_RGB)], track, gpu_t, Some(gpu_sub), fg, 15.0, 9.0))
                .child(ring_gauge(78.0, 5.0, vec![(fan_f, CYAN_RGB)], track, fan_txt, Some("FANS".into()), fg, 14.0, 9.0)),
        )
        .child(section_divider(sep))
        // TEMPERATURE sensors list
        .child(
            v_flex()
                .w_full()
                .gap(px(4.0))
                .child(div().text_size(px(10.0)).font_weight(FontWeight::SEMIBOLD).text_color(Hsla { a: 0.62, ..fg }).child("TEMPERATURE"))
                .when(s.sensors.is_empty(), |d| {
                    d.child(div().text_size(px(11.0)).text_color(Hsla { a: 0.60, ..fg }).child("No ACPI thermal zones exposed"))
                })
                .children(s.sensors.iter().take(7).map(|sensor| {
                    let frac = (sensor.temp_c / 100.0).clamp(0.0, 1.0);
                    let col = sysmon::temp_color_rgb(sensor.temp_c);
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(11.0)).text_color(Hsla { a: 0.85, ..fg }).child(sensor.name.clone()))
                        .child(
                            h_flex()
                                .gap(px(6.0))
                                .items_center()
                                .child(div().text_size(px(11.0)).font_weight(FontWeight::MEDIUM).text_color(fg).child(format!("{:.0}°", sensor.temp_c)))
                                .child(mini_ring(14.0, 2.2, frac, col, track)),
                        )
                })),
        )
        .child(section_divider(sep))
        // POWER
        .child(
            v_flex()
                .w_full()
                .gap(px(3.0))
                .child(div().text_size(px(10.0)).font_weight(FontWeight::SEMIBOLD).text_color(Hsla { a: 0.62, ..fg }).child("POWER"))
                .child(kv_row("Battery", if b.present { format!("{:+.1} W", b.power_w) } else { "--".into() }, fg))
                .when_some(s.gpu_power_w, |d, gw| d.child(kv_row("Graphics", format!("{gw:.1} W"), fg))),
        )
        .child(section_divider(sep))
        // VOLTAGE & AMPERAGE
        .child(
            v_flex()
                .w_full()
                .gap(px(3.0))
                .child(div().text_size(px(10.0)).font_weight(FontWeight::SEMIBOLD).text_color(Hsla { a: 0.62, ..fg }).child("VOLTAGE & AMPERAGE"))
                .child(kv_row("Battery Voltage", if b.present && b.voltage_v > 0.0 { format!("{:.2} V", b.voltage_v) } else { "--".into() }, fg))
                .child(kv_row("Battery Current", if b.present { format!("{:+.2} A", b.current_a) } else { "--".into() }, fg)),
        )
        .child(section_divider(sep))
        // FREQUENCY
        .child(
            v_flex()
                .w_full()
                .gap(px(3.0))
                .child(div().text_size(px(10.0)).font_weight(FontWeight::SEMIBOLD).text_color(Hsla { a: 0.62, ..fg }).child("FREQUENCY"))
                .child(kv_row("CPU Current", s.cpu_ghz.map_or_else(|| "--".into(), |g| format!("{g:.2} GHz")), fg))
                .child(kv_row("CPU Max", s.cpu_max_ghz.map_or_else(|| "--".into(), |g| format!("{g:.2} GHz")), fg))
                .when_some(s.gpu_ghz, |d, g| d.child(kv_row("Graphics", format!("{g:.2} GHz"), fg))),
        )
        .into_any_element()
}

fn render_battery_tab(
    s: &Snapshot,
    status_note: Option<&str>,
    fg: Hsla,
    chip_bg: Hsla,
    track: Hsla,
    sep: Hsla,
    cx: &mut Context<SysMonView>,
) -> AnyElement {
    let b = &s.battery;
    let c: ConservationState = s.conservation;

    let cons_active = c.conservation_on;
    let rapid_active = c.rapid_charge_on;

    let cons_bg: Hsla = if cons_active {
        let mut h: Hsla = rgb(GREEN_RGB).into();
        h.a = 0.24;
        h
    } else {
        chip_bg
    };
    let cons_border: Hsla = if cons_active {
        Hsla { a: 0.65, ..rgb(GREEN_RGB).into() }
    } else {
        sep
    };
    let cons_fg: Hsla = if cons_active { rgb(GREEN_RGB).into() } else { fg };

    let rapid_bg: Hsla = if rapid_active {
        let mut h: Hsla = rgb(AMBER_RGB).into();
        h.a = 0.24;
        h
    } else {
        chip_bg
    };
    let rapid_border: Hsla = if rapid_active {
        Hsla { a: 0.65, ..rgb(AMBER_RGB).into() }
    } else {
        sep
    };
    let rapid_fg: Hsla = if rapid_active { rgb(AMBER_RGB).into() } else { fg };

    let pct_frac = (f32::from(b.pct.min(100)) / 100.0).clamp(0.0, 1.0);
    let bar_fill: Hsla = if cons_active && b.on_ac {
        rgb(GREEN_RGB).into()
    } else if b.charging {
        rgb(CYAN_RGB).into()
    } else if b.pct <= 20 {
        rgb(RED_RGB).into()
    } else {
        rgb(CYAN_RGB).into()
    };

    let flow_label = if !b.present {
        "Desktop / No Battery".into()
    } else if cons_active && b.on_ac && !b.charging && !b.discharging {
        "Bypass Active · 0.0 W".into()
    } else if b.charging {
        format!("+{:.1} W · Charging", b.power_w.abs())
    } else if b.discharging {
        format!("-{:.1} W · Discharging", b.power_w.abs())
    } else {
        format!("{:.1} W · AC Power", b.power_w.abs())
    };

    let flow_tint: Hsla = if cons_active && b.on_ac {
        Hsla { a: 0.16, ..rgb(GREEN_RGB).into() }
    } else if b.charging {
        Hsla { a: 0.16, ..rgb(CYAN_RGB).into() }
    } else {
        chip_bg
    };

    v_flex()
        .w_full()
        .flex_1()
        .gap(px(10.0))
        // Top AlDente-style Conservation / Rapid Charge pill controls
        .child(
            h_flex()
                .w_full()
                .gap(px(6.0))
                .child(
                    h_flex()
                        .id("easystats-conservation-toggle")
                        .flex_1()
                        .h(px(34.0))
                        .px(px(10.0))
                        .gap(px(6.0))
                        .rounded(px(10.0))
                        .bg(cons_bg)
                        .border_1()
                        .border_color(cons_border)
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|me, _, _, cx| {
                                cx.stop_propagation();
                                me.toggle_conservation(cx);
                            }),
                        )
                        .child(Icon::new(L::ShieldCheck).size(px(14.0)).text_color(cons_fg))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(cons_fg)
                                .child(if cons_active { "Bypass: ON (80%)" } else { "Bypass: OFF" }),
                        ),
                )
                .child(
                    h_flex()
                        .id("easystats-rapid-toggle")
                        .h(px(34.0))
                        .px(px(10.0))
                        .gap(px(5.0))
                        .rounded(px(10.0))
                        .bg(rapid_bg)
                        .border_1()
                        .border_color(rapid_border)
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|me, _, _, cx| {
                                cx.stop_propagation();
                                me.toggle_rapid_charge(cx);
                            }),
                        )
                        .child(Icon::new(L::Zap).size(px(13.0)).text_color(rapid_fg))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rapid_fg)
                                .child(if rapid_active { "Rapid" } else { "Normal" }),
                        ),
                ),
        )
        // Optional status / driver feedback
        .when(status_note.is_some() || !c.supported, |d| {
            let msg = if let Some(n) = status_note {
                n.to_string()
            } else if c.access_denied {
                "Lenovo EnergyDrv requires elevated permissions".into()
            } else {
                "Lenovo Conservation driver not detected on this PC".into()
            };
            d.child(
                div()
                    .w_full()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(7.0))
                    .bg(chip_bg)
                    .text_size(px(10.0))
                    .text_color(Hsla { a: 0.78, ..fg })
                    .child(msg),
            )
        })
        // Battery Level Bar with 80% Conservation Limit Marker (AlDente style)
        .child(
            div()
                .relative()
                .w_full()
                .h(px(30.0))
                .rounded(px(15.0))
                .bg(track)
                .border_1()
                .border_color(sep)
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(relative(pct_frac))
                        .bg(Hsla { a: 0.35, ..bar_fill })
                        .rounded(px(15.0)),
                )
                .when(cons_active, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top(px(2.0))
                            .bottom(px(2.0))
                            .left(relative(0.80))
                            .w(px(3.0))
                            .rounded(px(2.0))
                            .bg(rgb(0xFFFFFF)),
                    )
                })
                .child(
                    h_flex()
                        .absolute()
                        .inset_0()
                        .px(px(12.0))
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(12.0)).font_weight(FontWeight::BOLD).text_color(fg).child(format!("{}%", b.pct)))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(Hsla { a: 0.80, ..fg })
                                .child(if cons_active { "Limit: ~80%" } else { "Limit: 100%" }),
                        ),
                ),
        )
        // AlDente-style Power Flow Card
        .child(
            h_flex()
                .w_full()
                .h(px(64.0))
                .gap(px(6.0))
                .child(
                    div()
                        .w(px(44.0))
                        .h_full()
                        .rounded(px(12.0))
                        .bg(chip_bg)
                        .border_1()
                        .border_color(sep)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(if b.charging { L::BatteryCharging } else { L::Battery }).size(px(18.0)).text_color(fg)),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .h_full()
                        .rounded(px(12.0))
                        .bg(flow_tint)
                        .border_1()
                        .border_color(sep)
                        .items_center()
                        .justify_center()
                        .gap(px(2.0))
                        .child(div().text_size(px(14.0)).font_weight(FontWeight::BOLD).text_color(fg).child(flow_label))
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(Hsla { a: 0.72, ..fg })
                                .child(if b.present { format!("{:.2} V · {:+.2} A", b.voltage_v, b.current_a) } else { "AC".into() }),
                        ),
                )
                .child(
                    div()
                        .w(px(44.0))
                        .h_full()
                        .rounded(px(12.0))
                        .bg(chip_bg)
                        .border_1()
                        .border_color(sep)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(L::Monitor).size(px(18.0)).text_color(rgb(CYAN_RGB))),
                ),
        )
        // Battery Health & Specs Grid
        .child(
            v_flex()
                .w_full()
                .gap(px(6.0))
                .child(
                    h_flex()
                        .w_full()
                        .gap(px(6.0))
                        .child(stat_chip("Health", if b.health_pct > 0 { format!("{}%", b.health_pct) } else { "--".into() }, chip_bg, sep, fg))
                        .child(stat_chip("Cycles", b.cycle_count.map_or_else(|| "--".into(), |c| c.to_string()), chip_bg, sep, fg)),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap(px(6.0))
                        .child(stat_chip("Remaining", if b.full_charged_wh > 0.0 { format!("{:.1} / {:.1} Wh", b.remaining_wh, b.full_charged_wh) } else { "--".into() }, chip_bg, sep, fg))
                        .child(stat_chip("Design", if b.designed_wh > 0.0 { format!("{:.1} Wh", b.designed_wh) } else { "--".into() }, chip_bg, sep, fg)),
                ),
        )
        // Using Significant Energy card (AlDente style)
        .child(
            v_flex()
                .w_full()
                .flex_1()
                .p(px(10.0))
                .gap(px(4.0))
                .rounded(px(12.0))
                .bg(chip_bg)
                .border_1()
                .border_color(sep)
                .child(div().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(Hsla { a: 0.70, ..fg }).child("Using Significant Energy"))
                .children(s.top_cpu_procs.iter().take(4).map(|p| {
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(fg).child(p.name.clone()))
                        .child(div().text_size(px(11.0)).text_color(Hsla { a: 0.72, ..fg }).child(format!("{:.1}% CPU", p.cpu_pct)))
                })),
        )
        .into_any_element()
}

fn stat_chip(label: &'static str, value: String, bg: Hsla, border: Hsla, fg: Hsla) -> impl IntoElement {
    v_flex()
        .flex_1()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(9.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .gap(px(1.0))
        .child(div().text_size(px(9.5)).text_color(Hsla { a: 0.65, ..fg }).child(label))
        .child(div().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(fg).child(value))
}

fn tab_btn(
    id: &'static str,
    icon: L,
    label: &'static str,
    active: bool,
    fg: Hsla,
    hover_bg: Hsla,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let active_bg: Hsla = if active {
        Hsla { a: 0.20, ..rgb(CYAN_RGB).into() }
    } else {
        rgba(0x00000000).into()
    };
    let icon_col: Hsla = if active { rgb(CYAN_RGB).into() } else { Hsla { a: 0.70, ..fg } };
    h_flex()
        .id(id)
        .flex_1()
        .h(px(30.0))
        .gap(px(5.0))
        .rounded(px(8.0))
        .bg(active_bg)
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(if active { active_bg } else { hover_bg }))
        .on_mouse_down(MouseButton::Left, on_click)
        .child(Icon::new(icon).size(px(13.5)).text_color(icon_col))
        .child(
            div()
                .text_size(px(10.5))
                .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                .text_color(icon_col)
                .child(label),
        )
}

impl Render for SysMonView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.open_spring.advance(Instant::now()) {
            window.request_animation_frame();
        }

        let open_t = self.open_spring.value.clamp(0.0, 1.0);
        let slide_y = (1.0 - open_t) * -7.0;

        let (pal, _) = host::frame_palette(&self.island, window);
        let fallback = self.glass.as_ref().is_none_or(|g| g.fallback());
        let dark = pal.mix < 0.5;
        let bg = glass_watch::dock_panel_fill(dark, fallback);
        let track: Hsla = if dark { rgba(0xFFFFFF1C).into() } else { rgba(0x00000016).into() };
        let sep: Hsla = if dark { rgba(0xFFFFFF14).into() } else { rgba(0x00000012).into() };
        let chip_bg = pal.field_fill().hsla();
        let hover_bg = pal.hover_fill().hsla();
        let fg = pal.text().hsla();

        let s = &self.snap;
        let peak = s.peak_pct();
        let badge_rgb = if s.conservation.conservation_on && s.battery.on_ac {
            GREEN_RGB
        } else {
            sysmon::usage_color_rgb(peak)
        };
        let mut badge_bg: Hsla = rgb(badge_rgb).into();
        badge_bg.a = 0.20;
        let badge_fg: Hsla = rgb(badge_rgb).into();
        let badge_label = if s.conservation.conservation_on && s.battery.on_ac {
            "Bypass 80%"
        } else {
            sysmon::usage_level_label(peak)
        };

        let body = match self.tab {
            Tab::Cpu => render_cpu_tab(s, &self.cpu_history, fg, track, sep),
            Tab::Memory => render_memory_tab(s, fg, track, sep),
            Tab::Sensors => render_sensors_tab(s, fg, track, sep),
            Tab::Battery => render_battery_tab(s, self.status_note.as_deref(), fg, chip_bg, track, sep, cx),
        };

        div()
            .id("sysmon-dialog-card")
            .size_full()
            .bg(bg)
            .child(
                v_flex()
                    .size_full()
                    .p(px(12.0))
                    .gap(px(8.0))
                    .opacity(open_t)
                    .mt(px(slide_y))
                    // Header
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(
                                h_flex()
                                    .gap(px(7.0))
                                    .items_center()
                                    .child(div().w(px(7.5)).h(px(7.5)).rounded_full().bg(badge_fg))
                                    .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(fg).child("EasyStats Menus")),
                            )
                            .child(
                                div()
                                    .px(px(8.0))
                                    .py(px(2.0))
                                    .rounded_full()
                                    .bg(badge_bg)
                                    .text_size(px(10.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(badge_fg)
                                    .child(badge_label),
                            ),
                    )
                    .child(section_divider(sep))
                    // Active Tab Body
                    .child(body)
                    // Bottom iStat Menus Tab Bar
                    .child(section_divider(sep))
                    .child(
                        h_flex()
                            .w_full()
                            .gap(px(4.0))
                            .child(tab_btn(
                                "easystats-tab-cpu",
                                L::Cpu,
                                "CPU",
                                self.tab == Tab::Cpu,
                                fg,
                                hover_bg,
                                cx.listener(|me, _, _, cx| {
                                    cx.stop_propagation();
                                    me.tab = Tab::Cpu;
                                    cx.notify();
                                }),
                            ))
                            .child(tab_btn(
                                "easystats-tab-mem",
                                L::Layers,
                                "Mem",
                                self.tab == Tab::Memory,
                                fg,
                                hover_bg,
                                cx.listener(|me, _, _, cx| {
                                    cx.stop_propagation();
                                    me.tab = Tab::Memory;
                                    cx.notify();
                                }),
                            ))
                            .child(tab_btn(
                                "easystats-tab-sensors",
                                L::Thermometer,
                                "Sens",
                                self.tab == Tab::Sensors,
                                fg,
                                hover_bg,
                                cx.listener(|me, _, _, cx| {
                                    cx.stop_propagation();
                                    me.tab = Tab::Sensors;
                                    cx.notify();
                                }),
                            ))
                            .child(tab_btn(
                                "easystats-tab-battery",
                                L::BatteryCharging,
                                "Power",
                                self.tab == Tab::Battery,
                                fg,
                                hover_bg,
                                cx.listener(|me, _, _, cx| {
                                    cx.stop_propagation();
                                    me.tab = Tab::Battery;
                                    cx.notify();
                                }),
                            )),
                    ),
            )
    }
}
