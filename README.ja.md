<div align="center">

<img src="assets/logo.svg" alt="DataBridge" width="96" height="96">

# DataBridge

**ネイティブのデータベースクライアント。**

スキーマの閲覧、データ編集、SQL エディター、AI アシスタントをひとつの
アプリに。26 種類のデータベースに対応。Rust 製。

[![最新リリース](https://img.shields.io/github/v/release/Incoderr/DataBridge?label=リリース&color=3E8BFF)](https://github.com/Incoderr/DataBridge/releases/latest)
[![Windows ビルド](https://img.shields.io/github/actions/workflow/status/Incoderr/DataBridge/windows.yml?label=ビルド)](https://github.com/Incoderr/DataBridge/actions/workflows/windows.yml)
![プラットフォーム](https://img.shields.io/badge/プラットフォーム-Windows%20%7C%20macOS%20%7C%20Linux-555)
![Rust](https://img.shields.io/badge/言語-Rust-B7410E)

[ダウンロード](https://github.com/Incoderr/DataBridge/releases/latest) ·
[機能](#機能) ·
[対応データベース](#対応データベース) ·
[ソースからのビルド](#ソースからのビルド) ·
[問題を報告](https://github.com/Incoderr/DataBridge/issues)

[English](README.md) · [Русский](README.ru.md) · [Deutsch](README.de.md) ·
[Español](README.es.md) · [Français](README.fr.md) ·
[Português (Brasil)](README.pt-BR.md) · [简体中文](README.zh-CN.md) ·
**日本語**

</div>

---

## 概要

DataBridge は、データベースの管理とデータ操作のためのネイティブ
デスクトップアプリです。Zed エディターの GPU アクセラレーション対応 UI
フレームワーク [GPUI](https://www.gpui.rs/) で作られており、すぐに起動し、
大きなテーブルでも滑らかに動作します。

リレーショナル、分析、ドキュメントの各データベースを同じ画面で扱えます。
スキーマツリー、レコード表、SQL エディターは共通です。秘密情報は手元の
マシンにだけ保存され、テレメトリーもアカウントもありません。AI アシスタントは
ローカルモデルを含む任意の OpenAI 互換サーバーで動作します。

## 機能

### データベースの閲覧

- スキーマツリー：テーブル、ビュー、関数、列。検索と行数表示に対応。
  ツリーは仮想化されているため、数千のオブジェクトを持つスキーマでも
  軽快です。
- リレーション図：外部キーをインタラクティブなキャンバスに表示。自動
  レイアウト、関連のハイライト、移動とズームに対応。
- MongoDB では、スキーマがない場合にドキュメントからコレクションの
  フィールドを推定します。
- Redis では、キーをプレフィックス（`user:*`）ごとにテーブルにまとめ、型・TTL・サイズ・値を表示します。Pub/Sub タブでチャンネルとパターンを購読し、メッセージを送信できます。

### データの操作

- ページ単位の読み込み、並べ替え、フィルター、型ごとの色分けに対応した
  レコード表。
- 表の中での編集：行やドキュメントの追加、変更、削除。
- 進捗表示とキャンセルに対応した CSV エクスポート。

### SQL エディター

- シンタックスハイライト、スキーマに基づく補完、次の一手の提案。
- 選択範囲またはカーソル位置のステートメントを実行。時間のかかるクエリは
  停止でき、ドライバーが対応していればサーバー側でもキャンセルされます。
- クエリ結果からグラフを作成（棒、折れ線、面、円）。軸と集計は自動で
  選ばれます。
- IDE 風の行操作コマンド。2 種類のショートカット（DataGrip / DBeaver と
  VS Code）。`keymap.json` で変更できます。

### AI アシスタント

- 任意の OpenAI 互換サーバーと話せるサイドチャット：OpenAI、OpenRouter、
  Groq、Ollama、LM Studio、vLLM、llama.cpp など。
- モデルに渡るのはスキーマオブジェクトの名前と型だけで、データは
  送信されません。
- 手動モード：提案された SQL は「実行」を押したときに実行されます。
  自動モード：アシスタントが自分のクエリを実行し、結果を見て作業を
  続けます。危険なステートメント（`DROP`、`TRUNCATE`、`WHERE` のない
  `UPDATE`/`DELETE`）は必ず確認を求めます。

### 接続

- 項目ごとの入力、または接続文字列（URL）。
- パスワードまたは鍵で認証する SSH トンネル。
- SQLite：ファイルをウィンドウにドロップ、既存のデータベースを開く、
  または新規作成。
- 接続履歴。パスワードは OS のキーチェーンに保存されます。

### カスタマイズ

- ダークテーマとライトテーマ、インターフェースの色の変更。
- インターフェースの拡大率と、SQL エディター専用のフォントサイズ。
- 8 言語にローカライズ：英語、ロシア語、ドイツ語、スペイン語、
  フランス語、ポルトガル語（ブラジル）、中国語（簡体字）、日本語。
  既定の言語はシステムに従います。
- 組み込みのアップデート：GitHub のリリースを確認し、インストーラーの
  チェックサムを照合して自動でインストールします。

## 対応データベース

| エンジン | 製品 |
|---|---|
| **PostgreSQL** | PostgreSQL、CockroachDB、YugabyteDB、TimescaleDB、Neon、Supabase |
| **MySQL** | MySQL、MariaDB、TiDB、PlanetScale、SingleStore、StarRocks、Apache Doris、OceanBase |
| **SQLite** | SQLite |
| **MongoDB** | MongoDB、FerretDB、Amazon DocumentDB、Azure Cosmos DB（MongoDB API） |
| **ClickHouse** | ClickHouse（HTTP インターフェース） |
| **Redis** | Redis、Valkey、KeyDB、Dragonfly（スタンドアロン、Cluster、Sentinel） |
| **Cassandra** | Apache Cassandra、ScyllaDB（CQL ネイティブプロトコル） |

互換製品はそれぞれのエンジンのドライバーで動作し、システムスキーマ、
カタログ、クエリのキャンセル、行数の見積もりといった違いに対応します。

## インストール

すべてのファイルは[最新リリース](https://github.com/Incoderr/DataBridge/releases/latest)にあります。
`<バージョン>` はバージョン番号です（例：`0.10.0`）。

> **テストは Windows x64 でのみ行っています。** Windows arm64、macOS、
> Linux 向けのビルドは CI で自動的に作成され、ユニットテストに合格して
> いますが、手動では確認していません。起動しない場合は
> [報告してください](https://github.com/Incoderr/DataBridge/issues)。

### Windows

| ビルド | インストーラー | ポータブル版 |
|---|---|---|
| x64（64 ビット Intel/AMD） | `DataBridge-Setup-x64.exe` | `databridge-<バージョン>-windows-x64-portable.zip` |
| arm64（Snapdragon などの ARM PC） | `DataBridge-Setup-arm64.exe` | `databridge-<バージョン>-windows-arm64-portable.zip` |

インストーラーは現在のユーザー向けに管理者権限なしでインストールし、
スタートメニューのショートカットとアンインストーラーを作成し、アプリ内
からのアップデートに対応します。ポータブル版はインストール不要の単一
実行ファイルです。インストーラーにはチェックサム入りの `.sha256`
ファイルが付属します。ファイルにはデジタル署名がないため、SmartScreen
が起動の確認を求めることがあります。

### macOS

| ビルド | ファイル | 備考 |
|---|---|---|
| アプリ、ユニバーサル（Apple シリコン + Intel） | `databridge-<バージョン>-macos-universal.dmg` | Apple の署名・公証なし |

macOS 11 以降が必要です。初回起動時は、アプリを右クリック →「開く」で
開くか、「システム設定」→「プライバシーとセキュリティ」で許可して
ください。

### Linux

| 形式 | x86_64 | aarch64 (ARM64) | 備考 |
|---|---|---|---|
| AppImage | `databridge-<バージョン>-linux-x86_64.AppImage` | `databridge-<バージョン>-linux-aarch64.AppImage` | どこでも動作：`chmod +x` して実行 |
| Debian / Ubuntu | `databridge-<バージョン>-linux-x86_64.deb` | `databridge-<バージョン>-linux-aarch64.deb` | `sudo apt install ./<ファイル>` |
| Fedora / RHEL / openSUSE | `databridge-<バージョン>-linux-x86_64.rpm` | `databridge-<バージョン>-linux-aarch64.rpm` | `sudo dnf install ./<ファイル>` |
| アーカイブ | `databridge-<バージョン>-linux-x86_64.tar.gz` | `databridge-<バージョン>-linux-aarch64.tar.gz` | 任意の場所に展開 |

Ubuntu 22.04 でビルドされており、glibc 2.35 以降が必要です。Vulkan 対応の
グラフィックドライバーと X11 または Wayland が必要です。

全ファイルのチェックサムはリリース内の `SHA256SUMS.txt` にあります。

## ソースからのビルド

最新の安定版 [Rust](https://rustup.rs/)（edition 2024）が必要です。

```sh
git clone https://github.com/Incoderr/DataBridge.git
cd DataBridge
cargo run --release
