<div align="center">

<img src="assets/logo.svg" alt="DataBridge" width="96" height="96">

# DataBridge

**Un client natif pour les bases de données.**

Explorateur de schémas, édition des données, éditeur SQL et assistant IA
dans une seule application. 20 bases de données prises en charge. Écrit en
Rust.

[![Dernière version](https://img.shields.io/github/v/release/Incoderr/DataBridge?label=version&color=3E8BFF)](https://github.com/Incoderr/DataBridge/releases/latest)
[![Build Windows](https://img.shields.io/github/actions/workflow/status/Incoderr/DataBridge/windows.yml?label=build)](https://github.com/Incoderr/DataBridge/actions/workflows/windows.yml)
![Plateformes](https://img.shields.io/badge/plateformes-Windows%20%7C%20macOS%20%7C%20Linux-555)
![Rust](https://img.shields.io/badge/écrit%20en-Rust-B7410E)

[Télécharger](https://github.com/Incoderr/DataBridge/releases/latest) ·
[Fonctionnalités](#fonctionnalités) ·
[Bases de données prises en charge](#bases-de-données-prises-en-charge) ·
[Compiler depuis les sources](#compiler-depuis-les-sources) ·
[Signaler un problème](https://github.com/Incoderr/DataBridge/issues)

[English](README.md) · [Русский](README.ru.md) · [Deutsch](README.de.md) ·
[Español](README.es.md) · **Français** ·
[Português (Brasil)](README.pt-BR.md) · [简体中文](README.zh-CN.md) ·
[日本語](README.ja.md)

</div>

---

## Présentation

DataBridge est une application de bureau native pour administrer des bases
de données et travailler avec les données. Elle repose sur
[GPUI](https://www.gpui.rs/), le framework d’interface accéléré par GPU de
l’éditeur Zed : elle démarre instantanément et reste fluide sur les grandes
tables.

Une seule interface pour les bases relationnelles, analytiques et
documentaires : le même arbre de schémas, la même grille d’enregistrements,
le même éditeur SQL. Les secrets restent sur votre machine ; ni télémétrie,
ni compte. L’assistant IA fonctionne avec tout serveur compatible OpenAI, y
compris les modèles locaux.

## Fonctionnalités

### Explorer une base

- Arbre des schémas : tables, vues, fonctions, colonnes ; recherche et
  nombre de lignes. L’arbre est virtualisé : les schémas de milliers
  d’objets restent rapides.
- Diagramme des relations : clés étrangères sur un canevas interactif avec
  disposition automatique, mise en évidence des liens, déplacement et zoom.
- Pour MongoDB, les champs des collections sont déduits des documents en
  l’absence de schéma.

### Travailler avec les données

- Grille d’enregistrements avec chargement par pages, tri, filtres et
  coloration des types.
- Édition dans la grille : insertion, modification et suppression de lignes
  et de documents.
- Export CSV avec indicateur de progression et annulation.

### Éditeur SQL

- Coloration syntaxique, complétion d’après le schéma, suggestions de
  l’étape suivante.
- Exécute la sélection ou l’instruction sous le curseur. Les requêtes
  longues peuvent être arrêtées ; si le pilote le permet, la requête est
  annulée sur le serveur.
- Graphiques à partir des résultats (barres, lignes, aires, secteurs) avec
  choix automatique des axes et agrégation.
- Commandes de ligne façon IDE. Deux jeux de raccourcis (DataGrip / DBeaver
  et VS Code). Personnalisation dans `keymap.json`.

### Assistant IA

- Chat latéral avec tout serveur compatible OpenAI : OpenAI, OpenRouter,
  Groq, Ollama, LM Studio, vLLM, llama.cpp et d’autres.
- Le modèle ne reçoit que les noms et types des objets du schéma ; aucune
  donnée n’est envoyée.
- Mode manuel : le SQL proposé s’exécute quand vous cliquez sur
  « Exécuter ». Mode automatique : l’assistant exécute ses propres requêtes
  et poursuit selon les résultats. Les instructions dangereuses (`DROP`,
  `TRUNCATE`, `UPDATE`/`DELETE` sans `WHERE`) demandent toujours une
  confirmation.

### Connexions

- Saisie champ par champ ou par chaîne de connexion (URL).
- Tunnels SSH avec authentification par mot de passe ou par clé.
- SQLite : glissez un fichier dans la fenêtre, ouvrez une base existante ou
  créez-en une nouvelle.
- Historique des connexions ; les mots de passe sont conservés dans le
  trousseau du système.

### Personnalisation

- Thèmes sombre et clair, couleurs de l’interface personnalisables.
- Échelle de l’interface et taille de police distincte pour l’éditeur SQL.
- Localisation en 8 langues : anglais, russe, allemand, espagnol,
  français, portugais (Brésil), chinois (simplifié), japonais. La langue
  par défaut est celle du système.
- Mises à jour intégrées : vérification des versions sur GitHub, contrôle de
  la somme de l’installateur, installation automatique.

## Bases de données prises en charge

| Moteur | Produits |
|---|---|
| **PostgreSQL** | PostgreSQL, CockroachDB, YugabyteDB, TimescaleDB, Neon, Supabase |
| **MySQL** | MySQL, MariaDB, TiDB, PlanetScale, SingleStore, StarRocks, Apache Doris, OceanBase |
| **SQLite** | SQLite |
| **MongoDB** | MongoDB, FerretDB, Amazon DocumentDB, Azure Cosmos DB (API MongoDB) |
| **ClickHouse** | ClickHouse (interface HTTP) |

Les produits compatibles passent par le pilote de leur moteur, qui tient
compte de leurs particularités : schémas système, catalogues, annulation des
requêtes, estimation du nombre de lignes. Redis et Cassandra / ScyllaDB sont
[prévus](#feuille-de-route).

## Installation

### Windows

Fichiers de la [dernière version](https://github.com/Incoderr/DataBridge/releases/latest) :

| Fichier | Description |
|---|---|
| `DataBridge-Setup-x64.exe` | **Recommandé.** Installateur pour l’utilisateur courant, sans droits administrateur. Crée un raccourci dans le menu Démarrer et un programme de désinstallation, prend en charge les mises à jour depuis l’application. |
| `databridge-<version>-windows-x64.zip` | Version portable : un seul exécutable, sans installation. |

L’installateur est accompagné d’un fichier `.sha256` avec sa somme de
contrôle.

### macOS et Linux

Pas encore de binaires prêts à l’emploi. Compilez et lancez depuis les
sources (voir ci-dessous).

## Compiler depuis les sources

Nécessite un [Rust](https://rustup.rs/) stable récent (édition 2024).

```sh
git clone https://github.com/Incoderr/DataBridge.git
cd DataBridge
cargo run --release
