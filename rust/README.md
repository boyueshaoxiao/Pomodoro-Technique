# 番茄时钟 · Pomodoro Desktop

Rust 原生桌面提醒应用。不是网页套壳——界面由 `egui / eframe` 直接绘制，没有 WebView、没有 HTML/CSS/JS。

## 已实现

| 能力 | 说明 |
|---|---|
| 专注计时 | 25/5/15 默认，可自定义时长与长休息间隔，自动或手动进入下一段 |
| 事件提醒 | 支持 **仅一次 / 每天 / 工作日 / 每周选几天 / 每月某日 / 每 N 分钟** 六种频率；日期/时间用**日历与时钟面板点选**（无需手输）；弹窗可选**手动确认**或显示 N 秒后**自动关闭**，多条向上堆叠、各自独立关闭 |
| 强提醒弹窗 | 到点弹出屏幕右下角置顶小窗，**不会自动消失**，必须点「我已知晓」或「稍后 N 分钟」；多条提醒同时**向上堆叠**排列，各自独立关闭、互不重叠 |
| 提示音 | 内置双音铃声（运行时生成 WAV），可换成自己的 `.wav`，可设重复遍数 |
| 托盘常驻 | 关闭窗口收起到托盘；托盘菜单（显示窗口 / 开始暂停 / 新建提醒 / 退出）**每一项都会先把主窗口唤起来**，不管窗口是收在托盘还是被系统最小化 |
| 数据交互 | 提醒、设置、专注记录全部写入 `%APPDATA%\PomodoroDesktop\data.json`，改动即时保存 |
| 统计 | 今日轮数/分钟、累计轮数、近 7 天柱状图、最近记录 |
| 主题 | 浅色 / 深色两套扁平配色，切换即时生效 |
| 防遗漏 | 错过提醒在时限内补弹并标注延迟；托盘模式下提醒照常弹出；其它窗口遮挡时自动重新置顶 |
| 防误操作 | 删提醒要二次确认（6 秒不确认自动撤回）；清空统计、退出应用同样要确认，退出时还会提示「还有 N 条提醒未确认」「计时会被中断」 |
| 窗口适配 | 启动时按显示器可用区自动等比缩放（小屏笔记本 + 125% 缩放不再被切掉底部）；拖标题栏可移动窗口，拖四边四角可调整大小 |
| 当日天气 | 标题栏右侧显示 **城市 + 气温 + 天气现象**（矢量图标，不依赖字体）；点击展开天气卡片，可看最高/最低、风速、观测与刷新时间，卡片里可立即刷新 |
| 农历日期 | 标题栏在公历后面显示当天农历（如「农历冬月初二」），含闰月标记，覆盖 1900–2099 |
| 定时关机/重启 | 设置页可选「关机 / 重启」并指定时刻（今天已过自动顺延到明天）；安排前有一次二次确认，安排后卡片显示倒计时并可「取消安排」，到点前系统还留 30 秒缓冲 |
| 圆角窗口 | 无边框窗口走系统圆角（DWM），再叠加自定义区域裁剪，主窗口与提醒弹窗四角都有 12 逻辑像素的圆滑过渡 |
| 单实例 | 命名互斥体（`Local\` 作用域，多用户账号互不影响）；重复双击不会起第二个托盘图标，而是通过命名事件把已有窗口唤起（最小化/收在托盘都能唤） |
| 版本可核对 | 托盘右键菜单底部有一行灰色只读项「版本 0.1.0 · 构建 MM-DD HH:MM」，取自 exe 自身的修改时间——免安装版最常见的困惑就是"我点的到底是不是新版本"，旧进程还占着托盘时一眼就能看出来 |
| 免安装 + 自定义图标 | 静态链接 MSVC 运行库，目标机器无需装 VC++ 运行库；图标由 `番茄.jpeg` 生成多尺寸 `app.ico`（16–256）编进 exe 资源段，窗口与托盘共用同一张位图 |

## 运行

```bash
cd 番茄时钟/rust
cargo run --release          # 或直接双击 target\release\pomodoro-desktop.exe
```

首次运行会在 `%APPDATA%\PomodoroDesktop\` 下生成 `data.json` 与 `chime.wav`。

## 打包成免安装版

```bash
python tools/make_icon.py      # 原图 → assets/icon.ico + assets/icon_rgba.bin（改图标只改 SRC 常量）
cargo build --release          # .cargo/config.toml 已开 +crt-static
python tools/check_portable.py target/release/pomodoro-desktop.exe   # 自检 DLL 依赖与资源
```

产物在 `../发布/番茄时钟-绿色版/`：`番茄时钟.exe` + `使用说明.txt`，
压缩包 `../发布/番茄时钟-v0.1.0-绿色版.zip`。把 exe 单独拷走即可运行，不装服务、不写系统目录。
（唯一会写的注册表项是用户主动开启「开机自动启动」时的 `HKCU\...\Run`，见下文；不开则完全不写注册表。）

改图标流程：把新图覆盖到 `tools/make_icon.py` 里的 `SRC`，重跑该脚本 → 重新 `cargo build --release`
（`assets/icon.ico` 经 `app.rc` → `build.rs` → `embed-resource` 进 exe 资源；`icon_rgba.bin` 用
`include_bytes!` 编进二进制，供窗口与托盘使用）。

## 目录

```
rust/
├── Cargo.toml
├── build.rs         资源编译：app.rc → exe 图标 + 版本信息
├── app.rc           图标与 VersionInfo（#pragma code_page(65001) 保证中文不乱码）
├── assets/          icon.ico（多尺寸）、icon_rgba.bin（64×64 运行时图标）
├── .cargo/config.toml  静态链接 MSVC 运行库
├── tools/           make_icon.py（图标生成）、check_portable.py（依赖自检）
└── src/
    ├── main.rs      入口：单实例锁、字体、主题、窗口参数
    ├── model.rs     数据模型（提醒/频率推算/番茄状态/设置）
    ├── store.rs     JSON 持久化 + 提示音生成
    ├── core.rs      共享状态、200ms 调度线程、提示音播放、弹窗置顶
    ├── lunar.rs     农历换算（1900–2099 年表，无第三方依赖）
    ├── theme.rs     配色与全局样式、中文字体加载
    ├── tray.rs      托盘图标（优先用 assets 里的位图，缺失时退回矢量绘制）与右键菜单
    ├── weather.rs   Open-Meteo 天气拉取（后台线程 + 30 分钟自刷新）
    └── ui.rs        四个页面 + 新建提醒抽屉 + 桌面强提醒窗口
```

## 实现要点

- **调度**：独立线程每 200ms 推进一次，按“下一次触发时刻”推进而不是累加计时，休眠唤醒后不会漂移；误差窗口外（默认 60 分钟）的漏触发只推进不补弹，避免开机瞬间弹一堆。
- **弹窗与多条堆叠**：用 egui 的 deferred viewport 开一个无边框、置顶、不占任务栏的独立窗口；窗口常驻，平时移到屏幕外，避免反复创建导致的丢事件。调度线程每 2.4 秒会把它重新置顶一次，防止被别的置顶窗口盖住。**多条提醒不再在同一位置反复弹**（那样看起来像"重叠、关不掉、要点好几次"）：`pending_notices()` 取出 `current + queue` 全部待显示项，窗口高度随条数动态增长（`InnerSize`，builder 的 size 只在首次创建生效，必须显式改），底部贴任务栏、新提醒往上堆，每张卡片占独立矩形。关闭/稍后改为 `dismiss_by_id`/`snooze_by_id` **按通知 id 精确操作**——egui 交互 id 也用通知 id（`iid.with("close"/"ok"/"later")`），关中间一条不会让其它卡片串位，一次点击即生效。窗口高度按屏幕高度动态封顶（顶部留 120 逻辑像素，最多 8 条），超出的留在队列里、关掉前面的自动补上，既不溢出屏幕也不丢提醒；条数变化时用新的高度重裁圆角区域。调试钩子 `POMODORO_DEBUG_NOTIFY_STACK=N` 一次造 N 条验证堆叠。
- **托盘模式**：关闭窗口时把主窗口缩到 1×1 并移出屏幕，保证事件循环继续运行——这样收起后提醒链路完全不受影响。同时用 `SetWindowLongPtrW(GWL_EXSTYLE)` 清掉 `WS_EX_APPWINDOW`、加上 `WS_EX_TOOLWINDOW`，把窗口从任务栏和 Alt+Tab 里摘掉（否则会出现"托盘 + 任务栏两个图标"）；恢复时反过来，重新显示任务栏按钮。**保持 WS_VISIBLE**——真隐藏窗口会让 eframe 的 `update` 停摆，提醒就不弹了。
- **托盘恢复无白闪**：1×1 窗口被 `SetWindowPos` 直接放大时，Windows 会先用窗口类背景刷擦出全尺寸客户区，默认刷是白色，egui 下一帧才画上主题色——肉眼看就是"白边一闪 + 卡一下"。修复是 `sync_theme` 里调 `SetClassLongPtrW(GCL_HBRBACKGROUND, CreateSolidBrush(主题背景色))`，让擦出来的第一帧就是主题色（core 内缓存颜色，切换深浅主题才重建画刷）。**不要**用"延迟 400ms 等 UI 线程自己恢复"来回避——那会引入明显卡顿，实测 `tools/capture_flash.py` 逐帧抓屏确认修复后全程无白色帧。
- **持久化**：先写临时文件再 `rename`，崩溃不会写坏数据。运行中退出时按「此刻剩余」冻结后再落盘，重启停在同一剩余时间，而不是退回到上一次手动暂停的位置。
- **计时记账**：自然走完记满额；点「跳过」按实际已专注时长记录（不足 1 分钟不记），标题标记为「专注（提前结束）」，不再让统计失真。
- **循环进度**：右栏「本轮循环 x/y」的 y 读设置里的长休息间隔，改完立即一致；休息提醒文案里的分钟数同样读设置，不再写死「5 分钟」。
- **确认层**：破坏性操作统一走 `confirm_layer`（前景遮罩 + 居中卡片），点遮罩、点取消或按 `Esc` 都等于放弃；遮罩消费掉点击，不会穿透到下面的按钮。
- **天气**：独立线程启动即拉一次，之后每 30 分钟一次（分段睡眠，退出与手动刷新都能即时响应）；先地理编码拿坐标与地名（按城市名缓存）再取天气；网络失败**不清空旧数据**，标题栏继续显示上次结果，卡片里标注错误；图标按 WMO 天气码用矢量绘制，避免字体缺字变成方块。
- **天气卡片**：用 `egui::Area` + `Order::Foreground` 做常驻浮层（早期用 `on_hover_ui` 的 tooltip，鼠标一移开就消失，没法点按钮）。注意该版本 eframe 下 Area 用 `fixed_pos` 会因首帧裁剪矩形为空而整块画不出来，改用 `anchor(Align2::RIGHT_TOP, offset)` 定位。
- **圆角**：`with_decorations(false)` 的窗口系统不给阴影和圆角。先调 `DwmSetWindowAttribute(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND)` 拿系统圆角（固定 8px，小窗口上几乎看不出），再用 `CreateRoundRectRgn` + `SetWindowRgn` 按 12 逻辑像素裁一次区域，弹窗尺寸固定只裁一次，主窗口在尺寸变化时重裁。
- **农历**：不引第三方库，把 1900–2099 的农历年表（闰月月份 + 各月大小 + 闰月大小，一年一个 u32）直接编进 `lunar.rs`，从 1900-01-31 起按天数推。补了 94 个参考日期与春节的单元测试，`cargo test --release` 校验。
- **定时电源**：任务存 `Persist.power`（重启应用也不会丢），调度线程到点后**先落盘再执行**；执行用 `shutdown /s|/r /t 30` 留 30 秒缓冲，取消时同时清任务并调 `shutdown /a`；安排前走一次 `confirm_layer` 确认。
- **托盘唤起**：窗口有两种"看不见"的状态——收起到托盘时被缩成 1×1 丢在屏幕外，被系统最小化时处于 iconic 态，这两种状态下 `ViewportCommand::Visible/Focus` 都不会让窗口出现。恢复统一走 `tray_action`：**先 `restore_window` 再执行动作**，分三步——`IsIconic` 直接问 Win32（不信 egui 的 viewport 状态）→ 需要时 `ShowWindow(SW_RESTORE)` + 还原尺寸/位置 → 下一帧 `bring_to_front`（临时 `AttachThreadInput` 到前台线程再 `SetForegroundWindow`，否则只是"恢复了但压在别的窗口后面"）。
- **托盘事件必须在独立线程收**（这条是踩出来的坑）：菜单事件本来只在 `update()` 里 `try_recv`，而 eframe 在窗口最小化/不可见、又没有其它事件时会**一直不调用 `update`**——事件躺在 muda 的通道里没人取，点「显示主窗口」就是毫无反应。现在由 `spawn_tray_listener` 起一个常驻线程阻塞 `recv()`，收到后先在 Win32 层 `ShowWindow(SW_RESTORE)` 或 `SetWindowPos` 把窗口摆回来（窗口重新可见，事件循环才会醒），再把动作排进 `tray_inbox` 交给 UI 线程。UI 线程迟到不会丢事件，也不会漏掉确认框/抽屉这类纯 UI 动作。诊断日志 `POMODORO_LOG=<文件路径>` 会记录监听线程、恢复步骤和每秒心跳，方便确认"UI 线程到底有没有在跑"。
- **单实例**：`CreateMutexW("Local\\PomodoroDesktop.SingleInstance")`，创建后立刻取 `GetLastError` 判断 `ERROR_ALREADY_EXISTS`；句柄 `mem::forget` 由系统在进程退出时回收（不必显式关闭也能保证互斥生效）。`Local\` 是会话级命名空间，所以多用户同时登录（RDP）时每人各一份，不会互相顶掉。调试要双开时设 `POMODORO_MULTI=1`。
- **重复双击要"有反应"**：只弹一句"已经在运行"等于什么都没发生，用户很容易误判成"新版没生效"（尤其旧进程还驻留在托盘里）。现在主实例启动时创建命名事件 `Local\PomodoroDesktop.Show`，后启动的实例 `OpenEventW` + `SetEvent` 一下就退出；主实例的 `spawn_wake_listener` 线程 `WaitForSingleObject` 到信号后走与托盘「显示主窗口」**完全相同**的唤起路径。事件拿不到（对方刚启动还没建）时退回 `IsIconic`/`bring_to_front`。
- **版本核对**：`core::build_stamp()` 读 `current_exe()` 的修改时间格式化成 `MM-DD HH:MM`，写进托盘菜单的只读项与托盘 tooltip。构建时间在运行时读，不依赖构建脚本，拷贝 exe（资源管理器保留修改时间）后仍然准确。
- **开机自启**：设置页开关直接写 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`，值名 `PomodoroDesktop.TomatoClock`，值是带引号的 exe 绝对路径 + `--autostart`。只写当前用户的 Run 项，**不需要管理员权限、不碰系统目录**；不开则一个注册表字都不写。真相源是注册表（不进 `data.json`），每次启动读 `autostart_status()` 回填开关，避免两处状态 drift。开机时带 `--autostart` 启动，`App::new` 置 `boot_pending`，首帧（等 `time>0.2` 让 winit 应用过 InnerSize 后）自动 `hide_to_tray`——静默进托盘、不弹窗、任务栏无图标，提醒照常。**绿色版便携性**：文件夹被移动/复制后，Run 项里的旧绝对路径会失效，`reconcile_autostart_path()` 在每次常规启动时比对，若已开启自启但路径对不上就静默改回当前 exe。验证脚本 `tools/verify_autostart.py`（读注册表项）。
- **图标**：原图是白底位图，`make_icon.py` 按色度/暗度求 alpha 再把颜色对白底反预乘（`F = (C - 255·(1-a)) / a`），避免缩到 16px 时边缘留一圈白毛；按内容包围盒裁成方形后逐尺寸 LANCZOS 缩放，ICO 容器手写、每帧 PNG 压缩。运行时图标走 `include_bytes!` 的 64×64 原始 RGBA，省掉在 exe 里反查资源与额外解码依赖。
- **Static CRT**：`.cargo/config.toml` 里 `rustflags = ["-C","target-feature=+crt-static"]`，PE 导入表只剩 system32 里的系统 DLL（user32 / gdi32 / dwmapi / opengl32 / shell32…），因此目标机器不需要 VC++ Redistributable。实测静态 CRT 只让 exe 多 **146 KB**（7.49 MB vs 动态 CRT 的 7.34 MB），但换来的是零 `VCRUNTIME140.dll` 依赖——这个交易非常划算。

### 为什么 exe 有 7.5 MB（"Rust 不是轻量吗？"）

Rust 的"轻量"指**运行时开销**（无 GC、空闲内存约 20–200 MB、无虚拟机），不是**单文件体积**。免安装 exe 把所有依赖静态链进一个文件，体积必然比动态链接大。实测构成（exe 7.49 MB，zip 压到 3.43 MB）：

| 组成 | 证据 / 大小 | 说明 |
|---|---|---|
| `.text` 代码段 | 4.34 MB（58%） | egui/eframe 渲染引擎 + winit 窗口管理 + 标准库 + 全部依赖；已开 `lto="thin"` + `strip=true` |
| `.rdata` 只读数据 | 2.83 MB（38%） | **egui 内置字体**（Ubuntu-Light 等 Latin 兜底字体，以完整 TTF 字节嵌入）+ **rustls WebPKI 根证书**（Amazon Root / DigiCert / ISRG Root / GlobalSign 等整套）+ 常量与字符串 |
| CRT 静态链接 | 比动态版多 146 KB | 换来目标机免装 VC++ 运行库 |
| `.rsrc` 资源 | 85 KB（1%） | 番茄图标（16–256 多尺寸 ICO）+ 版本信息 |
| `.pdata`/`.reloc`/`.data` | 248 KB（3%） | 异常处理表、重定位、全局变量 |

**中文字体不在 exe 里**：`load_fonts()` 运行时从 `C:/Windows/Fonts/msyh.ttc` 等系统字体读取，exe 内只有 `msyh` 这些路径字符串。体积大头是**图形栈 + TLS 加密栈 + 字体/证书数据**，不是业务代码（业务代码 6300 行，占很小一块）。想要更小可以去掉天气功能（`ureq` + `rustls` + `ring`），但会牺牲联网天气；zip 压缩后 3.43 MB 已经和一张手机照片差不多。

## 天气数据源

[Open-Meteo](https://open-meteo.com/)，免费、无需 API Key。两段请求：

```
# 1) 城市名 → 坐标 + 规范地名（供界面显示）
https://geocoding-api.open-meteo.com/v1/search?name=北京&count=1&language=zh

# 2) 坐标 → 当日天气
https://api.open-meteo.com/v1/forecast
  ?latitude=39.9075&longitude=116.39723
  &current_weather=true
  &daily=temperature_2m_max,temperature_2m_min
  &timezone=auto&forecast_days=1
```

**换城市**：设置 → 天气 → 「城市」填名字（北京 / 上海 / 深圳 / 杭州 …），失焦或回车后自动重新解析坐标并刷新；标题栏和卡片抬头显示的就是解析出来的规范地名（如「北京 · 北京市 · 中国」）。

也可以直接用环境变量指定坐标（跳过地理编码），适合想精确到某区某点的情况：

```bash
set POMODORO_WEATHER_LAT=31.23
set POMODORO_WEATHER_LON=121.47
set POMODORO_WEATHER_PLACE=上海徐汇
```

## 天气卡片交互

点标题栏天气块展开卡片，**卡片不会随鼠标移开而消失**，可以慢慢看、随时点按钮：

- 点卡片外的任意位置 / 关闭按钮 / `Esc` 关闭；
- 卡片里「立即刷新」按钮手动拉取一次；
- 天气块和卡片都会用配置里的城市名解析坐标，解析结果按城市名缓存，只有改了城市才会重新解析。

调试用：设 `POMODORO_DEBUG_WEATHER_POP=1` 启动，可让卡片一开机就展开（用于截图核对布局）。

托盘行为调试：`POMODORO_DEBUG_TRAY=show|toggle|new|quit` 启动，程序会在第 2 秒自动触发一次对应的托盘菜单动作——
配合外部脚本（先 `ShowWindow(SW_MINIMIZE)` 或 `WM_CLOSE` 把窗口弄得"看不见"）即可回归
「最小化/收起状态下点托盘菜单是否会把主窗口唤起来」，不依赖真的去点托盘图标。

⚠️ 但调试钩子是从 `update()` 里触发的，**绕过了"最小化时 update 不被调用"这个真实坑**，所以它绿了不代表真机没问题。
真机验收要用 `tools/` 里的脚本走真实鼠标事件（已验证可用）：

```bash
# 1) 带日志启动（诊断线会写进 log）
POMODORO_LOG=/c/Users/<你>/AppData/Local/Temp/pomo.log ./发布/番茄时钟-绿色版/番茄时钟.exe
# 2) 最小化（可以手动 Win+D，也可以用脚本）
# 3) 打开溢出面板 → 真实右键番茄图标 → 点第 0 项「显示主窗口」
python tools/tray_menu_click.py <pid> 0 min     # 面板已展开时会自动跳过打开步骤
# 4) 只看日志就够判定：
grep 'tray-listener\|wake\|restore' <log>
```

`tools/shot_tray_menu.py` 用 `PrintWindow` 把右键菜单本身抓成 PNG（屏幕 BitBlt 抓不到弹出菜单），用于核对菜单项文案。
`tools/probe_tray.py` 枚举目标进程的窗口并探测 `Shell_NotifyIconGetRect`，用来确认图标是不是被收进了溢出区。

## 已知限制

- Windows 11 默认把新应用的托盘图标放进“隐藏的图标”区，需要在 任务栏设置 → 其他系统托盘图标 里打开，图标才会常驻显示。
- 提示音走 `PlaySound`，同一时刻只播放一条，多条提醒同时到点时会依次播放。
- 界面按 1004×660 的设计尺寸排版，小屏会自动等比缩小，最小窗口 820×540；窗口再小时设置页需要滚动。
- 天气依赖网络，离线时标题栏显示「天气不可用」，展开卡片可看具体原因并点「立即刷新」重试；恢复网络后最多 30 分钟自动恢复。
- 城市名靠 Open-Meteo 地理编码解析，只取第一个匹配结果；同名小地名可能落到市区，此时改用环境变量给坐标。默认城市解析失败（离线 / 服务异常）时会退回内置北京坐标，天气仍可显示。
- 定时关机/重启**只在应用运行时生效**：退出应用后不再执行（安排在 `data.json` 里，重新打开会继续倒计时）。真要保证关机，别在到点前退出应用。
- 关机需要当前账户有权限；域策略禁用 `shutdown` 时会静默失败，系统不会关机。`/t 30` 的 30 秒缓冲可用「取消安排」或 `shutdown /a` 中止。
- 农历表覆盖 1900–2099，超出范围标题栏不显示农历（不会报错）。
- 圆角依赖 DWM 与区域裁剪：Windows 10 上系统圆角不可用，只剩区域裁剪那圈，观感略硬。
- 免安装版未做数字签名。发给别人首次运行时 SmartScreen 会出现「Windows 已保护你的电脑」，需点「更多信息 → 仍要运行」，或先右键 exe → 属性 → 解除锁定。对外正式分发建议加代码签名。
- 静态链接运行库后 exe 约 7.4 MB（比动态链接大一些），换来的是拷到任何 Win10/11 x64 机器都能直接双击运行。
