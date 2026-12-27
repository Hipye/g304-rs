# g304-rs — 罗技 G304 独立配置工具（Rust 移植）

不依赖 LGS / G HUB，直接通过接收器的 HID++ 4.2 接口读写 G304（G305/G102 同族）的板载配置。
本仓库是 `D:\tools\g304` Python 实现的 Rust 移植，CLI 语义与输出文本与 Python 版逐字一致
（仅行尾为 LF，Python 版为 CRLF），两者共享同一份 `backup.json`。

- 交付二进制：
  - `G304mouse.exe`（合并版，主用）：**双击 = 中文 GUI；带参数 = CLI**（与 `g304.exe` 输出一致）
  - `g304.exe`（CLI）/ `g304gui.exe`（GUI）：拆分版仍可构建，用于调试与回退
- 协议真值文档：`D:\tools\g304\README.md`（扇区布局、死路清单、LED、宏格式等，本文不重复）

## 工作区结构

```
D:\rustp\g304-rs
├── Cargo.toml                  # workspace（resolver 2，dev.opt-level = 1）
└── crates
    ├── g304-core               # 协议库，无 UI 依赖
    │   └── src
    │       ├── hidpp.rs        # HID++ 2.0 传输层（双句柄、请求/响应匹配、超时重试）
    │       ├── onboard.rs      # 0x8100 板载扇区读写、CRC16、描述符、字段访问器
    │       ├── button.rs       # 按键绑定编码/解码、键位与消费者映射表
    │       ├── macros.rs       # 宏记录编码/解码（大端延时、END 哨兵）
    │       ├── g304.rs         # G304 高层句柄（profile 扇区映射、写入即重算 CRC）
    │       └── lib.rs
    └── g304ctl                 # CLI（bin 目标名 g304）
        └── src/main.rs
    └── g304-gui                # GUI 库（bin 目标名 g304gui，gpui-kit 0.13）
        ├── src/lib.rs          # run_gui()：窗口引导（标题「G304 鼠标配置器」）
        ├── src/app.rs          # 根实体：连接状态、页签、工作线程事件循环
        ├── src/device.rs       # 工作线程：唯一持有 hidapi 句柄，收发 Cmd/Evt
        └── src/views.rs        # 7 个页签视图（只读快照 + 发送 Cmd）
    └── g304mouse               # 合并二进制（bin 目标名 G304mouse）
        └── src/main.rs         # 无参 → GUI；带参 → g304ctl::run_from_env()
vendored/                       # gpui-pre / gpui-pre-macros 的最小补丁（见下文）
```

`g304-core` 不依赖任何 UI/CLI crate，后续 gpui-kit GUI 可直接以 path 依赖复用。
`g304ctl` / `g304-gui` 各自是「lib + 瘦 bin」：lib 暴露 `run_from_env()` / `run_gui()`，
供合并二进制 `g304mouse` 同时复用 CLI 与 GUI。

## 构建与部署

```bash
cd D:\rustp\g304-rs
cargo build --release
cargo test

# 部署（覆盖 D:\tools\g304\G304mouse.exe）
cp target/release/G304mouse.exe D:/tools/g304/
```

依赖：`hidapi = "2"`（与 Python `hid` 同是 hidapi C 库）、`clap`、`serde` / `serde_json`
（启用 `preserve_order`，保证 backup.json 键序与 Python `json.dump` 字节一致）、`thiserror`。

## GUI（`G304mouse.exe` 中文界面）

合并后的 `G304mouse.exe` 无参数（双击）即进入图形界面；`G304mouse --gui` 也等价。
纯 Rust，复用同一个 `g304-core`（无 Python、无 WebView），渲染层为 gpui-kit 0.13。

```bash
cargo build -p g304mouse --release
cp target/release/G304mouse.exe D:/tools/g304/
```

- 界面已本地化为中文：7 个页签「状态 / DPI / 回报率 / 按键 / 指示灯 / 宏 / 备份」，
  CLI 输出保持英文（与 `g304.exe` 逐字一致，不受本地化影响）。
- 设备 I/O 全部在专用工作线程：hidapi 句柄非 `Send`，且无线首帧唤醒可达 ~1.2 s。
  UI 线程只渲染 `Snapshot`、向工作线程发送 `Cmd`，所以界面不会卡死。
- 每条写命令后工作线程回传新快照，界面始终展示设备回读值而非本地猜测。
- `backup.json` 与 CLI 同路径（可执行文件同目录）、同格式（键序一致），可双向互换。
- 不提供自由文本输入（规避 Windows IME 风险）：宏通过预设下拉选择，
  语义与 CLI `macro set` 相同（覆盖扇区 2 并把所选按键指向偏移 0）。
- 破坏性操作（恢复、清除扇区）需要二次点击确认。

CLI 仍有而 GUI 暂无的命令：`raw`、`crc`、`measure`、`macro set` 的自定义步骤文本。

仅调试构建支持以下环境变量（release 不含，用于无设备时的界面自检）：

| 变量 | 作用 |
|---|---|
| `G304_GUI_DEMO=1` | 使用合成快照，不打开设备 |
| `G304_GUI_TAB=0..6` | 启动时直接打开指定页签 |

### 为什么带 `vendored/`

gpui-kit 0.13 固定的 `gpui-pre 0.3.16` 用到了 `drop_guard` 与 `trim_prefix` 两个在
Rust 1.100.1 上仍未稳定的 API，且 `GpuiBorrow` 依赖 `DropGuard`。仓库保存两份最小补丁，
经 workspace 根 `[patch.crates-io]` 接入，版本号保持不变以满足 gpui-kit 的 `=` 约束：

- `vendored/gpui-pre-macros`：`trim_prefix(' ')` → `strip_prefix(' ').unwrap_or(&line)`
- `vendored/gpui-pre`：把 `DropGuard<(Lease<T>, &mut App), fn(...)>` 换成手写守卫
  （`Option<Lease<T>>` + `Drop` impl，负责 `notify` / `end_lease` / `finish_update`），
  并移除 `std::mem::zeroed()`（对 `Lease<T>` 属未定义行为）。

**`[patch.crates-io]` 必须写在 workspace 根 `Cargo.toml`**；放在成员 crate 会被 cargo 忽略
（只给一条 warning），结果编译的是未打补丁的 registry 版本。

### GUI 验收方法

1. 合并二进制与拆分 CLI 同命令对比（输出逐字一致，仅 `--help` 的 usage 行因 clap 使用
   argv[0] 而显示各自程序名）：
   ```
   ./G304mouse.exe info > /tmp/mouse.txt 2>&1
   ./g304.exe info      > /tmp/rs.txt 2>&1
   diff /tmp/mouse.txt /tmp/rs.txt      # 期望无差异
   ```
2. 与 CLI 对比：`info` / `dpi` / `rate` / `buttons` / `macro show` 的数值必须与 GUI 显示一致。
3. 备份互通：GUI 点「立即备份」后，`backup.json` 与 `g304 backup` 产物逐字节相同；
   CLI `restore` 能读 GUI 写的文件，反之亦然。
4. 扇区真值：备份中扇区 0/1/2 必须与 `D:\tools\g304\backup.json` 逐字节一致。
5. 写路径：改一次 DPI/回报率/按键/LED，回读确认；随后 `restore` 回到原状并再次校验。


## 用法

合并版 `G304mouse.exe` 带任何参数即进入 CLI（与 `g304.exe` 完全等价），下文的 `g304`
换成 `G304mouse` 或 `g304.exe` 均可：

```text
g304 info                          # 设备/固件/电量/模式/DPI/回报率/按键 一览
g304 dpi                           # 读取 DPI 档位与默认/Shift 索引
g304 dpi 400,800,1600,3200         # 写入 DPI 档位（最多 5 档，100..12000）
g304 dpi 400,800,1600 --default 2 --shift 0
g304 dpi --slot 1                  # 立即切换活动 DPI 档位（0-based）
g304 rate                          # 读取回报率
g304 rate 500                      # 设置回报率：125/250/500/1000
g304 buttons                       # 列出按键绑定
g304 buttons set 3 func:cycle_dpi  # 重映射按键
g304 raw                           # 导出全部扇区（hex）
g304 raw 1                         # 导出单个扇区
g304 macro show                    # 查看宏扇区内容与解码结果
g304 macro set 5 "delay:100 key:ctrl+c"   # 写入宏并绑定到按键 5
g304 macro set 5 "key:enter" --play       # 写入后立即执行一次
g304 macro play [offset]           # 执行宏扇区指定偏移处的宏
g304 macro stop                    # 中止正在运行的宏
g304 macro clear                   # 清空宏扇区（全 0xFF）
g304 crc [start]                   # 读取设备计算的逐扇区 CRC16
g304 led on|blink [--persist]      # 指示 LED（0x8070 fn5）
g304 measure [--seconds 4]         # 测真实回报率（运行中移动鼠标）
g304 backup                        # 写 backup.json（exe 同目录）
g304 restore                       # 按 backup.json 逐扇区恢复
```

按键编号：`0=left 1=right 2=middle 3=back 4=forward 5=dpi`

绑定规格：

```text
key:left|right|middle|back|forward|task
combo:ctrl+shift+c                  单键 + 修饰键
consumer:vol_up|vol_down|mute|play_pause|next|prev|calculator|home
func:cycle_dpi|next_dpi|prev_dpi|shift_dpi|default_dpi|battery|cycle_profile|mode_switch
none
```

宏步骤：`delay:MS` `key:组合键` `press:键` `release:键` `down:按键` `up:按键`
`cons:多媒体` `consup:多媒体` `wait_release` `repeat` `repeat_until_cancel` `noop`

## 一致性验证方法（本移植的验收标准）

```bash
cd /d/tools/g304

# 1) 只读命令逐行对比（忽略 CRLF/LF）
./g304ctl.exe info > /tmp/py.txt 2>&1
./g304.exe info     > /tmp/rs.txt 2>&1
diff <(sed 's/\r$//' /tmp/py.txt) <(sed 's/\r$//' /tmp/rs.txt)

# 2) 扇区与 backup.json 逐字节比对
./g304.exe raw 1 | tr -d '\n' > /tmp/rs_s1.txt
python -c "import json; b=json.load(open('backup.json')); print(b['sectors']['1']==open('/tmp/rs_s1.txt').read().strip())"

# 3) backup.json 与 Python 版字节级对比
cp backup.json /tmp/backup.py.json && ./g304.exe backup
diff <(sed 's/\r$//' /tmp/backup.py.json) <(sed 's/\r$//' backup.json)
```

已验证通过（2026-12-11，真机 G304 + 046D:C53F 接收器）：

- `info / dpi / crc / buttons / macro show / raw 0/1/2` 与 `g304ctl.exe` 输出逐行一致
- 扇区 0/1/2 与 `backup.json` 逐字节一致；`restore` 后原样恢复
- 写路径回读通过：`rate`、`buttons set`、`led on/blink`、`macro set/show/clear`
- `g304 backup` 产物与 Python 版字节级一致（键序、缩进、无尾随换行）

## 已知陷阱

- **合并二进制的 CLI 输出**：`G304mouse.exe --help` 的 usage 行显示 argv[0]
  （`G304mouse.exe`），与 `g304.exe` 只在程序名这一行不同；其余输出逐字一致。
- **无参启动 = GUI**：`G304mouse.exe` 是 console 子系统；GUI 分支先调用
  `FreeConsole()` 释放控制台窗口（双击不会残留黑窗口），CLI 分支保持控制台输出。
- **切片越界**：`write_sector` 的 16 字节分块在末段必须截断
  （`end = (o + 16).min(len)`）。Python 的 `data[o:o+16]` 自动截断，Rust 的
  `&data[o..o+16]` 在 255 字节扇区最后一块（只剩 15 字节）会 panic。
- **备份键序**：`serde_json` 默认 `BTreeMap` 会按字母序输出键；必须启用
  `preserve_order` 特性，否则 backup.json 与 Python 版不再字节一致。
- **超时**：接收器无线唤醒首帧可达 ~1.2 s，默认超时必须保持 3000 ms；
  短超时会读到全零陈旧帧并误导判断。请求失败重试 1 次是必要的（接收器偶发丢首帧）。
- **设备争用**：LGS / G HUB 的 `LCore.exe` 在跑时可能抢占设备；写入前先 `backup`。
- **`DropdownButton` 是分裂按钮**：左半是动作按钮、右半小箭头才是菜单触发器。
  想让"点整个按钮就弹菜单"，要用 `Button::dropdown_menu(...)`（`DropdownMenu` trait）。
  用 `DropdownButton` + 一个没有 `on_click` 的按钮时，点主体毫无反应。
- **gpui 事件/布局**：`h_flex` / `v_flex` 不存在，用 `div().flex().flex_row()/flex_col()`；
  `AnyElement` 需用 `.into_any_element()`（`AnyElement::new` 是私有的）。
- **GUI 中文化**：gpui 在 Windows 上走 DirectWrite，中文字形由系统字体回退提供，
  无需自带 CJK 字体；所有用户可见文案已汉化，CLI 输出保持英文。

## 与 Python 版的关系

| 文件 | 来源 | 定位 |
|---|---|---|
| `D:\tools\g304\G304mouse.exe` | 本仓库 | 主用（合并：双击 = 中文 GUI，带参 = CLI） |
| `D:\tools\g304\g304.exe.bak` / `g304gui.exe.bak` | 本仓库 | 合并前的拆分版备份 |
| `D:\tools\g304\g304ctl.exe` | Python / PyInstaller | 行为参考与回退 |

可执行文件同目录，共用同一份 `backup.json`（exe 同目录），格式完全互通。
协议细节、死路清单与逆向结论见 `D:\tools\g304\README.md`。
