<div align="center">

<img src="assets/logo.svg" alt="DataBridge" width="96" height="96">

# DataBridge

**A native database client.**

Schema browser, data editor, SQL editor and AI assistant in one app.
26 databases supported. Written in Rust.

[![Latest release](https://img.shields.io/github/v/release/Incoderr/DataBridge?label=release&color=3E8BFF)](https://github.com/Incoderr/DataBridge/releases/latest)
[![Windows build](https://img.shields.io/github/actions/workflow/status/Incoderr/DataBridge/windows.yml?label=build)](https://github.com/Incoderr/DataBridge/actions/workflows/windows.yml)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-555)
![Rust](https://img.shields.io/badge/written%20in-Rust-B7410E)

[Download](https://github.com/Incoderr/DataBridge/releases/latest) ·
[Features](#features) ·
[Supported databases](#supported-databases) ·
[Building from source](#building-from-source) ·
[Report an issue](https://github.com/Incoderr/DataBridge/issues)

**English** · [Русский](README.ru.md) · [Deutsch](README.de.md) ·
[Español](README.es.md) · [Français](README.fr.md) ·
[Português (Brasil)](README.pt-BR.md) · [简体中文](README.zh-CN.md) ·
[日本語](README.ja.md)

</div>

---

## Overview

DataBridge is a native desktop app for administering and working with
data. It is built on [GPUI](https://www.gpui.rs/), the GPU-accelerated UI
framework of the Zed editor, so it starts instantly and stays smooth on
large tables.

One interface for relational, analytical and document databases: the same
schema tree, records grid and SQL editor. Secrets stay on your machine; no
telemetry, no accounts. The AI assistant works with any OpenAI-compatible
server, local models included.

## Features

### Browsing a database

- Schema tree: tables, views, functions, columns; search and row counts.
  The tree is virtualized, so schemas with thousands of objects stay fast.
- Relationship diagram: foreign keys on an interactive canvas with
  automatic layout, highlighted links, panning and zooming.
- For MongoDB, collection fields are inferred from documents when there is
  no schema.
- For Redis, keys are grouped into tables by prefix (`user:*`) with type,
  TTL, size and value; a Pub/Sub tab subscribes to channels and patterns and
  publishes messages.

### Working with data

- Records grid with paging, sorting, filters and type highlighting.
- In-grid editing: insert, update and delete rows and documents.
- CSV export with a progress indicator and cancel.

### SQL editor

- Syntax highlighting, schema-aware completion, next-step suggestions.
- Runs the selection or the statement under the cursor. Long queries can be
  stopped; where the driver supports it, the query is cancelled on the
  server.
- Charts from query results (bar, line, area, pie) with automatic axes and
  aggregation.
- IDE-style line commands. Two shortcut presets (DataGrip / DBeaver and
  VS Code). Rebind keys in `keymap.json`.

### AI assistant

- Side chat with any OpenAI-compatible server: OpenAI, OpenRouter, Groq,
  Ollama, LM Studio, vLLM, llama.cpp and others.
- The model only receives names and types of schema objects; no data is
  sent.
- Manual mode: suggested SQL runs when you press Run. Auto mode: the
  assistant runs its own queries and continues from the results. Dangerous
  statements (`DROP`, `TRUNCATE`, `UPDATE`/`DELETE` without `WHERE`) always
  ask for confirmation.

### Connections

- Separate fields or a connection string (URL).
- SSH tunnels with password or key authentication.
- SQLite: drop a file onto the window, open an existing database or create
  a new one.
- Connection history; passwords live in the OS keychain.

### Customization

- Dark and light themes, custom interface colors.
- Interface scale and a separate SQL editor font size.
- Localization in 8 languages: English, Russian, German, Spanish,
  French, Portuguese (Brazil), Chinese (Simplified), Japanese. The
  default language follows the system.
- Built-in updates: checks GitHub releases, verifies the installer
  checksum, installs automatically.

## Supported databases

| Engine | Products |
|---|---|
| **PostgreSQL** | PostgreSQL, CockroachDB, YugabyteDB, TimescaleDB, Neon, Supabase |
| **MySQL** | MySQL, MariaDB, TiDB, PlanetScale, SingleStore, StarRocks, Apache Doris, OceanBase |
| **SQLite** | SQLite |
| **MongoDB** | MongoDB, FerretDB, Amazon DocumentDB, Azure Cosmos DB (MongoDB API) |
| **ClickHouse** | ClickHouse (HTTP interface) |
| **Redis** | Redis, Valkey, KeyDB, Dragonfly (standalone, Cluster, Sentinel) |
| **Cassandra** | Apache Cassandra, ScyllaDB (CQL native protocol) |

Compatible products run on their engine's driver, which accounts for their
differences: system schemas, catalogs, query cancellation, row estimates.

## Installation

All files are in the [latest release](https://github.com/Incoderr/DataBridge/releases/latest).
`<version>` is the version number, for example `0.10.0`.

> **Tested on Windows x64 only.** The Windows arm64, macOS and Linux
> builds are produced automatically and pass the unit tests in CI, but
> have not been tested by hand. If something does not start, please
> [report it](https://github.com/Incoderr/DataBridge/issues).

### Windows

| Build | Installer | Portable |
|---|---|---|
| x64 (64-bit Intel/AMD) | `DataBridge-Setup-x64.exe` | `databridge-<version>-windows-x64-portable.zip` |
| arm64 (Snapdragon and other ARM PCs) | `DataBridge-Setup-arm64.exe` | `databridge-<version>-windows-arm64-portable.zip` |

The installer installs the app for the current user without admin
rights, adds a Start menu shortcut and an uninstaller, and supports
in-app updates. The portable version is a single executable with no
installation. The installers come with `.sha256` checksum files. The
files are not digitally signed: SmartScreen may ask you to confirm the
launch.

### macOS

| Build | File | Note |
|---|---|---|
| App, universal (Apple silicon + Intel) | `databridge-<version>-macos-universal.dmg` | Not signed or notarized by Apple |

Requires macOS 11 or later. On first launch, open the app with
right-click → "Open", or allow it in System Settings → Privacy &
Security.

### Linux

| Format | x86_64 | aarch64 (ARM64) | Note |
|---|---|---|---|
| AppImage | `databridge-<version>-linux-x86_64.AppImage` | `databridge-<version>-linux-aarch64.AppImage` | Runs anywhere: `chmod +x` and run |
| Debian / Ubuntu | `databridge-<version>-linux-x86_64.deb` | `databridge-<version>-linux-aarch64.deb` | `sudo apt install ./<file>` |
| Fedora / RHEL / openSUSE | `databridge-<version>-linux-x86_64.rpm` | `databridge-<version>-linux-aarch64.rpm` | `sudo dnf install ./<file>` |
| Archive | `databridge-<version>-linux-x86_64.tar.gz` | `databridge-<version>-linux-aarch64.tar.gz` | Unpack anywhere |

Built on Ubuntu 22.04; requires glibc 2.35 or later. Needs a Vulkan
graphics driver and X11 or Wayland.

Checksums for all files are in `SHA256SUMS.txt` in the release.

## Building from source

Requires a current stable [Rust](https://rustup.rs/) (edition 2024).

```sh
git clone https://github.com/Incoderr/DataBridge.git
cd DataBridge
cargo run --release
