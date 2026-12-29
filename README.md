# Zero（零）

<p align="center">
  <strong>Windows 11 原生极速无边框图片查看器（v1.0.10）</strong><br/>
  Rust + DirectComposition + Direct3D 11 · 55+ 格式原片直出 & 资源管理器缩略图全补全 · 零后台 · 零文件占用 · 无边框原比例 macOS Dock 缩略图栏 · 双主题液态玻璃光学引擎
</p>

<p align="center">
  <a href="https://github.com/yinyues2/zero/releases/latest">⬇️ 下载 v1.0.10 便携版</a> ·
  <a href="./LICENSE">📄 MIT License</a>
</p>

---

## 快速上手

1. 前往 [Releases](https://github.com/yinyues2/zero/releases/latest) 下载 `Zero-v1.0.10-win11-x64.zip`（便携绿色版，无需安装，不写后台服务）。
2. 解压至任意目录，直接运行 `Zero.exe` 或将图片拖入窗口即可查看。
3. 如需接入右键菜单「在 Zero 中打开」、设为默认看图程序，或补全 Windows 资源管理器缺失格式缩略图，按 `F5` 打开内置「设置 → 关联」一键开关（仅当前用户 `HKCU`，无需管理员权限，关闭即零残留清理）。

## 核心特性

- **极致干净 · 零后台 · 零文件占用**
  - 单一原生可执行文件（`Zero.exe`，`~7.2 MB`），无托盘常驻、无后台进程、无遥测联网。
  - 启动瞬间脱离所在目录句柄；图片、壁纸与内置鸿蒙字体均按 `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE` 毫秒级读入内存后**立即关闭文件句柄**（禁用 `mmap`）。**即使图片正在查看中，也可直接删除、重命名或移动图片及其所在文件夹，绝不提示“文件被占用”**。
  - 中键单击或 `Esc` 关闭后立刻释放全部内存与显存退出（实测退出 `~17 ms`，常规运行内存 `~45 MB`，静置 CPU/GPU `0.00%`）。
- **无边框精简交互 · 零闪屏常驻舞台画布缩放**
  - **DirectComposition 常驻工作区透明舞台画布 & 零啸叫严格物理 VBlank 节拍**：DirectComposition 窗口模式下画布常驻当前显示器工作区（窗口外像素 `alpha = 0` 完全透明且硬件鼠标穿透桌面），连续滚轮缩放、拖拽、切图与打开内置设置期间**零 `SetWindowPos`、零换链、零坐标偏移**；采用 `DwmFlush()` 物理合成器垂直同步 + Windows 11 高精度内核定时器（自动探测当前显示器 `60~540 Hz` 真实刷新率）双保险节拍 + `FLIP_DISCARD` 双缓冲与事件合并，严格按显示器原生刷新率 `1:1` 同步提交，彻底消除 DirectComposition 异步提交触发千帧空跑导致的显卡供电电感啸叫，并配合 `NonRudeHWND` 与恒定缩放联合区域彻底根治大面积闪屏、抖动与任务栏误闪；并在画面正中柔和浮现当前倍率（`%`）。
  - **高刷顺滑交互 & 静置零开销**：UI 弹簧、macOS Dock 缩放波与滚轮切图期间锁定原生硬件刷新率丝滑渲染，动画收口后立即回落 `GetMessageW` 阻塞（实测静置 `0.00%` CPU/GPU）；超长图（如 `960×9600`）放大时按光标与顶边精准锚定不丢顶部细节，搭配自由拖拽与 `8px` 边缘磁吸贴边（按住 `Shift` 临时跳过）。
  - **切图默认锁定窗口大小 · 菜单与 Dock 零位移连点**：通过底栏 `|<` / `>|`、`F6` 文件列表、macOS Dock、快捷键或鼠标侧键连续切图（及旋转）时，默认保持当前窗口尺寸与位置不变，顶栏/底栏/Dock/文件列表像素级不动方便连续点选（可在 `F5 → 浏览` 随时切换「切换图片保持窗口大小」，按 `0` 键或重新打开新文件即可重新贴合图片比例）。
  - **底栏置底 + 无边框原比例 macOS Dock 缩略图栏 + 悬停滚轮自动切图**：打开图片默认 100% 纯净无遮挡；移至顶部仅显顶栏，移至底部在最底端显示紧凑控制胶囊，上方紧贴悬浮**无外框、无描边、不裁剪原比例**的 macOS Dock 缩略图栏（支持余弦钟形平滑放大、**鼠标悬停 Dock 滚动滚轮/触摸板横滑自动切换上下张照片**并后台异步无缝解码不卡动画、拖拽甩动与点击秒切；首张与末张默认留白完整显示、放大不裁边，滚动溢出边缘采用原比例整卡缩放渐隐，绝无半截裁切；全部缩略图在后台线程纯内存无锁解码，零磁盘缓存、零文件句柄占用）；打开 `F6` 文件列表或 `Tab` 信息卡片时自动分栏避让，从小窗到大屏全尺寸均实现零遮挡、零错位。
  - **按场景圆角 & 真透明画布**：空白欢迎页采用 `10px` 抗锯齿圆角，打开图片自动切换 `0px` 纯直角；PNG / WebP / SVG / ICO 等透明图默认真透明画布直透桌面且不穿透点击。
  - **直出 100% 原片 & 无损 GPU 管线优化**：D3D11 Flip-Model + 64 位视口子图裁剪 + 无分支 Horner Mitchell-Netravali 4×4 HLSL（不透明图零冗余通道快路径 + 缩小自动抗锯齿 Mip 选择）+ 静态画面毛玻璃背景缓存，不做模糊首屏，不叠加滤镜，不做编辑功能；`.svg` / `.svgz` 矢量图放大时由常驻后台线程按视口实时重栅格化，任意倍率均保持锐利边缘；支持 ICC 广色域、完整 EXIF 自动旋转（含奥林巴斯 `.orf` / 松下 `.rw2`）与 `>8192px` 巨图 GPU 自动分块。
- **双主题视觉体系 · 16 款 HLSL 动态壁纸 · 可调通透液态玻璃**
  - **鸿蒙开源字体便携排版**：随包携带 `HarmonyOS Sans SC`（`fonts\`），经 DirectWrite 内存无锁加载。
  - **清爽卡片（默认）**：内置 6 款背景 + 自定义无留白 `cover` 壁纸 + 8 款专业配色与自定义取色器（WCAG 自动对比度适配）。
  - **液态玻璃（一键切换）**：中央玻璃默认零雾化通透（`磨砂 = 0%`），在 `F5 → 常规` 提供「折射 / 色散 / 磨砂 / 浓度」4 条实时滑块；内置 16 款 8 大引擎原生 HLSL 动态壁纸（移窗与打开菜单期间均不暂停），BT.709 亮度探测自动适配明暗文字对比度。
  - **统一单窗内嵌设置 & 一键配置迁移**：`F5` 设置与空白页统一为 `860×620` 单窗内嵌 5 页结构（常规 / 浏览 / 键鼠 / 关联 / 关于），支持记忆窗口位置与 `zero.toml` 一键导出/导入（亦支持 CLI `--export-config` / `--import-config`）。
- **55+ 格式全支持 & Windows 11 资源管理器全格式缩略图补全**
  - 原生解码 JPEG（`.jpg/.jpeg/.jfif/.jpe/.jfi`）、PNG、APNG、WebP（静/动）、GIF、JPEG XL (`.jxl`)、SVG/SVGZ、Photoshop (`.psd`/`.psb`)、OpenEXR (`.exr`)、Radiance HDR (`.hdr`/`.rgbe`)、DDS（BC1~BC3 及无压缩/DX10）、TGA、QOI、TIFF、BMP/DIB/RLE、ICO、CUR、PNM/PAM/PBM/PGM/PPM、Farbfeld (`.ff`)、24 种相机 RAW（CR2/CR3/CRW/NEF/NRW/ARW/SRF/SR2/DNG/RAF/ORF/RW2/RWL/PEF/SRW/3FR/FFF/IIQ/MEF/MOS/Erf/KDC/DCR/MRW/X3F）+ Windows 11 WIC（HEIC/HEIF/HIF/AVIF/AVIFS/JXR/WDP/HDP）+ `.cbz`/`.zip` 内存无锁直看。
  - **搭配 Windows 自带缩略图实现全量直显**：内置原生 COM `IThumbnailProvider`（`IInitializeWithStream` 按需由系统 `DllHost.exe` 隔离加载，直接复用 Windows 原生缩略图缓存、零后台进程、零文件占用），保持 JPG/PNG/WebP/HEIC/AVIF/标准 RAW 使用系统自带缩略图，仅精准补全系统缺失格式（APNG / JXL / SVG / SVGZ / PSD / PSB / CUR / TGA / DDS / EXR / HDR / RGBE / QOI / PNM / PAM / PBM / PGM / PPM / FF / HDP / CBZ 及扩展 RAW），在 `F5 → 关联` 中可随时一键开关与刷新（纯 `HKCU`，关闭即零残留卸载）。

## 默认键鼠操作（均可在 `F5 → 键鼠` 下拉选择自定义，右键单项停用）

| 操作 | 默认功能 |
| :--- | :--- |
| **滚轮上 / 下** | 画面上：中心锚定无闪屏整窗放大 / 缩小（居中显示 `%`）；悬停底栏 Dock 缩略图上：自动切换上一张 / 下一张照片 |
| **滚轮中键单击** | 立即关闭并释放 |
| **鼠标上侧键 / 下侧键** | 下一张 / 上一张（支持互换或改绑） |
| **左键按住拖动** | 窗口模式零顿挫拖动（`8px` 磁吸，`Shift` 跳过）；全屏/超屏内平移 |
| **左键单击** | 自动收起已打开的浮层/文件列表，否则默认留空（可自定义） |
| **左键双击** | 全屏 / 退出全屏 |
| **右键单击** | 右键菜单（支持在 `F5 → 键鼠` 自由改绑或停用） |
| **`F5` / `F6` / `Ctrl+F1`** | 设置 / 文件列表 / 图片属性 |
| **`F2` / `F3` / `F4`** | 打开文件夹 / 打开图片 / 关闭图片 |
| **`1` / `2` / `3` / `4` / `0` / `6`** | 50% / 原分辨率 / 150% / 200% / 适应屏幕 / 最大化 |
| **`R` / `L` / `H` / `V`** | 顺时针 / 逆时针旋转 90° / 水平翻转 / 垂直翻转（纯视图只读） |
| **`Tab`** | 显隐左上角分组图片信息浮层 |
| **`Space` / `,` / `.`** | 动图播放暂停 / 上一帧 / 下一帧（仅动图生效） |
| **`Esc`** | 优先关闭设置/浮层/文件列表，无浮层时立即退出 |
| **`Ctrl+T` / `Ctrl+C` / `Ctrl+Shift+C` / `Ctrl+E`** | 窗口置顶 / 复制图片 / 复制路径 / 定位文件 |

## 从源码构建

需要 Windows 11 SDK（含 `fxc.exe` 与 `rc.exe`）、Visual Studio Build Tools（MSVC）及 Rust `stable-x86_64-pc-windows-msvc`：

```powershell
.\scripts\build_dist.ps1
.\scripts\verify_all.ps1
```

产物输出至 `dist\Zero.exe`、`dist\fonts\HarmonyOS_Sans_SC_*.ttf` 与 `dist\zero.example.toml`。

## 开源许可 (License)

本项目基于 [MIT License](./LICENSE) 开源，零 GPL/LGPL/AGPL 依赖。内置字体 **HarmonyOS Sans SC** 遵循 HarmonyOS Sans 开源字体许可协议（详见 [LICENSE-HarmonyOS-Sans.txt](./assets/fonts/LICENSE-HarmonyOS-Sans.txt)）。
