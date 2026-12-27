# kyne `v4.5`

[![CI](https://github.com/bary-lab/kyne/actions/workflows/ci.yml/badge.svg)](https://github.com/bary-lab/kyne/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/bary-lab/kyne)](https://github.com/bary-lab/kyne/releases/latest)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](./LICENSE)

**纯 Rust 打造的 AI 原生无头 GPU 程序化视频与动效合成引擎。**

> **单文件 · 零 Chromium · 零 Node · 零 Python · 无需安装 FFmpeg**  
> **`1.20 MiB` 纯 CPU 轻量版 (`51.6 fps`) · `2.62 MiB` Metal/Vulkan/DX12 GPU 正式版 (`220.6 fps`) · 8 语言语法高亮 `code_block` / `code_diff`（打字光标 + 行聚光灯 + 增删 Diff）· 双场景电影转场（`crossfade`/`wipe-left`/`wipe-up`/`slide-left`/`zoom-in`）· 纯 Rust Lottie JSON · 3D `.cube` 电影 LUT · 原生 `--contact-sheet 3x2` · SVG 路径变形 · `@beat` 自动节拍响应 · 24 位透明 APNG · 一行命令验签安装 · `< 1,000` Token DSL 与 5 工具 MCP**

[English](./README.md) | 简体中文 · [同机实测基准报告](./BENCHMARK_REPORT.md) · [竞品深度分析](./COMPETITOR_ANALYSIS.md) · [53 版本迭代日志](./ITERATION_LOG.md)

![Kyne 对比传统与浏览器方案 — Apple M5 同机实测基准图](./docs/assets/ab_benchmark_charts.png)

---

## 为什么打造 `kyne`？

现有程序化视频方案长期存在三重死结：
- **浏览器系工具**（Remotion、Motion Canvas、Revideo）：必须捆绑 **`500–900+ MB`** 的 Node + Headless Chromium，峰值内存轻松飙破 **`2.6 GB`**，冷启动动辄 **`1.8–4.0 秒`**，开启毛玻璃与渐变动效后 1080p60 渲染跌至个位数帧率。
- **FFmpeg `filter_complex`**：转码极快，但滤镜语法晦涩、极易让大模型写错，且原生缺乏圆角卡片、弹簧物理动画、毛玻璃背景模糊、流体极光、SVG 描边路径（Trim Paths）、动能排版、动态数据图表与电影级 HDR 调色。
- **Python / MoviePy**：依托 `110+ MB` 运行时进行单核 CPU 软渲染，无 GPU 着色器、无实时音频频谱分析，也缺乏面向 AI Agent 的自动质检闭环。

**`kyne`** 将矢量排版、物理动效、HDR GPU 着色器、1024 点 FFT 音频响应、多轨音频合成与原生 H.264 / HEVC / GIF89a 封装全部浓缩进**一个零依赖原生 Rust 可执行文件**，同时满足专业动效制作与 AI Agent 无人值守视频生产闭环。

---

## 同机公平 A/B 实测基准（Apple M5 · 1080p @ 60fps · 180 帧）

所有数据均在同一台 Apple M5（10 核 CPU / 10 核 Metal GPU，24 GB 统一内存）上实跑测得，取热身中位数，并以 `/usr/bin/time -l` 叠加 50ms 全进程树 RSS 采样如实记录 Chromium 多进程真实内存峰值（[可复现基准脚本](./benchmarks/run_ab_suite.py) · [完整报告](./BENCHMARK_REPORT.md)）：

| 引擎 | 画面特效复杂度 | 中位耗时 (180 帧) | 实测帧率 | 内存峰值 (RSS) | 单帧冷启动 | 运行时体积 |
|---|---|---:|---:|---:|---:|---:|
| **`kyne` (Metal GPU + VideoToolbox)** | **完整 HDR：毛玻璃 + 泛光 + ACES + 径向柔光** | **`0.816 s`** | **`220.6 fps`** | **`224.5 MB`** | **`121.6 ms`** | **`2.41 MiB`** |
| **`kyne-lite` (零 GPU 纯 CPU + VT)** | **完整 HDR：毛玻璃 + 泛光 + ACES + 径向柔光** | **`3.487 s`** | **`51.6 fps`** | **`575.1 MB`** | **`161.5 ms`** | **`1.01 MiB`** |
| **FFmpeg `filter_complex` (HW VT)** | 仅直角 `drawbox`（无圆角、无模糊、无辉光/泛光） | `0.831 s` | `216.6 fps` | `113.1 MB` | `26.8 ms` | `49.66 MiB` |
| **FFmpeg `filter_complex` (`libx264`)** | 仅直角 `drawbox`（无圆角、无模糊、无辉光/泛光） | `0.599 s` | `300.5 fps` | `611.9 MB` | `26.8 ms` | `49.66 MiB` |
| **MoviePy 2.1 (Python + Pillow)** | 平面硬圆 + 预缓存卡片（无毛玻璃、无 HDR 泛光） | `2.034 s` | `88.5 fps` | `876.3 MB` | `584.3 ms` | `112.65 MiB` |
| **Remotion 4 (Node + Chromium)** | CSS `backdrop-filter: blur(16px)` + 渐变 | `21.350 s` | `8.4 fps` | `2,680.9 MB` | `2,149.3 ms` | `915.05 MiB` |

- **对比 Remotion 4（同等毛玻璃画质）**：速度 **`26.2×` 领先**、峰值内存 **`11.9×` 更低**、冷启动 **`17.7×` 更快**、部署体积 **`379.5×` 更小**。
- **即便是 `1.01 MiB` 零 GPU 的 `kyne-lite`**：依然比 Remotion 4 快 **`6.12×`**、内存省 **`4.66×`**、冷启动快 **`13.3×`**、体积小 **`906×`**！
- **跨档画质一致性（`kyne diff`）**：纯 CPU `kyne-lite` 与 Metal GPU `kyne` 在全分辨率商业场景下实测达到 **`39.9–40.9 dB PSNR`（`0.97–0.993 RGB SSIM`）**。

### 同机实测画质并排对比（各引擎 MP4 成品 `t = 1.50s` 真实解码帧）

![同机并排 A/B 实测画质与性能对比](./docs/assets/ab_visual_comparison.png)

---

## 十大商业级 60fps 成品样例

以下十个 6.0 秒（`360` 帧）60fps 完整成片均通过 `kyne eval`（含 WCAG 2.1 对比度检查）**零缺陷质检**，且端到端 H.264 / HEVC + AAC MP4 全部突破 60fps 实时门槛（`60.6–191.8 fps`）：

### 1. Apple / Linear 风格产品发布片 — `160.7 fps` HEVC（`2.24 秒` · `6.2 MB`）/ `155.0 fps` H.264
> 三幕转场 · 5 组 VisionOS 顶部高光倒角毛玻璃卡片 · 矢量 SVG 徽标 · 预计算散景微粒 · 缩放模糊转场 · ACES 与 1/4 分辨率 HDR 光晕 · 8 轨程序化音效（[`examples/showcase_01_product_launch.kyne`](./examples/showcase_01_product_launch.kyne)）

![样例 01：Apple / Linear 风格产品发布片多帧 Contact Sheet](./docs/assets/showcase_01_final.png)

### 2. 动态数据可视化竞赛图与遥测仪表盘 — `191.8 fps` HEVC（`1.88 秒` · `5.1 MB`）/ `208.2 fps` 纯 GPU
> 联动动态条形竞赛图（平滑连续超车排名）+ KPI 大字指标卡 + 趋势面积图 · 光学中英混排与等宽数字 · 多核并行图表光栅化（[`examples/showcase_02_data_race.kyne`](./examples/showcase_02_data_race.kyne)）

![样例 02：动态数据可视化竞赛图多帧 Contact Sheet](./docs/assets/showcase_02_final.png)

### 3. 电影级 2.39:1 3D 后期合成片（`bary` × `kyne`） — `161.6 fps` HEVC（`2.23 秒` · `7.4 MB`）/ `181.7 fps` 纯 GPU
> 无缝接入 [`bary`](../bary) 路径追踪与 OIDN 神经降噪直出的 38,593 三角面瑞士陀飞轮 3D 帧序列 · GPU 原生双线性子帧 60fps 插帧 · AgX 胶片色彩科学 · 2.4× 变形镜头光晕 · 中英双语电影字幕 · 管弦合成配乐（[`examples/showcase_03_bary_cinema.kyne`](./examples/showcase_03_bary_cinema.kyne)）

![样例 03：Bary 3D + Kyne 电影级后期合成多帧 Contact Sheet](./docs/assets/showcase_03_final.png)

### 4. `9:16` 竖屏音频响应爆款短视频（`1080×1920 @ 60fps`） — `109.3 fps` H.264 / `105.2 fps` HEVC（`7.7 MB`）+ GIF89a
> 四点流体极光 `mesh` 背景 · 点阵 `grid` · 实时 1024 点基-2 FFT 360° 对称圆环与镜像均衡器 `audio_viz` · 逐词弹簧弹入（`stagger=word`）与基线遮罩擦除（`stagger=mask`）· 逐词发光卡拉 OK 字幕（`karaoke` + `glow`）与 14 轨 48 kHz 音乐精准同步（[`examples/showcase_04_vertical_short.kyne`](./examples/showcase_04_vertical_short.kyne)）

![样例 04：9:16 竖屏音频响应短视频多帧 Contact Sheet](./docs/assets/showcase_04_final.png)

### 5. Stripe / Vercel 风格技术架构发布片 — `151.1 fps` HEVC（`2.38 秒` · `7.4 MB`）/ `171.3 fps` 纯 GPU
> 建筑蓝图网格 `grid style=lines` 丝滑过渡至滚动 3D 透视地平线 `grid style=perspective` · 实时音频示波器 `audio_viz wave` · 程序化多边形/星形节点 `poly` · After Effects 级 SVG 描边路径（`trim_start`/`trim_end` + 激光光头 `tip_glow=true`）与发光 AI 质检闭环回流管线（[`examples/showcase_05_tech_architecture.kyne`](./examples/showcase_05_tech_architecture.kyne)）

![样例 05：Stripe / Vercel 技术架构发布片多帧 Contact Sheet](./docs/assets/showcase_05_final.png)

### 6. 实拍/3D MP4 视频轨 + 文字轨道遮罩 + 2.5D 透视 + Flexbox 综合旗舰片 — `60.6 fps` HEVC（`5.94 秒` · `7.8 MB`）
> 集齐 `v3.1–v4.2` 全部新一代能力：巨幅 `"KYNE 4.2"` 文字轨道遮罩（`mask=ID` + 青蓝流光描边）内部实时播放硬件解码的 1080p60 3D 视频 · 悬浮 2.5D 透视翻转视频舞台（`rx`/`ry`/`persp` + VisionOS 角度高光）· 零手算坐标嵌套 Flexbox（`row`/`col`）HUD · 双路 1080p60 H.264 + HEVC 并行硬件解码（实测 `110.8 fps`）· 原生 `ExtAudioFile` 直读 MP4 AAC 音轨驱动 1024 点 FFT 频谱（[`examples/showcase_06_video_composite_3d.kyne`](./examples/showcase_06_video_composite_3d.kyne)）

![样例 06：实拍视频轨、轨道遮罩、2.5D 透视与 Flexbox 自动排版多帧 Contact Sheet](./docs/assets/showcase_06_final.png)

### 7. `9:16` 竖屏 AI 短视频：原生 `.srt` 逐词高亮胶囊字幕 + 180° 电影快门动态模糊（`v4.2` 旗舰片）
> 一行 `subtitles "assets/demo_shorts.srt" style=pill accent=#38BDF8` 零依赖直读 `.srt` / `.vtt`（含内联词级时间戳）/ Whisper JSON，自动合成中英双语逐词高亮胶囊动效字幕（支持 `pill` / `karaoke` / `cinema` / `boxed` 四大样式）· GPU（独立 `fb_accum` 零污染积累）与 CPU 双端真 6 子帧 `shutter=180` 快门动态模糊 · 2.5D 毛玻璃指标舞台 · 实时 1024 点 FFT 圆环与频谱柱（[`examples/07_ai_shorts_srt_captions.kyne`](./examples/07_ai_shorts_srt_captions.kyne) · [`examples/assets/demo_shorts.srt`](./examples/assets/demo_shorts.srt)）

![样例 07：9:16 AI 短视频原生 SRT 逐词高亮字幕与 180° 动态模糊多帧 Contact Sheet](./docs/assets/showcase_07_final.png)

### 8. 真 SVG 矢量路径变形 + 自动 `@beat` 音乐节拍响应 & 24 位 APNG（`v4.3` 旗舰片）
> 多阶段三次贝塞尔 SVG 矢量路径平滑变形（`morph_to` + `anim ID morph 0 -> 1`，基于 De Casteljau 均匀细分与零扭曲环路对齐：六边形 → AI 星芒 → 播放棱镜 → 八角徽章）· 频谱通量自动节拍/BPM 检测（`kyne analyze`）驱动零手写关键帧 `react` 音频响应（`cam zoom @beat`、`grade bloom @beat`、`sat_l morph @bass`）· 跨三端纯 Rust 零 FFmpeg 24 位 RGB + 8 位 Alpha APNG（`--format apng`）直出（[`examples/08_svg_morph_beat_sync.kyne`](./examples/08_svg_morph_beat_sync.kyne)）

![样例 08：SVG 矢量路径变形与自动音频节拍响应多帧 Contact Sheet](./docs/assets/showcase_08_final.png)

### 9. 纯 Rust Lottie JSON 动效 + 3D `.cube` 电影级 LUT 调色 + 原生 `--contact-sheet 3x2` 分镜图（`v4.4` 旗舰片）
> 零外部依赖 Bodymovin Lottie JSON 解析与关键帧引擎（`lottie "assets/pulse_loader.lottie.json"` — 完整支持 `ty:4` 矢量形状层、三次贝塞尔路径 `sh`、圆角矩形 `rc`、椭圆 `el`、星形 `sr`、父级空对象旋转与 `o`/`i` 三次贝塞尔缓动）· 17³ 四面体插值 3D 电影 LUT（`grade aces lut=teal-orange lut_strength=0.82`，内置 `kodak` / `teal-orange` / `fuji` / `noir` 并支持任意 Adobe `.cube` 文件，GPU WGSL 与 CPU 完全一致）· 下图由一行原生命令 `kyne render ... --contact-sheet 3x2` 在 `721 ms` 内直出带帧号/时间码角标的分镜审片图（[`examples/09_lottie_cinema_lut_reel.kyne`](./examples/09_lottie_cinema_lut_reel.kyne) · [`examples/assets/pulse_loader.lottie.json`](./examples/assets/pulse_loader.lottie.json)）

![样例 09：Lottie JSON 动效 + 青橙 3D 电影 LUT 调色原生 3x2 分镜审片图](./docs/assets/showcase_09_final.png)

### 10. 8 语言动态代码打字 + 行聚光灯 + 重构 Diff + 电影级 `wipe-left` 双场景转场（`v4.5` 旗舰片）
> 零外部依赖 8 语言语法高亮引擎（Rust / Python / TypeScript / Go / SQL / Bash / JSON / YAML）与 macOS 暗色毛玻璃终端窗口（`code_block` / `code_diff`）· 平滑逐字打字动效（`type_progress=0..1`）+ 闪烁青色光标 · 行聚光灯（`focus_lines="4..6"`）智能压暗上下文并高亮核心代码 · 翡翠绿 `+` / 珊瑚红 `-` 动态代码重构 Diff · 原生双场景 GPU/CPU 电影转场 `transition wipe-left 0.80s at 3.50s` 丝滑扫入节拍响应性能仪表盘（`615 ms` 直出 3×2 分镜审片图）（[`examples/10_code_typing_transitions_reel.kyne`](./examples/10_code_typing_transitions_reel.kyne)）

![样例 10：动态语法高亮代码打字、行聚光灯、重构 Diff 与双场景电影转场分镜审片图](./docs/assets/showcase_10_final.png)

---

## 核心技术规格（`v4.5`）

- **双档极致体量（`release-lite`）**：`kyne-lite` **`1.20 MiB`**（`< 1.5 MB`，零 GPU 纯 CPU `51.6 fps`），`kyne` 正式版 **`2.62 MiB`**（`< 5.0 MB`，`wgpu 30` Metal/Vulkan/DX12 含 Lavapipe/WARP 软件适配回退，实测 `220.6 fps` 端到端 / `233.8 fps` 纯 GPU）。
- **动态 8 语言 `code_block` / `code_diff` + 真双场景电影转场**：原生内置 8 语言语法高亮、逐字打字光标（`type_progress`）、行聚光灯（`focus_lines`）与 `+`/`-` 动态 Diff 高亮；新增 `transition crossfade|wipe-left|wipe-up|slide-left|zoom-in DURs at Ts` 声明式双场景合成转场（GPU 与 CPU 像素级一致）。
- **纯 Rust Lottie JSON + 3D `.cube` 电影 LUT + 原生 `--contact-sheet`**：原生导入标准 Lottie JSON 动效（`lottie` 指令，支持 `sh`/`rc`/`el`/`sr`/`fl`/`st` 与三次贝塞尔关键帧）；支持任意 Adobe `.cube` 3D LUT 与 4 套内置电影预设（`kodak` / `teal-orange` / `fuji` / `noir`），GPU WGSL 与 CPU 均采用四面体精确插值（`< 1/255` 一致性）；CLI 原生支持 `kyne render --contact-sheet 3x2` 一键导出带帧号/时间码角标的分镜审片图。
- **SVG 矢量路径变形 & 自动音频节拍响应 & 透明 APNG**：内置三次贝塞尔 De Casteljau 路径变形（`morph_to` / `morph=0..1`）、纯 Rust 频谱通量节拍检测（`kyne analyze`）与零关键帧 `react <id> <prop> @beat|@bass|@energy` 音频驱动表达式，以及零 FFmpeg 纯 Rust 24 位+Alpha APNG（`--format apng` / `.apng`）编码器。
- **原生 `.srt`/`.vtt`/Whisper JSON 逐词高亮字幕 & 180° 真快门动态模糊**：零外部依赖解析 `.srt`、`.vtt` 与 Whisper JSON，一行 `subtitles` 指令合成 TikTok/Reels/Shorts 级中英混排逐词胶囊高光字幕；GPU 独立懒加载 `fb_accum` + CPU 同步支持多子帧 `shutter=180` 电影快门运动模糊（`shutter=0` 零额外显存与零性能回退）。
- **零 FFmpeg 原生音视频解码与节拍检测**：直连 Apple `AVFoundation` 硬件解码外部 H.264 / HEVC / ProRes 视频轨（`video` 指令，双 1080p60 流 `110.8 fps`）+ `ExtAudioFile` 直读 MP3 / M4A / AAC / FLAC / MP4 音轨 + 频谱通量节拍与 BPM 检测（`kyne inspect --beats`）。
- **AE 级轨道遮罩、真 2.5D 透视与零坐标 Flexbox**：零额外显存 GPU/CPU Alpha 轨道遮罩（`mask=ID` / `invert_mask=true`）、精确射线-平面逆单应性 2.5D 透视翻转（`rx` / `ry` / `persp` + 动态高光）、以及 `row` / `col` 嵌套自动排版容器。
- **专业多格式直出（含透明通道 ProRes 4444）**：支持 `bg=transparent` 全链路真 Alpha 透明通道，原生 Apple 硬件 **ProRes 4444 (`.mov` / `ap4h`，实测 `266.2 fps`)**、HEVC/H.265（立省 30%–36% 体积）、H.264、纯 Rust Animated GIF89a 与 PNG 帧序列。
- **内置零 Chromium 热重载预览服务 + AI 闭环**：单文件内置 **`kyne studio`** 可视化时间轴热重载 Web 预览（仅 `+17 KiB`）、`< 1,000` Token DSL（支持 `include` 与 `--aspect` 一键重构图）、5 工具 MCP、六维 `eval --autofix`（含 WCAG 2.1）与 RGB-SSIM `kyne diff`。

---

## 快速上手

### 1. 一行命令自动验签安装（macOS · Linux · Windows）

自动检测系统架构、校验 [GitHub Releases](https://github.com/bary-lab/kyne/releases/latest) 的 `SHA256SUMS.txt` 并安装到 `~/.local/bin`：

```bash
# macOS (Apple Silicon arm64) & Linux (x86_64) — 完整 GPU 版 (`kyne`)
curl -fsSL https://raw.githubusercontent.com/bary-lab/kyne/main/install.sh | sh

# 零 GPU 超轻纯 CPU 版 (`kyne-lite`，仅 1.20 MiB)
curl -fsSL https://raw.githubusercontent.com/bary-lab/kyne/main/install.sh | sh -s -- --lite
```

```powershell
# Windows (x86_64 PowerShell) — 完整 GPU 版 (`kyne.exe`)
irm https://raw.githubusercontent.com/bary-lab/kyne/main/install.ps1 | iex

# Windows — 零 GPU 超轻纯 CPU 版 (`kyne-lite.exe`)
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/bary-lab/kyne/main/install.ps1))) -Lite
```

### 2. 或从源码构建双档可执行文件

```bash
# 极轻纯 CPU 零 GPU 版（1.20 MiB）
cargo build --profile release-lite -p kyne-cli --no-default-features --bin kyne-lite

# 完整 Metal / Vulkan / DX12 GPU 正式版（2.62 MiB）
cargo build --profile release-lite -p kyne-cli --bin kyne
```

### 3. 质检、分镜审片、多格式出片、回归对比与测速

```bash
# 确定性六维质检（含 WCAG 2.1 对比度）+ 自动修复
./target/release-lite/kyne eval examples/09_lottie_cinema_lut_reel.kyne --autofix

# 一行命令导出带帧号/时间码角标的 3x2 分镜审片图（约 720 ms）
./target/release-lite/kyne render examples/09_lottie_cinema_lut_reel.kyne --contact-sheet 3x2 -o storyboard.png

# 1080p @ 60fps FastStart H.264 或体积小 35% 的原生 HEVC/H.265 + AAC MP4（无需 FFmpeg）
./target/release-lite/kyne render examples/showcase_01_product_launch.kyne --codec hevc -o launch_hevc.mp4

# 零依赖纯 Rust 动态 GIF89a 导出 / 一键横转竖 9:16 智能重构图
./target/release-lite/kyne render examples/showcase_04_vertical_short.kyne -o preview.gif --gif-fps 15 --gif-w 360
./target/release-lite/kyne render examples/showcase_05_tech_architecture.kyne --aspect 9:16 -o shorts_9x16.mp4

# 感知视觉回归对比（输出 PSNR / RGB SSIM / MAE 与热力图 PNG）
./target/release-lite/kyne diff v1.kyne v2.kyne --frame 150 -o diff_heatmap.png

# 内置同机遥测测速（FPS、冷启动、Peak RSS、体积）
./target/release-lite/kyne bench examples/showcase_02_data_race.kyne

# 打印 < 1,000 Token 完整 DSL 语法规范（可直接喂给任意 LLM）
./target/release-lite/kyne spec
```

### 4. 接入 AI Agent（极简 5 工具 MCP 服务）

在 Claude Code、Cursor 或 Antigravity 中配置：

```json
{
  "mcpServers": {
    "kyne": {
      "command": "/path/to/kyne/target/release-lite/kyne",
      "args": ["mcp"]
    }
  }
}
```

提供 5 个核心工具：`kyne_spec`、`kyne_eval`、`kyne_preview`、`kyne_render`、`kyne_inspect`。

---

## 质量验证与测试矩阵

```bash
# 启动内置零 Chromium 实时热重载时间轴预览（http://127.0.0.1:4173）
./target/release-lite/kyne studio examples/showcase_06_video_composite_3d.kyne

# 导出带 32 位透明通道的 Apple ProRes 4444 .mov（实测 266 fps，直接拖入剪映/FCP/达芬奇）
./target/release-lite/kyne render lower_third.kyne -o overlay_alpha.mov

# 全工作区单元测试 + 35 项跨平台混沌/代码动效/双场景转场/Lottie/LUT/变形/节拍/APNG/字幕/快门模糊/MCP 测试（82/82 全绿）
RUSTFLAGS="-D warnings" cargo test --workspace

# 纯 CPU 轻量版专项测试（36/36 全绿）
RUSTFLAGS="-D warnings" cargo test -p kyne-cli --no-default-features

# 全目标零警告 Clippy 检查（GPU 与 Lite 双档）
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p kyne-cli --no-default-features --all-targets -- -D warnings
```

## 许可证

采用 `MIT OR Apache-2.0` 双重开源许可。
