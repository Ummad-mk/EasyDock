use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, TitleBar, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::select_box::{Choice, select_box};
use crate::settings::{self, Settings};
use crate::settings_nav::{Place, Sub};
use crate::t;
use crate::theme::{self, Palette};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    General,
    Appearance,
    Layout,
    Files,
    Actions,
    Tags,
    Dock,
    Desktop,
    FileTypes,
    Ferry,
    Search,
    Addons,
    Speed,
    Organizer,
    Look,
    Advanced,
    About,
}

impl Page {
    pub fn label(self) -> &'static str {
        match self {
            Page::Dock => t!("Dock"),
            _ => t!("Ayarlar"),
        }
    }
}

#[derive(Default)]
struct UiState {
    hg_focus: Vec<FocusHandle>,
}

impl Global for UiState {}

fn ui(cx: &mut App) -> &mut UiState {
    if !cx.has_global::<UiState>() {
        cx.set_global(UiState::default());
    }
    cx.global_mut::<UiState>()
}

pub(crate) fn part_at(_len: usize, _sub: Sub) {}
pub(crate) fn note_as(_sub: Sub) {}

pub fn open_page(_page: Page, cx: &mut App) {
    open_dock_settings(cx);
}

pub fn open_place(_place: Place, cx: &mut App) {
    open_dock_settings(cx);
}

pub fn open_dock_settings(cx: &mut App) {
    let existing = cx
        .windows()
        .into_iter()
        .find_map(|h| h.downcast::<DockSettingsView>());
    if let Some(handle) = existing {
        let _ = handle.update(cx, |_, window, _| {
            window.activate_window();
        });
        return;
    }
    let bounds = Bounds::centered(None, size(px(820.), px(700.)), cx);
    let opts = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("Cool Dock Settings".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        window_min_size: Some(size(px(540.), px(420.))),
        ..Default::default()
    };
    let _ = cx.open_window(opts, |window, cx| {
        cx.new(|cx| DockSettingsView::new(window, cx))
    });
}

struct DockSettingsView {
    scroll: ScrollHandle,
}

impl DockSettingsView {
    fn new(_window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            scroll: ScrollHandle::new(),
        }
    }
}

impl Render for DockSettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window);
        let s = cx.global::<Settings>().clone();
        let items = crate::dock_page::page(&p, &s, None, None);

        v_flex()
            .size_full()
            .bg(p.window_bg)
            .text_color(p.text)
            .child(TitleBar::new().child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Cool Dock Settings")))
            .child(
                div()
                    .id("dock-settings-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px_6()
                    .py_4()
                    .child(
                        v_flex()
                            .max_w(px(760.))
                            .mx_auto()
                            .gap_3()
                            .children(items),
                    ),
            )
    }
}

// ---------------------------------------------------------------- controls

pub(crate) fn switch(
    id: impl Into<ElementId>,
    p: &Palette,
    on: bool,
    toggle: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let id: ElementId = id.into();
    let track: AnyElement = if p.liquid {
        crate::liquid::switch_track(id, p, on, false, toggle)
    } else {
        let knob = if on { p.accent_text } else { p.text_secondary };
        h_flex()
            .id(id)
            .w(px(40.))
            .h(px(20.))
            .px(px(3.))
            .items_center()
            .rounded_full()
            .border_1()
            .tab_index(0)
            .when(on, |d| d.bg(p.accent).border_color(p.accent).justify_end())
            .when(!on, |d| d.border_color(p.text_secondary).hover(|s| s.bg(p.hover)))
            .child(div().size(px(12.)).rounded_full().bg(knob))
            .on_click(move |_, window, cx| toggle(window, cx))
            .into_any_element()
    };
    h_flex()
        .gap_3()
        .items_center()
        .child(div().text_sm().text_color(p.text_secondary).child(if on { t!("Açık") } else { t!("Kapalı") }))
        .child(track)
        .into_any_element()
}

pub(crate) fn sw(id: &'static str, p: &Palette, on: bool, set: fn(&mut Settings, bool)) -> AnyElement {
    switch(id, p, on, move |_, cx| settings::update(cx, |s| set(s, !on)))
}

pub(crate) fn dropdown<T: Copy + PartialEq + 'static>(
    id: &'static str,
    p: &Palette,
    current: T,
    options: Vec<(T, String)>,
    set: fn(&mut Settings, T),
) -> AnyElement {
    dropdown_with_disabled(id, p, current, options, |_| false, set)
}

pub(crate) fn dropdown_with_disabled<T: Copy + PartialEq + 'static>(
    id: &'static str,
    p: &Palette,
    current: T,
    options: Vec<(T, String)>,
    is_disabled: impl Fn(T) -> bool + Copy + 'static,
    set: fn(&mut Settings, T),
) -> AnyElement {
    let label = options
        .iter()
        .find(|(v, _)| *v == current)
        .map(|(_, l)| l.clone())
        .unwrap_or_default();
    select_box(id, p, label, move |_| {
        options
            .iter()
            .map(|(v, l)| {
                let v = *v;
                let disabled = is_disabled(v);
                Choice::new(l.clone(), v == current, move |_, cx| {
                    if !disabled {
                        settings::update(cx, |s| set(s, v));
                    }
                })
                .disabled(disabled)
            })
            .collect()
    })
}

pub(crate) fn button(
    id: impl Into<ElementId>,
    p: &Palette,
    label: impl Into<SharedString>,
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .h(px(32.))
        .px_4()
        .flex()
        .items_center()
        .rounded(theme::RADIUS_SM)
        .bg(p.hover)
        .border_1()
        .border_color(p.border)
        .text_sm()
        .cursor_pointer()
        .tab_index(0)
        .hover(|s| s.bg(p.pressed))
        .active(|s| s.opacity(0.8))
        .child(label.into())
        .on_click(move |_, window, cx| run(window, cx))
        .into_any_element()
}

pub(crate) const WORDS_MIN: f32 = 120.0;

pub(crate) fn beside(control: AnyElement) -> Div {
    h_flex().flex_shrink_0().max_w_full().ml_auto().child(control)
}

pub(crate) fn card_body(
    p: &Palette,
    icon: L,
    title: SharedString,
    desc: Option<SharedString>,
    control: Option<AnyElement>,
) -> Div {
    h_flex()
        .min_h(px(64.))
        .px_4()
        .py_3()
        .gap_x_4()
        .gap_y_2()
        .items_center()
        .flex_wrap()
        .child(
            h_flex()
                .flex_1()
                .min_w(px(WORDS_MIN + 34.))
                .gap_4()
                .items_center()
                .child(Icon::new(icon).size(px(18.)).flex_shrink_0().text_color(p.text))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(div().text_sm().child(title))
                        .children(desc.map(|d| div().text_xs().text_color(p.text_secondary).child(d))),
                ),
        )
        .children(control.map(beside))
}

pub(crate) fn shell(p: &Palette) -> Div {
    v_flex().w_full().rounded(theme::RADIUS).bg(p.hover).border_1().border_color(p.border)
}

pub(crate) fn card(
    p: &Palette,
    icon: L,
    title: &str,
    desc: Option<&str>,
    control: AnyElement,
) -> AnyElement {
    shell(p)
        .child(card_body(
            p,
            icon,
            title.to_string().into(),
            desc.map(|d| d.to_string().into()),
            Some(control),
        ))
        .into_any_element()
}

pub(crate) fn section(p: &Palette, title: &str) -> AnyElement {
    div()
        .pt_3()
        .pb_1()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text_secondary)
        .child(title.to_string())
        .into_any_element()
}

// ---------------------------------------------------------------- sliders

const SLIDER_W: f32 = 180.0;
const THUMB: f32 = 16.0;

static SLIDER_HELD: AtomicUsize = AtomicUsize::new(usize::MAX);
static HG_DRAG: AtomicUsize = AtomicUsize::new(usize::MAX);

#[derive(Clone)]
struct SliderDrag(usize);

struct SliderGhost;
impl Render for SliderGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn slider_position_at(x: f32, left: f32, width: f32, thumb_w: f32, max: u8) -> u8 {
    let usable = (width - thumb_w).max(1.0);
    let frac = ((x - left - thumb_w / 2.0) / usable).clamp(0.0, 1.0);
    (frac * f32::from(max)).round() as u8
}

fn slider_key_in(now: u8, key: &str, shift: bool, max: u8, big: u8) -> Option<u8> {
    let step = if shift { big } else { 1 };
    match key {
        "left" | "down" => Some(now.saturating_sub(step)),
        "right" | "up" => Some(now.saturating_add(step).min(max)),
        "home" => Some(0),
        "end" => Some(max),
        "pageup" => Some(now.saturating_add(big).min(max)),
        "pagedown" => Some(now.saturating_sub(big)),
        _ => None,
    }
}

pub(crate) type SliderStep = Rc<dyn Fn(u8, &mut App)>;
pub(crate) type SliderEnd = Rc<dyn Fn(&mut App)>;

#[derive(Clone)]
pub(crate) struct SliderSpec {
    pub id: usize,
    pub max: u8,
    pub big: u8,
    pub get: Rc<dyn Fn(&App) -> u8>,
    pub apply: SliderStep,
    pub release: Option<SliderEnd>,
}

pub(crate) fn slider_for(
    spec: SliderSpec,
    p: &Palette,
    value: u8,
    focus: FocusHandle,
    dragging: bool,
) -> AnyElement {
    let id = spec.id;
    let max = spec.max.max(1);
    let value = value.min(max);
    let frac = f32::from(value) / f32::from(max);
    let liquid = p.liquid;
    let thumb_w = if liquid { crate::liquid::SL_REST_W } else { THUMB };
    let group: Option<SharedString> = liquid.then(|| format!("hg-slider-{id}").into());
    let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let (apply_down, apply_drag, apply_key) = (spec.apply.clone(), spec.apply.clone(), spec.apply.clone());
    let (b_down, f_down) = (bounds.clone(), focus.clone());
    let (b_drag, b_probe) = (bounds.clone(), bounds.clone());
    let root = div()
        .id(("hg-slider", id))
        .when_some(group.clone(), |d, g| d.group(g))
        .relative()
        .w(px(SLIDER_W))
        .h(px(24.))
        .flex_shrink_0()
        .cursor_pointer()
        .rounded(px(12.))
        .border_1()
        .border_color(transparent_black())
        .track_focus(&focus)
        .focus(|s| s.border_color(p.accent))
        .child(canvas(move |b, _, _| b_probe.set(b), |_, _, _, _| {}).absolute().top_0().left_0().size_full());
    let root = if let Some(group) = group {
        let (track, lane) = crate::liquid::slider_parts(id, group, p, SLIDER_W - 2.0 * crate::liquid::SL_BORDER, frac, dragging);
        root.child(track).child(lane)
    } else {
        root.child(
            div()
                .absolute()
                .left(px(THUMB / 2.0))
                .right(px(THUMB / 2.0))
                .top(px(10.))
                .h(px(4.))
                .rounded_full()
                .bg(p.pressed)
                .child(div().h_full().rounded_full().bg(p.accent).w(relative(frac))),
        )
        .child(
            div().absolute().top(px(3.)).left_0().right(px(THUMB)).h(px(THUMB)).child(
                div()
                    .absolute()
                    .top_0()
                    .left(relative(frac))
                    .size(px(THUMB))
                    .rounded_full()
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(p.border)
                    .child(div().m(px(4.)).size(px(8.)).rounded_full().bg(p.accent)),
            ),
        )
    };
    let root = root
        .on_mouse_down(MouseButton::Left, move |e, window, cx| {
            window.focus(&f_down, cx);
            SLIDER_HELD.store(id, Ordering::Relaxed);
            let b = b_down.get();
            apply_down(slider_position_at(f32::from(e.position.x), f32::from(b.left()), f32::from(b.size.width), thumb_w, max), cx);
            cx.stop_propagation();
        })
        .on_drag(SliderDrag(id), |_, _, _, cx| cx.new(|_| SliderGhost))
        .on_drag_move(move |e: &DragMoveEvent<SliderDrag>, window, cx| {
            if e.drag(cx).0 == id {
                if liquid && HG_DRAG.swap(id, Ordering::Relaxed) != id {
                    window.refresh();
                }
                let b = b_drag.get();
                apply_drag(slider_position_at(f32::from(e.event.position.x), f32::from(b.left()), f32::from(b.size.width), thumb_w, max), cx);
            }
        })
        .capture_key_down({
            let get = spec.get.clone();
            let big = spec.big;
            move |ev: &KeyDownEvent, _, cx| {
                let now = get(cx);
                if let Some(v) = slider_key_in(now, ev.keystroke.key.as_str(), ev.keystroke.modifiers.shift, max, big) {
                    apply_key(v, cx);
                    cx.stop_propagation();
                }
            }
        });
    let release = spec.release.clone();
    if !liquid && release.is_none() {
        return root.into_any_element();
    }
    let (release_in, release_out) = (release.clone(), release);
    root.on_mouse_up(MouseButton::Left, move |_, window, cx| {
        HG_DRAG.store(usize::MAX, Ordering::Relaxed);
        window.refresh();
        if let Some(r) = &release_in
            && SLIDER_HELD.swap(usize::MAX, Ordering::Relaxed) == id
        {
            r(cx);
        }
    })
    .on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
        HG_DRAG.store(usize::MAX, Ordering::Relaxed);
        window.refresh();
        if let Some(r) = &release_out
            && SLIDER_HELD.swap(usize::MAX, Ordering::Relaxed) == id
        {
            r(cx);
        }
    })
    .into_any_element()
}

pub(crate) fn slider_frozen(p: &Palette, value: u8, max: u8) -> AnyElement {
    let frac = if max == 0 { 0.0 } else { (value.min(max) as f32) / (max as f32) };
    div()
        .relative()
        .w(px(SLIDER_W))
        .h(px(24.))
        .flex_shrink_0()
        .opacity(0.42)
        .child(
            div()
                .absolute()
                .left(px(THUMB / 2.0))
                .right(px(THUMB / 2.0))
                .top(px(10.))
                .h(px(4.))
                .rounded_full()
                .bg(p.pressed)
                .child(div().h_full().rounded_full().bg(p.text_secondary).w(relative(frac))),
        )
        .child(
            div().absolute().top(px(3.)).left_0().right(px(THUMB)).h(px(THUMB)).child(
                div()
                    .absolute()
                    .top_0()
                    .left(relative(frac))
                    .size(px(THUMB))
                    .rounded_full()
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(p.border)
                    .child(div().m(px(4.)).size(px(8.)).rounded_full().bg(p.text_secondary)),
            ),
        )
        .into_any_element()
}

pub(crate) fn slider_dragged(cx: &App, id: usize) -> bool {
    if !cx.has_active_drag() {
        HG_DRAG.store(usize::MAX, Ordering::Relaxed);
        return false;
    }
    HG_DRAG.load(Ordering::Relaxed) == id
}

pub(crate) fn hg_focus(cx: &mut App, i: usize) -> FocusHandle {
    while ui(cx).hg_focus.len() <= i {
        let h = cx.focus_handle();
        ui(cx).hg_focus.push(h);
    }
    ui(cx).hg_focus[i].clone()
}
