//! Click-activated System Monitor dialog anchored below the Top-Center Pill:
//! - Displays live CPU, RAM, GPU VRAM, and Disk C: usage as Apple-style spring-animated rings
//! - Hovering any metric tile reveals live detailed hardware specs in the inspector bar
//!   (CPU clock GHz / logical threads / processes, RAM used/free/total, GPU adapter & VRAM, Disk C: used/free/total)
//! - Displays live CPU Temperature (°C) and GPU Temperature (°C) chips (no fan gauge)
//! - Uses shaped glass (`PopupGlass::start_dock_panel_shaped`) + matching Win32 rounded window region
//!   (`rf_win::dock::hit::set_region`) so there is zero rectangular transparent overhang around corners
//! - Opened/toggled by clicking the performance icon; dismissed by clicking the icon again, clicking outside,
//!   or clicking the header close button (0% CPU when closed).

use std::cell::RefCell;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_win::dock::hit;
use rf_win::dock::island;
use rf_win::dock::layout::Rect;
use rf_win::dock::panel as geo;
use rf_win::dock::spring::Spring;
use rf_win::dock::sysmon::{self, Sampler, Snapshot};

use super::backdrop::IslandGlass;
use super::host::{self, Kind, MonId};
use super::popup_win;
use crate::glass_watch::{self, PopupGlass};

const CARD_W: f32 = 376.0;
const CARD_H: f32 = 246.0;
const CARD_RADIUS: f32 = 18.0;
const CLICK_WATCH_EVERY: Duration = Duration::from_millis(45);
const REFRESH_EVERY: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Metric {
    Cpu,
    Ram,
    Gpu,
    Disk,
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

    fn set_target(&mut self, target: f32) {
        self.advance(Instant::now());
        self.target = target;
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
        });
    }
    cx.global_mut::<SysMonHost>()
}

pub fn is_shown(cx: &App) -> bool {
    cx.try_global::<SysMonHost>().is_some_and(|h| h.shown)
}

/// Click-to-open / click-to-close toggle for the System Monitor dialog.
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
            v.hovered = None;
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
    host_mut(cx).snap = snap.clone();

    let w_px = (CARD_W * scale).round() as i32;
    let h_px = (CARD_H * scale).round() as i32;
    let radius_px = CARD_RADIUS * scale;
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
            let Some(h) = popup_win::open_hidden(
                (CARD_W, CARD_H),
                display,
                target,
                scale,
                hide,
                move |window, _cx| {
                    let hwnd = crate::look::window::hwnd_of(window);
                    let _ = island::make_popup(hwnd);
                    SysMonView::new(hwnd, ig, init_snap)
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

    let shape = [0.0_f32, 0.0, w_px as f32, h_px as f32];
    let _ = handle.update(cx, |v, _, cx| {
        v.island = island_glass;
        v.hovered = None;
        v.apply_snapshot(snap, !was_shown);
        if !was_shown && v.hwnd != 0 {
            v.open_spring.reset(0.0, 1.0);
            v.glass = Some(PopupGlass::start_dock_panel_shaped(
                v.hwnd,
                v.island.borrow().dark(),
                shape,
                radius_px,
            ));
            v.glass_task = Some(glass_watch::watch(cx, |v: &mut SysMonView| v.glass.as_mut()));
        }
        cx.notify();
    });

    if hwnd != 0 {
        let region_parts = hit::parts(shape, radius_px, &[], w_px, h_px);
        host::on_message_loop(cx, move || {
            island::place(hwnd, target);
            hit::set_region(hwnd, &region_parts);
            island::set_visible(hwnd, true);
            island::raise(hwnd);
        });
    }

    if !was_shown {
        // Click-outside watcher: dismisses the dialog when the user clicks anywhere outside
        // the card and outside the Top Pill. Zero CPU when closed.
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
                    host_mut(cx).snap = next_snap.clone();
                    if let Some(h) = handle {
                        let _ = h.update(cx, |v, _, cx| {
                            v.apply_snapshot(next_snap, false);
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
    hovered: Option<Metric>,
    open_spring: AnimSpring,
    rings: [AnimSpring; 4],
}

impl SysMonView {
    fn new(hwnd: isize, island: Rc<RefCell<IslandGlass>>, snap: Snapshot) -> Self {
        Self {
            hwnd,
            glass: None,
            glass_task: None,
            island,
            snap,
            hovered: None,
            open_spring: AnimSpring::new(260.0, 0.0),
            rings: [
                AnimSpring::new(420.0, 0.0),
                AnimSpring::new(420.0, 0.0),
                AnimSpring::new(420.0, 0.0),
                AnimSpring::new(420.0, 0.0),
            ],
        }
    }

    fn apply_snapshot(&mut self, snap: Snapshot, animate_from_zero: bool) {
        let targets = [
            f32::from(snap.cpu_pct.min(100)) / 100.0,
            f32::from(snap.ram_pct.min(100)) / 100.0,
            f32::from(snap.gpu_pct.min(100)) / 100.0,
            f32::from(snap.disk_pct.min(100)) / 100.0,
        ];
        self.snap = snap;
        for (ring, target) in self.rings.iter_mut().zip(targets) {
            if animate_from_zero {
                ring.reset(0.0, target);
            } else {
                ring.set_target(target);
            }
        }
    }

    fn advance_animations(&mut self, now: Instant) -> bool {
        let mut moving = self.open_spring.advance(now);
        for ring in &mut self.rings {
            moving |= ring.advance(now);
        }
        moving
    }
}

fn pie_ring(
    id: &'static str,
    pct: u8,
    frac: f32,
    color_rgb: u32,
    track_rgba: Hsla,
    text_color: Hsla,
    dark: bool,
    is_hovered: bool,
    label: &'static str,
    detail: String,
    on_hover: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let frac = frac.clamp(0.0, 1.0);
    let ring_color: Hsla = rgb(color_rgb).into();
    let glow_color = Hsla { a: if is_hovered { 0.34 } else { 0.20 }, ..ring_color };
    let ring_size = 56.0_f32;
    let tile_bg: Hsla = if is_hovered {
        if dark { rgba(0xFFFFFF18).into() } else { rgba(0x00000010).into() }
    } else {
        rgba(0x00000000).into()
    };
    let tile_border: Hsla = if is_hovered {
        Hsla { a: 0.45, ..ring_color }
    } else {
        rgba(0x00000000).into()
    };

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
                    let outer_r = (f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.5) - 3.0;
                    let stroke = 5.5_f32;
                    let mid_r = (outer_r - stroke * 0.5).max(4.0);

                    let mut track = PathBuilder::stroke(px(stroke));
                    let segs = 40usize;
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
                        let arc_segs = ((frac * 48.0).ceil() as usize).max(3);
                        // Soft outer halo ring behind the active arc (Apple Activity Ring style)
                        let mut halo = PathBuilder::stroke(px(stroke + 4.0));
                        for i in 0..=arc_segs {
                            let a = -FRAC_PI_2 + TAU * frac * (i as f32 / arc_segs as f32);
                            let pt = point(px(cx_p + mid_r * a.cos()), px(cy_p + mid_r * a.sin()));
                            if i == 0 {
                                halo.move_to(pt);
                            } else {
                                halo.line_to(pt);
                            }
                        }
                        if let Ok(path) = halo.build() {
                            window.paint_path(path, glow_color);
                        }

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
        .id(id)
        .flex_1()
        .py(px(6.0))
        .px(px(4.0))
        .rounded(px(12.0))
        .bg(tile_bg)
        .border_1()
        .border_color(tile_border)
        .cursor_pointer()
        .items_center()
        .gap(px(4.0))
        .on_hover(on_hover)
        .child(ring)
        .child(div().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(text_color).child(label))
        .child(div().text_size(px(10.0)).text_color(Hsla { a: 0.72, ..text_color }).child(detail))
}

fn inspector_content(hovered: Option<Metric>, s: &Snapshot) -> (u32, String) {
    match hovered {
        Some(Metric::Cpu) => {
            let speed = match (s.cpu_ghz, s.cpu_max_ghz) {
                (Some(cur), Some(max)) => format!("{cur:.2} / {max:.2} GHz"),
                (Some(cur), None) => format!("{cur:.2} GHz"),
                (None, Some(max)) => format!("Base {max:.2} GHz"),
                (None, None) => sysmon::usage_level_label(s.cpu_pct).to_string(),
            };
            let mut parts = vec![format!("CPU · {speed}")];
            if s.cpu_threads > 0 {
                parts.push(format!("{} Threads", s.cpu_threads));
            }
            if s.process_count > 0 {
                parts.push(format!("{} Procs", s.process_count));
            }
            (sysmon::usage_color_rgb(s.cpu_pct), parts.join(" · "))
        }
        Some(Metric::Ram) => {
            let text = if s.ram_total_gb > 0.0 {
                format!(
                    "RAM · {:.1} GB Used · {:.1} GB Free · {:.0} GB Total",
                    s.ram_used_gb, s.ram_free_gb, s.ram_total_gb
                )
            } else {
                format!("RAM · {}% in use", s.ram_pct)
            };
            (sysmon::usage_color_rgb(s.ram_pct), text)
        }
        Some(Metric::Gpu) => {
            let name = if s.gpu_name.is_empty() {
                "GPU".to_string()
            } else if s.gpu_name.chars().count() > 26 {
                let short: String = s.gpu_name.chars().take(25).collect();
                format!("{short}…")
            } else {
                s.gpu_name.clone()
            };
            let text = if s.gpu_total_gb > 0.0 {
                format!("{name} · {:.1}/{:.1} GB VRAM", s.gpu_used_gb, s.gpu_total_gb)
            } else {
                format!("{name} · {}% VRAM", s.gpu_pct)
            };
            (sysmon::usage_color_rgb(s.gpu_pct), text)
        }
        Some(Metric::Disk) => {
            let text = if s.disk_total_gb > 0.0 {
                format!(
                    "Disk C: · {:.0} GB Used · {:.0} GB Free · {:.0} GB Total",
                    s.disk_used_gb, s.disk_free_gb, s.disk_total_gb
                )
            } else {
                format!("Disk C: · {}% used", s.disk_pct)
            };
            (sysmon::usage_color_rgb(s.disk_pct), text)
        }
        None => {
            let summary = if s.process_count > 0 && s.os_thread_count > 0 {
                format!("Hover a ring for specs · {} Procs · {} OS Threads", s.process_count, s.os_thread_count)
            } else {
                "Hover any ring to inspect live hardware specs".to_string()
            };
            (sysmon::usage_color_rgb(s.peak_pct()), summary)
        }
    }
}

fn temp_chip(label: &'static str, temp: Option<f32>, chip_bg: Hsla, fg: Hsla) -> impl IntoElement {
    let (text, color, border_c): (String, Hsla, Hsla) = match temp {
        Some(c) => {
            let col: Hsla = rgb(sysmon::temp_color_rgb(c)).into();
            (format!("{:.0}°C", c.round()), col, Hsla { a: 0.28, ..col })
        }
        None => ("N/A".into(), Hsla { a: 0.62, ..fg }, rgba(0xFFFFFF14).into()),
    };

    h_flex()
        .flex_1()
        .h(px(30.0))
        .px(px(10.0))
        .rounded(px(9.0))
        .bg(chip_bg)
        .border_1()
        .border_color(border_c)
        .items_center()
        .justify_between()
        .child(
            h_flex()
                .gap(px(5.0))
                .items_center()
                .child(Icon::new(L::Thermometer).size(px(13.5)).text_color(color))
                .child(div().text_size(px(11.0)).font_weight(FontWeight::MEDIUM).text_color(Hsla { a: 0.82, ..fg }).child(label)),
        )
        .child(div().text_size(px(12.0)).font_weight(FontWeight::BOLD).text_color(color).child(text))
}

impl Render for SysMonView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        if self.advance_animations(now) {
            window.request_animation_frame();
        }

        let open_t = self.open_spring.value.clamp(0.0, 1.0);
        let slide_y = (1.0 - open_t) * -7.0;

        let (pal, _) = host::frame_palette(&self.island, window);
        let fallback = self.glass.as_ref().is_none_or(|g| g.fallback());
        let dark = pal.mix < 0.5;
        let bg: Hsla = if fallback {
            pal.fallback_fill().hsla()
        } else if dark {
            rgba(0x101318C4).into()
        } else {
            rgba(0xF8FAFCC8).into()
        };
        let border: Hsla = if dark { rgba(0xFFFFFF2A).into() } else { rgba(0x0000001E).into() };
        let track: Hsla = if dark { rgba(0xFFFFFF1C).into() } else { rgba(0x00000016).into() };
        let chip_bg: Hsla = if dark { rgba(0xFFFFFF10).into() } else { rgba(0x0000000C).into() };
        let inspector_bg: Hsla = if dark { rgba(0xFFFFFF12).into() } else { rgba(0x0000000D).into() };
        let close_hover: Hsla = if dark { rgba(0xFFFFFF1E).into() } else { rgba(0x00000016).into() };
        let fg = pal.text().hsla();

        let s = &self.snap;
        let peak = s.peak_pct();
        let badge_rgb = sysmon::usage_color_rgb(peak);
        let mut badge_bg: Hsla = rgb(badge_rgb).into();
        badge_bg.a = 0.20;
        let badge_fg: Hsla = rgb(badge_rgb).into();

        let cpu_sub = match s.cpu_ghz {
            Some(ghz) => format!("{ghz:.2} GHz"),
            None => sysmon::usage_level_label(s.cpu_pct).into(),
        };
        let ram_sub = if s.ram_total_gb > 0.0 {
            format!("{:.1}/{:.0}G", s.ram_used_gb, s.ram_total_gb)
        } else {
            "RAM".into()
        };
        let gpu_sub = if s.gpu_total_gb > 0.0 {
            format!("{:.1}/{:.0}G", s.gpu_used_gb, s.gpu_total_gb)
        } else {
            "VRAM".into()
        };
        let disk_sub = if s.disk_total_gb > 0.0 {
            format!("{:.0}/{:.0}G", s.disk_used_gb, s.disk_total_gb)
        } else {
            "C:".into()
        };

        let (insp_rgb, insp_text) = inspector_content(self.hovered, s);
        let insp_dot: Hsla = rgb(insp_rgb).into();
        let insp_border: Hsla = if self.hovered.is_some() {
            Hsla { a: 0.34, ..insp_dot }
        } else if dark {
            rgba(0xFFFFFF16).into()
        } else {
            rgba(0x00000012).into()
        };

        let hovered = self.hovered;
        let [f_cpu, f_ram, f_gpu, f_disk] = [
            self.rings[0].value,
            self.rings[1].value,
            self.rings[2].value,
            self.rings[3].value,
        ];

        let cpu_tile = pie_ring(
            "sysmon-tile-cpu",
            s.cpu_pct,
            f_cpu,
            sysmon::usage_color_rgb(s.cpu_pct),
            track,
            fg,
            dark,
            hovered == Some(Metric::Cpu),
            "CPU",
            cpu_sub,
            cx.listener(|me, on: &bool, _, cx| {
                me.hovered = if *on { Some(Metric::Cpu) } else if me.hovered == Some(Metric::Cpu) { None } else { me.hovered };
                cx.notify();
            }),
        );
        let ram_tile = pie_ring(
            "sysmon-tile-ram",
            s.ram_pct,
            f_ram,
            sysmon::usage_color_rgb(s.ram_pct),
            track,
            fg,
            dark,
            hovered == Some(Metric::Ram),
            "RAM",
            ram_sub,
            cx.listener(|me, on: &bool, _, cx| {
                me.hovered = if *on { Some(Metric::Ram) } else if me.hovered == Some(Metric::Ram) { None } else { me.hovered };
                cx.notify();
            }),
        );
        let gpu_tile = pie_ring(
            "sysmon-tile-gpu",
            s.gpu_pct,
            f_gpu,
            sysmon::usage_color_rgb(s.gpu_pct),
            track,
            fg,
            dark,
            hovered == Some(Metric::Gpu),
            "GPU",
            gpu_sub,
            cx.listener(|me, on: &bool, _, cx| {
                me.hovered = if *on { Some(Metric::Gpu) } else if me.hovered == Some(Metric::Gpu) { None } else { me.hovered };
                cx.notify();
            }),
        );
        let disk_tile = pie_ring(
            "sysmon-tile-disk",
            s.disk_pct,
            f_disk,
            sysmon::usage_color_rgb(s.disk_pct),
            track,
            fg,
            dark,
            hovered == Some(Metric::Disk),
            "Disk",
            disk_sub,
            cx.listener(|me, on: &bool, _, cx| {
                me.hovered = if *on { Some(Metric::Disk) } else if me.hovered == Some(Metric::Disk) { None } else { me.hovered };
                cx.notify();
            }),
        );

        v_flex()
            .id("sysmon-dialog-card")
            .size_full()
            .p(px(13.0))
            .gap(px(9.0))
            .rounded(px(CARD_RADIUS))
            .bg(bg)
            .border_1()
            .border_color(border)
            .opacity(open_t)
            .mt(px(slide_y))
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
                            .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(fg).child("System Monitor")),
                    )
                    .child(
                        h_flex()
                            .gap(px(6.0))
                            .items_center()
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
                            )
                            .child(
                                div()
                                    .id("sysmon-close-btn")
                                    .w(px(22.0))
                                    .h(px(22.0))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(close_hover))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                        hide(cx);
                                    })
                                    .child(Icon::new(L::X).size(px(12.0)).text_color(Hsla { a: 0.78, ..fg })),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_1()
                    .items_center()
                    .gap(px(4.0))
                    .child(cpu_tile)
                    .child(ram_tile)
                    .child(gpu_tile)
                    .child(disk_tile),
            )
            .child(
                h_flex()
                    .w_full()
                    .h(px(28.0))
                    .px(px(10.0))
                    .gap(px(6.0))
                    .rounded(px(8.0))
                    .bg(inspector_bg)
                    .border_1()
                    .border_color(insp_border)
                    .items_center()
                    .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(insp_dot).flex_shrink_0())
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .text_size(px(10.5))
                            .when(self.hovered.is_some(), |d| d.font_weight(FontWeight::MEDIUM))
                            .text_color(if self.hovered.is_some() { fg } else { Hsla { a: 0.72, ..fg } })
                            .child(insp_text),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap(px(8.0))
                    .child(temp_chip("CPU Temp", s.cpu_temp_c, chip_bg, fg))
                    .child(temp_chip("GPU Temp", s.gpu_temp_c, chip_bg, fg)),
            )
    }
}
