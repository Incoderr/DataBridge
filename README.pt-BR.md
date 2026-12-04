<div align="center">

<img src="assets/logo.svg" alt="DataBridge" width="96" height="96">

# DataBridge

**Um cliente nativo de bancos de dados.**

Navegador de esquemas, edição de dados, editor SQL e assistente de IA em um
só aplicativo. Suporte a 20 bancos de dados. Escrito em Rust.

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

Os produtos compatíveis usam o driver da sua engine, que considera as
particularidades de cada um: esquemas do sistema, catálogos, cancelamento de
consultas, estimativa de linhas. Redis e Cassandra / ScyllaDB estão nos
[planos](#planos).

## Instalação

### Windows

Arquivos da [versão mais recente](https://github.com/Incoderr/DataBridge/releases/latest):

| Arquivo | Descrição |
|---|---|
| `DataBridge-Setup-x64.exe` | **Recomendado.** Instalador para o usuário atual, sem permissões de administrador. Cria um atalho no menu Iniciar e um desinstalador, e permite atualizar pelo aplicativo. |
| `databridge-<versão>-windows-x64.zip` | Versão portátil: um único executável, sem instalação. |

O instalador vem com um arquivo `.sha256` com o checksum.

### macOS e Linux

Ainda não há builds prontos. Compile e execute a partir do código-fonte
(veja abaixo).

## Compilar a partir do código-fonte

Requer um [Rust](https://rustup.rs/) estável recente (edição 2024).

```sh
git clone https://github.com/Incoderr/DataBridge.git
cd DataBridge
cargo run --release
