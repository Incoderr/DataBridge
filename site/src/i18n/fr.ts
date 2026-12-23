import type { Strings } from ".";

export default {
    meta: {
        title: "DataBridge : un client natif pour 26 bases de données",
        description:
            "Parcourez, modifiez, interrogez et visualisez PostgreSQL, MySQL, MongoDB, Redis, ClickHouse et 21 autres bases de données dans une seule application native.",
    },
    skip: "Aller au contenu",
    language: "Langue",
    nav: { main: "Navigation principale", databases: "Bases de données", editor: "Éditeur", assistant: "Assistant", faq: "Questions" },
    hero: {
        title: "Toutes vos bases de données dans une fenêtre native",
        text: "Parcourez, modifiez, interrogez et visualisez 26 bases de données, de PostgreSQL et MySQL à Redis et ClickHouse. Écrit en Rust, dessiné par le GPU.",
        otherPlatforms: "macOS et Linux",
    },
    downloadWindows: "Télécharger pour Windows",
    app: {
        alt: "DataBridge affichant la table users d’une base PostgreSQL",
        search: "Rechercher",
        range: "1-50 sur 24,812",
        page: "Page 1 / 497",
        run: "Exécuter",
        rows: "12 lignes · 24 ms",
        table: "Tableau",
        chart: "Graphique",
        executed: "Exécuté",
        needsConfirm: "Confirmation requise",
    },
    databases: { title: "26 bases de données.", title2: "Une même arborescence, une même grille, un même éditeur." },
    editor: {
        title: "Demandez en SQL, lisez un graphique",
        text: [
            "La complétion connaît votre schéma et termine les noms de tables et de colonnes. Exécutez l’instruction sous le curseur, puis passez le résultat du tableau au graphique.",
            "Une longue requête peut être arrêtée et, si le pilote le permet, le serveur cesse aussi d’y travailler.",
        ],
    },
    diagram: {
        title: "Voyez comment les tables sont liées",
        text: "Les clés étrangères deviennent un diagramme à déplacer, zoomer et réorganiser. Choisissez une table pour mettre en évidence tout ce qu’elle touche.",
    },
    assistant: {
        title: "Un assistant qui attend avant de supprimer",
        text: [
            "Laissez-le écrire le SQL que vous exécutez, ou passez en mode Auto : il lance ses propres requêtes et lit les résultats.",
            "DROP, TRUNCATE et tout UPDATE ou DELETE sans WHERE attendent toujours votre confirmation.",
        ],
        question: "Vide la table sessions",
        answer: "J’ai d’abord compté les lignes. TRUNCATE supprime les 9 221 lignes et déconnecte tout le monde : c’est donc à vous de l’exécuter.",
    },
    statement: {
        lead: "Pas de compte. Pas de télémétrie.",
        rest: "Les mots de passe restent dans le trousseau du système, et les requêtes vont de votre machine à votre serveur.",
    },
    more: {
        title: "Et aussi",
        items: [
            { title: "Tunnels SSH", text: "Accédez à un serveur privé avec un mot de passe ou une clé." },
            { title: "Édition dans la grille", text: "Ajoutez, modifiez et supprimez lignes ou documents sur place." },
            { title: "Export CSV", text: "Suivez la progression et annulez quand vous en avez assez." },
            { title: "Vos raccourcis", text: "Partez de ceux de DataGrip et DBeaver ou de VS Code, puis adaptez-les." },
            { title: "Redis Pub/Sub", text: "Abonnez-vous aux canaux et aux motifs, publiez depuis le même onglet." },
            { title: "Huit langues", text: "L’interface suit la langue de votre système." },
        ],
    },
    faq: {
        title: "Questions fréquentes",
        items: [
            { q: "Est-ce gratuit ?", a: "Oui. Toutes les versions se téléchargent gratuitement sur GitHub, et l’application ne demande jamais de compte." },
            {
                q: "Fonctionne-t-il sous macOS et Linux ?",
                a: "Chaque version est publiée pour les deux et passe les tests unitaires. Seul Windows x64 est testé à la main : merci de signaler tout problème.",
            },
            {
                q: "Pourquoi Windows m’avertit-il au premier lancement ?",
                a: "Le programme d’installation n’est pas encore signé numériquement, SmartScreen demande donc une confirmation. Une somme de contrôle SHA256 accompagne chaque programme d’installation.",
            },
            { q: "Où sont conservés mes mots de passe ?", a: "Dans le trousseau de votre système d’exploitation. Ils ne sont jamais écrits dans un fichier de configuration." },
            {
                q: "Quels modèles d’IA puis-je utiliser ?",
                a: "Tout serveur compatible avec le protocole OpenAI : OpenAI, OpenRouter, Groq, ou un serveur local comme Ollama, LM Studio et llama.cpp.",
            },
            {
                q: "Que voit le modèle d’IA ?",
                a: "Les noms des tables, les noms et les types des colonnes. Quand une requête s’exécute dans le chat, le modèle lit aussi jusqu’à 20 lignes du résultat. Avec un modèle local, tout cela reste sur votre machine.",
            },
        ],
    },
    download: {
        title: "Ouvrez votre base de données",
        text: "Collez une chaîne de connexion et commencez à lire.",
        arch: { mac: "Apple silicon et Intel", linux: "x86_64 et aarch64" },
        files: { windows: "Installateur, zip portable", mac: "dmg, macOS 11 ou plus", linux: "AppImage, deb, rpm, tar.gz" },
    },
    footer: { label: "Pied de page", source: "Code source", releases: "Versions", issue: "Signaler un problème" },
} satisfies Strings;
