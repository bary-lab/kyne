# kyne

**纯 Rust 打造的 AI 原生无头 GPU 程序化视频与动效合成引擎。**

> **单文件 · 零 Chromium · 零 Node · 零 Python · 无需安装 FFmpeg**  
> **`969 KiB` 纯 CPU 轻量版 · `2.33 MiB` Metal/Vulkan/DX12 GPU 正式版 · `220.6 fps` 1080p60 · `< 1,000` Token DSL 与极简 5 工具 MCP**

[English](./README.md) | 简体中文 · [同机实测基准报告](./BENCHMARK_REPORT.md) · [竞品深度分析](./COMPETITOR_ANALYSIS.md) · [25 版本迭代日志](./ITERATION_LOG.md)

![Kyne 对比传统与浏览器方案 — Apple M5 同机实测基准图](./docs/assets/ab_benchmark_charts.png)

---

## 为什么打造 `kyne`？

现有程序化视频方案长期存在三重死结：
- **浏览器系工具**（Remotion、Motion Canvas、Revideo）：必须捆绑 **`500–900+ MB`** 的 Node + Headless Chromium，峰值内存轻松飙破 **`2.6 GB`**，冷启动动辄 **`1.8–4.0 秒`**，开启毛玻璃与渐变动效后 1080p60 渲染跌至个位数帧率。
- **FFmpeg `filter_complex`**：转码极快，但滤镜语法极其晦涩、极易让大模型写错，且原生缺乏圆角卡片、弹簧物理动画、毛玻璃背景模糊、中英混排排版、动态数据图表与电影级 HDR 调色。
- **Python / MoviePy**：依托 `110+ MB` 运行时进行单核 CPU 软渲染，无 GPU 着色器管线，也缺乏面向 AI Agent 的自动质检闭环。

**`kyne`** 将矢量排版、物理动效、HDR GPU 合成、多轨音频合成与硬件 H.264/AAC MP4 封装全部浓缩进**一个零依赖原生 Rust 可执行文件**，同时满足专业动效制作与 AI Agent 无人值守视频生产闭环。

---

## 同机公平 A/B 实测基准（Apple M5 · 1080p @ 60fps · 180 帧）

所有数据均在同一台 Apple M5（10 核 CPU / 10 核 Metal GPU，24 GB 统一内存）上实跑测得，取热身中位数，并以 `/usr/bin/time -l` 叠加 50ms 全进程树 RSS 采样如实记录 Chromium 多进程真实内存峰值（[可复现基准脚本](./benchmarks/run_ab_suite.py) · [完整报告](./BENCHMARK_REPORT.md)）：

| 引擎 | 画面特效复杂度 | 中位耗时 (180 帧) | 实测帧率 | 内存峰值 (RSS) | 单帧冷启动 | 运行时体积 |
|---|---|---:|---:|---:|---:|---:|
| **`kyne` (Metal GPU + VideoToolbox)** | **完整 HDR：毛玻璃 + 泛光 + ACES + 径向柔光** | **`0.816 s`** | **`220.6 fps`** | **`222.7 MB`** | **`133.5 ms`** | **`2.33 MiB`** |
| **`kyne-lite` (零 GPU 纯 CPU + VT)** | **完整 HDR：毛玻璃 + 泛光 + ACES + 径向柔光** | **`6.577 s`** | **`27.4 fps`** | **`611.2 MB`** | **`228.0 ms`** | **`0.95 MiB`** |
| **FFmpeg `filter_complex` (HW VT)** | 仅直角 `drawbox`（无圆角、无模糊、无辉光/泛光） | `0.829 s` | `217.1 fps` | `115.6 MB` | `27.5 ms` | `49.66 MiB` |
| **FFmpeg `filter_complex` (`libx264`)** | 仅直角 `drawbox`（无圆角、无模糊、无辉光/泛光） | `0.772 s` | `233.2 fps` | `612.7 MB` | `27.5 ms` | `49.66 MiB` |
| **MoviePy 2.1 (Python + Pillow)** | 平面硬圆 + 预缓存卡片（无毛玻璃、无 HDR 泛光） | `2.162 s` | `83.3 fps` | `900.9 MB` | `129.5 ms` | `112.65 MiB` |
| **Remotion 4 (Node + Chromium)** | CSS `backdrop-filter: blur(16px)` + 渐变 | `18.974 s` | `9.5 fps` | `2,614.4 MB` | `1,796.1 ms` | `915.05 MiB` |

- **对比 Remotion 4（同等毛玻璃画质）**：速度 **`23.3×` 领先**、峰值内存 **`11.7×` 更低**、冷启动 **`13.5×` 更快**、部署体积 **`392.6×` 更小**。
- **即便是 `969 KiB` 零 GPU 的 `kyne-lite`**：依然比 Remotion 4 快 **`2.88×`**、内存省 **`4.28×`**、体积小 **`967×`**！
- **对比 FFmpeg `filter_complex` (HW VT)**：`kyne` 在多出整套毛玻璃、圆角高光边框、径向柔光与 ACES HDR 泛光的前提下，实测耗时 **`0.816 s` 反超 FFmpeg 硬件转码 (`0.829 s`)**，且体积小 **`21.3×`**。

### 同机实测画质并排对比（各引擎 MP4 成品 `t = 1.50s` 真实解码帧）

![同机并排 A/B 实测画质与性能对比](./docs/assets/ab_visual_comparison.png)

---

## 三大商业级 1080p @ 60fps 成品样例

以下三个 6.0 秒（`360` 帧）1080p60 完整成片均通过 `kyne eval` **零缺陷质检**，且端到端 H.264 + AAC MP4 输出速度全部大幅超越 60fps 实时门槛：

### 1. Apple / Linear 风格产品发布片 — `117.3 fps`（`3.07 秒` 直出 360 帧 MP4+AAC）
> 三幕转场 · 5 组 VisionOS 顶部高光倒角毛玻璃卡片 · 矢量 SVG 徽标 · 散景微粒 · 缩放模糊转场 · ACES 与 1/4 分辨率 HDR 光晕 · 8 轨程序化音效（[`examples/showcase_01_product_launch.kyne`](./examples/showcase_01_product_launch.kyne)）

![样例 01：Apple / Linear 风格产品发布片多帧 Contact Sheet](./docs/assets/showcase_01_final.png)

### 2. 动态数据可视化竞赛图与遥测仪表盘 — `93.9 fps`（`3.83 秒` 直出 360 帧 MP4+AAC）
> 联动动态条形竞赛图（平滑连续超车排名）+ KPI 大字指标卡 + 趋势面积图 · 光学中英混排与等宽数字 · 多核并行图表光栅化（[`examples/showcase_02_data_race.kyne`](./examples/showcase_02_data_race.kyne)）

![样例 02：动态数据可视化竞赛图多帧 Contact Sheet](./docs/assets/showcase_02_final.png)

### 3. 电影级 2.39:1 3D 后期合成片（`bary` × `kyne`） — `130.0 fps`（`2.77 秒` 直出 360 帧 MP4+AAC）
> 无缝接入 [`bary`](../bary) 路径追踪与 OIDN 神经降噪直出的 38,593 三角面瑞士陀飞轮 3D 帧序列 · GPU 原生双线性子帧 60fps 插帧 · AgX 胶片色彩科学 · 2.4× 变形镜头光晕 · 中英双语电影字幕 · 管弦合成配乐（[`examples/showcase_03_bary_cinema.kyne`](./examples/showcase_03_bary_cinema.kyne)）

![样例 03：Bary 3D + Kyne 电影级后期合成多帧 Contact Sheet](./docs/assets/showcase_03_final.png)

---

## 核心技术规格

- **双档极致体量（`release-lite`：`opt-level="z"`, `lto="fat"`, `codegen-units=1`, `strip="symbols"`, `panic="abort"`）**
  - `kyne-lite`：**`969 KiB`**（`< 1.5 MB` 预算），零 GPU 纯 CPU 多核合成，零外部依赖。
  - `kyne` 正式版：**`2.33 MiB`**（`< 5.0 MB` 预算），统一 `wgpu 30`（Metal / Vulkan / DX12）GPU 计算着色器管线。
- **电影级 GPU 合成与后期着色器**
  - 线性光 HDR `f32` 帧缓冲、逐层紧包围盒 GPU Scissor 调度（削减 80%–99% 无效显存读写）、1/4 分辨率丝滑毛玻璃与 2.4× 变形光晕、GPU 直出 BT.709 NV12 零拷贝硬件编码通道、ACES / AgX 电影级色调映射、感知 sRGB 胶片颗粒与三角抖动防色带。
- **物理动效与矢量排版**
  - 解析闭式 Spring 物理弹簧求解器（欠阻尼/临界/过阻尼）、牛顿迭代精确 Cubic Bézier、防环 `Affine2D` 父子层级、镜头推拉摇移与快门角度运动模糊；自研解析面积覆盖率光栅化器、`ttf-parser` 多字重 `.ttc` 中英混排（0.14em 光学间距 + 避头尾折行 + 等宽数字 + 4-subpixel 缓存）及零依赖完整 SVG 解析器。
- **多轨音频 DSP 与原生 MP4 封装**
  - 48 kHz 立体声 `f32` 混音器、8 种动效合成器（`sub_hit`/`whoosh`/`chime`/`click`/`pad`/`pulse`/`riser`/`arp`）、WAV 重采样、Biquad 高低通与广播级软限幅器；纯 Rust FastStart ISO-BMFF MP4 封装器 + macOS 原生 VideoToolbox H.264 & AudioToolbox AAC-LC FFI（亦支持 `--encoder ffmpeg` 回退）。
- **AI 原生闭环**
  - `< 1,000` Token 紧凑声明式 `.kyne` DSL 与 JSON IR；
  - 极简 5 工具 MCP stdio JSON-RPC 2.0 服务（全部工具 Schema 严格 `< 1,000` Token，单元测试强保障）；
  - 确定性 `eval --autofix` 质检与自动修复引擎：精准检测并一键修复 **黑帧、静默音轨、文字裁切/安全区越界/胶囊溢出/重叠、音画不同步、高光过曝** 五大类缺陷。

---

## 快速上手

### 1. 构建双档可执行文件

```bash
# 极轻纯 CPU 零 GPU 版（969 KiB）
cargo build --profile release-lite -p kyne-cli --no-default-features --bin kyne-lite

# 完整 Metal / Vulkan / DX12 GPU 正式版（2.33 MiB）
cargo build --profile release-lite -p kyne-cli --bin kyne
```

### 2. 质检、预览、出片与测速

```bash
# 确定性五维质检 + 自动修复
./target/release-lite/kyne eval examples/showcase_01_product_launch.kyne --autofix

# 极速导出 6 帧 Contact Sheet 预览审片图（约 260 ms）
./target/release-lite/kyne preview examples/showcase_01_product_launch.kyne -o sheet.png --cols 3 --rows 2 --tile-w 640

# 1080p @ 60fps FastStart H.264 + AAC MP4 硬件直出（无需 FFmpeg）
./target/release-lite/kyne render examples/showcase_01_product_launch.kyne -o launch.mp4

# 内置同机遥测测速（FPS、冷启动、Peak RSS、体积）
./target/release-lite/kyne bench examples/showcase_01_product_launch.kyne

# 打印 < 1,000 Token 完整 DSL 语法规范（可直接喂给任意 LLM）
./target/release-lite/kyne spec
```

### 3. 接入 AI Agent（极简 5 工具 MCP 服务）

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
# 全工作区单元测试 + 对抗混沌测试 + MCP stdio 模糊测试 + CPU/GPU 一致性测试（31/31 全绿）
RUSTFLAGS="-D warnings" cargo test --workspace

# 纯 CPU 轻量版专项测试（8/8 全绿）
RUSTFLAGS="-D warnings" cargo test -p kyne-cli --no-default-features

# 全目标零警告 Clippy 检查
cargo clippy --workspace --all-targets -- -D warnings
```

## 许可证

采用 `MIT OR Apache-2.0` 双重开源许可。
