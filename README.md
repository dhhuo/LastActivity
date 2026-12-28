# LastActivity · 本机活动汇总

[![build](https://github.com/dhhuo/LastActivity/actions/workflows/build.yml/badge.svg)](https://github.com/dhhuo/LastActivity/actions/workflows/build.yml)

Windows 本机活动取证与汇总工具，把散落在注册表、文件系统、SQLite 库和事件日志里的"这台机器上发生过什么"收拢成一条可排序、可下钻、可导出的时间线。

> 版权所有 © 2026 墨云 · 作者：墨云

本仓库是同一个工具的两代实现：

| 目录 | 语言 | 状态 | 说明 |
| --- | --- | --- | --- |
| [`LastActivity/`](LastActivity/) | Python 3.12 + tkinter | **v0.9.6，可用** | 完整实现：19 个数据源、14 条告警规则、图形界面 + CLI，可打包为单文件 exe |
| [`LastActivityRS/`](LastActivityRS/) | Rust 2021 | **v1.1.9，可用** | 1:1 重写：19 个数据源（含通用应用 MRU 扫描）、14 条告警、egui 图形界面 + CLI、中英双语，单文件 exe（含图标与版本资源）；虚拟机 / 远程桌面可走软件渲染 |

## 能力概览（两版一致）

- **19 个数据源**：UserAssist、最近文档、资源管理器 MRU、跳转列表、浏览器历史（Chrome / Edge / Firefox，含无痕会话入库残留）、下载目录、回收站、ShellBags、活动时间线（ActivitiesCache）、事件日志、计划任务、已安装程序、驱动安装、系统维护、USB 存储设备、Prefetch、BAM、PowerShell 脚本历史、应用最近文件（通用 MRU 扫描：Office / WPS / MMC 等把文件路径写进注册表的软件）。
- **14 条告警规则**：无痕浏览、深夜活动、U 盘接入、驱动安装、软件卸载、可疑脚本等，按高危 / 注意 / 提示分级。
- **「打开文件」怎么判定**：来源里凡是「文档/文件夹访问、最近打开列表、Office 最近文件、打开/保存对话框、跳转列表项目、手动输入路径、应用最近文件」这七类行为都归到「打开文件」视图；双击打开文档靠 Recent 目录的 .lnk，经「打开」对话框打开的文件靠 `ComDlg32\OpenSavePidlMRU\<扩展名>`（每个扩展名只保留最近一次）。若系统设置里关掉了「显示最近使用的文件」（`Start_TrackDocs=0`），Windows 本身就不再写这些痕迹，台账会直接注明原因。
- **逐条时间精度标注**：每条记录都注明时间是"精确到秒""近似（注册表键最后写入）""近似（跳转列表容器最后写入）"还是"仅日期"，不把不可靠的时间伪装成精确时间。
- **界面**：来源树 + 六列表格 + 字段级详情面板 + 可下钻的时间轴直方图 + 深色模式 + 中英双语切换。
- **无显卡环境也能开**：虚拟机、远程桌面里只有"微软基本显示适配器"（OpenGL 1.1）时，Rust 版会自动改用随包的 Mesa llvmpipe 软件渲染，不会双击闪退。
- **导出**：CSV / JSON，以及可直接读的文本报告；命令行支持 `--days / --source / --kind / --view / --grep / --lang` 等过滤。

![Rust 版界面](LastActivityRS/shot_rs_final.png)

## 在 GitHub 上编译（无需本地环境）

`.github/workflows/build.yml` 会在 GitHub Actions 的 `windows-latest` 上自动跑两条流水线：

| 任务 | 内容 | 产物 |
| --- | --- | --- |
| `windows-exe` | 装 Python 3.12 + PyInstaller，做版本自检与采集冒烟，再打包单文件 exe | `LastActivity-exe`：`LastActivity.exe` + `.sha256` 校验和 + 构建说明 |
| `rust-cli` | 用 stable Rust 编译重写工程（含 egui 界面与图标资源），并跑 `--list-sources` 自检 | `LastActivityRS-exe` |

触发方式：往 `main` 推提交、提 PR、手动 `Run workflow`，都会产出可下载的 Artifact。
打一个 `v*` 标签（如 `v1.0.1`）则会额外建 Release，把**两个** exe 和各自的 `.sha256` 挂上去：

```powershell
git tag v1.0.1
git push origin v1.0.1
```

Release 附件（以 `v1.1.9` 为例）：

| 附件 | 说明 |
| --- | --- |
| `LastActivity.exe` + `.sha256` | Python 版（0.9.6），单文件 |
| `LastActivityRS.exe` + `.sha256` | Rust 版（1.1.9），单文件，普通机器直接用（主题默认跟随系统） |
| `LastActivityRS-<版本>-VM-mesa.zip` | Rust 版虚拟机 / 远程桌面包（按需打包）：exe + `mesa\` 软件 OpenGL，解压即用（Mesa 二进制只随这个包和 `vm-mesa` 分支提供，不进 `main`） |

日常构建产物在 **Actions → 对应运行 → Artifacts** 下载，不需要自己配 Windows 打包机。

## 快速开始

Python 版（推荐）：

```powershell
cd LastActivity
python -m lastactivity            # 打开图形界面
python -m lastactivity --report   # 命令行扫描并打印汇总
```

打包单文件 exe：

```powershell
cd LastActivity
python -m PyInstaller --noconfirm --clean --onefile --windowed `
  --name LastActivity --icon app.ico --version-file version_info.txt run.py
```

Rust 版（v1.1.9，单文件、无运行时不依赖）：

```powershell
cd LastActivityRS
pwsh -NoProfile -File .\build.ps1 build --release   # 自动定位 mingw-w64 工具链
.\target\release\LastActivityRS.exe                 # 不带参数 = 直接打开界面
.\target\release\LastActivityRS.exe --gui           # 显式打开界面
.\target\release\LastActivityRS.exe --report        # 命令行扫描 + 来源台账
.\target\release\LastActivityRS.exe --alerts        # 只看告警
.\target\release\LastActivityRS.exe --list-sources  # 数据源自检
```

同一台机器上两版逐项对齐：19 个数据源、2752 条记录、10 条告警，条数与顺序完全一致。

## 权限说明

普通用户即可运行，但 **Prefetch、BAM、安全日志、部分计划任务**需要管理员权限；未提权时这些源会被跳过，并在来源台账里写明原因，其余数据源不受影响。

## 免责声明

本工具只读取本机已有的痕迹数据，不做任何写入或清除操作，用于自查、运维排障与合法授权范围内的取证。请勿用于侵犯他人隐私或未经授权的设备。

## 许可证

本项目采用 [Apache License 2.0](LICENSE) 开源。

Copyright 2026 墨云

你可以自由使用、修改、分发本项目（含商业用途），但需保留版权与许可声明，并遵守 Apache-2.0 第 4 条的署名要求。本项目按"现状"提供，不附带任何明示或默示担保。
