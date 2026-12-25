# LastActivity（Rust 版）

NirSoft LastActivityView 式的**本机活动汇总 / 取证**工具，正在按 1:1 复刻 Python 版（`..\LastActivity`）。
目标是最终交付一个**单文件 exe**（比 Python 版更小、启动更快、无运行时依赖），界面用 egui。

## 当前进度

| 阶段 | 内容 | 状态 |
| --- | --- | --- |
| M1 | 内核：事件模型、时间基准（FILETIME/Unix → 本地时间）、注册表封装（含键最后写入） | ✅ 完成 |
| M2 | 采集器：UserAssist、最近文档（RecentDocs + Office MRU）、下载目录、回收站、已安装程序 | ✅ 5 / 18 |
| M3 | 剩余采集器：资源管理器 MRU、跳转列表、浏览器历史、时间线、事件日志、计划任务、驱动、系统维护、外接设备、Prefetch、BAM、脚本历史、文件夹痕迹 | ⬜ 待做 |
| M4 | 告警规则引擎（14 条） | ⬜ 待做 |
| M5 | egui 界面（侧栏树 / 表格 / 详情 / 时间轴 / 深色 / 双语 / 导出） | ⬜ 待做 |
| M6 | 打包单文件 exe、图标、版本资源、签名信息（墨云） | ⬜ 待做 |

## 与 Python 版的对齐校验（2026-12-25 实测）

| 数据源 | Python 条数 | Rust 条数 |
| --- | --- | --- |
| UserAssist | 245 | 245 |
| 最近文档 | 0 | 0 |
| 下载目录 | 4 | 4 |
| 回收站 | 300 | 300 |
| 已安装程序 | 147 | 147 |
| 合计耗时 | 0.13s | 0.12s（仅这 5 源） |

## 构建

本机是 `x86_64-pc-windows-gnu` 工具链，rustup 自带的 mingw 只有 `ld`，**缺 `dlltool` 和 `as`**，
所以直接用 `cargo build` 会在生成导入库时报 `error calling dlltool`。解决办法是装一份完整 mingw-w64：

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
├─ main.rs           # CLI：过滤、台账、CSV/JSON、表格输出
├─ model.rs          # Event / SourceReport / ScanResult，分类与精度文案
├─ engine.rs         # 采集调度、耗时台账、排序
├─ registry.rs       # 注册表枚举与键最后写入时间（RegQueryInfoKeyW）
├─ util.rs           # FILETIME/Unix → 本地时间、plausibility、ROT13、路径与终端宽度
└─ collectors/
   ├─ mod.rs         # Ctx（时间窗口）+ 采集器注册表
   ├─ userassist.rs
   ├─ recentdocs.rs
   ├─ downloads.rs
   ├─ recycle.rs
   └─ programs.rs
```
