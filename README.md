<div align="center">

# Zero（零）

**Windows 11 原生极速无边框图片查看器**

[![Release](https://img.shields.io/badge/Release-v1.2.15-eb457d?style=flat-square)](https://github.com/yinyues2/zero/releases/latest)
[![Platform](https://img.shields.io/badge/Windows%2011-x64-0078d4?style=flat-square&logo=windows11&logoColor=white)](https://github.com/yinyues2/zero/releases/latest)
[![Built with Rust](https://img.shields.io/badge/Rust-Direct3D%2011%20%2B%20DComp-dea584?style=flat-square&logo=rust&logoColor=white)](./Cargo.toml)
[![Formats](https://img.shields.io/badge/Formats-55%2B%20Native%20%2B%20Shell%20Thumbs-16a34a?style=flat-square)](#支持格式全景55-格式原片直出--资源管理器缩略图)
[![Languages](https://img.shields.io/badge/i18n-7%20Languages-6366f1?style=flat-square)](#7-国语言原生适配与实时热切换)
[![License: MIT](https://img.shields.io/badge/License-MIT-334155?style=flat-square)](./LICENSE)

**简体中文** · [English](./README.en.md)

[⬇️ 下载 v1.2.15 便携绿色版](https://github.com/yinyues2/zero/releases/latest) · [✨ 界面预览](#界面预览) · [🌐 多语言支持](#7-国语言原生适配与实时热切换) · [⌨️ 键鼠操作](#默认键鼠操作) · [🛠️ 从源码构建](#从源码构建)

<br/>

<img src="./docs/screenshots/viewer_dock_hud_zh.jpg" alt="Zero 无边框看图界面：居中底部控制胶囊、紧凑原比例无外框缩略图栏、不挤压菜单的 F6 文件列表与 Tab 元数据浮层" width="100%" />

<sub>实机截图（Windows 11）：无边框 100% 原片直出 · 紧凑原比例无外框缩略图栏（滚轮高速滑动丝滑居中、左右两端柔和渐隐渐显、悬停 1 秒顶层渐显/渐隐详情、跨首尾弹性微抖提示）· F6 文件列表严格夹在上下菜单之间零挤压 · Tab 元数据浮层</sub>

</div>

---

## 为什么选择 Zero？

Zero 专为追求**极致画质、瞬间启动、零干扰、零残留**的 Windows 11 用户打造。以纯 **Rust + DirectComposition + Direct3D 11 + Direct2D** 原生编写，无 Electron、无 WebView、无后台驻留服务，不做多余的修图滤镜，把「看图」这一件事做到商业级水准。

| 维度 | 实测表现 / 特性 |
| :--- | :--- |
| **启动与退出** | 即开即用，无后台常驻；中键单击或 `Esc` 立即释放全部内存与显存退出（实测退出 `~17–20 ms`） |
| **资源占用** | 常规看图内存 `~45–53 MB`，静置自动回落 `GetMessageW` 阻塞，**CPU `0.00%` / GPU `0.00%`** |
| **零文件占用** | 全程 `FILE_SHARE_READ \| WRITE \| DELETE` 毫秒级读入内存后立刻关闭句柄；**看图期间可直接删除、重命名或移动图片与所在文件夹** |
| **高刷零闪屏零啸叫** | DirectComposition 常驻舞台画布 + `DwmFlush()` & Win11 高精度物理 VBlank 1:1 锁帧（`60~540 Hz`），彻底消除缩放闪屏、抖动与显卡电感啸叫 |
| **画质与解码** | 1:1 像素零误差直出、无分支 Horner Mitchell-Netravali 4×4 重采样、SVG 任意倍率矢量实时重栅格化、`>8192px` 巨图 GPU 自动分块、ICC 广色域与完整 EXIF 旋转 |
| **便携与无感升级** | 单文件绿色便携，默认零注册表写入、零配置生成、零后台遥测；内置「关于」页一键检查/自动更新，升级绝不覆盖 `zero.toml` 且旧版配置自动无损兼容 |

---

## 界面预览

### 无边框原生体验 × 50 FPS 丝滑滚轮切图（实机录屏）

<div align="center">
  <img src="./docs/screenshots/demo_wheel_switch.gif" alt="Zero 无边框原片悬浮桌面与 50 FPS 丝滑滚轮切图、左右边缘渐隐渐显、跨首尾微抖与 1 秒顶层浮标实机录屏" width="92%" />
  <br/>
  <sub><strong>实机录屏（Windows 11 桌面直录 · 50 FPS）</strong>：真正零标题栏零边框零阴影悬浮桌面 · 移入底部唤出无外框缩略图栏 · 滚轮双向高速切换平滑居中、左右边缘柔和渐隐渐显 · 跨首尾弹性微抖提示 · 悬停 1 秒顶层渐显文件名浮标</sub>
</div>

### 双主题视觉引擎：清爽卡片 × 液态玻璃

内置两套独立设计的视觉体系，均支持明暗自动自适应（BT.709 亮度探测）与自定义无留白 `cover` 壁纸：

<table>
  <tr>
    <td width="50%" align="center">
      <img src="./docs/screenshots/hero_lightcard_zh.png" alt="清爽卡片主题欢迎页" width="100%" />
      <br/><sub><strong>清爽卡片（默认）</strong>：6 款精选渐变背景 + 8 款专业配色与自定义取色器</sub>
    </td>
    <td width="50%" align="center">
      <img src="./docs/screenshots/hero_liquidglass_zh.png" alt="液态玻璃主题欢迎页" width="100%" />
      <br/><sub><strong>液态玻璃</strong>：16 款原生 HLSL 实时动态壁纸 + 无雾光学折射玻璃（折射/色散/磨砂/浓度实时可调）</sub>
    </td>
  </tr>
</table>

### 极简无背景「设为桌面墙纸」：原图直选构图位置与比例

在任意图片上右键选择 **「设为墙纸...」**，无需弹窗与菜单背景，直接在原图上叠加选图框与单条悬浮半透明胶囊（屏幕比例 / `16:9` / `16:10` / `21:9` / `4:3` / `9:16` + 设为墙纸），拖动调位置、拖拽四角或滚轮无级缩放，通过 Windows 11 原生 `IDesktopWallpaper` 无损应用：

<table>
  <tr>
    <td width="50%" align="center">
      <img src="./docs/screenshots/wallpaper_crop_zh.png" alt="极简无背景设为桌面墙纸构图裁剪（中文）" width="100%" />
      <br/><sub><strong>原图直选 · 简体中文</strong>：无菜单背景遮挡，底部悬浮单胶囊切换屏幕比例 / 常用比例并一键应用</sub>
    </td>
    <td width="50%" align="center">
      <img src="./docs/screenshots/wallpaper_crop_en.png" alt="Minimal frameless Set as Desktop Wallpaper cropper (English)" width="100%" />
      <br/><sub><strong>Frameless Overlay · English</strong>：支持自由拖拽与滚轮缩放取景，SVG 矢量图原生分辨率直出</sub>
    </td>
  </tr>
</table>

### 真透明直透桌面 × Windows 11 资源管理器 55+ 格式缩略图全补全

<table>
  <tr>
    <td width="42%" align="center">
      <img src="./docs/screenshots/viewer_transparent.png" alt="真透明 PNG 直透桌面演示" width="100%" />
      <br/><sub><strong>真透明直透桌面</strong>：PNG / WebP / SVG / ICO 透明区域默认完全通透无黑框（不穿透点击），支持一键切换棋盘格/纯黑/纯白底图</sub>
    </td>
    <td width="58%" align="center">
      <img src="./docs/screenshots/explorer_thumbnails.png" alt="Windows 11 资源管理器 55+ 格式全缩略图直显" width="100%" />
      <br/><sub><strong>资源管理器 55+ 格式缩略图全补全</strong>：内置原生 COM <code>IThumbnailProvider</code>，保留系统自带缩略图并精准补齐 APNG / JXL / SVG / SVGZ / PSD / PSB / CUR / TGA / DDS / EXR / HDR / QOI / PNM / FF / HDP / CBZ / RAW 等缺失格式</sub>
    </td>
  </tr>
</table>

---

## 7 国语言原生适配与实时热切换

Zero 首次启动自动识别 Windows 系统显示语言（`GetUserDefaultUILanguage()`），完整适配 **7 国语言**，并可在 **`F5 → 设置 → 常规`** 右上角下拉框中一键实时热切换（无需重启，含欢迎页、控制栏、文件列表、HUD、右键菜单、设置全分页、文件对话框及资源管理器右键菜单）。

- **全语种零乱码排版**：中 / 英 / 西 / 法 / 俄采用便携无锁内置开源字体 **HarmonyOS Sans SC**；日语自动启用 **Yu Gothic UI**（`ja-JP` 原生字形）；韩语自动启用 **Malgun Gothic**（`ko-KR`）并通过 DirectWrite `IDWriteFontFallback` 挂接系统回退链，确保任意语言下语言列表中的 `한국어` 与多语种文件名均锐利清晰、零 `□□□` 方块。

<table>
  <tr>
    <td width="50%" align="center">
      <img src="./docs/screenshots/settings_i18n_dropdown_zh.png" alt="设置面板语言切换下拉框" width="100%" />
      <br/><sub><strong>跟随系统自动识别 + 实时热切换</strong>（仅在 <code>F5 → 设置 → 常规</code> 切换，保持右键与主界面极简）</sub>
    </td>
    <td width="50%" align="center">
      <img src="./docs/screenshots/settings_liquidglass_en.png" alt="英文版液态玻璃光学滑块设置界面" width="100%" />
      <br/><sub><strong>English + Liquid Glass</strong>：实时调节折射 / 色散 / 磨砂 / 浓度 4 条光学滑块</sub>
    </td>
  </tr>
</table>

<table>
  <tr>
    <td width="33.3%" align="center">
      <img src="./docs/screenshots/i18n_ja.png" alt="日本語 UI" width="100%" />
      <br/><sub><strong>日本語</strong>（Yu Gothic UI 原生字形）</sub>
    </td>
    <td width="33.3%" align="center">
      <img src="./docs/screenshots/i18n_ko.png" alt="한국어 UI" width="100%" />
      <br/><sub><strong>한국어</strong>（Malgun Gothic 零乱码）</sub>
    </td>
    <td width="33.3%" align="center">
      <img src="./docs/screenshots/i18n_ru.png" alt="Русский UI" width="100%" />
      <br/><sub><strong>Русский</strong>（西里尔宽距自适应排版）</sub>
    </td>
  </tr>
</table>

| 语言 | 配置值 (`zero.toml`) | 系统自动匹配 | 渲染字体 |
| :--- | :--- | :--- | :--- |
| **跟随系统（默认）** | `auto` | 自动识别 Windows 显示语言（未收录语种默认回退 `en`） | 按实际语种自动切换 |
| **简体中文** | `zh_cn` | 中文 (`0x04`) | HarmonyOS Sans SC（内置无锁） |
| **English** | `en` | 英语 (`0x09`) 及默认回退 | HarmonyOS Sans SC |
| **日本語** | `ja` | 日语 (`0x11`) | Yu Gothic UI (`ja-JP`) |
| **한국어** | `ko` | 韩语 (`0x12`) | Malgun Gothic (`ko-KR`) |
| **Español** | `es` | 西班牙语 (`0x0A`) | HarmonyOS Sans SC |
| **Français** | `fr` | 法语 (`0x0C`) | HarmonyOS Sans SC |
| **Русский** | `ru` | 俄语 (`0x19`) | HarmonyOS Sans SC |

---

## 核心特性一览

- **紧凑原比例中心聚焦缩略图栏（线性惯性余量滑行 · 左右平滑渐隐渐显 · 1 秒顶层浮标 · 跨首尾微抖）**
  - 打开图片默认 100% 纯净无遮挡；鼠标移至底部（`118dp` 舒适触发高度，齐平第二高缩略图，兼顾顺手唤出与画面观感）即唤出居中控制胶囊与无外框、无底部灰影的缩略图栏。
  - **Win11 系统缩略图缓存互补直读 + 三级金字塔零跳帧飞轮（并行冷启动真秒开）**：
    - 优先通过 Win11 原生 `IShellItemImageFactory`（`SIIGBF_INCACHEONLY`）在 **`0.2~0.5 ms`** 内零锁直读系统自带 `thumbcache_256.db` / `thumbcache_1280.db`（同时直接复用内嵌 `ZeroThumb.dll` 写入系统缓存的 30+ 新增格式，不重复自建磁盘库），未命中时无缝回退至零拷贝 `IWICStream` + WIC DCT/Fant 缩尺快解。
    - 冷启动双击新图时 **CPU 首图快解、目录扫描与 GPU/DirectComposition 初始化多路并行**，首帧上屏后再启动后台预热池且跳过未展示的欢迎壁纸加载，实现真正点开即现；滚轮快滑内置**无阻滞零跳图安全极速封顶（`≤22 张/秒`）+ 3 线程并行前瞻预览池（前方 20 张）+ 单帧 `<0.85` 格防跨号锁步 + 单向减速无回弹稳停 + 反向滚轮/点击/快捷键即刻打断**，连续猛滚绝不越滚越慢、不跳图、停在最后一张零回弹，停稳/放大瞬间零闪烁原位热替换 100% 原片（严控 `96 MB` 预览 / `160 MB` 原片 / `128 MB` GPU 纹理环缓存）。
  - **深度原生 Windows 11 生态融合（真 HDR · 触屏/触控板捏合 · 原生打印 · 云盘防误下载）**：
    - **Win11 真 HDR（16-bit 浮点 `scRGB`）**：通过 `IDXGIOutput6` 自动识别开启 HDR 的显示器并读取系统 `SDRWhiteLevel` 亮度滑块，浏览 `.exr` / `.hdr` / 浮点 HDR 图片时自动切入 `R16G16B16A16_FLOAT` 广色域高动态范围输出（UI 自动做精确 sRGB→scRGB 白点校准绝不发灰，普通 SDR 屏零开销自动旁路）。
    - **触控板 & 触屏双指捏合缩放**：原生响应 Win11 精密触控板连续捏合与 `WM_POINTER`（`PT_TOUCH`）触屏双指捏合缩放 + 双指平移，缩放中心严丝合缝锁定于双指中点。
    - **Win11 原生「打印图片」向导（`Ctrl+P`）**：直接调用系统 `photowiz.dll` COM 向导，55+ 全格式与旋转图均自动无损转交系统原生打印界面。
    - **OneDrive / iCloud 云占位文件保护**：后台缩略图与预热池自动识别 `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`，对未下载的云端按需文件只读系统缓存、绝不误触发批量拉取云端流量。
  - **紧凑自然间距 + 100% 原比例不裁剪 + 左右边缘柔和渐隐渐显**：所有相邻缩略图保持紧凑均匀间距（横图、竖图自然衔接无空洞）；底部缩略图同步启用 WIC 硬件缩尺快路径（打开大目录载入速度提升 4~6 倍）；两侧进出视界的缩略图均伴随不透明度与轻柔等比缩放平滑渐隐、渐显（零生硬跳变、零半截残片）。
  - **永久居中聚焦，1 秒顶层柔和渐显**：当前照片始终锁定正中放大、小白点固定于正中下方；快速划过缩略图不改变缩放、不闪烁弹出文件名，仅在悬停单张缩略图 **1 秒**后于最高缩略图顶部上方柔和渐显序号与文件名（置顶层级零遮挡），移开或滚动即平滑渐隐（等待期间零 CPU 占用）。
  - **首尾循环与跨界微抖**：默认开启首尾循环（支持右键菜单与 `F5 → 浏览` 开关）——开启时视觉无首尾断点、小目录不重复渲染分身，并在跨过「末张 ↔ 首张」时仅由缩略图栏给出清晰阻尼微抖提示（主图丝毫不动）；关闭循环时首张与末张依然稳居正中、外侧自然留空。
- **F6 文件列表零挤压分区 · 菜单栏智能动态重适配**
  - **`F6` 文件列表严格夹在上下菜单之间**：高度自动扣除顶部栏与底部控制栏/缩略图栏空间，展开或收起时底部居中控制栏与缩略图栏纹丝不动、零挤压零遮挡。
  - **移开即释放，重唤即重算**：连续切图期间菜单位置稳固便于操作；鼠标移开隐藏后再次触边唤出，自动按**当前图片真实尺寸**重算 4 级响应式布局与按钮分级，绝不悬空溢出画面。
- **真置顶体验 · 极简墙纸构图 · 全屏铺满**
  - **全屏自动铺满（Cover 墙纸展示）+ 菜单随图定位**：进入全屏默认等比铺满宽与高（无黑边），缩放后菜单栏始终紧随当前可见图片区域。
  - **极简无背景「设为墙纸」**：右键图片直接在原图上叠加选框与单条半透明胶囊（屏幕比例 / `16:9` / `16:10` / `21:9` / `4:3` / `9:16`），Lanczos3 / SVG 原生分辨率无损输出并通过 `IDesktopWallpaper` 应用。
  - **真置顶零串联**：开启置顶（`Ctrl+T`）可覆盖任务栏且不触发任务栏闪烁、绝不串联污染 Chrome 等其他窗口 Z 序；点击右下角「显示桌面」或 `Win+D` 切回后自动恢复置顶与画幅。
- **拖动 & 缩放双磁吸贴边 · 场景化圆角**
  - 空白欢迎页采用 `10px` 抗锯齿圆角，看图自动切换 `0px` 纯直角；**拖动窗口**与**按住四边/四角拖拽缩放窗口大小**均支持屏幕与工作区四边磁吸贴边（按住 `Shift` 临时跳过）；超长图（如 `960×9600`）放大时顶边不裁切，自由拖拽浏览全图。
- **单窗内嵌设置 · 一键安全删图 · 一键检查更新 · 旧配置无损兼容**
  - **底部栏垃圾箱一键移至回收站（`Delete`）**：底部控制胶囊右侧与右键菜单内置垃圾箱图标按钮（悬停呈现柔和警示红），点击或按 `Delete` 键无弹窗直接安全移入 Windows 回收站（可随时在回收站还原）并无缝切至下一张；同时瞬间平移已解码缓存、缩略图预览条与 F6 文件列表索引（零闪烁、零越界、删完最后一张平滑退回欢迎页），支持连续快速挑图删废片，浏览 `.cbz`/`.zip` 压缩包时自动隐藏防止误删整包。
  - `F5` 设置与欢迎页统一为 `860×620` 单窗 5 页结构，键鼠动作全可视化下拉定制（右键单项即停用），支持 `zero.toml` 一键导出/导入。
  - **`F5 → 关于` 新增 GitHub 仓库入口与一键检查/自动更新**：通过 Windows 11 原生 `WinHTTP` 异步查询最新 Release，有新版本时交由用户确认是否一键更新，静默替换并重启；**更新绝不覆盖用户已有 `zero.toml`**，且内置逐键容错迁移器让旧版配置自动无感适配新版软件。

<table>
  <tr>
    <td width="50%" align="center">
      <img src="./docs/screenshots/settings_controls_zh.png" alt="F5 键鼠可视化下拉定制界面" width="100%" />
      <br/><sub><strong>F5 → 键鼠</strong>：全可视化下拉改绑，右键单项即清空停用</sub>
    </td>
    <td width="50%" align="center">
      <img src="./docs/screenshots/settings_about_zh.png" alt="F5 关于页：GitHub 仓库直达与一键检查自动更新" width="100%" />
      <br/><sub><strong>F5 → 关于</strong>：GitHub 仓库入口与原生 WinHTTP 一键检查/自动更新（保留 <code>zero.toml</code>）</sub>
    </td>
  </tr>
</table>

---

## 支持格式全景（55+ 格式原片直出 + 资源管理器缩略图）

| 类别 | 支持扩展名 | 解码与缩略图策略 |
| :--- | :--- | :--- |
| **常见与现代 Web** | `jpg` `jpeg` `jfif` `jpe` `jfi` `png` `apng` `webp`（静/动）`gif` `jxl` `avif` `avifs` `heic` `heif` `hif` | 原生解码 + Win11 WIC 内存流；系统已有格式保留原生缩略图，`apng`/`jxl` 等由 ZeroThumb 补全 |
| **矢量与设计工程** | `svg` `svgz` `psd` `psb` | SVG 缩放任意倍率后台矢量重栅格化锐利无锯齿；PSD/PSB 纯 Rust 极速合成层解码 + 全量缩略图 |
| **图标、印刷与 HDR** | `bmp` `dib` `rle` `ico` `cur` `tif` `tiff` `tga` `dds`（BC1~3/无压缩/DX10）`exr` `hdr` `rgbe` `qoi` `pnm` `pam` `pbm` `pgm` `ppm` `ff` `jxr` `wdp` `hdp` | 原生高动态浮点转 sRGB / 16-bit 支持；补齐全部缺失格式资源管理器缩略图 |
| **相机 RAW（24+ 种）** | `cr2` `cr3` `crw` `nef` `nrw` `arw` `srf` `sr2` `dng` `raf` `orf` `rw2` `rwl` `pef` `srw` `3fr` `fff` `iiq` `mef` `mos` `erf` `kdc` `dcr` `mrw` `x3f` | 规范分段提取全尺寸内嵌 JPEG 预览 + 完整 EXIF 自动旋转（含奥林巴斯 `ORF` / 松下 `RW2`）+ WIC 回退 |
| **免解压漫画图包** | `cbz` `zip` | 毫秒级整包读入内存直接翻页浏览，零临时文件落地、零文件锁定，并支持 `.cbz` 封面缩略图 |

---

## 快速上手

1. 前往 [GitHub Releases](https://github.com/yinyues2/zero/releases/latest) 下载 `Zero-v1.2.15-win11-x64.zip`（便携绿色版，解压即用，不写后台服务）。
2. 双击运行 `Zero.exe`，或直接将图片、文件夹、`.cbz`/`.zip` 拖入窗口即可查看。后续更新可在 **`F5 → 关于 → 检查更新`** 一键自动升级，无需手动覆盖，原有 `zero.toml` 完整保留并自动兼容新版。
3. 如需开启右键菜单「在 Zero 中打开」、设为 Windows 默认看图程序或补全资源管理器缺失格式缩略图，按 `F5` 打开「设置 → 关联」一键开关（仅当前用户 `HKCU`，无需管理员权限，关闭即零残留清理）。

---

## 默认键鼠操作

所有键鼠动作均可在 **`F5 → 键鼠`** 中通过下拉菜单自由改绑或右键单项停用：

| 操作 | 默认功能 |
| :--- | :--- |
| **滚轮上 / 下** | 画面上：类地图 64 位纯浮点光标锚定无抖动整窗放大 / 缩小（无论左右上下放大或缩小，鼠标下像素严丝合缝零漂移）；悬停缩略图栏：慢滚精准切图、快滚触发类苹果相册飞轮惯性滑行（反向即刹停） |
| **触控板 / 触屏双指捏合** | Win11 精密触控板连续无级捏合缩放，触屏支持原生双指中点锚定捏合缩放与双指平移 |
| **滚轮中键单击** | 立即关闭并释放退出 |
| **鼠标上侧键 / 下侧键** | 下一张 / 上一张（支持一键互换或改绑） |
| **左键按住拖动** | 窗口模式拖动（`8px` 四边磁吸，`Shift` 跳过）；拖拽窗口四边/四角缩放同样支持四边磁吸；全屏/超屏内平移 |
| **左键单击** | 自动收起已打开的浮层/文件列表，否则默认留空（可自定义） |
| **左键双击** | 全屏 / 退出全屏（自动铺满屏幕，菜单随图定位） |
| **右键单击** | 打开右键菜单（含「设为墙纸...」、置顶、复制、视图、设置等；可改绑或停用） |
| **`F5` / `F6` / `Ctrl+F1`** | 设置 / 文件列表 / 图片属性 |
| **`F2` / `F3` / `F4`** | 打开文件夹 / 打开图片 / 关闭图片 |
| **`1` / `2` / `3` / `4` / `0`** | 50% / 原分辨率 / 150% / 200% / 适应屏幕 |
| **`R` / `L` / `H` / `V`** | 顺时针 / 逆时针旋转 90° / 水平翻转 / 垂直翻转（纯视图只读不改原图） |
| **`Tab`** | 显隐左上角分组图片信息浮层（HUD） |
| **`Space` / `,` / `.`** | 动图播放暂停 / 上一帧 / 下一帧（仅动图生效） |
| **`Esc`** | 优先关闭设置/浮层/文件列表，无浮层时立即退出 |
| **`Ctrl+T` / `Ctrl+C` / `Ctrl+Shift+C` / `Ctrl+E` / `Ctrl+P` / `Delete`** | 窗口置顶 / 复制图片 / 复制路径 / 资源管理器定位 / Win11 原生打印 / 移至回收站（亦可在底部栏垃圾箱一键删除） |

---

## 从源码构建

构建环境要求：Windows 11 SDK（含 `fxc.exe` 与 `rc.exe`）、Visual Studio Build Tools（MSVC）及 Rust `stable-x86_64-pc-windows-msvc`。

```powershell
# 1. 编译 ZeroThumb.dll 并内嵌构建单文件 Zero.exe 至 dist\
.\scripts\build_dist.ps1

# 2. 运行全套单元/集成测试、GPU 1:1 零误差与巨图分块自检、零文件锁定与缩略图回归验证
.\scripts\verify_all.ps1
```

产物输出至 `dist\Zero.exe`、`dist\fonts\HarmonyOS_Sans_SC_*.ttf` 与 `dist\zero.example.toml`。

---

## 开源许可 (License)

本项目基于 [MIT License](./LICENSE) 开源，零 GPL/LGPL/AGPL 依赖。内置字体 **HarmonyOS Sans SC** 遵循 HarmonyOS Sans 开源字体许可协议（详见 [LICENSE-HarmonyOS-Sans.txt](./assets/fonts/LICENSE-HarmonyOS-Sans.txt)）。
