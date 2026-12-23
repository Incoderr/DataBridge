export default {
    meta: {
        title: "DataBridge: one native client for 26 databases",
        description:
            "Browse, edit, query and chart PostgreSQL, MySQL, MongoDB, Redis, ClickHouse and 21 more databases in one native desktop app.",
    },
    skip: "Skip to content",
    language: "Language",
    nav: { main: "Main", databases: "Databases", editor: "Editor", assistant: "Assistant", faq: "Questions" },
    hero: {
        title: "Every database you run, in one native window",
        text: "Browse, edit, query and chart 26 databases, from PostgreSQL and MySQL to Redis and ClickHouse. Written in Rust, drawn on the GPU.",
        otherPlatforms: "macOS and Linux",
    },
    downloadWindows: "Download for Windows",
    /** Labels inside the app mock-ups: the same words as the app's own `locales/*.yml`. */
    app: {
        alt: "DataBridge showing the users table of a PostgreSQL database",
        search: "Search",
        range: "1-50 of 24,812",
        page: "Page 1 / 497",
        run: "Run",
        rows: "12 rows · 24 ms",
        table: "Table",
        chart: "Chart",
        executed: "Executed",
        needsConfirm: "Needs confirmation",
    },
    databases: { title: "26 databases.", title2: "The same tree, grid and editor." },
    editor: {
        title: "Ask in SQL, answer in a chart",
        text: [
            "Completion knows your schema, so table and column names finish themselves. Run the statement under the cursor, then flip the result from a table to a chart.",
            "A long query can be stopped, and where the driver supports it the server stops working on it too.",
        ],
    },
    diagram: {
        title: "See how the tables hold together",
        text: "Foreign keys become a diagram you can pan, zoom and rearrange. Pick a table to light up everything it touches.",
    },
    assistant: {
        title: "An assistant that waits before it deletes",
        text: [
            "Let it write SQL for you to run, or switch to Auto and it runs its own queries and reads the results.",
            "DROP, TRUNCATE, and any UPDATE or DELETE without WHERE always stop for your confirmation.",
        ],
        question: "Empty the sessions table",
        answer: "I counted the rows first. Truncating removes all 9,221 of them and signs everyone out, so this one is yours to run.",
    },
    statement: {
        lead: "No account. No telemetry.",
        rest: "Passwords stay in your system keychain, and queries go from your machine to your server.",
    },
    more: {
        title: "Also in the box",
        items: [
            { title: "SSH tunnels", text: "Reach a private server with a password or a key." },
            { title: "Editing in the grid", text: "Insert, update and delete rows or documents in place." },
            { title: "CSV export", text: "Watch the progress and cancel when you have enough." },
            { title: "Your shortcuts", text: "Start from DataGrip and DBeaver or VS Code keys, then rebind." },
            { title: "Redis Pub/Sub", text: "Subscribe to channels and patterns, publish from the same tab." },
            { title: "Eight languages", text: "The interface follows your system language." },
        ],
    },
    faq: {
        title: "Questions people ask first",
        items: [
            { q: "Is it free?", a: "Yes. Every build is a free download from GitHub releases, and the app never asks for an account." },
            {
                q: "Does it run on macOS and Linux?",
                a: "Builds for both come out with every release and pass the unit tests. Only Windows x64 is tested by hand, so please report anything that breaks.",
            },
            {
                q: "Why does Windows warn me at first launch?",
                a: "The installer is not digitally signed yet, so SmartScreen asks you to confirm. A SHA256 checksum sits next to each installer.",
            },
            { q: "Where are my passwords kept?", a: "In the keychain of your operating system. They are never written to a settings file." },
            {
                q: "Which AI models can I use?",
                a: "Any server that speaks the OpenAI protocol: OpenAI, OpenRouter, Groq, or a local one such as Ollama, LM Studio and llama.cpp.",
            },
            {
                q: "What does the AI model see?",
                a: "Table names, column names and types. When a query runs in the chat, the model also reads up to 20 rows of its result. With a local model, all of that stays on your machine.",
            },
        ],
    },
    download: {
        title: "Point it at your database",
        text: "Paste a connection string and start reading.",
        arch: { mac: "Apple silicon and Intel", linux: "x86_64 and aarch64" },
        files: { windows: "Installer, portable zip", mac: "dmg, macOS 11 or later", linux: "AppImage, deb, rpm, tar.gz" },
    },
    footer: { label: "Footer", source: "Source", releases: "Releases", issue: "Report an issue" },
};
