import type { Strings } from ".";

export default {
    meta: {
        title: "DataBridge: um cliente nativo para 26 bancos de dados",
        description:
            "Navegue, edite, consulte e crie gráficos com PostgreSQL, MySQL, MongoDB, Redis, ClickHouse e outros 21 bancos de dados em um só aplicativo nativo.",
    },
    skip: "Ir para o conteúdo",
    language: "Idioma",
    nav: { main: "Navegação principal", databases: "Bancos de dados", editor: "Editor", assistant: "Assistente", faq: "Perguntas" },
    hero: {
        title: "Todos os seus bancos de dados em uma janela nativa",
        text: "Navegue, edite, consulte e crie gráficos em 26 bancos de dados, de PostgreSQL e MySQL a Redis e ClickHouse. Escrito em Rust, desenhado na GPU.",
        otherPlatforms: "macOS e Linux",
    },
    downloadWindows: "Baixar para Windows",
    app: {
        alt: "DataBridge mostrando a tabela users de um banco PostgreSQL",
        search: "Pesquisar",
        range: "1-50 de 24,812",
        page: "Página 1 / 497",
        run: "Executar",
        rows: "12 linhas · 24 ms",
        table: "Tabela",
        chart: "Gráfico",
        executed: "Executado",
        needsConfirm: "Requer confirmação",
    },
    databases: { title: "26 bancos de dados.", title2: "A mesma árvore, tabela e editor." },
    editor: {
        title: "Pergunte em SQL, veja em um gráfico",
        text: [
            "O autocompletar conhece o seu esquema e completa os nomes de tabelas e colunas. Execute a instrução sob o cursor e troque o resultado de tabela para gráfico.",
            "Uma consulta longa pode ser interrompida e, quando o driver permite, o servidor também para de processá-la.",
        ],
    },
    diagram: {
        title: "Veja como as tabelas se conectam",
        text: "As chaves estrangeiras viram um diagrama que você pode mover, ampliar e reorganizar. Escolha uma tabela para destacar tudo o que ela toca.",
    },
    assistant: {
        title: "Um assistente que espera antes de apagar",
        text: [
            "Deixe que ele escreva o SQL para você executar, ou mude para Auto e ele roda as próprias consultas e lê os resultados.",
            "DROP, TRUNCATE e qualquer UPDATE ou DELETE sem WHERE sempre esperam a sua confirmação.",
        ],
        question: "Esvazie a tabela sessions",
        answer: "Primeiro contei as linhas. O TRUNCATE remove todas as 9.221 e desconecta todo mundo, então quem deve executar é você.",
    },
    statement: {
        lead: "Sem conta. Sem telemetria.",
        rest: "As senhas ficam no cofre de credenciais do sistema, e as consultas vão da sua máquina para o seu servidor.",
    },
    more: {
        title: "Também incluído",
        items: [
            { title: "Túneis SSH", text: "Acesse um servidor privado com senha ou chave." },
            { title: "Edição na tabela", text: "Insira, altere e exclua linhas ou documentos no próprio lugar." },
            { title: "Exportação para CSV", text: "Acompanhe o progresso e cancele quando for suficiente." },
            { title: "Seus atalhos", text: "Comece com os do DataGrip e DBeaver ou do VS Code e personalize." },
            { title: "Redis Pub/Sub", text: "Assine canais e padrões e publique na mesma aba." },
            { title: "Oito idiomas", text: "A interface segue o idioma do sistema." },
        ],
    },
    faq: {
        title: "Perguntas frequentes",
        items: [
            { q: "É gratuito?", a: "Sim. Todas as versões podem ser baixadas de graça no GitHub, e o aplicativo nunca pede uma conta." },
            {
                q: "Funciona no macOS e no Linux?",
                a: "Cada versão sai para os dois e passa nos testes unitários. Só o Windows x64 é testado manualmente, então avise se algo não funcionar.",
            },
            {
                q: "Por que o Windows mostra um aviso na primeira vez?",
                a: "O instalador ainda não tem assinatura digital, por isso o SmartScreen pede confirmação. Ao lado de cada instalador há um checksum SHA256.",
            },
            { q: "Onde ficam as minhas senhas?", a: "No cofre de credenciais do seu sistema operacional. Elas nunca são gravadas em um arquivo de configurações." },
            {
                q: "Quais modelos de IA posso usar?",
                a: "Qualquer servidor compatível com o protocolo da OpenAI: OpenAI, OpenRouter, Groq ou um local, como Ollama, LM Studio e llama.cpp.",
            },
            {
                q: "O que o modelo de IA vê?",
                a: "Nomes de tabelas, nomes e tipos de colunas. Quando uma consulta é executada no chat, o modelo também lê até 20 linhas do resultado. Com um modelo local, tudo isso fica na sua máquina.",
            },
        ],
    },
    download: {
        title: "Conecte ao seu banco de dados",
        text: "Cole uma string de conexão e comece a ler.",
        arch: { mac: "Apple silicon e Intel", linux: "x86_64 e aarch64" },
        files: { windows: "Instalador, zip portátil", mac: "dmg, macOS 11 ou mais novo", linux: "AppImage, deb, rpm, tar.gz" },
    },
    footer: { label: "Rodapé", source: "Código-fonte", releases: "Versões", issue: "Relatar um problema" },
} satisfies Strings;
