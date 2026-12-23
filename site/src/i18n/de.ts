import type { Strings } from ".";

export default {
    meta: {
        title: "DataBridge: ein nativer Client für 26 Datenbanken",
        description:
            "PostgreSQL, MySQL, MongoDB, Redis, ClickHouse und 21 weitere Datenbanken in einer nativen Desktop-App durchsuchen, bearbeiten, abfragen und als Diagramm darstellen.",
    },
    skip: "Zum Inhalt springen",
    language: "Sprache",
    nav: { main: "Hauptnavigation", databases: "Datenbanken", editor: "Editor", assistant: "Assistent", faq: "Fragen" },
    hero: {
        title: "Alle Ihre Datenbanken in einem nativen Fenster",
        text: "Daten ansehen, bearbeiten, abfragen und als Diagramm zeigen: 26 Datenbanken, von PostgreSQL und MySQL bis Redis und ClickHouse. In Rust geschrieben, auf der GPU gezeichnet.",
        otherPlatforms: "macOS und Linux",
    },
    downloadWindows: "Für Windows herunterladen",
    app: {
        alt: "DataBridge mit der Tabelle users einer PostgreSQL-Datenbank",
        search: "Suchen",
        range: "1-50 von 24,812",
        page: "Seite 1 / 497",
        run: "Ausführen",
        rows: "12 Zeilen · 24 ms",
        table: "Tabelle",
        chart: "Diagramm",
        executed: "Ausgeführt",
        needsConfirm: "Bestätigung nötig",
    },
    databases: { title: "26 Datenbanken.", title2: "Ein Schemabaum, eine Tabelle, ein Editor." },
    editor: {
        title: "In SQL fragen, als Diagramm sehen",
        text: [
            "Die Vervollständigung kennt Ihr Schema und ergänzt Tabellen- und Spaltennamen. Führen Sie die Anweisung unter dem Cursor aus und schalten Sie das Ergebnis von der Tabelle zum Diagramm um.",
            "Lange Abfragen lassen sich abbrechen. Wenn der Treiber es unterstützt, hört auch der Server damit auf.",
        ],
    },
    diagram: {
        title: "Sehen, wie die Tabellen zusammenhängen",
        text: "Aus Fremdschlüsseln wird ein Diagramm, das Sie verschieben, zoomen und umordnen können. Wählen Sie eine Tabelle, und alle ihre Beziehungen leuchten auf.",
    },
    assistant: {
        title: "Ein Assistent, der vor dem Löschen fragt",
        text: [
            "Er schreibt SQL, und Sie führen es aus. Im Modus „Auto“ führt er seine Abfragen selbst aus und liest die Ergebnisse.",
            "DROP, TRUNCATE sowie jedes UPDATE oder DELETE ohne WHERE warten immer auf Ihre Bestätigung.",
        ],
        question: "Leere die Tabelle sessions",
        answer: "Ich habe zuerst die Zeilen gezählt. TRUNCATE entfernt alle 9.221 und meldet alle Benutzer ab. Deshalb müssen Sie es selbst ausführen.",
    },
    statement: {
        lead: "Kein Konto. Keine Telemetrie.",
        rest: "Passwörter bleiben im Schlüsselbund Ihres Systems, und Abfragen gehen von Ihrem Rechner direkt an Ihren Server.",
    },
    more: {
        title: "Auch dabei",
        items: [
            { title: "SSH-Tunnel", text: "Erreichen Sie private Server mit Passwort oder Schlüssel." },
            { title: "Bearbeiten in der Tabelle", text: "Zeilen und Dokumente direkt einfügen, ändern und löschen." },
            { title: "CSV-Export", text: "Fortschritt verfolgen und abbrechen, sobald es reicht." },
            { title: "Eigene Tastenkürzel", text: "Mit der Belegung von DataGrip und DBeaver oder VS Code starten und dann anpassen." },
            { title: "Redis Pub/Sub", text: "Kanäle und Muster abonnieren und im selben Tab veröffentlichen." },
            { title: "Acht Sprachen", text: "Die Oberfläche folgt Ihrer Systemsprache." },
        ],
    },
    faq: {
        title: "Häufige Fragen",
        items: [
            { q: "Ist es kostenlos?", a: "Ja. Alle Builds stehen kostenlos in den GitHub-Releases, und die App verlangt nie ein Konto." },
            {
                q: "Läuft es unter macOS und Linux?",
                a: "Builds für beide erscheinen mit jedem Release und bestehen die Unit-Tests. Von Hand getestet wird nur Windows x64. Bitte melden Sie, wenn etwas nicht funktioniert.",
            },
            {
                q: "Warum warnt Windows beim ersten Start?",
                a: "Das Installationsprogramm ist noch nicht digital signiert, deshalb bittet SmartScreen um Bestätigung. Neben jedem Installationsprogramm liegt eine SHA256-Prüfsumme.",
            },
            { q: "Wo werden meine Passwörter gespeichert?", a: "Im Schlüsselbund Ihres Betriebssystems. Sie werden nie in eine Einstellungsdatei geschrieben." },
            {
                q: "Welche KI-Modelle kann ich verwenden?",
                a: "Jeden Server, der das OpenAI-Protokoll spricht: OpenAI, OpenRouter, Groq oder einen lokalen wie Ollama, LM Studio und llama.cpp.",
            },
            {
                q: "Was sieht das KI-Modell?",
                a: "Tabellennamen, Spaltennamen und Typen. Wird eine Abfrage im Chat ausgeführt, liest das Modell auch bis zu 20 Zeilen des Ergebnisses. Mit einem lokalen Modell bleibt alles auf Ihrem Rechner.",
            },
        ],
    },
    download: {
        title: "Verbinden Sie Ihre Datenbank",
        text: "Verbindungs-URL einfügen und loslegen.",
        arch: { mac: "Apple silicon und Intel", linux: "x86_64 und aarch64" },
        files: { windows: "Installer, portables Zip", mac: "dmg, ab macOS 11", linux: "AppImage, deb, rpm, tar.gz" },
    },
    footer: { label: "Fußzeile", source: "Quellcode", releases: "Releases", issue: "Problem melden" },
} satisfies Strings;
