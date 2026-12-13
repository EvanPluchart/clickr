//! Interface GPUI. Rien n'est redessiné tant que rien ne change :
//! hors clic, l'application dort (0 % CPU).

use crate::{
    config::{self as cfg, Config},
    engine::{Engine, EngineEvent},
    system::{self, Hotkey},
};
use gpui::{
    AnyElement, ClickEvent, Context, Div, FocusHandle, FontWeight, KeyDownEvent, Keystroke,
    MouseButton, MouseDownEvent, ScrollEvent, Stateful, Task, Window, WindowControlArea, div,
    linear_color_stop, linear_gradient, prelude::*, px, rgb, rgba, svg,
};
use std::time::{Duration, Instant};

// ─────────────────────────────────── Thème ───────────────────────────────────

const BG: u32 = 0x0D0E12;
const SURFACE: u32 = 0x15171D;
const FIELD: u32 = 0x1C1F27;
const FIELD_HOVER: u32 = 0x232733;
const BORDER: u32 = 0x262A34;
const TEXT: u32 = 0xE9EBF1;
const MUTED: u32 = 0x8B91A1;
const DIM: u32 = 0x5C6272;
const ACCENT: u32 = 0x7C6CFF;
const ACCENT_2: u32 = 0x4F8BFF;
const ACCENT_SOFT: u32 = 0x7C6CFF26;
const SUCCESS: u32 = 0x3DDC97;
const WARNING: u32 = 0xFFB547;
const DANGER: u32 = 0xFF5C7A;
const DANGER_2: u32 = 0xFF7A59;

const UI_FONT: &str = "Segoe UI";
const ICON_FONT: &str = "Segoe Fluent Icons";

/// Délai avant le premier clic quand on démarre depuis le bouton,
/// pour avoir le temps de placer la souris sur le jeu.
const START_DELAY: Duration = Duration::from_secs(3);

// ──────────────────────────────── Champs numériques ──────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Hours,
    Minutes,
    Seconds,
    Millis,
    Jitter,
    Count,
    X,
    Y,
}

impl Field {
    const ORDER: [Field; 8] = [
        Field::Hours,
        Field::Minutes,
        Field::Seconds,
        Field::Millis,
        Field::Jitter,
        Field::Count,
        Field::X,
        Field::Y,
    ];

    fn id(self) -> &'static str {
        match self {
            Field::Hours => "f-hours",
            Field::Minutes => "f-minutes",
            Field::Seconds => "f-seconds",
            Field::Millis => "f-millis",
            Field::Jitter => "f-jitter",
            Field::Count => "f-count",
            Field::X => "f-x",
            Field::Y => "f-y",
        }
    }

    fn range(self) -> (i64, i64) {
        match self {
            Field::Hours => (0, 99),
            Field::Minutes | Field::Seconds => (0, 59),
            Field::Millis => (0, 999),
            Field::Jitter => (0, 60_000),
            Field::Count => (1, 99_999_999),
            Field::X | Field::Y => (-32_768, 32_767),
        }
    }

    fn get(self, c: &Config) -> i64 {
        match self {
            Field::Hours => c.hours as i64,
            Field::Minutes => c.minutes as i64,
            Field::Seconds => c.seconds as i64,
            Field::Millis => c.millis as i64,
            Field::Jitter => c.jitter_ms as i64,
            Field::Count => c.repeat_count as i64,
            Field::X => c.x as i64,
            Field::Y => c.y as i64,
        }
    }

    fn set(self, c: &mut Config, v: i64) {
        let (lo, hi) = self.range();
        let v = v.clamp(lo, hi);
        match self {
            Field::Hours => c.hours = v as u32,
            Field::Minutes => c.minutes = v as u32,
            Field::Seconds => c.seconds = v as u32,
            Field::Millis => c.millis = v as u32,
            Field::Jitter => c.jitter_ms = v as u32,
            Field::Count => c.repeat_count = v as u32,
            Field::X => c.x = v as i32,
            Field::Y => c.y = v as i32,
        }
    }

    fn visible(self, c: &Config) -> bool {
        match self {
            Field::Count => c.repeat == cfg::Repeat::Count,
            Field::X | Field::Y => c.position == cfg::Position::Fixed,
            _ => true,
        }
    }
}

/// Chiffre tapé, y compris sur un clavier AZERTY sans Maj (`&é"'(-è_çà`).
fn typed_digit(ks: &Keystroke) -> Option<i64> {
    const AZERTY: [(&str, i64); 10] = [
        ("&", 1),
        ("é", 2),
        ("\"", 3),
        ("'", 4),
        ("(", 5),
        ("-", 6),
        ("è", 7),
        ("_", 8),
        ("ç", 9),
        ("à", 0),
    ];
    let as_digit = |s: &str| {
        let mut it = s.chars();
        match (it.next(), it.next()) {
            (Some(c), None) if c.is_ascii_digit() => Some(c as i64 - '0' as i64),
            _ => AZERTY.iter().find(|(k, _)| *k == s).map(|(_, d)| *d),
        }
    };
    ks.key_char
        .as_deref()
        .and_then(as_digit)
        .or_else(|| as_digit(&ks.key))
}

// ─────────────────────────────────── Vue ─────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Arming(Instant),
    Running(Instant),
}

pub struct ClickrView {
    config: Config,
    engine: Engine,
    hotkey: Hotkey,
    focus: FocusHandle,
    editing: Option<Field>,
    /// Le prochain chiffre tapé remplace la valeur (comme un « tout sélectionner »).
    fresh_edit: bool,
    phase: Phase,
    picking: bool,
    capturing_hotkey: bool,
    hotkey_ok: bool,
    ticker: Option<Task<()>>,
    _events: Task<()>,
}

impl ClickrView {
    pub fn new(
        config: Config,
        engine: Engine,
        hotkey: Hotkey,
        events: flume::Receiver<EngineEvent>,
        cx: &mut Context<Self>,
    ) -> Self {
        // Pompe d'événements du moteur → UI. Endormie tant que rien n'arrive.
        let pump = cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv_async().await {
                if this
                    .update(cx, |view, cx| view.on_engine_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            config,
            engine,
            hotkey,
            focus: cx.focus_handle(),
            editing: None,
            fresh_edit: false,
            phase: Phase::Idle,
            picking: false,
            capturing_hotkey: false,
            hotkey_ok: true,
            ticker: None,
            _events: pump,
        }
    }

    fn locked(&self) -> bool {
        self.phase != Phase::Idle
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.engine.set_settings(self.config.clone());
        self.config.save();
        cx.notify();
    }

    fn on_engine_event(&mut self, event: EngineEvent, cx: &mut Context<Self>) {
        match event {
            EngineEvent::Arming(delay) => {
                self.phase = Phase::Arming(Instant::now() + delay);
                self.editing = None;
                self.start_ticker(cx);
            }
            EngineEvent::Started => {
                self.phase = Phase::Running(Instant::now());
                self.editing = None;
                self.start_ticker(cx);
            }
            EngineEvent::Stopped => {
                self.phase = Phase::Idle;
                self.ticker = None;
            }
            EngineEvent::Picked(result) => {
                self.picking = false;
                if let Some((x, y)) = result {
                    self.config.x = x;
                    self.config.y = y;
                    self.config.position = cfg::Position::Fixed;
                    self.changed(cx);
                }
            }
            EngineEvent::HotkeyRegistered(ok) => self.hotkey_ok = ok,
        }
        cx.notify();
    }

    /// Rafraîchit les compteurs 5 fois par seconde, uniquement pendant les clics.
    fn start_ticker(&mut self, cx: &mut Context<Self>) {
        if self.ticker.is_some() {
            return;
        }
        self.ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let alive = this.update(cx, |view, cx| {
                    cx.notify();
                    view.phase != Phase::Idle
                });
                if !matches!(alive, Ok(true)) {
                    break;
                }
            }
        }));
    }

    fn toggle_from_button(&mut self, cx: &mut Context<Self>) {
        self.editing = None;
        if self.engine.is_running() {
            self.engine.stop();
        } else {
            self.engine.set_settings(self.config.clone());
            self.engine.start(START_DELAY);
        }
        cx.notify();
    }

    fn begin_hotkey_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = None;
        self.capturing_hotkey = true;
        // Libère la touche actuelle pour pouvoir la recapturer dans la fenêtre.
        self.hotkey.set(0);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn end_hotkey_capture(&mut self, vk: Option<u32>, cx: &mut Context<Self>) {
        self.capturing_hotkey = false;
        if let Some(vk) = vk {
            self.config.hotkey_vk = vk;
            self.changed(cx);
        }
        self.hotkey.set(self.config.hotkey_vk);
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        if self.capturing_hotkey {
            if ks.key == "escape" {
                self.end_hotkey_capture(None, cx);
            } else if let Some(vk) = system::vk_from_key(&ks.key) {
                self.end_hotkey_capture(Some(vk), cx);
            }
            cx.stop_propagation();
            return;
        }

        let Some(field) = self.editing else { return };
        if self.locked() {
            return;
        }
        let current = field.get(&self.config);
        let next = match ks.key.as_str() {
            "backspace" => Some(if self.fresh_edit { 0 } else { current / 10 }),
            "delete" => Some(0),
            "up" => Some(current + 1),
            "down" => Some(current - 1),
            "enter" | "escape" => {
                self.editing = None;
                None
            }
            "tab" => {
                self.editing = Some(self.next_field(field, ks.modifiers.shift));
                self.fresh_edit = true;
                None
            }
            _ => typed_digit(ks).map(|d| {
                let base = if self.fresh_edit { 0 } else { current };
                let sign = if base < 0 { -1 } else { 1 };
                base.saturating_mul(10).saturating_add(sign * d)
            }),
        };
        if let Some(v) = next {
            self.fresh_edit = false;
            field.set(&mut self.config, v);
            self.changed(cx);
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn next_field(&self, from: Field, backwards: bool) -> Field {
        let fields: Vec<Field> = Field::ORDER
            .into_iter()
            .filter(|f| f.visible(&self.config))
            .collect();
        let i = fields.iter().position(|f| *f == from).unwrap_or(0);
        let n = fields.len();
        fields[if backwards {
            (i + n - 1) % n
        } else {
            (i + 1) % n
        }]
    }

    // ─────────────────────────────── Composants ──────────────────────────────

    fn num_field(&self, field: Field, unit: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let editing = self.editing == Some(field);
        let value = field.get(&self.config);
        div()
            .id(field.id())
            .h(px(36.))
            .px(px(10.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .rounded(px(8.))
            .bg(rgb(FIELD))
            .border_1()
            .border_color(if editing { rgb(ACCENT) } else { rgb(BORDER) })
            .when(editing, |d| d.bg(rgb(FIELD_HOVER)))
            .when(!self.locked(), |d| {
                d.cursor_text().hover(|s| s.bg(rgb(FIELD_HOVER)))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .text_size(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(value.to_string())
                    .when(editing, |d| {
                        d.child(div().ml(px(1.)).w(px(1.5)).h(px(16.)).bg(rgb(ACCENT)))
                    }),
            )
            .child(div().text_size(px(12.)).text_color(rgb(DIM)).child(unit))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                if this.locked() {
                    return;
                }
                this.capturing_hotkey = false;
                this.editing = Some(field);
                this.fresh_edit = true;
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .on_scroll(cx.listener(move |this, ev: &ScrollEvent, _, cx| {
                if this.locked() {
                    return;
                }
                let dy = ev.delta.pixel_delta(px(16.)).y;
                let step = if dy > px(0.) {
                    1
                } else if dy < px(0.) {
                    -1
                } else {
                    return;
                };
                let v = field.get(&this.config) + step;
                field.set(&mut this.config, v);
                this.changed(cx);
            }))
    }

    fn segmented<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        options: &[(T, &'static str)],
        current: T,
        apply: fn(&mut Config, T),
        cx: &mut Context<Self>,
    ) -> Div {
        let locked = self.locked();
        div()
            .flex_1()
            .flex()
            .p(px(3.))
            .gap(px(3.))
            .rounded(px(9.))
            .bg(rgb(FIELD))
            .border_1()
            .border_color(rgb(BORDER))
            .children(options.iter().enumerate().map(|(i, &(value, label))| {
                let selected = value == current;
                div()
                    .id((id, i))
                    .flex_1()
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .text_size(px(13.))
                    .whitespace_nowrap()
                    .when(selected, |d| {
                        d.bg(rgba(ACCENT_SOFT))
                            .text_color(rgb(TEXT))
                            .font_weight(FontWeight::SEMIBOLD)
                            .border_1()
                            .border_color(rgba(0x7C6CFF66))
                    })
                    .when(!selected, |d| {
                        d.text_color(rgb(MUTED)).when(!locked, |d| {
                            d.cursor_pointer()
                                .hover(|s| s.bg(rgb(FIELD_HOVER)).text_color(rgb(TEXT)))
                        })
                    })
                    .child(label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if this.locked() {
                            return;
                        }
                        apply(&mut this.config, value);
                        this.editing = None;
                        this.changed(cx);
                    }))
            }))
    }

    fn titlebar(&self) -> Div {
        let status_color = match self.phase {
            Phase::Idle => DIM,
            Phase::Arming(_) => WARNING,
            Phase::Running(_) => SUCCESS,
        };
        div()
            .h(px(42.))
            .flex_none()
            .flex()
            .items_center()
            .child(
                div()
                    .id("drag")
                    .flex_1()
                    .h_full()
                    .pl(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .size(px(22.))
                            .rounded(px(6.))
                            .bg(linear_gradient(
                                135.,
                                linear_color_stop(rgb(ACCENT), 0.),
                                linear_color_stop(rgb(ACCENT_2), 1.),
                            ))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                svg()
                                    .path(crate::assets::MARK_SMALL)
                                    .size(px(15.))
                                    .text_color(rgb(0xFFFFFF)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Clickr"),
                    )
                    .child(div().size(px(6.)).rounded_full().bg(rgb(status_color))),
            )
            .child(caption_button(
                "min",
                "\u{E921}",
                WindowControlArea::Min,
                false,
            ))
            .child(caption_button(
                "close",
                "\u{E8BB}",
                WindowControlArea::Close,
                true,
            ))
    }

    fn interval_card(&self, cx: &mut Context<Self>) -> Div {
        let ms = self.config.interval().as_millis() as u64;
        let presets: [(u64, &str); 5] = [
            (1, "1 ms"),
            (10, "10 ms"),
            (50, "50 ms"),
            (100, "100 ms"),
            (1000, "1 s"),
        ];
        let locked = self.locked();

        card("Intervalle", Some(rate_label(ms, self.config.kind)))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(self.num_field(Field::Hours, "h", cx).flex_1())
                    .child(self.num_field(Field::Minutes, "min", cx).flex_1())
                    .child(self.num_field(Field::Seconds, "s", cx).flex_1())
                    .child(self.num_field(Field::Millis, "ms", cx).flex_1()),
            )
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .children(presets.into_iter().map(|(p, label)| {
                        let active = ms == p;
                        div()
                            .id(("preset", p as usize))
                            .flex_1()
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(13.))
                            .text_size(px(12.))
                            .border_1()
                            .when(active, |d| {
                                d.bg(rgba(ACCENT_SOFT))
                                    .border_color(rgba(0x7C6CFF66))
                                    .text_color(rgb(TEXT))
                            })
                            .when(!active, |d| {
                                d.border_color(rgb(BORDER)).text_color(rgb(MUTED)).when(
                                    !locked,
                                    |d| {
                                        d.cursor_pointer()
                                            .hover(|s| s.bg(rgb(FIELD_HOVER)).text_color(rgb(TEXT)))
                                    },
                                )
                            })
                            .child(label)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                if this.locked() {
                                    return;
                                }
                                this.config.set_interval_ms(p);
                                this.editing = None;
                                this.changed(cx);
                            }))
                    })),
            )
            .child(
                row("Variation")
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(12.))
                            .text_color(rgb(DIM))
                            .child("aléatoire, plus naturel"),
                    )
                    .child(self.num_field(Field::Jitter, "± ms", cx).w(px(112.))),
            )
    }

    fn click_card(&self, cx: &mut Context<Self>) -> Div {
        card("Clic", None)
            .child(row("Bouton").child(self.segmented(
                "button",
                &[
                    (cfg::Button::Left, "Gauche"),
                    (cfg::Button::Right, "Droit"),
                    (cfg::Button::Middle, "Milieu"),
                ],
                self.config.button,
                |c, v| c.button = v,
                cx,
            )))
            .child(row("Type").child(self.segmented(
                "kind",
                &[
                    (cfg::ClickKind::Single, "Simple"),
                    (cfg::ClickKind::Double, "Double"),
                ],
                self.config.kind,
                |c, v| c.kind = v,
                cx,
            )))
    }

    fn repeat_card(&self, cx: &mut Context<Self>) -> Div {
        let count = self.config.repeat == cfg::Repeat::Count;
        card("Répétition", None).child(
            div()
                .flex()
                .gap(px(8.))
                .items_center()
                .child(self.segmented(
                    "repeat",
                    &[
                        (cfg::Repeat::UntilStopped, "Jusqu'à l'arrêt"),
                        (cfg::Repeat::Count, "Nombre"),
                    ],
                    self.config.repeat,
                    |c, v| c.repeat = v,
                    cx,
                ))
                .when(count, |d| {
                    d.child(self.num_field(Field::Count, "clics", cx).w(px(124.)))
                }),
        )
    }

    fn position_card(&self, cx: &mut Context<Self>) -> Div {
        let fixed = self.config.position == cfg::Position::Fixed;
        let locked = self.locked();
        let picking = self.picking;
        card("Position", None)
            .child(row("Où").child(self.segmented(
                "position",
                &[
                    (cfg::Position::Cursor, "Sous le curseur"),
                    (cfg::Position::Fixed, "Position fixe"),
                ],
                self.config.position,
                |c, v| c.position = v,
                cx,
            )))
            .when(fixed, |d| {
                d.child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(self.num_field(Field::X, "X", cx).flex_1())
                        .child(self.num_field(Field::Y, "Y", cx).flex_1())
                        .child(
                            div()
                                .id("pick")
                                .w(px(118.))
                                .h(px(36.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(6.))
                                .rounded(px(8.))
                                .border_1()
                                .text_size(px(13.))
                                .when(picking, |d| {
                                    d.bg(rgba(ACCENT_SOFT))
                                        .border_color(rgb(ACCENT))
                                        .text_color(rgb(TEXT))
                                })
                                .when(!picking, |d| {
                                    d.border_color(rgba(0x7C6CFF80))
                                        .text_color(rgb(0xB9B1FF))
                                        .when(!locked, |d| {
                                            d.cursor_pointer().hover(|s| s.bg(rgba(ACCENT_SOFT)))
                                        })
                                })
                                .child(
                                    div()
                                        .font_family(ICON_FONT)
                                        .text_size(px(13.))
                                        .child("\u{E7C9}"),
                                )
                                .child(if picking { "Clique…" } else { "Choisir" })
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    if this.locked() || this.picking {
                                        return;
                                    }
                                    this.picking = true;
                                    this.editing = None;
                                    system::pick_position(this.engine.events().clone());
                                    cx.notify();
                                })),
                        ),
                )
            })
    }

    fn action_area(&self, cx: &mut Context<Self>) -> Div {
        let key = system::vk_name(self.config.hotkey_vk);
        let (label, background) = match self.phase {
            Phase::Idle => (
                "Démarrer".to_string(),
                linear_gradient(
                    135.,
                    linear_color_stop(rgb(ACCENT), 0.),
                    linear_color_stop(rgb(ACCENT_2), 1.),
                ),
            ),
            Phase::Arming(until) => {
                let left = until.saturating_duration_since(Instant::now());
                let secs = left.as_millis().div_ceil(1000).max(1);
                (
                    format!("Démarrage dans {secs}…"),
                    linear_gradient(
                        135.,
                        linear_color_stop(rgb(0x3A3550), 0.),
                        linear_color_stop(rgb(0x2C3550), 1.),
                    ),
                )
            }
            Phase::Running(_) => (
                "Arrêter".to_string(),
                linear_gradient(
                    135.,
                    linear_color_stop(rgb(DANGER), 0.),
                    linear_color_stop(rgb(DANGER_2), 1.),
                ),
            ),
        };

        let status: AnyElement = match self.phase {
            Phase::Idle if self.picking => {
                status_line(ACCENT, "Clique sur l'écran · Échap pour annuler".into())
            }
            Phase::Idle => status_line(DIM, "Prêt".into()),
            Phase::Arming(_) => status_line(WARNING, "Place ta souris sur le jeu".into()),
            Phase::Running(since) => {
                let clicks = self.engine.clicks();
                let elapsed = since.elapsed();
                let cps = clicks as f64 / elapsed.as_secs_f64().max(0.001);
                status_line(
                    SUCCESS,
                    format!(
                        "{} clics · {}/s · {}",
                        thousands(clicks),
                        decimal(cps),
                        clock(elapsed)
                    ),
                )
            }
        };

        let capturing = self.capturing_hotkey;
        let hotkey_ok = self.hotkey_ok;

        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .id("toggle")
                    .h(px(50.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .rounded(px(12.))
                    .bg(background)
                    .text_color(rgb(0xFFFFFF))
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.92))
                    .active(|s| s.opacity(0.8))
                    .child(label)
                    .child(
                        div()
                            .px(px(7.))
                            .py(px(1.))
                            .rounded(px(5.))
                            .bg(rgba(0xFFFFFF2E))
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(key.clone()),
                    )
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_from_button(cx)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .child(status)
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(if hotkey_ok { rgb(DIM) } else { rgb(DANGER) })
                                    .child(if hotkey_ok {
                                        "Raccourci"
                                    } else {
                                        "Touche déjà prise"
                                    }),
                            )
                            .child(
                                div()
                                    .id("hotkey")
                                    .h(px(26.))
                                    .min_w(px(44.))
                                    .px(px(9.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(6.))
                                    .border_1()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .when(capturing, |d| {
                                        d.bg(rgba(ACCENT_SOFT))
                                            .border_color(rgb(ACCENT))
                                            .text_color(rgb(TEXT))
                                    })
                                    .when(!capturing, |d| {
                                        d.bg(rgb(FIELD))
                                            .border_color(rgb(BORDER))
                                            .text_color(rgb(TEXT))
                                            .hover(|s| s.bg(rgb(FIELD_HOVER)))
                                    })
                                    .child(if capturing {
                                        "Appuie sur une touche…".to_string()
                                    } else {
                                        key
                                    })
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        if this.capturing_hotkey {
                                            this.end_hotkey_capture(None, cx);
                                        } else if !this.locked() {
                                            this.begin_hotkey_capture(window, cx);
                                        }
                                    })),
                            ),
                    ),
            )
    }
}

/// Au-delà de cette largeur, les réglages passent sur deux colonnes.
const TWO_COLUMNS_FROM: f32 = 680.;

impl Render for ClickrView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let locked = self.locked();
        let wide = window.viewport_size().width >= px(TWO_COLUMNS_FROM);
        let column = || div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(10.));

        let settings = if wide {
            div()
                .flex()
                .items_start()
                .gap(px(10.))
                .child(
                    column()
                        .child(self.interval_card(cx))
                        .child(self.repeat_card(cx)),
                )
                .child(
                    column()
                        .child(self.click_card(cx))
                        .child(self.position_card(cx)),
                )
        } else {
            column()
                .child(self.interval_card(cx))
                .child(self.click_card(cx))
                .child(self.repeat_card(cx))
                .child(self.position_card(cx))
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .font_family(UI_FONT)
            .text_size(px(13.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    if this.editing.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .child(self.titlebar())
            // Réglages : défilent si la fenêtre est trop petite.
            .child(
                div()
                    .id("settings-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .child(
                        div()
                            .px(px(14.))
                            .pb(px(4.))
                            .when(locked, |d| d.opacity(0.45))
                            .child(settings),
                    ),
            )
            // Pied fixe : le bouton et l'état restent toujours visibles.
            .child(
                div()
                    .flex_none()
                    .px(px(14.))
                    .pt(px(10.))
                    .pb(px(14.))
                    .border_t_1()
                    .border_color(rgb(SURFACE))
                    .child(self.action_area(cx)),
            )
    }
}

// ─────────────────────────────── Petits éléments ─────────────────────────────

fn card(title: &'static str, right: Option<AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(12.))
        .rounded(px(12.))
        .bg(rgb(SURFACE))
        .border_1()
        .border_color(rgb(BORDER))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(MUTED))
                        .child(title.to_uppercase()),
                )
                .children(right),
        )
}

fn row(label: &'static str) -> Div {
    div().flex().items_center().gap(px(10.)).child(
        div()
            .w(px(62.))
            .flex_none()
            .text_size(px(13.))
            .text_color(rgb(MUTED))
            .child(label),
    )
}

fn caption_button(
    id: &'static str,
    glyph: &'static str,
    area: WindowControlArea,
    danger: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(46.))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .font_family(ICON_FONT)
        .text_size(px(10.))
        .text_color(rgb(MUTED))
        .window_control_area(area)
        .hover(move |s| {
            if danger {
                s.bg(rgb(0xC42B1C)).text_color(rgb(0xFFFFFF))
            } else {
                s.bg(rgb(FIELD_HOVER)).text_color(rgb(TEXT))
            }
        })
        .child(glyph)
}

fn status_line(color: u32, text: String) -> AnyElement {
    div()
        .flex_1()
        .min_w(px(0.))
        .flex()
        .items_center()
        .gap(px(7.))
        .child(div().flex_none().size(px(7.)).rounded_full().bg(rgb(color)))
        .child(
            div()
                .min_w(px(0.))
                .truncate()
                .text_size(px(12.))
                .text_color(rgb(MUTED))
                .child(text),
        )
        .into_any_element()
}

fn rate_label(interval_ms: u64, kind: cfg::ClickKind) -> AnyElement {
    let per_action = if kind == cfg::ClickKind::Double {
        2.0
    } else {
        1.0
    };
    let cps = 1000.0 / interval_ms.max(1) as f64 * per_action;
    let text = if cps >= 1.0 {
        format!("≈ {} clics/s", decimal(cps))
    } else {
        format!(
            "1 clic toutes les {} s",
            decimal(interval_ms as f64 / 1000.0)
        )
    };
    div()
        .px(px(8.))
        .py(px(2.))
        .rounded(px(10.))
        .bg(rgba(ACCENT_SOFT))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(0xB9B1FF))
        .child(text)
        .into_any_element()
}

/// Nombre décimal à la française : `9,9` ; entier au-delà de 100.
fn decimal(v: f64) -> String {
    if v >= 100.0 || (v - v.round()).abs() < 0.05 {
        thousands(v.round() as u64)
    } else {
        format!("{v:.1}").replace('.', ",")
    }
}

/// `1234567` → `1 234 567`.
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{202F}');
        }
        out.push(c);
    }
    out
}

fn clock(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}
