<div align="center">

<img src="assets/logo.svg" alt="DataBridge" width="96" height="96">

# DataBridge

**Un cliente nativo de bases de datos.**

Explorador de esquemas, edición de datos, editor SQL y asistente de IA en
una sola aplicación. Compatible con 26 bases de datos. Escrito en Rust.

[![Última versión](https://img.shields.io/github/v/release/Incoderr/DataBridge?label=versión&color=3E8BFF)](https://github.com/Incoderr/DataBridge/releases/latest)
[![Compilación Windows](https://img.shields.io/github/actions/workflow/status/Incoderr/DataBridge/windows.yml?label=compilación)](https://github.com/Incoderr/DataBridge/actions/workflows/windows.yml)
![Plataformas](https://img.shields.io/badge/plataformas-Windows%20%7C%20macOS%20%7C%20Linux-555)
![Rust](https://img.shields.io/badge/escrito%20en-Rust-B7410E)

[Descargar](https://github.com/Incoderr/DataBridge/releases/latest) ·
[Funciones](#funciones) ·
[Bases de datos compatibles](#bases-de-datos-compatibles) ·
[Compilar desde el código fuente](#compilar-desde-el-código-fuente) ·
[Informar de un problema](https://github.com/Incoderr/DataBridge/issues)

[English](README.md) · [Русский](README.ru.md) · [Deutsch](README.de.md) ·
**Español** · [Français](README.fr.md) ·
[Português (Brasil)](README.pt-BR.md) · [简体中文](README.zh-CN.md) ·
[日本語](README.ja.md)

</div>

---

## Resumen

DataBridge es una aplicación de escritorio nativa para administrar bases de
datos y trabajar con datos. Está construida sobre
[GPUI](https://www.gpui.rs/), el framework de interfaz acelerado por GPU del
editor Zed: arranca al instante y se mantiene fluida con tablas grandes.

Una sola interfaz para bases de datos relacionales, analíticas y
documentales: el mismo árbol de esquemas, la misma tabla de registros y el
mismo editor SQL. Los secretos se quedan en su equipo; sin telemetría ni
cuentas. El asistente de IA funciona con cualquier servidor compatible con
OpenAI, incluidos los modelos locales.

## Funciones

### Explorar la base de datos

- Árbol de esquemas: tablas, vistas, funciones, columnas; búsqueda y
  recuento de filas. El árbol está virtualizado, así que los esquemas con
  miles de objetos siguen siendo rápidos.
- Diagrama de relaciones: claves foráneas en un lienzo interactivo con
  diseño automático, resaltado de relaciones, desplazamiento y zoom.
- En MongoDB, los campos de las colecciones se deducen de los documentos
  cuando no hay esquema.
- En Redis, las claves se agrupan en tablas por prefijo (`user:*`) con tipo,
  TTL, tamaño y valor; una pestaña Pub/Sub se suscribe a canales y patrones
  y publica mensajes.

### Trabajar con datos

- Tabla de registros con carga por páginas, ordenación, filtros y resaltado
  de tipos.
- Edición en la tabla: insertar, modificar y eliminar filas y documentos.
- Exportación a CSV con indicador de progreso y cancelación.

### Editor SQL

- Resaltado de sintaxis, autocompletado según el esquema, sugerencias del
  siguiente paso.
- Ejecuta la selección o la sentencia bajo el cursor. Las consultas largas
  se pueden detener; si el controlador lo permite, se cancelan en el
  servidor.
- Gráficos a partir de los resultados (barras, líneas, áreas, circular) con
  ejes y agregación automáticos.
- Comandos de línea al estilo de un IDE. Dos esquemas de atajos (DataGrip /
  DBeaver y VS Code). Reasignación en `keymap.json`.

### Asistente de IA

- Chat lateral con cualquier servidor compatible con OpenAI: OpenAI,
  OpenRouter, Groq, Ollama, LM Studio, vLLM, llama.cpp y otros.
- El modelo solo recibe nombres y tipos de los objetos del esquema; los
  datos no se envían.
- Modo manual: el SQL propuesto se ejecuta al pulsar «Ejecutar». Modo
  automático: el asistente ejecuta sus propias consultas y continúa según
  los resultados. Las sentencias peligrosas (`DROP`, `TRUNCATE`,
  `UPDATE`/`DELETE` sin `WHERE`) siempre piden confirmación.

### Conexiones

- Campos separados o cadena de conexión (URL).
- Túneles SSH con autenticación por contraseña o clave.
- SQLite: arrastre un archivo a la ventana, abra una base existente o cree
  una nueva.
- Historial de conexiones; las contraseñas se guardan en el almacén de
  credenciales del sistema.

### Personalización

- Temas oscuro y claro, colores de interfaz personalizables.
- Escala de la interfaz y tamaño de fuente propio para el editor SQL.
- Localización en 8 idiomas: inglés, ruso, alemán, español, francés,
  portugués (Brasil), chino (simplificado), japonés. El idioma por
  defecto se toma del sistema.
- Actualizaciones integradas: consulta las versiones en GitHub, verifica la
  suma de comprobación del instalador e instala automáticamente.

## Bases de datos compatibles

| Motor | Productos |
|---|---|
| **PostgreSQL** | PostgreSQL, CockroachDB, YugabyteDB, TimescaleDB, Neon, Supabase |
| **MySQL** | MySQL, MariaDB, TiDB, PlanetScale, SingleStore, StarRocks, Apache Doris, OceanBase |
| **SQLite** | SQLite |
| **MongoDB** | MongoDB, FerretDB, Amazon DocumentDB, Azure Cosmos DB (API de MongoDB) |
| **ClickHouse** | ClickHouse (interfaz HTTP) |
| **Redis** | Redis, Valkey, KeyDB, Dragonfly (servidor único, Cluster, Sentinel) |
| **Cassandra** | Apache Cassandra, ScyllaDB (protocolo nativo CQL) |

Los productos compatibles funcionan con el controlador de su motor, que
tiene en cuenta sus particularidades: esquemas del sistema, catálogos,
cancelación de consultas, estimación de filas.

## Instalación

Todos los archivos están en la [última versión](https://github.com/Incoderr/DataBridge/releases/latest).
`<versión>` es el número de versión, por ejemplo `0.10.0`.

> **Probado solo en Windows x64.** Las compilaciones para Windows arm64,
> macOS y Linux se generan automáticamente y pasan las pruebas unitarias
> en CI, pero no se han probado a mano. Si algo no arranca, por favor
> [infórmelo](https://github.com/Incoderr/DataBridge/issues).

### Windows

| Compilación | Instalador | Versión portátil |
|---|---|---|
| x64 (Intel/AMD de 64 bits) | `DataBridge-Setup-x64.exe` | `databridge-<versión>-windows-x64-portable.zip` |
| arm64 (Snapdragon y otros PC ARM) | `DataBridge-Setup-arm64.exe` | `databridge-<versión>-windows-arm64-portable.zip` |

El instalador instala el programa para el usuario actual sin permisos de
administrador, crea un acceso directo en el menú Inicio y un
desinstalador, y admite actualizaciones desde la aplicación. La versión
portátil es un único ejecutable sin instalación. Los instaladores
incluyen archivos `.sha256` con la suma de comprobación. Los archivos no
tienen firma digital: SmartScreen puede pedir que confirme la ejecución.

### macOS

| Compilación | Archivo | Nota |
|---|---|---|
| Aplicación, universal (Apple silicon + Intel) | `databridge-<versión>-macos-universal.dmg` | Sin firma de Apple ni notarización |

Requiere macOS 11 o posterior. En el primer inicio, abra la aplicación
con clic derecho → «Abrir» o permítala en «Ajustes del Sistema» →
«Privacidad y seguridad».

### Linux

| Formato | x86_64 | aarch64 (ARM64) | Nota |
|---|---|---|---|
| AppImage | `databridge-<versión>-linux-x86_64.AppImage` | `databridge-<versión>-linux-aarch64.AppImage` | Funciona en cualquier sitio: `chmod +x` y ejecutar |
| Debian / Ubuntu | `databridge-<versión>-linux-x86_64.deb` | `databridge-<versión>-linux-aarch64.deb` | `sudo apt install ./<archivo>` |
| Fedora / RHEL / openSUSE | `databridge-<versión>-linux-x86_64.rpm` | `databridge-<versión>-linux-aarch64.rpm` | `sudo dnf install ./<archivo>` |
| Archivo comprimido | `databridge-<versión>-linux-x86_64.tar.gz` | `databridge-<versión>-linux-aarch64.tar.gz` | Descomprimir en cualquier lugar |

Compilado en Ubuntu 22.04; requiere glibc 2.35 o posterior. Necesita un
controlador gráfico con Vulkan y X11 o Wayland.

Las sumas de comprobación de todos los archivos están en
`SHA256SUMS.txt` en la versión.

## Compilar desde el código fuente

Requiere un [Rust](https://rustup.rs/) estable reciente (edición 2024).

```sh
git clone https://github.com/Incoderr/DataBridge.git
cd DataBridge
cargo run --release
