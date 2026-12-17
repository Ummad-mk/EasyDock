//! AlDente-inspired EasyBattery view with Lenovo Conservation (Bypass Charging),
//! Top Up Force Charging, 40°C Heat Protection, curved Sankey Power Flow breakdown,
//! inline Health/Cycles/Capacity/EasyAwake drawer, and Using Significant Energy card.

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_win::dock::sysmon::{ConservationState, Snapshot};

use super::sysmon_panel::{AMBER_RGB, BLUE_RGB, CYAN_RGB, GREEN_RGB, HEAT_LIMIT_C, RED_RGB, SysMonView, ring_gauge, toggle_pill};

pub struct BatteryViewState<'a> {
    pub snap: &'a Snapshot,
    pub expanded: bool,
    pub details_open: bool,
    pub awake_on: bool,
    pub heat_protection: bool,
    pub heat_tripped: bool,
    pub top_up_force: bool,
    pub status_note: Option<&'a str>,
}

/// Smooth curved Sankey power-flow ribbons matching the expanded AlDente view (Screenshot 3).
fn sankey_ribbons(cpu_w: f32, gpu_w: f32, other_w: f32, fg: Hsla, dark: bool) -> impl IntoElement {
    let total = (cpu_w + gpu_w + other_w).max(0.1);
    let f_top = (cpu_w / total).clamp(0.18, 0.65);
    let f_mid = (gpu_w / total).clamp(0.10, 0.35);
    let f_bot = (1.0 - f_top - f_mid).max(0.16);
    let sum = f_top + f_mid + f_bot;
    let (w0, w1, _w2) = (f_top / sum, f_mid / sum, f_bot / sum);

    let ribbon_col: Hsla = if dark { rgba(0x60A5FA44).into() } else { rgba(0x3B82F638).into() };
    let border_col: Hsla = if dark { rgba(0xFFFFFF2A).into() } else { rgba(0x0000001E).into() };

    div()
        .relative()
        .flex_1()
        .h_full()
        .child(
            canvas(
                move |_, _, _| {},
                move |bounds, _, window, _| {
                    let x0 = f32::from(bounds.origin.x);
                    let y0 = f32::from(bounds.origin.y);
                    let w = f32::from(bounds.size.width).max(1.0);
                    let h = f32::from(bounds.size.height).max(1.0);
                    let gap = 6.0_f32;
                    let avail_h = (h - gap * 2.0).max(12.0);

                    // Left source segments stacked contiguously inside [y0 + 4 .. y0 + h - 4]
                    let src_h = (h - 8.0).max(12.0);
                    let s0_top = y0 + 4.0;
                    let s0_bot = s0_top + src_h * w0;
                    let s1_top = s0_bot;
                    let s1_bot = s1_top + src_h * w1;
                    let s2_top = s1_bot;
                    let s2_bot = y0 + h - 4.0;

                    // Right target segments spaced to align with the 3 right-side icon tiles
                    let d0_top = y0;
                    let d0_bot = d0_top + avail_h * w0;
                    let d1_top = d0_bot + gap;
                    let d1_bot = d1_top + avail_h * w1;
                    let d2_top = d1_bot + gap;
                    let d2_bot = y0 + h;

                    let bands = [
                        (s0_top, s0_bot, d0_top, d0_bot),
                        (s1_top, s1_bot, d1_top, d1_bot),
                        (s2_top, s2_bot, d2_top, d2_bot),
                    ];

                    let steps = 20usize;
                    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);

                    for (ly0, ly1, ry0, ry1) in bands {
                        let mut pb = PathBuilder::fill();
                        for i in 0..=steps {
                            let t = i as f32 / steps as f32;
                            let x = x0 + w * t;
                            let y = ly0 + (ry0 - ly0) * smooth(t);
                            if i == 0 {
                                pb.move_to(point(px(x), px(y)));
                            } else {
                                pb.line_to(point(px(x), px(y)));
                            }
                        }
                        for i in (0..=steps).rev() {
                            let t = i as f32 / steps as f32;
                            let x = x0 + w * t;
                            let y = ly1 + (ry1 - ly1) * smooth(t);
                            pb.line_to(point(px(x), px(y)));
                        }
                        pb.close();
                        if let Ok(path) = pb.build() {
                            window.paint_path(path, ribbon_col);
                        }

                        // Crisp top & bottom edge highlight
                        let mut top_edge = PathBuilder::stroke(px(1.0));
                        let mut bot_edge = PathBuilder::stroke(px(1.0));
                        for i in 0..=steps {
                            let t = i as f32 / steps as f32;
                            let x = x0 + w * t;
                            let yt = ly0 + (ry0 - ly0) * smooth(t);
                            let yb = ly1 + (ry1 - ly1) * smooth(t);
                            if i == 0 {
                                top_edge.move_to(point(px(x), px(yt)));
                                bot_edge.move_to(point(px(x), px(yb)));
                            } else {
                                top_edge.line_to(point(px(x), px(yt)));
                                bot_edge.line_to(point(px(x), px(yb)));
                            }
                        }
                        if let Ok(p) = top_edge.build() {
                            window.paint_path(p, border_col);
                        }
                        if let Ok(p) = bot_edge.build() {
                            window.paint_path(p, border_col);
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
                .justify_between()
                .py(px(6.0))
                .items_center()
                .child(div().text_size(px(11.0)).font_weight(FontWeight::BOLD).text_color(fg).child(format!("{cpu_w:.1} W")))
                .child(div().text_size(px(10.0)).font_weight(FontWeight::BOLD).text_color(fg).child(format!("{gpu_w:.2} W")))
                .child(div().text_size(px(11.0)).font_weight(FontWeight::BOLD).text_color(fg).child(format!("{other_w:.1} W"))),
        )
}

pub fn render(
    st: BatteryViewState<'_>,
    fg: Hsla,
    chip_bg: Hsla,
    track: Hsla,
    sep: Hsla,
    dark: bool,
    cx: &mut Context<SysMonView>,
) -> AnyElement {
    let s = st.snap;
    let b = &s.battery;
    let c: ConservationState = s.conservation;
    let cons_on = c.conservation_on;

    let glass_pill_bg: Hsla = if dark { rgba(0xFFFFFF18).into() } else { rgba(0x00000010).into() };
    let glass_rim: Hsla = if dark { rgba(0xFFFFFF2E).into() } else { rgba(0x0000001F).into() };

    let bypass_bg: Hsla = if cons_on { Hsla { a: 0.24, ..rgb(GREEN_RGB).into() } } else { glass_pill_bg };
    let bypass_rim: Hsla = if cons_on { Hsla { a: 0.65, ..rgb(GREEN_RGB).into() } } else { glass_rim };
    let bypass_fg: Hsla = if cons_on { rgb(GREEN_RGB).into() } else { fg };

    let topup_bg: Hsla = if st.top_up_force { Hsla { a: 0.26, ..rgb(AMBER_RGB).into() } } else { glass_pill_bg };
    let topup_rim: Hsla = if st.top_up_force { Hsla { a: 0.72, ..rgb(AMBER_RGB).into() } } else { glass_rim };
    let topup_fg: Hsla = if st.top_up_force { rgb(AMBER_RGB).into() } else { fg };

    let pct_frac = (f32::from(b.pct.min(100)) / 100.0).clamp(0.0, 1.0);
    let bar_rgb = if st.heat_tripped {
        RED_RGB
    } else if st.top_up_force {
        AMBER_RGB
    } else if cons_on && b.on_ac {
        GREEN_RGB
    } else if b.pct <= 20 {
        RED_RGB
    } else {
        CYAN_RGB
    };
    let bar_fill: Hsla = rgb(bar_rgb).into();

    let total_w = b.power_w.abs();
    let flow_main = if !b.present {
        "AC Power".into()
    } else if st.heat_tripped && b.on_ac {
        "Paused · ≥40°C".into()
    } else if cons_on && b.on_ac && !b.charging && !b.discharging {
        "0.0 W".into()
    } else {
        format!("{total_w:.1} W")
    };
    let flow_sub: &'static str = if !b.present {
        "No Battery"
    } else if st.heat_tripped {
        "Heat Guard Active"
    } else if st.top_up_force {
        "Force Charging"
    } else if cons_on && b.on_ac && !b.charging && !b.discharging {
        "Bypass Active"
    } else if b.charging {
        "Charging"
    } else if b.discharging {
        "Discharging"
    } else {
        "AC Power"
    };

    let gpu_w = s.gpu_power_w.unwrap_or((total_w * 0.14).max(0.0));
    let cpu_share = ((f32::from(s.cpu_pct.max(12)) / 100.0) * 0.65).clamp(0.25, 0.65);
    let cpu_w = (total_w - gpu_w).max(0.0) * cpu_share;
    let other_w = (total_w - gpu_w - cpu_w).max(0.0);

    let flow_bg: Hsla = if st.heat_tripped {
        Hsla { a: 0.20, ..rgb(RED_RGB).into() }
    } else if st.top_up_force {
        Hsla { a: 0.20, ..rgb(AMBER_RGB).into() }
    } else if cons_on && b.on_ac {
        Hsla { a: 0.18, ..rgb(GREEN_RGB).into() }
    } else {
        Hsla { a: 0.18, ..rgb(BLUE_RGB).into() }
    };

    let bat_temp_str = b.temp_c.map_or_else(|| "--°C".into(), |t| format!("{t:.0}°C"));
    let bat_temp_hot = b.temp_c.is_some_and(|t| t >= HEAT_LIMIT_C);
    let heat_col_rgb = if st.heat_tripped {
        RED_RGB
    } else if st.top_up_force && bat_temp_hot {
        AMBER_RGB
    } else if st.heat_protection {
        CYAN_RGB
    } else {
        0x94A3B8
    };
    let heat_fg: Hsla = if st.heat_tripped || st.heat_protection { rgb(heat_col_rgb).into() } else { fg };

    let health_col = if b.health_pct >= 80 { GREEN_RGB } else if b.health_pct >= 60 { AMBER_RGB } else { RED_RGB };

    v_flex()
        .w_full()
        .flex_1()
        .gap(px(10.0))
        // 1. Top AlDente Capsule Row: [Limit: 80%]  [Bypass (-)] [Top Up (+)] [Grid]
        .child(
            h_flex()
                .w_full()
                .gap(px(6.0))
                .items_center()
                .child(
                    div()
                        .h(px(34.0))
                        .px(px(11.0))
                        .rounded_full()
                        .bg(glass_pill_bg)
                        .border_1()
                        .border_color(glass_rim)
                        .flex()
                        .items_center()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child(if cons_on { "Limit: 80%" } else { "Limit: 100%" }),
                )
                .child(div().flex_1())
                .child(
                    h_flex()
                        .id("easybattery-bypass-btn")
                        .h(px(34.0))
                        .px(px(11.0))
                        .gap(px(6.0))
                        .rounded_full()
                        .bg(bypass_bg)
                        .border_1()
                        .border_color(bypass_rim)
                        .items_center()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|me, _, _, cx| {
                                cx.stop_propagation();
                                me.toggle_bypass(cx);
                            }),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(bypass_fg)
                                .child(if cons_on { "Bypass" } else { "Bypass" }),
                        )
                        .child(
                            div()
                                .w(px(17.0))
                                .h(px(17.0))
                                .rounded_full()
                                .border_1()
                                .border_color(bypass_fg)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(Icon::new(L::ShieldCheck).size(px(10.5)).text_color(bypass_fg)),
                        ),
                )
                .child(
                    h_flex()
                        .id("easybattery-topup-btn")
                        .h(px(34.0))
                        .px(px(11.0))
                        .gap(px(6.0))
                        .rounded_full()
                        .bg(topup_bg)
                        .border_1()
                        .border_color(topup_rim)
                        .items_center()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|me, _, _, cx| {
                                cx.stop_propagation();
                                me.toggle_top_up(cx);
                            }),
                        )
                        .child(div().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(topup_fg).child("Top Up"))
                        .child(
                            div()
                                .w(px(17.0))
                                .h(px(17.0))
                                .rounded_full()
                                .border_1()
                                .border_color(topup_fg)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(topup_fg)
                                .child("+"),
                        ),
                )
                .child(
                    div()
                        .id("easybattery-details-btn")
                        .w(px(34.0))
                        .h(px(34.0))
                        .rounded_full()
                        .bg(if st.details_open { Hsla { a: 0.24, ..rgb(CYAN_RGB).into() } } else { glass_pill_bg })
                        .border_1()
                        .border_color(if st.details_open { Hsla { a: 0.65, ..rgb(CYAN_RGB).into() } } else { glass_rim })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|me, _, _, cx| {
                                cx.stop_propagation();
                                me.battery_details_open = !me.battery_details_open;
                                cx.notify();
                            }),
                        )
                        .child(Icon::new(L::LayoutGrid).size(px(14.5)).text_color(if st.details_open { rgb(CYAN_RGB).into() } else { fg })),
                ),
        )
        // 2. AlDente Charge Slider Bar with iconic tall white vertical 80% handle
        .child(
            div()
                .relative()
                .w_full()
                .h(px(34.0))
                .py(px(4.0))
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h_full()
                        .rounded_full()
                        .bg(track)
                        .border_1()
                        .border_color(glass_rim)
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(relative(pct_frac))
                                .bg(Hsla { a: 0.36, ..bar_fill })
                                .rounded_full(),
                        )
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
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(Hsla { a: 0.85, ..fg })
                                        .child(if b.charging { "+" } else if b.discharging { "−" } else { "•" }),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(Hsla { a: 0.72, ..fg })
                                        .child(bat_temp_str.clone()),
                                ),
                        ),
                )
                .when(cons_on, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top(px(0.0))
                            .bottom(px(0.0))
                            .left(relative(0.80))
                            .w(px(5.0))
                            .rounded_full()
                            .bg(rgb(0xFFFFFF)),
                    )
                }),
        )
        // 3. Hero AlDente Power Flow Diagram (Collapsed Screenshot 2 / Expanded Curved Sankey Screenshot 3!)
        .child(
            h_flex()
                .w_full()
                .h(px(132.0))
                .gap(px(6.0))
                // Left Battery capsule
                .child(
                    div()
                        .w(px(if st.expanded { 34.0 } else { 46.0 }))
                        .h_full()
                        .rounded(px(16.0))
                        .bg(glass_pill_bg)
                        .border_1()
                        .border_color(glass_rim)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(if b.charging { L::BatteryCharging } else { L::Battery }).size(px(18.0)).text_color(fg)),
                )
                // Center Power Flow block
                .child(
                    v_flex()
                        .when(!st.expanded, |d| d.flex_1())
                        .when(st.expanded, |d| d.w(px(88.0)))
                        .h_full()
                        .rounded(px(12.0))
                        .bg(flow_bg)
                        .border_1()
                        .border_color(glass_rim)
                        .items_center()
                        .justify_center()
                        .gap(px(2.0))
                        .child(div().text_size(px(if st.expanded { 14.0 } else { 17.0 })).font_weight(FontWeight::BOLD).text_color(fg).child(flow_main))
                        .child(div().text_size(px(9.5)).text_color(Hsla { a: 0.75, ..fg }).child(flow_sub)),
                )
                // Laptop node (click to expand/collapse Sankey!)
                .child(
                    div()
                        .id("easybattery-flow-expand")
                        .relative()
                        .w(px(if st.expanded { 34.0 } else { 46.0 }))
                        .h_full()
                        .rounded(px(16.0))
                        .bg(glass_pill_bg)
                        .border_1()
                        .border_color(if st.expanded { Hsla { a: 0.65, ..rgb(CYAN_RGB).into() } } else { glass_rim })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|me, _, _, cx| {
                                cx.stop_propagation();
                                me.battery_flow_expanded = !me.battery_flow_expanded;
                                cx.notify();
                            }),
                        )
                        .child(Icon::new(L::Monitor).size(px(18.0)).text_color(rgb(CYAN_RGB)))
                        .when(!st.expanded, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .top(px(-4.0))
                                    .right(px(-4.0))
                                    .w(px(18.0))
                                    .h(px(18.0))
                                    .rounded_full()
                                    .bg(rgb(CYAN_RGB))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(10.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0x090D16))
                                    .child("3"),
                            )
                        }),
                )
                // Expanded Curved Sankey Ribbons + 3 Right Icon Tiles (Screenshot 3!)
                .when(st.expanded, |d| {
                    d.child(sankey_ribbons(cpu_w, gpu_w, other_w, fg, dark)).child(
                        v_flex()
                            .w(px(36.0))
                            .h_full()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .w_full()
                                    .flex_1()
                                    .rounded(px(10.0))
                                    .bg(glass_pill_bg)
                                    .border_1()
                                    .border_color(glass_rim)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(Icon::new(L::Cpu).size(px(14.0)).text_color(rgb(CYAN_RGB))),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(26.0))
                                    .rounded(px(9.0))
                                    .bg(glass_pill_bg)
                                    .border_1()
                                    .border_color(glass_rim)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(Icon::new(L::Monitor).size(px(12.5)).text_color(rgb(AMBER_RGB))),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .flex_1()
                                    .rounded(px(10.0))
                                    .bg(glass_pill_bg)
                                    .border_1()
                                    .border_color(glass_rim)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(div().text_size(px(13.0)).font_weight(FontWeight::BOLD).text_color(Hsla { a: 0.78, ..fg }).child("···")),
                            ),
                    )
                }),
        )
        // 4. Compact Battery Temp + 40°C Heat Protection bar (always 1-click accessible)
        .child(
            h_flex()
                .id("easybattery-heat-toggle")
                .w_full()
                .h(px(32.0))
                .px(px(11.0))
                .rounded(px(12.0))
                .bg(glass_pill_bg)
                .border_1()
                .border_color(if st.heat_tripped { Hsla { a: 0.65, ..rgb(RED_RGB).into() } } else { glass_rim })
                .items_center()
                .justify_between()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|me, _, _, cx| {
                        cx.stop_propagation();
                        me.toggle_heat_protection(cx);
                    }),
                )
                .child(
                    h_flex()
                        .gap(px(6.0))
                        .items_center()
                        .child(Icon::new(L::Thermometer).size(px(13.5)).text_color(heat_fg))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(fg)
                                .child(format!("Battery {bat_temp_str} · Heat Guard 40°C")),
                        ),
                )
                .child(toggle_pill(st.heat_protection, heat_col_rgb, track)),
        )
        // 5. Optional Details Drawer (toggled by the top-right Grid icon: Health, Cycles, Capacity, EasyAwake)
        .when(st.details_open, |d| {
            d.child(
                v_flex()
                    .w_full()
                    .p(px(9.0))
                    .gap(px(7.0))
                    .rounded(px(14.0))
                    .bg(chip_bg)
                    .border_1()
                    .border_color(glass_rim)
                    .child(
                        h_flex()
                            .w_full()
                            .gap(px(8.0))
                            .items_center()
                            .justify_between()
                            .child(
                                h_flex()
                                    .gap(px(6.0))
                                    .items_center()
                                    .child(ring_gauge(
                                        30.0,
                                        3.0,
                                        vec![(f32::from(b.health_pct) / 100.0, health_col)],
                                        track,
                                        format!("{}%", b.health_pct),
                                        None,
                                        fg,
                                        8.0,
                                        0.0,
                                    ))
                                    .child(
                                        v_flex()
                                            .child(div().text_size(px(9.0)).text_color(Hsla { a: 0.65, ..fg }).child("Health"))
                                            .child(div().text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD).text_color(fg).child(format!("{}%", b.health_pct))),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .child(div().text_size(px(9.0)).text_color(Hsla { a: 0.65, ..fg }).child("Cycles"))
                                    .child(div().text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD).text_color(fg).child(b.cycle_count.map_or_else(|| "--".into(), |n| n.to_string()))),
                            )
                            .child(
                                v_flex()
                                    .child(div().text_size(px(9.0)).text_color(Hsla { a: 0.65, ..fg }).child("Capacity"))
                                    .child(div().text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD).text_color(fg).child(if b.full_charged_wh > 0.0 { format!("{:.0}/{:.0} Wh", b.remaining_wh, b.full_charged_wh) } else { "--".into() })),
                            )
                            .child(
                                v_flex()
                                    .child(div().text_size(px(9.0)).text_color(Hsla { a: 0.65, ..fg }).child("Voltage"))
                                    .child(div().text_size(px(11.0)).font_weight(FontWeight::SEMIBOLD).text_color(fg).child(if b.voltage_v > 0.0 { format!("{:.2} V", b.voltage_v) } else { "--".into() })),
                            ),
                    )
                    .child(
                        h_flex()
                            .id("easybattery-awake-toggle")
                            .w_full()
                            .pt(px(5.0))
                            .border_t_1()
                            .border_color(sep)
                            .items_center()
                            .justify_between()
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|me, _, _, cx| {
                                    cx.stop_propagation();
                                    me.toggle_awake(cx);
                                }),
                            )
                            .child(
                                h_flex()
                                    .gap(px(6.0))
                                    .items_center()
                                    .child(Icon::new(L::Coffee).size(px(13.0)).text_color(if st.awake_on { rgb(AMBER_RGB).into() } else { fg }))
                                    .child(div().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(fg).child("EasyAwake (Keep Screen Awake)")),
                            )
                            .child(toggle_pill(st.awake_on, AMBER_RGB, track)),
                    ),
            )
        })
        // Optional subtle status note
        .when_some(st.status_note, |d, note| {
            d.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(3.5))
                    .rounded(px(9.0))
                    .bg(Hsla { a: 0.14, ..rgb(AMBER_RGB).into() })
                    .text_size(px(9.5))
                    .text_color(Hsla { a: 0.88, ..fg })
                    .child(note.to_string()),
            )
        })
        // 6. AlDente-style "Using Significant Energy" Glass Card
        .child(
            v_flex()
                .w_full()
                .flex_1()
                .p(px(12.0))
                .gap(px(6.0))
                .rounded(px(18.0))
                .bg(glass_pill_bg)
                .border_1()
                .border_color(glass_rim)
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Hsla { a: 0.72, ..fg })
                        .child("Using Significant Energy"),
                )
                .children(s.top_cpu_procs.iter().take(if st.details_open { 2 } else { 4 }).map(|p| {
                    h_flex()
                        .w_full()
                        .gap(px(8.0))
                        .items_center()
                        .justify_between()
                        .child(
                            h_flex()
                                .flex_1()
                                .gap(px(8.0))
                                .items_center()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .w(px(20.0))
                                        .h(px(20.0))
                                        .rounded_full()
                                        .bg(track)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .flex_shrink_0()
                                        .child(Icon::new(L::AppWindow).size(px(11.0)).text_color(rgb(CYAN_RGB))),
                                )
                                .child(div().flex_1().overflow_hidden().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(fg).child(p.name.clone())),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(Hsla { a: 0.72, ..fg })
                                .child(format!("{:.1}%", p.cpu_pct)),
                        )
                })),
        )
        .into_any_element()
}
