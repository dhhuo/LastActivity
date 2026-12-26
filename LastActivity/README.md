# LastActivity v0.9.6 · 本机活动汇总

类 NirSoft LastActivityView 的 Windows 活动汇总工具：**同时读取十九处系统痕迹**，
再叠加一层告警规则，合并成一张按时间排序、可检索、可导出的活动表，
用来回答“这台电脑上最近发生过什么、有没有不正常”。

纯 Python 标准库实现（tkinter + winreg + ctypes），源码运行不需要第三方包、不联网；
已打包成单文件 **`桌面\LastActivity.exe`（v0.9.6，免安装，双击即用；
文件属性里的“文件版本”也是 0.9.6.0）**。

版本号只在两处维护：`lastactivity/__init__.py` 的 `__version__`（界面/命令行读它）
和 `version_info.txt`（写进 exe 的资源）。改版本时两处一起改，再用 `build_exe.bat` 重打包。

## 快速开始

| 方式 | 操作 | 能读到什么 |
| --- | --- | --- |
| 桌面 exe | 双击 `LastActivity.exe` | 当前用户的全部活动痕迹（本机实测 2742 条 / 18 个数据源 / 3.4 秒） |
| 桌面 exe（提权） | 右键 exe → “以管理员身份运行” | 额外解锁 **Prefetch 程序执行**、**BAM 后台活动**、**安全日志的 4624 登录事件** |
| 源码运行 | 双击 `启动 LastActivity.bat` 或 `python run.py` | 同 exe |
| 命令行导出 | `python -m lastactivity --days 7 --csv 活动.csv --report` | 批量导出、脚本化取证 |
| 重新打包 | 双击 `build_exe.bat` | 重新生成 exe 并覆盖到桌面 |

## 界面：看得全、看得细、看得懂

- **快捷视图（独立入口）**：五个横向聚合入口——**运行程序 / 打开文件 / 告警 / 驱动安装 / 系统维护**，
  跨全部数据源按“行为实质”归类，不必在十几个来源里翻。窄窗口自动换成短标签（程序/文件/告警/驱动/维护）。
- **左侧来源树**：按「用户行为 / 系统事件 / 设备与系统」分组，每组显示条数，点一下就只看该组或该来源；
  顶部另有一组「快捷视图」，其下「告警」还能按高危 / 注意 / 提示再分一层。
- **中间活动表**：来源（彩色圆点）/ 时间 / 类型 / 主体 / 路径·目标 / 详情六列，表头点击排序、列宽随窗口自动分配；
  行间用**隔行浅底**区分（不画分隔线），选中行是浅紫底。
- **右侧（窄屏为底部）详情面板**：选中一行就展开全部细化字段——时间精度、分组、分类、浏览器与配置文件、
  域名、命令行参数、文件类型与目录、占用空间、注册表位置、告警的判定依据与处置建议……字段值可单独复制。
- **底部时间轴**：直方图显示活动分布（24 小时视图按小时、跨年按月份、否则按天），
  点柱子只看那个时段，再点取消；柱高按平方根缩放，冷门时段也能看见。
- **搜索与筛选**：搜索框空格分隔多关键词（全部命中才保留，会连细化字段一起搜）；
  来源 / 时间范围 / 类型三个下拉可与来源树、时间轴叠加使用。
- **右键更多操作**：打开路径、打开所在文件夹、在浏览器打开链接、复制路径/整行/详情、
  只看这个主体、只看这个来源、只看这个类型。
- **白色 / 黑色双主题**：浅色是白底，深色是纯黑底（`#08080A`），右上角一键切换，表格、面板、下拉框、
  时间轴、标题栏配色一起变；也可用环境变量 `LASTACTIVITY_THEME=light|dark` 强制指定，不设则跟随系统。
- **响应式**：竖屏窄窗口自动收起来源树、精简列、把详情面板移到底部，600×1232 也完整可用。

## 数据源（18 个）

| 来源 | 位置 | 能说明什么 | 权限 |
| --- | --- | --- | --- |
| UserAssist | `HKCU\...\Explorer\UserAssist\*` | 程序/快捷方式的启动次数与**最后一次运行时间**（ROT13 值名 + 72 字节结构，偏移 60 取 FILETIME） | 用户 |
| 最近文档 | `%APPDATA%\Microsoft\Windows\Recent`、`RecentDocs`、Office `File MRU` | 打开过的文档、文件夹 | 用户 |
| 资源管理器 | `RunMRU` / `TypedPaths` / `WordWheelQuery` / `OpenSavePidlMRU` | 运行对话框命令、地址栏手输路径、搜索词、打开/另存为对话框历史 | 用户 |
| 跳转列表 | `AutomaticDestinations`（复合文档 + DestList）、`CustomDestinations`（LNK 流） | 任务栏右键菜单里的最近项目、程序启动参数（如 Chrome 的 `--profile-directory`） | 用户 |
| 浏览器 | Chrome/Edge/Brave/Chromium/Vivaldi/夸克 的 `User Data\*\History`、Firefox `places.sqlite` | **访问过的网页**（标题、URL、域名、停留时长、打开方式、累计次数）、**搜索关键词**、**浏览器下载记录** | 用户 |
| 下载目录 | `%USERPROFILE%\Downloads`（含两层子目录） | 微信/QQ/网盘客户端与脚本下载落地的文件、类型、大小 | 用户 |
| 回收站 | 各盘 `\$Recycle.Bin\<SID>\$I*` | **被删除的文件**：原始完整路径、大小、删除时间（$I 记录结构解析，时间精确到秒） | 用户 |
| 文件夹痕迹 | `HKCU\...\Shell\BagMRU`（UsrClass.dat 与 NTUSER.DAT 两处） | **在资源管理器里打开过哪些文件夹**：层级、完整路径、条目类型、所属 hive（ShellBags） | 用户 |
| 时间线 | `%LOCALAPPDATA%\ConnectedDevicesPlatform\*\ActivitiesCache.db` | 跨应用活动流水（SQLite，复制后只读查询），含持续时长 | 用户 |
| 事件日志 | 任务计划 200/201、程序清单 903、服务安装 7045、开关机 6005/6006/1074、崩溃 1000/1002、Defender 1116/1117、设备接入 400、电源/时间 1、**安全日志 4624/4625/4634/4647 登录注销** | 驱动/服务安装、计划任务执行、崩溃、设备接入、休眠唤醒、**谁在什么时间从哪登录**（账户、登录类型、来源地址、认证包） | 用户（安全日志需管理员） |
| 计划任务 | 任务计划服务（`Get-ScheduledTask`） | **注册了哪些任务、谁创建（Author）、跑什么命令与参数、注册时间** | 用户 |
| 已安装程序 | HKLM 64/32 位与 HKCU 三处 `Uninstall` | 装过什么、版本、发布者、占用空间、安装时间 | 用户 |
| 驱动安装 | `HKLM\SYSTEM\CurrentControlSet\Services`（Type=内核/文件系统驱动） | **装过哪些驱动**：显示名、驱动类型、启动方式、映像路径、注册表位置；事件日志 7045 的内核驱动也归到这里 | 用户 |
| 系统维护 | WindowsUpdateClient 19/20/43/44、Setup 1/2/3、MsiInstaller 11707/11724、磁盘检查 26212–26226/1001、系统还原点 8194 | **机器被维护过什么**：补丁安装成功/失败（含 KB 号）、软件安装/卸载、磁盘检查、还原点 | 用户 |
| 外接设备 | `Enum\USBSTOR`、`Enum\USB`、`Enum\SCSI` | 插过的 U 盘/移动硬盘/外设、实例 ID 与序列号 | 用户 |
| Prefetch | `C:\Windows\Prefetch\*.pf` | **最硬的程序执行证据**：可执行文件名 + 最近 8 个运行时间（MAM/XPRESS-Huffman 解压 + PFS 解析） | 管理员 |
| 后台活动 | `HKLM\SYSTEM\...\bam\State\UserSettings\<SID>` | 后台进程启动时间（BAM） | 管理员 |
| 脚本历史 | `PSReadLine\ConsoleHost_history.txt` | 终端里执行过的命令 | 用户 |

> 普通权限下 `C:\Windows\System32\Tasks` 目录不可读，计划任务改走任务计划服务的只读查询，
> 因此 200 多个任务里只有带注册时间的会进入时间线（其余时间未知，不硬凑）。

## 告警：把记录变成判断

「告警」不是第六个数据源，而是跑在全部记录之上的一层规则引擎（`lastactivity/alerts.py`）：
每条告警都写着**严重度、命中的记录数、判定依据、处置建议**，点开能看到证据路径，
可以和原始记录互相印证。本机实测 2742 条记录派生 10 条告警。

| 规则 | 严重度 | 判据 |
| --- | --- | --- |
| 日志被清空 | 高危 | 事件 1102 / 104 |
| 防护被关闭 | 高危 | Defender 5001 / 5010 |
| 检出威胁 | 高危 | Defender 1116 / 1117 |
| 可疑驱动 | 高危/注意 | 驱动映像不在 `System32`，临时目录为高危 |
| 暴力破解迹象 | 高危 | 安全日志 4625 登录失败 ≥ 3 次（按账户汇总） |
| 远程登录 | 注意 | 安全日志 4624 且登录类型 10 |
| 无痕浏览 | 注意 | 命令行/跳转列表含 `--incognito`、`-inprivate` |
| 临时目录运行 | 注意 | 从 `Temp`/`Downloads` 直接执行 exe/脚本 |
| 可疑计划任务 | 注意 | 任务调用了 powershell/mshta/certutil/rundll32 或下载命令 |
| 更新反复失败 | 注意 | 同一 KB 安装失败 ≥ 2 次 |
| 集中删除 | 注意 | 单日删除 ≥ 50 个文件 |
| 深夜活动 | 提示 | 00:00–06:00 有程序执行（按天汇总） |
| 外接存储 | 提示 | 最近 30 天有移动存储接入（按设备名去重） |
| 组件包安装失败 | 提示 | CBS 组件包失败 ≥ 5 条 |

## 精细化：时间精度是分级的

这是这类工具的诚实之处，也是界面用灰色行区分的原因：

- **精确到秒**：UserAssist、Prefetch、时间线、事件日志、跳转列表（DestList 条目）、Recent 快捷方式、
  浏览器访问与下载、回收站删除、计划任务（有注册时间）。
- **只能到“键最后写入”**：`RecentDocs`、`FeatureUsage`、`MuiCache`、`AppCompat Store`、`RunMRU`、
  `TypedPaths`、`WordWheelQuery`、`OpenSavePidlMRU`、`USBSTOR`、无 `InstallDate` 的程序。
  这些注册表只存名称或计数，没有逐条时间戳，界面里时间前缀 `≈`、整行淡化，详情面板标注
  「近似（注册表键最后写入）」。
- **近似到容器最后写入**：跳转列表里从 `CustomDestinations` 容器反解出的条目，时间取容器文件本身
  的最后写入，标注「近似（跳转列表容器最后写入）」，不和 DestList 的精确时间混为一谈。
- **只有日期**：已安装程序的 `InstallDate` 本身没有时刻，界面显示 `2026-12-24（仅日期）`
  而不是硬凑一个 `00:00:00` 冒充精确时间。

CSV / JSON 导出都会带上 `时间精度` 与 `分组` 两列，避免下游把近似时间当成精确时间用。

### 时间基准：一律换算成本机本地时间

不同来源的原始时间字段格式各异，但**都按“存的是什么时区”分别换算**，不会混用：

| 原始字段 | 时区 | 处理 |
| --- | --- | --- |
| FILETIME（UserAssist / 回收站 $I / 跳转列表 / 浏览器 Chromium / Prefetch / BAM / 注册表键最后写入） | **UTC** | 先还原成 UTC 时刻，再乘时区偏移转本地（v0.8.1 修正：早期版本漏了这一步，导致这些来源整体慢 8 小时） |
| Unix 时间戳（时间线、Firefox places） | 绝对时刻 | 直接转本地 |
| 事件日志 `TimeCreated` | 系统已转本地 | 直接用 |
| 计划任务 `Date` | 本地（带 `Z` 才当 UTC） | 带 `Z` 的先转本地 |

所以同一秒发生的两件事，不管来自注册表还是事件日志，在表里时间是对齐的。

### 逐源时间核对（2026-12-25 实测）

不只看代码，还用“独立真值”反查了一遍：外部 API 或人为制造的事件，和工具显示的时间逐条对齐。

| 来源 | 核对方式 | 结果 |
| --- | --- | --- |
| 下载目录 | 往 `Downloads` 写一个探测文件，比对文件 `mtime` | 一致（21:40:43） |
| 回收站 | 手工把探测文件删进回收站，比对删除时刻 | 一致（21:40:43） |
| UserAssist | 直接读注册表原始 FILETIME，用独立实现换算 | 一致（21:34:08） |
| 浏览器 | 直接读 Chrome `visits.visit_time`，独立换算 | 一致（10:36:58） |
| 时间线 | 直接读 `Activity.StartTime`，独立换算 | 一致（11-01 10:30:34） |
| 驱动安装 | 直接读服务键最后写入，独立换算 | 一致（17:39:45） |
| 事件日志 | 与 `Get-WinEvent` 同类事件对比 | 一致（20:46:50，最新一条 7040 未采集） |
| 计划任务 | 与 `Get-ScheduledTask` 原始 `Date` 字符串对比 | 一致 |
| 文件夹痕迹 | 事件时间须 ≤ `BagMRU` 子树最大最后写入 | 一致（12-23 09:16:49） |
| 跳转列表 | 容器 / `.lnk` 最后写入不早于事件时间 | 一致 |
| 已安装程序 | `InstallDate` 只有日期 | 已改为「仅日期」，不再冒充秒级 |
| Prefetch / 后台活动 | 需管理员权限，非管理员下不采集 | 未验证（代码路径同上） |

结论：除已修掉的 UTC 偏差外，各来源时间与真值均在 1～2 秒内一致；精度标签也已按真实依据分类。

## 事件粒度：一条记录拆到字段级

每条事件都由「时间 + 来源 + 类型 + 主体 + 路径·目标 + 摘要」加一组细化字段构成，例如：

- 网页访问：浏览器、配置文件（Default/Profile 1）、域名与完整域名、停留时长、打开方式（地址栏/书签/点击链接/刷新…）、累计访问次数、完整 URL。
- 浏览器下载：目标路径、来源页面、文件大小、完成状态。
- 被删文件：原始完整路径、文件大小、所在磁盘、$I 记录文件名。
- 计划任务：任务全名、创建者、命令行、参数、工作目录、任务状态。
- 已安装程序：32/64 位、版本、发布者、占用空间、注册表位置。
- 外接设备：类别（USB 存储/USB 设备/SCSI）、实例 ID、序列号。
- 跳转列表：所属应用、来源文件（AutomaticDestinations/CustomDestinations）、启动参数。
- 程序痕迹：使用计数、原始记录名、注册表位置。
- 事件日志：日志名、事件 ID、提供程序。

## 界面语言：中文 / English

右上角的 `EN` / `中文` 按钮一键切换，切换时**不重新采集**：数据、筛选、排序、当前选中行都原样保留。

- 内部数据（数据源、类型、严重度、分组）始终用中文常量存储，只在**显示**与**导出**时翻译，所以切换语言不会打乱过滤与排序；
- 表格、侧栏、时间轴、详情面板、右键菜单、状态栏、关于窗口全部跟随；
- CSV / JSON 导出的表头与枚举值也跟随（`--lang en` 对 CLI 生效）；
- 词表集中在一个文件 `lastactivity/i18n.py`，未收录的字符串原样显示，不会变成空白。

## 命令行

```powershell
python -m lastactivity                       # 终端打印时间线
python -m lastactivity --report              # 各数据源条数 + 耗时 + 分组台账
python -m lastactivity --days 3 --json a.json
python -m lastactivity --source 浏览器 --csv 网页.csv
python -m lastactivity --kind 文件被删除 --days 7
python -m lastactivity --view 运行程序            # 等价于界面的「运行程序」按钮
python -m lastactivity --view 打开文件 --days 30
python -m lastactivity --view 告警
python -m lastactivity --alerts --csv 告警.csv     # 只导出告警（含依据与建议）
python -m lastactivity --view 驱动安装 --days 90
python -m lastactivity --grep "chrome 下载"
python -m lastactivity --list-sources
```

导出 CSV 会自动把所有出现过的细化字段并成附加列（`字段·域名`、`字段·参数` …），不用二次加工。

## 去噪规则（避免被系统日志淹没）

- `System` 的事件 ID 1 只接受 `Microsoft-Windows-Kernel-General` 提供程序，否则会混进大量无关日志。
- 1000/1002 必须带崩溃特征（错误应用程序名/异常代码等）才计入“程序崩溃”。
- 过滤 VBS 安全信任件（`Secure Trustlet`）这类固定噪音。
- 设备接入、服务安装、电源事件各设条数上限；`FeatureUsage` 每个类别只取计数最高的 25 条，
  `MuiCache`/`AppCompat` 汇总成单条，避免几千条淹没界面。
- 跳转列表按 `(目标, 参数)` 去重，并过滤解析错位产生的乱码路径。
- 浏览器每配置最多 320 次访问，回收站先按 $I 修改时间取最近 400 个再解析，控制扫描在 3 秒内。

## 文件结构

```
LastActivity/
├─ 启动 LastActivity.bat              # 源码方式启动
├─ 启动 LastActivity（管理员）.bat     # 源码 + 提权，解锁 Prefetch/BAM
├─ build_exe.bat                     # 重新打包 exe 到桌面（带版本资源与图标）
├─ version_info.txt                  # exe 的文件版本/产品版本（当前 0.9.2）
├─ app.ico / screenshot.png           # 程序图标、界面截图
├─ LastActivity.spec                 # PyInstaller 打包配置
├─ run.py                            # 图形界面入口
└─ lastactivity/
   ├─ engine.py                      # 采集调度、分组回填、计时、单源容错、派生告警
   ├─ model.py                       # Event（含精度/分组/分类/细化字段）/ SourceReport / ScanResult
   ├─ alerts.py                      # 告警规则引擎（14 条规则，输出高危/注意/提示）
   ├─ util.py                        # FILETIME、注册表键最后写入时间、ROT13…
   ├─ cfb.py                         # 复合文档（OLE2）读取器，解析 JumpList
   ├─ lnk.py                         # .lnk 最小解析器（LinkInfo/相对路径/环境变量块）
   ├─ constants.py                   # UserAssist 分组、Shell 命名空间、KNOWN_FOLDER 解析
   ├─ gui.py                         # 快捷视图 + 来源树 + 表格 + 详情 + 时间轴 + 深色模式
   ├─ cli.py                         # 命令行（--view / --alerts / --kind / --grep）
   └─ collectors/                    # 每个数据源一个模块，互不影响
      userassist.py  recentdocs.py   explorer_mru.py  jumplist.py  muicache.py
      browser.py     downloads.py    recycle.py       shellbags.py timeline.py
      eventlog.py    tasks.py        programs.py      drivers.py   maintenance.py
      usbstor.py     prefetch.py     bam.py           scripts.py   context.py
```

单个数据源抛异常不会影响整体：`engine.scan()` 逐源 try/except 并记录到台账，
界面上该源标记为 `⚠`、条数为 0。

## 已知限制

- Prefetch/BAM 需要管理员权限；普通权限下这两个源显示“需要管理员权限，已跳过”。
- `DestList` 没有公开格式，这里用“长度前缀 + UTF-16 路径 + 回看最近有效 FILETIME”的启发式解析，
  个别条目可能取不到时间（时间列为空），但不会影响其他数据源。
- 账户登录（Security 4624/4625）需要管理员权限；提权运行后才会出现“账户登录”“登录失败”等记录。
- 告警是启发式判断，不是结论：白天正常运维同样会触发“服务安装”“深夜活动”这类提示，需人工核对证据。
- 只看“活动痕迹”，不做实时监控；需要持续监控可用任务计划定时跑 `--csv` 做增量比对。

## 边界

工具只读本机已有痕迹，不做注入、不提权、不修改任何系统项。取证结论请交叉验证：
同一行为在 UserAssist / Prefetch / 时间线 / 事件日志里往往能互相印证。

## 版权

**作者：墨云 · 版权所有 © 2026 墨云**

界面主区不再展示版权字样（v0.9.2 起按需求移除了页头与状态栏的版权标签），版权信息保留在元数据与「关于」里：

| 位置 | 内容 |
| --- | --- |
| 窗口标题栏 | `LastActivity v0.9.2 · 本机活动汇总` |
| 页头（标题右侧） | 版本号 `v0.9.2` |
| 右键菜单 → 关于 | `作者：墨云` / `版权所有 © 2026 墨云`（`show_about`） |
| exe 属性 → 详细信息 | 公司 `墨云`、版权 `版权所有 © 2026 墨云`、文件版本 `0.9.2.0` |
| 命令行 | `python -m lastactivity --version` 输出作者与版权 |



