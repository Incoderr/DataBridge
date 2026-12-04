<div align="center">

<img src="assets/logo.svg" alt="DataBridge" width="96" height="96">

# DataBridge

**Ein nativer Datenbank-Client.**

Schema-Browser, Datenbearbeitung, SQL-Editor und KI-Assistent in einer
App. Unterstützt 20 Datenbanken. Geschrieben in Rust.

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

Kompatible Produkte laufen über den Treiber ihrer Engine, der ihre
Besonderheiten berücksichtigt: Systemschemas, Kataloge, Abbruch von
Abfragen, Zeilenschätzungen. Redis und Cassandra / ScyllaDB sind
[geplant](#pläne).

## Installation

### Windows

Dateien aus dem [neuesten Release](https://github.com/Incoderr/DataBridge/releases/latest):

| Datei | Beschreibung |
|---|---|
| `DataBridge-Setup-x64.exe` | **Empfohlen.** Installer für den aktuellen Benutzer, ohne Administratorrechte. Legt eine Startmenü-Verknüpfung und ein Deinstallationsprogramm an, unterstützt Updates aus der App. |
| `databridge-<version>-windows-x64.zip` | Portable Version: eine einzelne ausführbare Datei, keine Installation. |

Zum Installer gehört eine `.sha256`-Datei mit der Prüfsumme.

### macOS und Linux

Noch keine fertigen Builds. Bauen und starten Sie aus dem Quellcode (siehe
unten).

## Aus dem Quellcode bauen

Benötigt ein aktuelles stabiles [Rust](https://rustup.rs/) (Edition 2024).

```sh
git clone https://github.com/Incoderr/DataBridge.git
cd DataBridge
cargo run --release
