//! Root entity: connection state, tab selection, and the worker event loop.

use std::sync::mpsc::Sender;

use futures::StreamExt;
use gpui_kit::component::button::Button;
use gpui_kit::component::tab::{Tab, TabBar, TabVariant};
use gpui_kit::*;

use crate::device::{self, binding_options, Cmd, Evt, Snapshot, Status};
use crate::views;

pub const TABS: [&str; 7] = [
    "Status", "DPI", "Rate", "Buttons", "LED", "Macro", "Backup",
];

pub struct App {
    pub cmd: Sender<Cmd>,
    pub status: Status,
    pub busy: bool,
    pub snap: Option<Snapshot>,
    pub tab: usize,
    pub log: Vec<String>,
    pub error: Option<String>,
    /// UI-side DPI edit buffer; committed with "Apply DPI list".
    pub dpi_draft: [u16; 5],
    pub dpi_dirty: bool,
    pub binding_options: Vec<(String, String)>,
    /// Two-click confirmation slot for destructive actions ("restore", "macro-clear").
    pub armed: Option<&'static str>,
    /// Macro tab: which button receives the preset.
    pub macro_target: usize,
}

impl App {
    pub fn new(cx: &mut Context<Self>) -> Self {
        #[cfg(debug_assertions)]
        if std::env::var("G304_GUI_DEMO").ok().as_deref() == Some("1") {
            // UI-only demo data for layout smoke tests; no worker is spawned.
            let (cmd, _rx) = std::sync::mpsc::channel();
            return Self {
                cmd,
                status: Status::Ready,
                busy: false,
                snap: Some(demo_snapshot()),
                tab: std::env::var("G304_GUI_TAB")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0)
                    .min(TABS.len() - 1),
                log: vec!["demo mode: synthetic snapshot, no device I/O".into()],
                error: None,
                dpi_draft: [400, 800, 2000, 2300, 3200],
                dpi_dirty: false,
                binding_options: binding_options(),
                armed: None,
                macro_target: 5,
            };
        }
        let (cmd, rx) = device::spawn();
        let app = Self {
            cmd: cmd.clone(),
            status: Status::Connecting,
            busy: false,
            snap: None,
            tab: std::env::var("G304_GUI_TAB")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0)
                .min(TABS.len() - 1),
            log: Vec::new(),
            error: None,
            dpi_draft: [400, 800, 1600, 3200, 6400],
            dpi_dirty: false,
            binding_options: binding_options(),
            armed: None,
            macro_target: 5,
        };
        let _ = cmd.send(Cmd::Refresh);

        cx.spawn(async move |this, cx| {
            let mut rx = rx;
            while let Some(evt) = rx.next().await {
                let alive = this.update(cx, |app: &mut App, cx| app.apply(evt, cx)).is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();

        app
    }

    fn apply(&mut self, evt: Evt, cx: &mut Context<Self>) {
        match evt {
            Evt::Busy(busy) => self.busy = busy,
            Evt::Status(status) => {
                if matches!(status, Status::Ready) {
                    self.error = None;
                }
                self.status = status;
            }
            Evt::Snapshot(snap) => {
                self.armed = None;
                if self.dpi_dirty && snap.dpi_list == self.dpi_draft {
                    // The write landed: the device now matches the draft.
                    self.dpi_dirty = false;
                }
                if !self.dpi_dirty {
                    self.dpi_draft = snap.dpi_list;
                }
                self.snap = Some(snap);
            }
            Evt::Log(line) => push_log(&mut self.log, line),
            Evt::Error(err) => self.error = Some(err),
        }
        cx.notify();
    }

    pub fn step_dpi(&mut self, slot: usize, delta: i32) {
        let next = (self.dpi_draft[slot] as i32 + delta).clamp(100, 12000) as u16;
        self.dpi_draft[slot] = next;
        self.dpi_dirty = true;
    }

    pub fn reset_dpi_draft(&mut self) {
        if let Some(snap) = &self.snap {
            self.dpi_draft = snap.dpi_list;
            self.dpi_dirty = false;
        }
    }

    fn header(&self, _cx: &mut Context<Self>) -> impl IntoElement {
        let (dot, text, color) = match &self.status {
            Status::Connecting => ("●", "connecting…".to_string(), rgb(0xB45309)),
            Status::Ready => ("●", "connected".to_string(), rgb(0x15803D)),
            Status::Failed(_) => ("●", "not connected".to_string(), rgb(0xB91C1C)),
        };
        let battery = self
            .snap
            .as_ref()
            .and_then(|s| s.battery)
            .map(|(level, _, _)| format!("{level}%"))
            .unwrap_or_else(|| "—".to_string());
        let protocol = self
            .snap
            .as_ref()
            .and_then(|s| s.protocol)
            .map(|(a, b)| format!("HID++ {a}.{b}"))
            .unwrap_or_else(|| "HID++ —".to_string());
        let tx = self.cmd.clone();

        div()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_3()
            .bg(rgb(0xFFFFFF))
            .border_b_1()
            .border_color(rgb(0xE5E7EB))
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("G304 Configurator"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .max_w(px(240.))
                    .text_sm()
                    .text_color(color)
                    .child(dot)
                    .child(div().truncate().child(text)),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0x6B7280))
                    .child(format!("battery {battery}")),
            )
            .child(div().text_sm().text_color(rgb(0x6B7280)).child(protocol))
            .child(if self.busy {
                div()
                    .text_sm()
                    .text_color(rgb(0xB45309))
                    .child("working…")
                    .into_any_element()
            } else {
                div().into_any_element()
            })
            .child(div().flex_1())
            .child(
                Button::new("refresh-btn")
                    .label("Refresh")
                    .outline()
                    .on_click(move |_, _, _| {
                        let _ = tx.send(Cmd::Refresh);
                    }),
            )
            .child(
                Button::new("reconnect-btn")
                    .label("Reconnect")
                    .outline()
                    .on_click({
                        let tx = self.cmd.clone();
                        move |_, _, _| {
                            let _ = tx.send(Cmd::Reconnect);
                            let _ = tx.send(Cmd::Refresh);
                        }
                    }),
            )
    }

    fn tab_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs: Vec<Tab> = TABS.iter().map(|label| Tab::new().label(*label)).collect();
        TabBar::new("main-tabs")
            .with_variant(TabVariant::Pill)
            .selected_index(self.tab)
            .on_click(cx.listener(|app: &mut App, index: &usize, _window, cx| {
                app.tab = *index;
                app.armed = None;
                cx.notify();
            }))
            .children(tabs)
            .px_4()
            .bg(rgb(0xFFFFFF))
            .border_b_1()
            .border_color(rgb(0xE5E7EB))
    }

    fn footer(&self) -> impl IntoElement {
        let recent: Vec<String> = self
            .log
            .iter()
            .rev()
            .take(if self.error.is_some() { 2 } else { 3 })
            .rev()
            .map(|line| line.clone())
            .collect();
        let mut list = div().flex().flex_col().gap_1();
        if let Some(err) = &self.error {
            list = list.child(
                div()
                    .text_xs()
                    .text_color(rgb(0xB91C1C))
                    .child(format!("error: {err}")),
            );
        }
        for line in recent {
            list = list.child(
                div()
                    .text_xs()
                    .text_color(rgb(0x6B7280))
                    .child(line),
            );
        }
        div()
            .h(px(72.))
            .px_4()
            .py_2()
            .bg(rgb(0xFFFFFF))
            .border_t_1()
            .border_color(rgb(0xE5E7EB))
            .child(list)
    }
}

fn push_log(log: &mut Vec<String>, line: String) {
    log.push(line);
    if log.len() > 200 {
        log.remove(0);
    }
}

impl Render for App {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.tab {
            0 => views::status(self, cx).into_any_element(),
            1 => views::dpi(self, cx).into_any_element(),
            2 => views::rate(self, cx).into_any_element(),
            3 => views::buttons(self, cx).into_any_element(),
            4 => views::led(self, cx).into_any_element(),
            5 => views::macros(self, cx).into_any_element(),
            _ => views::backup(self, cx).into_any_element(),
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0xF6F7F9))
            .text_color(rgb(0x1F2937))
            .child(self.header(cx))
            .child(self.tab_bar(cx))
            .child(div().flex_1().p_4().overflow_hidden().child(content))
            .child(self.footer())
    }
}

#[cfg(debug_assertions)]
fn demo_snapshot() -> Snapshot {
    use g304_core::{encode_button, OnboardInfo};
    let specs = [
        "key:left",
        "key:right",
        "key:middle",
        "key:back",
        "key:forward",
        "func:cycle_dpi",
    ];
    let buttons = specs
        .iter()
        .filter_map(|s| encode_button(s).ok())
        .collect();
    Snapshot {
        protocol: Some((4, 2)),
        battery: Some((90, 90, 1)),
        info: OnboardInfo {
            memory: 1,
            profile: 1,
            macro_slot: 1,
            count: 5,
            oob: 1,
            buttons: 6,
            sectors: 6,
            size: 255,
            shift: 1,
            gbuttons: 2,
        },
        mode: 1,
        profile_index: 1,
        active_dpi: Some(1),
        dpi_list: [400, 800, 2000, 2300, 3200],
        dpi_default: 1,
        dpi_shift: 0,
        rate_ms: 1,
        buttons,
        macro_hex: "43 1E 44 1E 43 1F 44 1F 00 00 FF FF".to_string(),
        macro_steps: vec![
            "key_press 0x1E".into(),
            "key_release 0x1E".into(),
            "key_press 0x1F".into(),
            "key_release 0x1F".into(),
            "end".into(),
        ],
    }
}
