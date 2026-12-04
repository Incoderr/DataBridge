<div align="center">

<img src="assets/logo.svg" alt="DataBridge" width="96" height="96">

# DataBridge

**A native database client.**

Schema browser, data editor, SQL editor and AI assistant in one app.
20 databases supported. Written in Rust.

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

Compatible products run on their engine's driver, which accounts for their
differences: system schemas, catalogs, query cancellation, row estimates.
Redis and Cassandra / ScyllaDB are on the [roadmap](#roadmap).

## Installation

### Windows

Files from the [latest release](https://github.com/Incoderr/DataBridge/releases/latest):

| File | Description |
|---|---|
| `DataBridge-Setup-x64.exe` | **Recommended.** Per-user installer, no admin rights needed. Adds a Start menu shortcut and an uninstaller, supports in-app updates. |
| `databridge-<version>-windows-x64.zip` | Portable: a single executable, no installation. |

The installer comes with a `.sha256` checksum file.

### macOS and Linux

No prebuilt binaries yet. Build and run from source (see below).

## Building from source

Requires a current stable [Rust](https://rustup.rs/) (edition 2024).

```sh
git clone https://github.com/Incoderr/DataBridge.git
cd DataBridge
cargo run --release
