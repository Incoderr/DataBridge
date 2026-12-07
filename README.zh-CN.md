<div align="center">

<img src="assets/logo.svg" alt="DataBridge" width="96" height="96">

# DataBridge

**原生数据库客户端。**

架构浏览、数据编辑、SQL 编辑器和 AI 助手集于一个应用。支持 26 种数据库。
使用 Rust 编写。

[![最新版本](https://img.shields.io/github/v/release/Incoderr/DataBridge?label=版本&color=3E8BFF)](https://github.com/Incoderr/DataBridge/releases/latest)
[![Windows 构建](https://img.shields.io/github/actions/workflow/status/Incoderr/DataBridge/windows.yml?label=构建)](https://github.com/Incoderr/DataBridge/actions/workflows/windows.yml)
![平台](https://img.shields.io/badge/平台-Windows%20%7C%20macOS%20%7C%20Linux-555)
![Rust](https://img.shields.io/badge/编写语言-Rust-B7410E)

[下载](https://github.com/Incoderr/DataBridge/releases/latest) ·
[功能](#功能) ·
[支持的数据库](#支持的数据库) ·
[从源码构建](#从源码构建) ·
[报告问题](https://github.com/Incoderr/DataBridge/issues)

[English](README.md) · [Русский](README.ru.md) · [Deutsch](README.de.md) ·
[Español](README.es.md) · [Français](README.fr.md) ·
[Português (Brasil)](README.pt-BR.md) · **简体中文** ·
[日本語](README.ja.md)

</div>

---

## 概述

DataBridge 是一款用于管理数据库和处理数据的原生桌面应用。它基于
[GPUI](https://www.gpui.rs/)——Zed 编辑器的 GPU 加速 UI 框架构建，
启动迅速，处理大表时依然流畅。

关系型、分析型和文档型数据库使用同一套界面：相同的架构树、记录表格和
SQL 编辑器。密钥只保存在本机；没有遥测，也不需要账号。AI 助手可连接任何
兼容 OpenAI 的服务器，包括本地模型。

## 功能

### 浏览数据库

- 架构树：表、视图、函数、列；支持搜索和行数统计。架构树经过虚拟化，
  包含数千个对象的架构也能快速浏览。
- 关系图：在交互式画布上展示外键，自动布局，高亮关联，支持拖动和缩放。
- 对于 MongoDB，在没有架构时根据文档推断集合的字段。
- 对于 Redis，键按前缀（`user:*`）分组为表，显示类型、TTL、大小和值；Pub/Sub 标签页可订阅频道和模式并发布消息。

### 处理数据

- 记录表格：分页加载、排序、筛选和类型高亮。
- 表格内编辑：插入、修改、删除行和文档。
- 导出 CSV，带进度显示，可随时取消。

### SQL 编辑器

- 语法高亮、基于架构的自动补全、下一步提示。
- 执行选中内容或光标所在的语句。长时间运行的查询可以停止；驱动支持时，
  查询会在服务器端取消。
- 根据查询结果绘制图表（柱状图、折线图、面积图、饼图），自动选择坐标轴并
  聚合。
- IDE 风格的行操作命令。两套快捷键方案（DataGrip / DBeaver 和 VS Code）。
  可在 `keymap.json` 中重新绑定。

### AI 助手

- 侧边聊天，可连接任何兼容 OpenAI 的服务器：OpenAI、OpenRouter、Groq、
  Ollama、LM Studio、vLLM、llama.cpp 等。
- 模型只会收到架构对象的名称和类型，不会发送数据。
- 手动模式：建议的 SQL 在点击"运行"后才执行。自动模式：助手自行执行查询
  并根据结果继续工作。危险语句（`DROP`、`TRUNCATE`、不带 `WHERE` 的
  `UPDATE`/`DELETE`）始终需要确认。

### 连接

- 按字段填写或使用连接字符串（URL）。
- SSH 隧道，支持密码或密钥认证。
- SQLite：把文件拖入窗口，打开现有数据库或新建数据库。
- 连接历史；密码保存在系统钥匙串中。

### 个性化

- 深色和浅色主题，可自定义界面颜色。
- 界面缩放，SQL 编辑器可单独设置字号。
- 支持 8 种语言：英语、俄语、德语、西班牙语、法语、葡萄牙语（巴西）、
  简体中文、日语。默认语言跟随系统。
- 内置更新：检查 GitHub 上的新版本，校验安装程序的校验和，自动安装。

## 支持的数据库

| 引擎 | 产品 |
|---|---|
| **PostgreSQL** | PostgreSQL、CockroachDB、YugabyteDB、TimescaleDB、Neon、Supabase |
| **MySQL** | MySQL、MariaDB、TiDB、PlanetScale、SingleStore、StarRocks、Apache Doris、OceanBase |
| **SQLite** | SQLite |
| **MongoDB** | MongoDB、FerretDB、Amazon DocumentDB、Azure Cosmos DB（MongoDB API） |
| **ClickHouse** | ClickHouse（HTTP 接口） |
| **Redis** | Redis、Valkey、KeyDB、Dragonfly（单机、Cluster、Sentinel） |
| **Cassandra** | Apache Cassandra、ScyllaDB（CQL 原生协议） |

兼容产品通过对应引擎的驱动运行，并考虑各自的差异：系统架构、目录、
查询取消、行数估算。

## 安装

所有文件都在[最新版本](https://github.com/Incoderr/DataBridge/releases/latest)中。
`<版本>` 是版本号，例如 `0.10.0`。

> **仅在 Windows x64 上测试过。** Windows arm64、macOS 和 Linux 版本由
> CI 自动构建并通过单元测试，但未经人工测试。如果无法启动，请
> [反馈问题](https://github.com/Incoderr/DataBridge/issues)。

### Windows

| 版本 | 安装程序 | 便携版 |
|---|---|---|
| x64（64 位 Intel/AMD） | `DataBridge-Setup-x64.exe` | `databridge-<版本>-windows-x64-portable.zip` |
| arm64（骁龙及其他 ARM 电脑） | `DataBridge-Setup-arm64.exe` | `databridge-<版本>-windows-arm64-portable.zip` |

安装程序为当前用户安装，无需管理员权限，创建开始菜单快捷方式和卸载程序，
支持在应用内更新。便携版是单个可执行文件，无需安装。安装程序附带包含校验和
的 `.sha256` 文件。文件没有数字签名：SmartScreen 可能会要求确认运行。

### macOS

| 版本 | 文件 | 说明 |
|---|---|---|
| 应用，通用版（Apple 芯片 + Intel） | `databridge-<版本>-macos-universal.dmg` | 未经 Apple 签名和公证 |

需要 macOS 11 或更高版本。首次启动时，请右键点击应用 →“打开”，或在
“系统设置”→“隐私与安全性”中允许运行。

### Linux

| 格式 | x86_64 | aarch64 (ARM64) | 说明 |
|---|---|---|---|
| AppImage | `databridge-<版本>-linux-x86_64.AppImage` | `databridge-<版本>-linux-aarch64.AppImage` | 随处运行：`chmod +x` 后运行 |
| Debian / Ubuntu | `databridge-<版本>-linux-x86_64.deb` | `databridge-<版本>-linux-aarch64.deb` | `sudo apt install ./<文件>` |
| Fedora / RHEL / openSUSE | `databridge-<版本>-linux-x86_64.rpm` | `databridge-<版本>-linux-aarch64.rpm` | `sudo dnf install ./<文件>` |
| 压缩包 | `databridge-<版本>-linux-x86_64.tar.gz` | `databridge-<版本>-linux-aarch64.tar.gz` | 解压到任意位置 |

在 Ubuntu 22.04 上构建，需要 glibc 2.35 或更高版本。需要支持 Vulkan 的
显卡驱动以及 X11 或 Wayland。

所有文件的校验和见版本中的 `SHA256SUMS.txt`。

## 从源码构建

需要最新的稳定版 [Rust](https://rustup.rs/)（edition 2024）。

```sh
git clone https://github.com/Incoderr/DataBridge.git
cd DataBridge
cargo run --release
