import type { Strings } from ".";

export default {
    meta: {
        title: "DataBridge: un cliente nativo para 26 bases de datos",
        description:
            "Explore, edite, consulte y represente en gráficos PostgreSQL, MySQL, MongoDB, Redis, ClickHouse y otras 21 bases de datos en una sola aplicación nativa de escritorio.",
    },
    skip: "Ir al contenido",
    language: "Idioma",
    nav: { main: "Navegación principal", databases: "Bases de datos", editor: "Editor", assistant: "Asistente", faq: "Preguntas" },
    hero: {
        title: "Todas sus bases de datos en una ventana nativa",
        text: "Explore, edite, consulte y cree gráficos en 26 bases de datos, de PostgreSQL y MySQL a Redis y ClickHouse. Escrito en Rust, dibujado en la GPU.",
        otherPlatforms: "macOS y Linux",
    },
    downloadWindows: "Descargar para Windows",
    app: {
        alt: "DataBridge con la tabla users de una base de datos PostgreSQL",
        search: "Buscar",
        range: "1-50 de 24,812",
        page: "Página 1 / 497",
        run: "Ejecutar",
        rows: "12 filas · 24 ms",
        table: "Tabla",
        chart: "Gráfico",
        executed: "Ejecutado",
        needsConfirm: "Requiere confirmación",
    },
    databases: { title: "26 bases de datos.", title2: "El mismo árbol, tabla y editor." },
    editor: {
        title: "Pregunte en SQL, vea un gráfico",
        text: [
            "El autocompletado conoce su esquema y completa los nombres de tablas y columnas. Ejecute la sentencia bajo el cursor y cambie el resultado de tabla a gráfico.",
            "Las consultas largas se pueden detener y, si el controlador lo admite, el servidor también deja de procesarlas.",
        ],
    },
    diagram: {
        title: "Vea cómo se relacionan las tablas",
        text: "Las claves foráneas se convierten en un diagrama que puede mover, ampliar y reorganizar. Elija una tabla y se iluminará todo lo que toca.",
    },
    assistant: {
        title: "Un asistente que espera antes de borrar",
        text: [
            "Deje que escriba el SQL y ejecútelo usted, o cambie a Auto para que ejecute sus propias consultas y lea los resultados.",
            "DROP, TRUNCATE y cualquier UPDATE o DELETE sin WHERE siempre esperan su confirmación.",
        ],
        question: "Vacía la tabla sessions",
        answer: "Primero conté las filas. TRUNCATE elimina las 9221 y cierra la sesión de todos, así que le toca a usted ejecutarlo.",
    },
    statement: {
        lead: "Sin cuenta. Sin telemetría.",
        rest: "Las contraseñas se quedan en el llavero del sistema y las consultas van de su equipo a su servidor.",
    },
    more: {
        title: "También incluye",
        items: [
            { title: "Túneles SSH", text: "Llegue a un servidor privado con contraseña o clave." },
            { title: "Edición en la tabla", text: "Inserte, modifique y elimine filas o documentos sin salir de ella." },
            { title: "Exportación a CSV", text: "Siga el progreso y cancele cuando tenga suficiente." },
            { title: "Sus atajos", text: "Parta de los de DataGrip y DBeaver o VS Code y reasígnelos." },
            { title: "Redis Pub/Sub", text: "Suscríbase a canales y patrones y publique desde la misma pestaña." },
            { title: "Ocho idiomas", text: "La interfaz sigue el idioma del sistema." },
        ],
    },
    faq: {
        title: "Preguntas frecuentes",
        items: [
            { q: "¿Es gratis?", a: "Sí. Todas las versiones se descargan gratis desde GitHub y la aplicación nunca pide una cuenta." },
            {
                q: "¿Funciona en macOS y Linux?",
                a: "Cada versión se publica para ambos y pasa las pruebas unitarias. Solo Windows x64 se prueba a mano, así que avísenos si algo falla.",
            },
            {
                q: "¿Por qué Windows muestra un aviso la primera vez?",
                a: "El instalador aún no tiene firma digital, por eso SmartScreen pide confirmación. Junto a cada instalador hay una suma de verificación SHA256.",
            },
            { q: "¿Dónde se guardan mis contraseñas?", a: "En el llavero de su sistema operativo. Nunca se escriben en un archivo de configuración." },
            {
                q: "¿Qué modelos de IA puedo usar?",
                a: "Cualquier servidor compatible con el protocolo de OpenAI: OpenAI, OpenRouter, Groq o uno local como Ollama, LM Studio y llama.cpp.",
            },
            {
                q: "¿Qué ve el modelo de IA?",
                a: "Los nombres de tablas y columnas y sus tipos. Cuando se ejecuta una consulta en el chat, el modelo también lee hasta 20 filas del resultado. Con un modelo local, todo eso se queda en su equipo.",
            },
        ],
    },
    download: {
        title: "Conéctelo a su base de datos",
        text: "Pegue una cadena de conexión y empiece a leer.",
        arch: { mac: "Apple silicon e Intel", linux: "x86_64 y aarch64" },
        files: { windows: "Instalador, zip portátil", mac: "dmg, macOS 11 o posterior", linux: "AppImage, deb, rpm, tar.gz" },
    },
    footer: { label: "Pie de página", source: "Código fuente", releases: "Versiones", issue: "Informar de un problema" },
} satisfies Strings;
