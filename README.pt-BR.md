<div align="center">

<img src="assets/logo.svg" alt="DataBridge" width="96" height="96">

# DataBridge

**Um cliente nativo de bancos de dados.**

Navegador de esquemas, edição de dados, editor SQL e assistente de IA em um
só aplicativo. Suporte a 26 bancos de dados. Escrito em Rust.

[![Última versão](https://img.shields.io/github/v/release/Incoderr/DataBridge?label=versão&color=3E8BFF)](https://github.com/Incoderr/DataBridge/releases/latest)
[![Build Windows](https://img.shields.io/github/actions/workflow/status/Incoderr/DataBridge/windows.yml?label=build)](https://github.com/Incoderr/DataBridge/actions/workflows/windows.yml)
![Plataformas](https://img.shields.io/badge/plataformas-Windows%20%7C%20macOS%20%7C%20Linux-555)
![Rust](https://img.shields.io/badge/escrito%20em-Rust-B7410E)

[Baixar](https://github.com/Incoderr/DataBridge/releases/latest) ·
[Recursos](#recursos) ·
[Bancos de dados suportados](#bancos-de-dados-suportados) ·
[Compilar a partir do código-fonte](#compilar-a-partir-do-código-fonte) ·
[Relatar um problema](https://github.com/Incoderr/DataBridge/issues)

[English](README.md) · [Русский](README.ru.md) · [Deutsch](README.de.md) ·
[Español](README.es.md) · [Français](README.fr.md) ·
**Português (Brasil)** · [简体中文](README.zh-CN.md) ·
[日本語](README.ja.md)

</div>

---

## Visão geral

DataBridge é um aplicativo desktop nativo para administrar bancos de dados
e trabalhar com dados. É construído sobre o [GPUI](https://www.gpui.rs/), o
framework de interface acelerado por GPU do editor Zed: abre na hora e
continua fluido em tabelas grandes.

Uma única interface para bancos relacionais, analíticos e de documentos: a
mesma árvore de esquemas, a mesma grade de registros e o mesmo editor SQL.
Os segredos ficam na sua máquina; sem telemetria e sem contas. O assistente
de IA funciona com qualquer servidor compatível com OpenAI, inclusive
modelos locais.

## Recursos

### Explorar o banco

- Árvore de esquemas: tabelas, views, funções, colunas; busca e contagem de
  linhas. A árvore é virtualizada, então esquemas com milhares de objetos
  continuam rápidos.
- Diagrama de relacionamentos: chaves estrangeiras em uma tela interativa
  com layout automático, destaque das ligações, movimentação e zoom.
- No MongoDB, os campos das coleções são inferidos dos documentos quando não
  há esquema.
- No Redis, as chaves são agrupadas em tabelas por prefixo (`user:*`) com
  tipo, TTL, tamanho e valor; uma aba Pub/Sub assina canais e padrões e
  publica mensagens.

### Trabalhar com dados

- Grade de registros com carregamento paginado, ordenação, filtros e
  destaque de tipos.
- Edição na grade: inserir, alterar e excluir linhas e documentos.
- Exportação para CSV com indicador de progresso e cancelamento.

### Editor SQL

- Realce de sintaxe, autocompletar pelo esquema, sugestões do próximo passo.
- Executa a seleção ou a instrução sob o cursor. Consultas longas podem ser
  interrompidas; quando o driver permite, a consulta é cancelada no
  servidor.
- Gráficos a partir dos resultados (barras, linhas, áreas, pizza) com
  escolha automática de eixos e agregação.
- Comandos de linha no estilo de IDE. Dois conjuntos de atalhos (DataGrip /
  DBeaver e VS Code). Personalização em `keymap.json`.

### Assistente de IA

- Chat lateral com qualquer servidor compatível com OpenAI: OpenAI,
  OpenRouter, Groq, Ollama, LM Studio, vLLM, llama.cpp e outros.
- O modelo recebe apenas nomes e tipos dos objetos do esquema; os dados não
  são enviados.
- Modo manual: o SQL sugerido roda quando você clica em "Executar". Modo
  automático: o assistente executa as próprias consultas e continua a partir
  dos resultados. Instruções perigosas (`DROP`, `TRUNCATE`,
  `UPDATE`/`DELETE` sem `WHERE`) sempre pedem confirmação.

### Conexões

- Campos separados ou string de conexão (URL).
- Túneis SSH com autenticação por senha ou chave.
- SQLite: arraste um arquivo para a janela, abra um banco existente ou crie
  um novo.
- Histórico de conexões; as senhas ficam no cofre de credenciais do sistema.

### Personalização

- Temas escuro e claro, cores da interface personalizáveis.
- Escala da interface e tamanho de fonte próprio para o editor SQL.
- Localização em 8 idiomas: inglês, russo, alemão, espanhol, francês,
  português (Brasil), chinês (simplificado), japonês. O idioma padrão
  segue o do sistema.
- Atualizações integradas: verifica as versões no GitHub, confere o checksum
  do instalador e instala automaticamente.

## Bancos de dados suportados

| Engine | Produtos |
|---|---|
| **PostgreSQL** | PostgreSQL, CockroachDB, YugabyteDB, TimescaleDB, Neon, Supabase |
| **MySQL** | MySQL, MariaDB, TiDB, PlanetScale, SingleStore, StarRocks, Apache Doris, OceanBase |
| **SQLite** | SQLite |
| **MongoDB** | MongoDB, FerretDB, Amazon DocumentDB, Azure Cosmos DB (API do MongoDB) |
| **ClickHouse** | ClickHouse (interface HTTP) |
| **Redis** | Redis, Valkey, KeyDB, Dragonfly (servidor único, Cluster, Sentinel) |
| **Cassandra** | Apache Cassandra, ScyllaDB (protocolo nativo CQL) |

Os produtos compatíveis usam o driver da sua engine, que considera as
particularidades de cada um: esquemas do sistema, catálogos, cancelamento de
consultas, estimativa de linhas.

## Instalação

Todos os arquivos estão na [versão mais recente](https://github.com/Incoderr/DataBridge/releases/latest).
`<versão>` é o número da versão, por exemplo `0.10.0`.

> **Testado apenas no Windows x64.** Os builds para Windows arm64, macOS e
> Linux são gerados automaticamente e passam nos testes unitários no CI,
> mas não foram testados manualmente. Se algo não iniciar, por favor
> [relate](https://github.com/Incoderr/DataBridge/issues).

### Windows

| Build | Instalador | Versão portátil |
|---|---|---|
| x64 (Intel/AMD de 64 bits) | `DataBridge-Setup-x64.exe` | `databridge-<versão>-windows-x64-portable.zip` |
| arm64 (Snapdragon e outros PCs ARM) | `DataBridge-Setup-arm64.exe` | `databridge-<versão>-windows-arm64-portable.zip` |

O instalador instala o programa para o usuário atual sem permissões de
administrador, cria um atalho no menu Iniciar e um desinstalador, e
permite atualizar pelo aplicativo. A versão portátil é um único
executável, sem instalação. Os instaladores vêm com arquivos `.sha256`
com o checksum. Os arquivos não têm assinatura digital: o SmartScreen
pode pedir para confirmar a execução.

### macOS

| Build | Arquivo | Observação |
|---|---|---|
| Aplicativo, universal (Apple silicon + Intel) | `databridge-<versão>-macos-universal.dmg` | Sem assinatura da Apple e sem notarização |

Requer macOS 11 ou posterior. Na primeira execução, abra o aplicativo
com clique direito → "Abrir" ou permita-o em "Ajustes do Sistema" →
"Privacidade e Segurança".

### Linux

| Formato | x86_64 | aarch64 (ARM64) | Observação |
|---|---|---|---|
| AppImage | `databridge-<versão>-linux-x86_64.AppImage` | `databridge-<versão>-linux-aarch64.AppImage` | Roda em qualquer lugar: `chmod +x` e executar |
| Debian / Ubuntu | `databridge-<versão>-linux-x86_64.deb` | `databridge-<versão>-linux-aarch64.deb` | `sudo apt install ./<arquivo>` |
| Fedora / RHEL / openSUSE | `databridge-<versão>-linux-x86_64.rpm` | `databridge-<versão>-linux-aarch64.rpm` | `sudo dnf install ./<arquivo>` |
| Arquivo compactado | `databridge-<versão>-linux-x86_64.tar.gz` | `databridge-<versão>-linux-aarch64.tar.gz` | Descompactar em qualquer lugar |

Compilado no Ubuntu 22.04; requer glibc 2.35 ou posterior. Precisa de um
driver de vídeo com Vulkan e X11 ou Wayland.

Os checksums de todos os arquivos estão em `SHA256SUMS.txt` na versão.

## Compilar a partir do código-fonte

Requer um [Rust](https://rustup.rs/) estável recente (edição 2024).

```sh
git clone https://github.com/Incoderr/DataBridge.git
cd DataBridge
cargo run --release
