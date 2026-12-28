# LastActivity（Rust 版）

NirSoft LastActivityView 式的**本机活动汇总 / 取证**工具，Rust + egui 实现，与 Python 版（`..\LastActivity`）数据语义一致。
单文件 exe，无运行时依赖，含图形界面与命令行两套入口。

- 版本：**1.1.9**（主题三态：跟随系统 / 深色 / 浅色，启动按系统注册表判深浅，系统改了自动跟上；虚拟机/远程桌面可用：硬件 OpenGL 用 glow，只有软件 OpenGL 时优先用随包的 Mesa llvmpipe 软件渲染、没有 mesa 时退到 wgpu/WARP + 卡片流 + 白/黑双主题 + 斑马纹分行 + 按类目着色 + 筛选联动修正 + 主题按钮与深色对比度 + 窄窗口自适应、不再叠字）
- 构建目标：`x86_64-pc-windows-gnu`
- 数据源：**19 个**；告警规则：**14 条**；界面：中文 / English

## 虚拟机 / 远程桌面（无显卡）怎么跑

普通机器直接双击 exe 即可（硬件 OpenGL 走显卡）。虚拟机、远程桌面这类只有"微软基本显示适配器"
（OpenGL 1.1）的环境，用随手带软件渲染的那一份：

1. 取 Release 附件 `LastActivityRS-<版本>-VM-mesa.zip`，解压到任意可写目录；
2. 确认 `LastActivityRS.exe` 与 `mesa\` 目录**同级**（`mesa\` 内含 `opengl32.dll`、`libgallium_wgl.dll`、`dxil.dll`）；
3. 双击 exe。启动时探测 OpenGL：硬件 ≥ 2.0 走显卡；只有 1.x 时程序把自己复制进 `mesa\` 再拉起，
   用 Mesa llvmpipe 纯软件渲染出界面（CPU 渲染，首帧与拖动比显卡慢一点属正常）。

`mesa\` 里的二进制是本仓库 `vm-mesa` 分支自带的三方文件（Mesa 26.3.3，来源见 `mesa/README.md`），
`main` 分支不含这些二进制。没有 `mesa\` 目录时，程序退到 wgpu(DX12/WARP)；全都起不来会弹错误框写明原因，
并在 `%LOCALAPPDATA%\LastActivityRS\startup.log` 逐条记录。强制指定后端：`set LASTACTIVITY_RENDERER=glow` 或 `wgpu`。


## 功能

**数据源（19）**

| 分组 | 数据源 |
| --- | --- |
| 用户行为 | UserAssist、最近文档（RecentDocs + Office MRU）、应用最近文件、资源管理器 MRU、跳转列表、浏览器历史、下载目录、回收站、文件夹痕迹、时间线、脚本历史 |
| 系统事件 | 事件日志、Prefetch、后台活动（BAM）、已安装程序、驱动安装、系统维护（Reliability）、外接设备 |

**其他**

- 告警引擎：14 条规则，区分高危 / 注意两档
- 时间精度标注：`精确到秒` / `近似`，并统计近似条数
- 导出：CSV（UTF-8 BOM，Excel 直接双击不乱码）、JSON（带时间精度字段）
- 时间轴：按天聚合的柱状图，点柱子即按该天筛选
- 键盘：`↑` / `↓` 逐条查看，自动滚动到选中行；`Ctrl+F` 聚焦搜索
- 明细字段：来源、分类、行为类型、主体、路径/目标、摘要、账户 SID、完整路径、注册表位置

## 界面（1.1.9）

- **浅色**：白色打底，白色卡片 + 细描边 + 软阴影；**深色**：纯黑打底，卡片压在黑底上
- 启动时跟随系统主题，标题栏右侧按钮可随时切换
- 自绘标题栏（无系统边框）：拖拽移动、双击最大化、四边八向拉伸、`— □ ✕` 窗口按钮
- Windows 10/11 上启用亚克力背景（`SetWindowCompositionAttribute`，失败退回 Mica），底色由主题决定
- 胶囊形筛选控件、彩色圆点分类导航、右侧常驻详情卡
- **按类目着色**：19 个数据源各有一个固定色（左栏圆点、表格「来源」列的圆点和文字、详情标签三处一致），
  行为类型再按语义分色（删除类=红、安装类=绿、访问类=蓝、驱动设备=橙、登录会话=青、任务=琥珀）；
  表格行用隔行浅底区分，不画分隔线
- **筛选联动**：点左栏数据源会把视图胶囊自动切回「全部」（避免"运行程序 ∩ 浏览器 = 空"），
  左栏计数跟随当前视图；真筛到 0 条时会列出所有生效条件，并给「清除全部筛选」按钮

| 数据源 | 色 | 数据源 | 色 |
| --- | --- | --- | --- |
| UserAssist / 跳转列表 | 紫 / 紫罗兰 | 事件日志 | 琥珀 |
| 最近文档 / 浏览器 | 蓝 / 深蓝 | Prefetch / 已安装程序 | 绿 / 黄绿 |
| 应用最近文件 / 资源管理器 | 天蓝 / 青 | 后台活动 | 墨绿 |
| 下载目录 | 绿 | 驱动安装 | 橙 |
| 回收站 | 红 | 系统维护 | 棕 |
| 文件夹痕迹 / 脚本历史 | 紫红 / 品红 | 外接设备 | 粉 |
| 时间线 | 石板灰 | 计划任务 | 深黄 |

## 构建

本机是 `x86_64-pc-windows-gnu` 工具链，rustup 自带的 mingw 只有 `ld`，**缺 `dlltool` 和 `as`**，
直接用 `cargo build` 会报 `error calling dlltool`。解决办法是装一份完整 mingw-w64：

```powershell
winget install --id BrechtSanders.WinLibs.POSIX.UCRT -e
```

然后用仓库里的 `build.ps1`（会先把 WinLibs 的 `mingw64\bin` 放到 PATH 最前面）：

```powershell
.\build.ps1 build --release
.\target\release\LastActivityRS.exe --report
.\build.ps1 run -- --report --lang en
```

命令行参数与 Python 版保持一致：`--days --source --kind --view --grep --csv --json --limit --report --no-stdout --list-sources`。

## 目录

```
src/
├─ main.rs           # 入口：CLI 参数、--report / --list-sources、GUI 启动
├─ gui.rs            # egui 界面：标题栏/工具栏/侧栏树/表格/详情/时间轴/状态栏、渲染后端选择与启动日志
├─ glprobe.rs        # 探测 OpenGL 主版本（隐藏窗口 + WGL），决定走显卡还是软件渲染
├─ theme.rs          # 双调色板（LIGHT / DARK）、卡片与控件绘制、背景渐变
├─ glass.rs          # Windows 亚克力 / Mica 模糊（DWM，最佳努力降级）
├─ model.rs          # Event / SourceReport / ScanResult，分类与精度文案
├─ engine.rs         # 采集调度、耗时台账、排序
├─ alerts.rs         # 14 条告警规则
├─ export.rs         # CSV（BOM）/ JSON（含精度）
├─ i18n.rs           # 中英文案与数据源名
├─ registry.rs       # 注册表枚举与键最后写入时间（RegQueryInfoKeyW）
├─ lnk.rs / cfb.rs   # 快捷方式解析、复合文档（跳转列表）解析
├─ shellns.rs        # Shell 命名空间（回收站等）
├─ ps.rs             # PowerShell 调用（事件日志 / Reliability）
├─ util.rs           # FILETIME/Unix → 本地时间、plausibility、ROT13、路径
└─ collectors/       # 各数据源采集器（19 个）

vendor/egui-wgpu/    # 本地补丁版 egui-wgpu 0.29：拿不到硬件适配器时允许 WARP 软件渲染
mesa/                # 虚拟机/远程桌面用的 Mesa llvmpipe 软件 OpenGL（二进制只在 vm-mesa 分支）
```
