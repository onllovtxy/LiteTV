# LiteTV

轻量高性能桌面端追番看剧应用，基于 **Tauri v2 + Rust + TypeScript + Vite** 构建，完整兼容 [Kazumi](https://github.com/Predidit/KazumiRules) 源规则生态。

## 核心特性

- **还原深色卡片流 UI**：顶部搜索栏、分类标签（推荐 / 日漫 / 国漫 / 剧场 / 美漫 / 特摄）、轮播横幅、热播榜、继续观看进度条、近期更新、为你推荐与底部导航（首页 / 新片 / 追番 / 我的）。
- **Rust 高性能内核**：
  - 内置 **Kazumi 规则引擎**（XPath + JSONPath 双模式，支持 API / XPath / 混合规则、编码自适应解码与规则测速）。
  - 预置 15 条 Kazumi 规则（`lzizy`、`AGE`、`DM84`、`giriGiriLove`、`Fantuan`、`blbl`、`cyfz`、`dalvdm`、`mgnacg`、`moonci`、`zakoway`、`xzh`、`7sefun`、`LMM`、`mutefun`），默认自动跳过需反爬验证的源。
  - 支持从官方或自定义仓库一键同步 `index.json` 与规则文件，支持导入标准 JSON 或 `kazumi://` 分享链接、启停与优先级调整。
  - **本地 Axum 回环流代理**：带会话 Token 鉴权，统一处理图片防盗链与内存缓存、M3U8 列表改写与 Range 分片转发，以及本地下载文件回放。
  - **三级视频解析**：直连流检测 → HTTP 递归页面解析 → 可选隐藏/可见 WebView2 嗅探窗口。
  - **离线下载管理**：支持 HLS 分片与直连 MP4 异步下载、进度/速率统计与取消删除。
- **Bangumi 元数据聚合**：接入 Bangumi API 提供新番时间表、作品搜索、评分/排名/简介与多源匹配。
- **流畅桌面播放体验**：基于 `hls.js` 与原生 `<video>`，支持倍速、音量、画中画、全屏、自动连播、跳过片头、观看历史自动保存与快捷键控制（`Space` / 方向键 / `F` / `M`）。

## 项目结构

```text
LiteTV/
├── index.html
├── public/logo.svg
├── src/
│   ├── main.ts         # 状态管理、路由切换、搜索、播放器控制与事件委托
│   ├── detail.ts       # 详情与播放器视图渲染
│   ├── profile.ts      # 源规则 / 历史 / 下载 / 设置视图渲染
│   ├── ui.ts           # 安全转义、图片代理与通用卡片/骨架屏组件
│   ├── api.ts          # Tauri invoke 命令封装
│   ├── player.ts       # hls.js + 原生视频播放控制器与快捷键
│   ├── icons.ts        # 内置 SVG 图标
│   ├── types.ts        # 前后端共享 TypeScript 类型
│   └── styles.css      # 深色主题响应式样式
└── src-tauri/
    ├── src/
    │   ├── lib.rs          # Tauri 命令注册与状态初始化
    │   ├── catalog.rs      # Bangumi & lzizy 目录/榜单/时间表聚合
    │   ├── proxy.rs        # 本地 Axum 流/图片/离线文件代理
    │   ├── resolver.rs     # HTTP 解析与 WebView 嗅探回退
    │   ├── downloader.rs   # 异步下载队列（HLS / 直连）
    │   ├── persistence.rs  # 收藏、历史与设置持久化
    │   └── kazumi/         # 规则模型、存储同步、JSONPath / XPath 引擎
    └── resources/kazumi_rules/  # 内置 15 条 Kazumi 规则
```

## 开发与构建

### 环境要求

- Node.js 18+
- Rust 1.78+（Windows 需 MSVC Build Tools 与 WebView2 Runtime）

### 安装依赖与启动

```bash
npm install
npm run tauri dev
```

### 运行测试与检查

```bash
npm run build
cd src-tauri && cargo test --lib
```

### 构建发行版与安装包

请使用 Tauri CLI 构建（确保启用 `custom-protocol` 内嵌前端资源，勿直接运行裸 `cargo build --release`）：

```bash
# 生成 Windows NSIS 安装包（自动覆盖安装，并在安装/卸载前自动检测关闭运行中的 LiteTV 进程）：
npm run tauri build
# 仅生成独立 exe 不打安装包：
npx tauri build --no-bundle
```

安装包输出位置：`src-tauri/target/release/bundle/nsis/LiteTV_<version>_x64-setup.exe`（默认安装目录为 `E:\App\LiteTV`，若无 E 盘则回退至 `%LOCALAPPDATA%\LiteTV`；支持自动覆盖安装并保留 `%APPDATA%\com.onllovtxy.litetv` 中的源规则、追番与历史记录）。

Release 配置已启用 `lto = true`、`codegen-units = 1`、`opt-level = "s"` 与 `strip = true`。

## 快捷键（播放页）

| 按键 | 功能 |
| --- | --- |
| `Space` | 播放 / 暂停 |
| `←` / `→` | 快退 / 快进 5 秒 |
| `↑` / `↓` | 音量 +5% / -5% |
| `F` | 切换全屏 |
| `M` | 静音 / 取消静音 |

## 免责声明

LiteTV 仅作为通用的桌面端聚合浏览与规则解析播放器，自身不存储或提供任何音视频内容。所有视频源与规则均来自第三方开源仓库或用户自行导入。

## License

[![License: MITNC-1.1](https://img.shields.io/badge/License-MITNC--1.1-red.svg)](https://github.com/the-shop/mitnc/blob/v1.1/LICENSE)

Licensed under the [MIT + No Capture License (MITNC-1.1)](LICENSE) (`LicenseRef-MITNC-1.1`).
