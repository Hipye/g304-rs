//! Per-tab views. State lives in [`App`]; every device mutation is a plain
//! [`Cmd`] sent to the worker thread — views never touch HID directly.

/// Chinese names of the six physical buttons, in CLI order.
const BUTTON_NAMES_ZH: [&str; 6] = ["左键", "右键", "中键", "后退", "前进", "DPI"];
use gpui_kit::component::button::{Button, ButtonVariants, Toggle, ToggleGroup};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::radio::Radio;
use gpui_kit::component::Disableable;
use gpui_kit::*;

use crate::app::App;
use crate::device::{self, binding_option_index, Cmd};

const CARD: u32 = 0xFFFFFF;
const BORDER: u32 = 0xE5E7EB;
const MUTED: u32 = 0x6B7280;
const RED: u32 = 0xB91C1C;

fn card() -> Div {
    div()
        .bg(rgb(CARD))
        .rounded_lg()
        .border_1()
        .border_color(rgb(BORDER))
        .p_4()
        .flex()
        .flex_col()
        .gap_3()
}

fn section_title(text: impl Into<SharedString>) -> impl IntoElement {
    div()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

fn kv(label: &'static str, value: String) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_3()
        .child(div().w(px(150.)).text_sm().text_color(rgb(MUTED)).child(label))
        .child(div().text_sm().child(value))
}

fn hint(text: impl Into<SharedString>) -> impl IntoElement {
    div().text_xs().text_color(rgb(MUTED)).child(text.into())
}

fn waiting(app: &App) -> AnyElement {
    if let crate::device::Status::Failed(err) = &app.status {
        let tx = app.cmd.clone();
        return card()
            .border_color(rgb(0xFCA5A5))
            .bg(rgb(0xFEF2F2))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(RED))
                    .child("无法连接设备"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0x7F1D1D))
                    .child(err.clone()),
            )
            .child(hint(
                "请确认 G304 已开机、接收器已插好；若运行了 Logitech G HUB（LCore.exe）请退出——它会独占 HID++ 接口。",
            ))
            .child(
                Button::new("retry-open")
                    .label("重试")
                    .primary()
                    .on_click(move |_, _, _| {
                        let _ = tx.send(Cmd::Reconnect);
                        let _ = tx.send(Cmd::Refresh);
                    }),
            )
            .into_any_element();
    }
    div()
        .p_4()
        .text_sm()
        .text_color(rgb(MUTED))
        .child("正在读取设备状态…")
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Status

pub fn status(app: &App, _cx: &mut Context<App>) -> AnyElement {
    let snap = match &app.snap {
        Some(s) => s,
        None => return waiting(app),
    };
    let (level, next, battery_status) = snap.battery.unwrap_or((0, 0, 0));
    let protocol = snap
        .protocol
        .map(|(a, b)| format!("{a}.{b}"))
        .unwrap_or_else(|| "—".into());
    let active_dpi = snap
        .active_dpi
        .map(|i| format!("档位 {i}（从 0 开始）"))
        .unwrap_or_else(|| "—".into());

    div()
        .flex()
        .gap_4()
        .items_start()
        .child(
            card()
                .w(px(430.))
                .child(section_title("设备"))
                .child(kv("HID++ 协议", protocol))
                .child(kv(
                    "电量",
                    format!("{level}%（下次 {next}%）状态={battery_status}"),
                ))
                .child(kv(
                    "模式",
                    match snap.mode {
                        1 => "板载 (1)".to_string(),
                        0 => "主机 (0)".to_string(),
                        other => format!("{other}"),
                    },
                ))
                .child(kv("当前配置", format!("{}", snap.profile_index)))
                .child(kv("当前 DPI", active_dpi)),
        )
        .child(
            card()
                .flex_1()
                .child(section_title("板载内存 (0x8100)"))
                .child(kv(
                    "内存模型",
                    format!(
                        "memory={} profile={} macro_slot={}",
                        snap.info.memory, snap.info.profile, snap.info.macro_slot
                    ),
                ))
                .child(kv(
                    "布局",
                    format!(
                        "{} 个配置、{} 个按键、{} 个扇区 × {} 字节",
                        snap.info.count, snap.info.buttons, snap.info.sectors, snap.info.size
                    ),
                ))
                .child(kv(
                    "特性标志",
                    format!(
                        "oob={} shift={} gbuttons={}",
                        snap.info.oob, snap.info.shift, snap.info.gbuttons
                    ),
                ))
                .child(hint(
                    "刷新会重新读取设备；重连会释放并重新打开 HID++ 句柄。",
                )),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// DPI

pub fn dpi(app: &App, cx: &mut Context<App>) -> AnyElement {
    let snap = match &app.snap {
        Some(s) => s,
        None => return waiting(app),
    };
    let tx = app.cmd.clone();
    let active = snap.active_dpi;
    let default = snap.dpi_default;
    let shift = snap.dpi_shift;

    let header = div()
        .flex()
        .items_center()
        .gap_3()
        .pb_2()
        .border_b_1()
        .border_color(rgb(BORDER))
        .text_xs()
        .text_color(rgb(MUTED))
        .child(div().w(px(64.)).child("档位"))
        .child(div().w(px(96.)).child("DPI"))
        .child(div().w(px(88.)).child("调整"))
        .child(div().w(px(64.)).child("当前"))
        .child(div().w(px(72.)).child("默认"))
        .child(div().w(px(64.)).child("切换"))
        .child(div().flex_1().child("DPI 值（已存储）"));

    let mut rows = div().flex().flex_col().child(header);
    for slot in 0..5usize {
        let value = app.dpi_draft[slot];
        let stored = snap.dpi_list[slot];
        let tx_active = tx.clone();
        let tx_default = tx.clone();
        let tx_shift = tx.clone();

        let row = div()
            .flex()
            .items_center()
            .gap_3()
            .py_2()
            .child(div().w(px(64.)).text_sm().child(format!("{}", slot + 1)))
            .child(
                div()
                    .w(px(96.))
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{value}")),
            )
            .child(
                div()
                    .w(px(88.))
                    .flex()
                    .gap_1()
                    .child(
                        Button::new(format!("dpi-minus-{slot}"))
                            .label("-")
                            .compact()
                            .outline()
                            .on_click(cx.listener(
                                move |app: &mut App, _: &ClickEvent, _window, cx| {
                                    app.step_dpi(slot, -50);
                                    cx.notify();
                                },
                            )),
                    )
                    .child(
                        Button::new(format!("dpi-plus-{slot}"))
                            .label("+")
                            .compact()
                            .outline()
                            .on_click(cx.listener(
                                move |app: &mut App, _: &ClickEvent, _window, cx| {
                                    app.step_dpi(slot, 50);
                                    cx.notify();
                                },
                            )),
                    ),
            )
            .child(
                div().w(px(64.)).child(
                    Button::new(format!("dpi-use-{slot}"))
                        .label(if active == Some(slot as u8) { "当前" } else { "启用" })
                        .compact()
                        .outline()
                        .disabled(active == Some(slot as u8))
                        .on_click(move |_, _, _| {
                            let _ = tx_active.send(Cmd::SetDpiSlot(slot as u8));
                        }),
                ),
            )
            .child(
                div().w(px(72.)).child(
                    Radio::new(format!("dpi-default-{slot}"))
                        .checked(default as usize == slot)
                        .label("默认")
                        .on_click(move |checked: &bool, _, _| {
                            if *checked {
                                let _ = tx_default.send(Cmd::SetDpiDefault(slot as u8));
                            }
                        }),
                ),
            )
            .child(
                div().w(px(64.)).child(
                    Radio::new(format!("dpi-shift-{slot}"))
                        .checked(shift as usize == slot)
                        .label("切换")
                        .on_click(move |checked: &bool, _, _| {
                            if *checked {
                                let _ = tx_shift.send(Cmd::SetDpiShift(slot as u8));
                            }
                        }),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child(format!("{stored}")),
            );
        rows = rows.child(row);
    }

    let apply_tx = tx.clone();
    let draft = app.dpi_draft;
    let dirty = app.dpi_dirty;

    card()
        .child(section_title("DPI 档位（配置 1）"))
        .child(rows)
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .pt_2()
                .child(
                    Button::new("dpi-apply")
                        .label("应用 DPI 列表")
                        .primary()
                        .disabled(!dirty)
                        .on_click(move |_, _, _| {
                            let _ = apply_tx.send(Cmd::SetDpiList(draft));
                        }),
                )
                .child(
                    Button::new("dpi-reset")
                        .label("重置")
                        .outline()
                        .disabled(!dirty)
                        .on_click(cx.listener(|app: &mut App, _: &ClickEvent, _window, cx| {
                            app.reset_dpi_draft();
                            cx.notify();
                        })),
                )
                .child(hint(
                    "步进 50 DPI，范围 100–12000。“默认”/“切换”选择 DPI 按键使用的档位。",
                )),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Rate

pub fn rate(app: &App, _cx: &mut Context<App>) -> AnyElement {
    let snap = match &app.snap {
        Some(s) => s,
        None => return waiting(app),
    };
    let tx = app.cmd.clone();
    let rates: [(u32, u8); 4] = [(125, 8), (250, 4), (500, 2), (1000, 1)];
    let current_ms = snap.rate_ms;

    let toggles: Vec<Toggle> = rates
        .iter()
        .map(|(hz, ms)| {
            Toggle::new(format!("rate-{hz}"))
                .label(format!("{hz} Hz"))
                .checked(*ms == current_ms)
        })
        .collect();

    card()
        .child(section_title("回报率"))
        .child(
            div()
                .flex()
                .items_center()
                .gap_4()
                .child(
                    ToggleGroup::new("rate-group")
                        .single()
                        .segmented()
                        .children(toggles)
                        .on_click(move |checked: &Vec<bool>, _, _| {
                            if let Some(i) = checked.iter().position(|v| *v) {
                                let _ = tx.send(Cmd::SetRateMs(rates[i].1));
                            }
                        }),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(MUTED))
                        .child(format!("当前：{current_ms} ms = {} Hz", snap.rate_hz())),
                ),
        )
        .child(hint(
            "对应配置第 0 字节：轮询间隔（毫秒，8 = 125 Hz，1 = 1000 Hz）。",
        ))
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Buttons

pub fn buttons(app: &App, _cx: &mut Context<App>) -> AnyElement {
    let snap = match &app.snap {
        Some(s) => s,
        None => return waiting(app),
    };
    let tx = app.cmd.clone();
    let mut rows = div().flex().flex_col().gap_2();

    for idx in 0..snap.buttons.len() {
        let raw = &snap.buttons[idx];
        let matched = binding_option_index(&app.binding_options, raw);
        let current_label = snap.button_label(idx);
        let name = BUTTON_NAMES_ZH.get(idx).copied().unwrap_or("?");
        let options = app.binding_options.clone();
        let tx_row = tx.clone();
        let raw = *raw;

        let dropdown = Button::new(format!("bind-{idx}-label"))
            .label(current_label)
            .outline()
            .dropdown_menu(move |menu, _window, _cx| {
                let mut menu = menu;
                for (i, (opt_label, spec)) in options.iter().enumerate() {
                    let spec = spec.clone();
                    let tx = tx_row.clone();
                    menu = menu.item(
                        PopupMenuItem::new(opt_label.clone())
                            .checked(Some(i) == matched)
                            .on_click(move |_, _, _| {
                                let _ = tx.send(Cmd::SetButton(idx, spec.clone()));
                            }),
                    );
                }
                menu
            });

        rows = rows.child(
            div()
                .flex()
                .items_center()
                .gap_4()
                .py_1()
                .child(
                    div()
                        .w(px(72.))
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name),
                )
                .child(div().w(px(230.)).child(dropdown))
                .child(
                    div()
                        .w(px(130.))
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(format!("raw {}", hex(&raw))),
                ),
        );
    }

    card()
        .child(section_title("按键绑定（配置 1）"))
        .child(rows)
        .child(hint(
            "改动会立即写入。“raw”是偏移 32+4·i 处的 4 字节编码。",
        ))
        .into_any_element()
}

// ---------------------------------------------------------------------------
// LED

pub fn led(app: &App, _cx: &mut Context<App>) -> AnyElement {
    let tx = app.cmd.clone();
    let tx2 = tx.clone();
    let tx3 = tx.clone();

    card()
        .child(section_title("指示灯 LED"))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    Button::new("led-blink")
                        .label("闪烁一次")
                        .outline()
                        .disabled(app.snap.is_none())
                        .on_click(move |_, _, _| {
                            let _ = tx.send(Cmd::Led {
                                blink: true,
                                persist: false,
                            });
                        }),
                )
                .child(
                    Button::new("led-blink-persist")
                        .label("闪烁（持久）")
                        .outline()
                        .disabled(app.snap.is_none())
                        .on_click(move |_, _, _| {
                            let _ = tx2.send(Cmd::Led {
                                blink: true,
                                persist: true,
                            });
                        }),
                )
                .child(
                    Button::new("led-steady")
                        .label("常亮")
                        .outline()
                        .disabled(app.snap.is_none())
                        .on_click(move |_, _, _| {
                            let _ = tx3.send(Cmd::Led {
                                blink: false,
                                persist: true,
                            });
                        }),
                ),
        )
        .child(hint(
            "特性 0x8070 功能 5：效果 1 = 常亮，2 = 闪烁；持久会把效果写入 NVRAM。",
        ))
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Macro

pub fn macros(app: &App, cx: &mut Context<App>) -> AnyElement {
    let snap = match &app.snap {
        Some(s) => s,
        None => return waiting(app),
    };
    let tx_play = app.cmd.clone();
    let tx_stop = app.cmd.clone();
    let tx_bind = app.cmd.clone();
    let steps = snap.macro_steps.join(" ");
    let empty = snap.macro_steps == ["end"];

    let presets = device::macro_presets();
    let target = app.macro_target.min(snap.buttons.len().saturating_sub(1));
    let target_toggles: Vec<Toggle> = (0..snap.buttons.len())
        .map(|i| {
            Toggle::new(format!("macro-target-{i}"))
                .label(BUTTON_NAMES_ZH.get(i).copied().unwrap_or("?"))
                .checked(i == target)
        })
        .collect();

    card()
        .child(section_title("宏（扇区 2，配置 1）"))
        .child(
            div()
                .text_sm()
                .child(if empty {
                    "未存储宏（扇区全为 0xFF）".to_string()
                } else {
                    format!("步骤：{steps}")
                }),
        )
        .child(
            div()
                .w_full()
                .rounded_md()
                .bg(rgb(0xF3F4F6))
                .p_3()
                .text_xs()
                .font_family("Consolas")
                .text_color(rgb(0x374151))
                .child(snap.macro_hex.clone()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .w(px(120.))
                        .text_sm()
                        .text_color(rgb(MUTED))
                        .child("绑定到按键"),
                )
                .child(
                    ToggleGroup::new("macro-target-group")
                        .single()
                        .segmented()
                        .children(target_toggles)
                        .on_click(cx.listener(
                            |app: &mut App, checked: &Vec<bool>, _window, cx| {
                                if let Some(i) = checked.iter().position(|v| *v) {
                                    app.macro_target = i;
                                    cx.notify();
                                }
                            },
                        )),
                )
                .child(
                    Button::new("macro-preset-btn")
                        .label("选择预设宏")
                        .outline()
                        .dropdown_menu(move |menu, _window, _cx| {
                            let mut menu = menu;
                            for (label, tokens) in presets.iter() {
                                let steps: Vec<String> =
                                    tokens.iter().map(|s| s.to_string()).collect();
                                let tx = tx_bind.clone();
                                let index = target;
                                menu = menu.item(
                                    PopupMenuItem::new(*label).on_click(move |_, _, _| {
                                        let _ = tx.send(Cmd::MacroSet {
                                            index,
                                            steps: steps.clone(),
                                        });
                                    }),
                                );
                            }
                            menu
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    Button::new("macro-play")
                        .label("播放")
                        .primary()
                        .disabled(empty)
                        .on_click(move |_, _, _| {
                            let _ = tx_play.send(Cmd::MacroPlay);
                        }),
                )
                .child(
                    Button::new("macro-stop")
                        .label("停止")
                        .outline()
                        .on_click(move |_, _, _| {
                            let _ = tx_stop.send(Cmd::MacroStop);
                        }),
                )
                .child(
                    Button::new("macro-clear")
                        .label(if app.armed == Some("macro-clear") {
                            "再次点击确认清除"
                        } else {
                            "清除扇区"
                        })
                        .danger()
                        .on_click(cx.listener(|app: &mut App, _: &ClickEvent, _window, cx| {
                            if app.armed == Some("macro-clear") {
                                app.armed = None;
                                let _ = app.cmd.send(Cmd::MacroClear);
                            } else {
                                app.armed = Some("macro-clear");
                            }
                            cx.notify();
                        })),
                ),
        )
        .child(hint(
            "预设会覆盖整个宏扇区，并把所选按键指向它（与 CLI 的 “macro set” 完全一致）。上方显示前 96 字节。",
        ))
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Backup

pub fn backup(app: &App, cx: &mut Context<App>) -> AnyElement {
    let tx_backup = app.cmd.clone();
    let path = device::backup_path();
    let exists = path.exists();
    let layout = match &app.snap {
        Some(s) => format!("{} 个扇区 × {} 字节", s.info.sectors, s.info.size),
        None => "—（尚未读取设备）".to_string(),
    };

    card()
        .child(section_title("备份与恢复"))
        .child(kv("文件", path.display().to_string()))
        .child(kv(
            "状态",
            if exists {
                "已存在".to_string()
            } else {
                "尚未创建".to_string()
            },
        ))
        .child(kv("设备布局", layout))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .pt_2()
                .child(
                    Button::new("backup-write")
                        .label("立即备份")
                        .primary()
                        .disabled(app.snap.is_none())
                        .on_click(move |_, _, _| {
                            let _ = tx_backup.send(Cmd::Backup);
                        }),
                )
                .child(
                    Button::new("backup-restore")
                        .label(if app.armed == Some("restore") {
                            "再次点击确认恢复"
                        } else {
                            "从文件恢复"
                        })
                        .danger()
                        .disabled(!exists)
                        .on_click(cx.listener(|app: &mut App, _: &ClickEvent, _window, cx| {
                            if app.armed == Some("restore") {
                                app.armed = None;
                                let _ = app.cmd.send(Cmd::Restore);
                            } else {
                                app.armed = Some("restore");
                            }
                            cx.notify();
                        })),
                ),
        )
        .child(hint(if exists {
            "backup.json 与本程序同目录，与 CLI 的备份格式逐字节兼容。"
        } else {
            "backup.json 不存在时无法恢复——请先点“立即备份”。"
        }))
        .into_any_element()
}

fn hex(data: &[u8]) -> String {
    g304_core::hex(data)
}