<div align="center">

<img src="assets/logo.svg" alt="DataBridge" width="96" height="96">

# DataBridge

**Ein nativer Datenbank-Client.**

Schema-Browser, Datenbearbeitung, SQL-Editor und KI-Assistent in einer
App. Unterstützt 26 Datenbanken. Geschrieben in Rust.

[![Neueste Version](https://img.shields.io/github/v/release/Incoderr/DataBridge?label=release&color=3E8BFF)](https://github.com/Incoderr/DataBridge/releases/latest)
[![Windows-Build](https://img.shields.io/github/actions/workflow/status/Incoderr/DataBridge/windows.yml?label=build)](https://github.com/Incoderr/DataBridge/actions/workflows/windows.yml)
![Plattformen](https://img.shields.io/badge/plattformen-Windows%20%7C%20macOS%20%7C%20Linux-555)
![Rust](https://img.shields.io/badge/geschrieben%20in-Rust-B7410E)

[Herunterladen](https://github.com/Incoderr/DataBridge/releases/latest) ·
[Funktionen](#funktionen) ·
[Unterstützte Datenbanken](#unterstützte-datenbanken) ·
[Aus dem Quellcode bauen](#aus-dem-quellcode-bauen) ·
[Problem melden](https://github.com/Incoderr/DataBridge/issues)

[English](README.md) · [Русский](README.ru.md) · **Deutsch** ·
[Español](README.es.md) · [Français](README.fr.md) ·
[Português (Brasil)](README.pt-BR.md) · [简体中文](README.zh-CN.md) ·
[日本語](README.ja.md)

</div>

---

## Überblick

DataBridge ist eine native Desktop-App zum Verwalten von Datenbanken und
Arbeiten mit Daten. Sie basiert auf [GPUI](https://www.gpui.rs/), dem
GPU-beschleunigten UI-Framework des Zed-Editors: Sie startet sofort und
bleibt auch bei großen Tabellen flüssig.

Eine Oberfläche für relationale, analytische und Dokumentdatenbanken:
derselbe Schemabaum, dieselbe Datentabelle, derselbe SQL-Editor. Geheimnisse
bleiben auf Ihrem Rechner; keine Telemetrie, keine Konten. Der KI-Assistent
arbeitet mit jedem OpenAI-kompatiblen Server, auch mit lokalen Modellen.

## Funktionen

### Datenbank erkunden

- Schemabaum: Tabellen, Views, Funktionen, Spalten; Suche und
  Zeilenzähler. Der Baum ist virtualisiert, auch Schemas mit Tausenden
  Objekten bleiben schnell.
- Beziehungsdiagramm: Fremdschlüssel auf einer interaktiven Fläche mit
  automatischem Layout, hervorgehobenen Verbindungen, Verschieben und Zoom.
- Bei MongoDB werden die Felder einer Collection aus den Dokumenten
  ermittelt, wenn es kein Schema gibt.
- Bei Redis werden Schlüssel nach Präfix (`user:*`) zu Tabellen gruppiert,
  mit Typ, TTL, Größe und Wert; ein Pub/Sub-Tab abonniert Kanäle und Muster
  und veröffentlicht Nachrichten.

### Mit Daten arbeiten

- Datentabelle mit seitenweisem Laden, Sortierung, Filtern und
  Typ-Hervorhebung.
- Bearbeitung direkt in der Tabelle: Zeilen und Dokumente einfügen, ändern,
  löschen.
- CSV-Export mit Fortschrittsanzeige und Abbruch.

### SQL-Editor

- Syntaxhervorhebung, Autovervollständigung aus dem Schema, Vorschläge für
  den nächsten Schritt.
- Führt die Auswahl oder die Anweisung unter dem Cursor aus. Lange Abfragen
  lassen sich stoppen; wo der Treiber es kann, wird die Abfrage auf dem
  Server abgebrochen.
- Diagramme aus Abfrageergebnissen (Balken, Linien, Flächen, Kreis) mit
  automatischer Achsenwahl und Aggregation.
- Zeilenbefehle wie in einer IDE. Zwei Tastenbelegungen (DataGrip / DBeaver
  und VS Code). Eigene Belegung in `keymap.json`.

### KI-Assistent

- Seitenchat mit jedem OpenAI-kompatiblen Server: OpenAI, OpenRouter, Groq,
  Ollama, LM Studio, vLLM, llama.cpp und andere.
- Das Modell erhält nur Namen und Typen der Schemaobjekte; Daten werden
  nicht übertragen.
- Manueller Modus: vorgeschlagenes SQL läuft erst nach Klick auf
  „Ausführen“. Automatikmodus: Der Assistent führt seine Abfragen selbst aus
  und arbeitet mit den Ergebnissen weiter. Gefährliche Anweisungen (`DROP`,
  `TRUNCATE`, `UPDATE`/`DELETE` ohne `WHERE`) brauchen immer eine
  Bestätigung.

### Verbindungen

- Eingabe in einzelnen Feldern oder als Verbindungszeichenfolge (URL).
- SSH-Tunnel mit Passwort- oder Schlüssel-Authentifizierung.
- SQLite: Datei ins Fenster ziehen, bestehende Datenbank öffnen oder neue
  anlegen.
- Verbindungsverlauf; Passwörter liegen im Schlüsselbund des Systems.

### Anpassung

- Dunkles und helles Design, eigene Oberflächenfarben.
- Oberflächenskalierung und eigene Schriftgröße für den SQL-Editor.
- Lokalisierung in 8 Sprachen: Englisch, Russisch, Deutsch, Spanisch,
  Französisch, Portugiesisch (Brasilien), Chinesisch (vereinfacht),
  Japanisch. Die Standardsprache richtet sich nach dem System.
- Integrierte Updates: prüft GitHub-Releases, vergleicht die Prüfsumme des
  Installers, installiert automatisch.

## Unterstützte Datenbanken

| Engine | Produkte |
|---|---|
| **PostgreSQL** | PostgreSQL, CockroachDB, YugabyteDB, TimescaleDB, Neon, Supabase |
| **MySQL** | MySQL, MariaDB, TiDB, PlanetScale, SingleStore, StarRocks, Apache Doris, OceanBase |
| **SQLite** | SQLite |
| **MongoDB** | MongoDB, FerretDB, Amazon DocumentDB, Azure Cosmos DB (MongoDB API) |
| **ClickHouse** | ClickHouse (HTTP-Schnittstelle) |
| **Redis** | Redis, Valkey, KeyDB, Dragonfly (Einzelserver, Cluster, Sentinel) |
| **Cassandra** | Apache Cassandra, ScyllaDB (natives CQL-Protokoll) |

Kompatible Produkte laufen über den Treiber ihrer Engine, der ihre
Besonderheiten berücksichtigt: Systemschemas, Kataloge, Abbruch von
Abfragen, Zeilenschätzungen.

## Installation

Alle Dateien liegen im [neuesten Release](https://github.com/Incoderr/DataBridge/releases/latest).
`<version>` ist die Versionsnummer, zum Beispiel `0.10.0`.

> **Nur unter Windows x64 getestet.** Die Builds für Windows arm64, macOS
> und Linux werden automatisch erstellt und bestehen die Unit-Tests in der
> CI, wurden aber nicht von Hand geprüft. Wenn etwas nicht startet,
> [melden Sie es bitte](https://github.com/Incoderr/DataBridge/issues).

### Windows

| Build | Installer | Portable Version |
|---|---|---|
| x64 (64-Bit Intel/AMD) | `DataBridge-Setup-x64.exe` | `databridge-<version>-windows-x64-portable.zip` |
| arm64 (Snapdragon und andere ARM-PCs) | `DataBridge-Setup-arm64.exe` | `databridge-<version>-windows-arm64-portable.zip` |

Der Installer installiert das Programm für den aktuellen Benutzer ohne
Administratorrechte, legt eine Startmenü-Verknüpfung und ein
Deinstallationsprogramm an und unterstützt Updates aus der App. Die
portable Version ist eine einzelne ausführbare Datei ohne Installation.
Zu den Installern gehören `.sha256`-Dateien mit der Prüfsumme. Die
Dateien sind nicht digital signiert: SmartScreen kann eine Bestätigung
des Starts verlangen.

### macOS

| Build | Datei | Hinweis |
|---|---|---|
| App, universal (Apple silicon + Intel) | `databridge-<version>-macos-universal.dmg` | Ohne Apple-Signatur und Notarisierung |

Erfordert macOS 11 oder neuer. Öffnen Sie die App beim ersten Start per
Rechtsklick → „Öffnen“ oder erlauben Sie sie unter
„Systemeinstellungen“ → „Datenschutz & Sicherheit“.

### Linux

| Format | x86_64 | aarch64 (ARM64) | Hinweis |
|---|---|---|---|
| AppImage | `databridge-<version>-linux-x86_64.AppImage` | `databridge-<version>-linux-aarch64.AppImage` | Läuft überall: `chmod +x` und starten |
| Debian / Ubuntu | `databridge-<version>-linux-x86_64.deb` | `databridge-<version>-linux-aarch64.deb` | `sudo apt install ./<datei>` |
| Fedora / RHEL / openSUSE | `databridge-<version>-linux-x86_64.rpm` | `databridge-<version>-linux-aarch64.rpm` | `sudo dnf install ./<datei>` |
| Archiv | `databridge-<version>-linux-x86_64.tar.gz` | `databridge-<version>-linux-aarch64.tar.gz` | Beliebig entpacken |

Gebaut unter Ubuntu 22.04; erfordert glibc 2.35 oder neuer. Benötigt
einen Vulkan-Grafiktreiber und X11 oder Wayland.

Prüfsummen aller Dateien stehen in `SHA256SUMS.txt` im Release.

## Aus dem Quellcode bauen

Benötigt ein aktuelles stabiles [Rust](https://rustup.rs/) (Edition 2024).

```sh
git clone https://github.com/Incoderr/DataBridge.git
cd DataBridge
cargo run --release
