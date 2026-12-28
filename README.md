# PowerShow 0.6.0

面向 Windows 11 x64 的无线外设电量工具，使用 Rust 监测设备，按需加载 Tauri 2 和 Vue 3 界面。发布文件为 `dist\PowerShow.exe`，单文件免安装。界面使用系统的 Microsoft Edge WebView2 运行时，前端资源内嵌，无需本地服务器或联网。

[下载最新版 PowerShow.exe](https://github.com/PesonJohn/Powershow/releases/latest/download/PowerShow.exe) · [查看版本说明与 SHA-256 校验文件](https://github.com/PesonJohn/Powershow/releases)

![设备总览](docs/overview-v3.png)

## 日常使用

- 单击托盘中的绿色闪电图标打开独立窗口，或直接双击程序。可移动、缩放和最小化窗口。关闭窗口会释放界面进程并保留后台监测，右键图标可以退出。
- “我的设备”支持按电量可读、未连接筛选。点击任一设备可查看[读取情况](docs/details-v3.png)，按 Esc 返回。用铅笔图标修改显示名称，留空可恢复默认。上下箭头可调整卡片顺序。别名与顺序只影响本地界面。
- 点击右上方刷新图标或按 F5 立即查询。程序收到设备变更通知后重新扫描，每 30 秒检查一次系统设备变化，每 5 分钟主动刷新电量。超时的 EVO80 会在定时刷新和手动刷新时重试。
- [应用设置](docs/settings-v3.png)中可选择跟随系统、浅色或[深色](docs/dark-v3.png)，也可切换开机自启和低电量提醒。确认正在使用电池、且当前百分比或估算值不高于 20% 时每台设备提醒一次，回升至 25% 后重置。充电状态未知、仅有档位、未连接或只有历史读数时不触发。
- 设备历史按 Windows 设备容器标识的散列值区分，最后一次电量、读取时间和提醒状态保存在 `%LOCALAPPDATA%\PowerShow\battery-v2.txt`。运行时首次升级会尝试迁移首版缓存。移动应用前请先关闭开机自启，在新位置重新开启。

## 识别与兼容性

程序枚举 Windows 设备容器并合并复合接口，识别已配对的蓝牙设备、提供电量的 USB 外设和名称可辨识的无线接收器。先收集 Windows 的电量属性，对已连接的 BLE 设备和匹配的手柄尝试直接读取。其余设备可通过标准 HID 电量字段补充读数。只对专用协议已知且接口匹配的接收器发送相应查询。无法从通用名称判断全部接收器，也不承诺获取同一接收器下每个配对外设的独立电量。

- 打开任一设备详情，展开[电量报告](docs/v0.6.md)查看最近检查、读数来源或历史记录。PowerShow 会读取手柄已发送的电量，不主动切换索尼手柄的蓝牙输入模式。未读到时可用 USB 数据线连接后按 F5 再试。
- [协议注册与设备库](docs/v0.5.md)支持在本机补充手柄型号。
- 支持蓝牙标准电池服务直读、HID 数位笔和电池系统字段，以及索尼和任天堂部分手柄的只读解析。详情区分百分比、估算值和原始档位。适用条件及验证范围见 [0.4 说明](docs/v0.4.md)。
- 罗技 LIGHTSPEED 鼠标和雷蛇 BlackShark V2 HS 2.4 已在本机通过接收器读取。
- Xbox 无线接收器连接的手柄会单独显示为“Xbox 无线手柄”。程序先核对适配器和在线游戏控制器，再读取 Windows.Gaming.Input 电池报告。[微软的电池容量说明](https://learn.microsoft.com/en-us/uwp/api/windows.devices.power.batteryreport.remainingcapacityinmilliwatthours)给出了百分比换算方法。读数可能按档位更新，无法读取有效容量时显示“已连接”，不猜测百分比。
- Xbox 的蓝牙配对记录和接收器连接分开显示。蓝牙条目的“未连接”只代表蓝牙链路，系统记录不参与实时提醒。只插入接收器不会自动把手柄标为在线。
- EVO80 的接收器已识别。Windows 没有提供百分比，电量请求在发送阶段超时，当前显示“查询超时”。该状态不表示键盘未连接。
- 蓝牙外设由 Windows 提供连接状态。标准蓝牙电池服务不可用时，尝试系统属性或标准 HID。未连接时显示的“系统记录”可能是上次连接时的数值。已连接时的上报频率也取决于设备和系统。

## 发布新版本

1. 在 `p_dev` 开发。准备发布时同步提高 `package.json`、`Cargo.toml` 和 `tauri.conf.json` 中的版本号，例如 `0.6.1`。更新 README 版本号，运行 `npm install --package-lock-only` 和 `cargo check`，一并提交两个锁文件的变化。
2. 合并到 `dev` 验证，通过后再合并到 `master` 并推送。GitHub Actions 比较推送前后的 `package.json` 版本，只在稳定版本号（`X.Y.Z`）提高时自动发布。
3. 在 [Release PowerShow](https://github.com/PesonJohn/Powershow/actions/workflows/release.yml) 查看构建和测试进度。成功后会自动创建 `vX.Y.Z` 标签和 Release，附上 EXE 与 SHA-256 校验文件。无需手动打标签。

如构建失败，修复后可在该工作流页面选择 **Run workflow**，从 `master` 重试。已存在的标签会跳过，不会覆盖已发布版本。

## 构建与检查

使用 x64 MSVC、Windows SDK、Rust MSVC 1.97 或更新版本和 Node.js 22.12 或更新的兼容版本。本机使用 Rust 1.101.0 和 Node.js 22.20.0。先在托盘退出旧版，再从项目根目录运行以下命令。

```powershell
pwsh -File scripts/build.ps1
.\dist\PowerShow.exe --check | Out-String
```

构建脚本优先使用项目中的 `.rust-local` 工具链与本地缓存，否则使用系统工具链。依赖已缓存时可以添加 `-Offline`。前端源码在 `ui/`，用 `npm ci` 和 `npm run build` 生成 `web-dist/` 后，再用对应工具链执行 `cargo test --release --locked` 和 `cargo clippy --release --locked --all-targets -- -D warnings`。请勿将构建缓存和开发依赖放入分发目录。

`--check` 只读取一次电量并退出，不写缓存。加上 `--verbose` 可查看专用接收器的查询和响应。输出可能包含个人设备名称。使用 `--background` 启动时仅显示托盘图标。

用接收器连接并打开手柄后，可运行 `cargo test --release xbox_receiver_live -- --ignored --nocapture` 检查实时电量。可用 `cargo test evo80_live -- --ignored --nocapture` 单独执行键盘硬件验收。该测试要求收到真实百分比，现有 EVO80 仍未通过。

[0.3 实测](docs/v0.3.md) · [界面按需加载](docs/adr/0003-on-demand-gui.md) · [0.2 实测](docs/v0.2.md) · [术语表](CONTEXT.md) · [独立读取决策](docs/adr/0001-independent-battery-reading.md)
