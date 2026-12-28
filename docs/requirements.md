# PowerShow 首版需求

首版面向用户当前的 Windows 11 x64 电脑及常用无线外设。

## 已确认

- 单图标常驻系统托盘，悬停显示摘要，单击打开中文紧凑面板，依次展示鼠标、耳机和键盘。
- [独立读取电量](adr/0001-independent-battery-reading.md)，允许保留正常的设备驱动。
- 面板收起并稳定后的进程私有工作集目标为 20 MB 以内，发布文件合计目标为 10 MB 以内。
- 免安装，首次手动运行。托盘菜单提供开机自启开关和退出项。
- 打开面板时刷新，后台每 5 分钟检查一次，尽量避免唤醒休眠外设。
- 无法获取新电量时显示“状态未知 · 上次 62% · 10 分钟前”。确认断开后标为“离线”。
- 每台外设首次读到 20% 或以下时提醒一次，达到 25% 才重置。重启保留提醒状态，充电中或只有旧读数时不触发。
- 使用 Rust 和原生 Win32，普通用户权限运行。只查询设备信息，保持外设配置不变。
- 首版以 2.4 GHz 为主，能确认正在充电时显示充电状态。有线读取和蓝牙切换不作为首版验收条件。

## 优先验证的设备

| 外设 | 本机接收器 VID/PID | 独立读取 |
| --- | --- | --- |
| 罗技 LIGHTSPEED 鼠标 | `046D:C547` | 通过，测试时为 70% |
| 雷蛇 BlackShark V2 HS 2.4 耳机 | `1532:0565` | 通过，测试时为 81% |
| EVO80 2.4G 键盘 | `36B0:3002` | 能识别，查询超时，暂不支持 |

首版试用条件为鼠标和耳机均能独立读取。键盘尚无可靠电量读数，显示“暂不支持”。

### 本机验证记录

- Windows 11 x64，未运行 G HUB 或 Synapse 主程序。临时停止 Logitech LampArray Service、Razer Elevation Service、Razer Game Manager Service 3，确认查询前后三项均已停用。普通权限下的检测程序直接从两个接收器取得上述电量，随后确认三项服务均恢复运行。
- 发布版单文件 308,736 字节。打开面板、刷新并按 Esc 收起后，用 Windows 进程性能计数器以 3 秒间隔采样 3 次。私有工作集均为 1,613,824 字节，总工作集均为 14,372,864 字节。此次短时测量不代表长期峰值。
- 已检查重复启动、面板打开与收起、F5 刷新、缓存文件及 200% 缩放下的[实际显示](panel.png)。5 项自动化测试通过，覆盖回包校验、旧读数、提醒重置与重启、损坏缓存。未实际改变开机自启设置，未用真实低电量设备触发系统通知。
- EVO80 的 `FF60:0061` 接口可枚举，但 VIA 电量查询发送超时。该接收器型号供多种键盘共用，不能根据相同编号推定固件兼容。后续应先确认固件和只读查询格式，再用键盘自身电量指示交叉核对。

### 兼容性线索

以下资料用于确定测试方向，不能替代本机实测。

- 罗技的接收器型号无法唯一确定所配对的鼠标。[Solaar 的 C547 报告](https://github.com/pwr-Solaar/Solaar/issues/3125)包含通过该型号接收器获取电量的记录。
- [Synapse for Linux](https://github.com/bbesli/Synapse-for-Linux)记录了同款耳机的实测。[blackshark-battery](https://github.com/arkady-emelyanov/blackshark-battery)提供了电量和充电状态的查询格式。
- [EVOWORKS Control](https://github.com/devclinic/evoworks-control)确认 EVO80 可以在键盘上指示电量，尚未确认可供电脑读取的数值。[Wireless Device Battery Monitor](https://github.com/notjiccu/wireless-device-battery-monitor)列出了同接收器的候选查询方式，EVO80 本身标为未实测。
