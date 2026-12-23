import type { Strings } from ".";

export default {
    meta: {
        title: "DataBridge：一个原生客户端，连接 26 种数据库",
        description: "在一个原生桌面应用中浏览、编辑、查询 PostgreSQL、MySQL、MongoDB、Redis、ClickHouse 等 26 种数据库，并生成图表。",
    },
    skip: "跳到正文",
    language: "语言",
    nav: { main: "主导航", databases: "数据库", editor: "编辑器", assistant: "助手", faq: "常见问题" },
    hero: {
        title: "所有数据库，尽在一个原生窗口",
        text: "浏览、编辑、查询 26 种数据库并生成图表，从 PostgreSQL、MySQL 到 Redis、ClickHouse。使用 Rust 编写，由 GPU 绘制。",
        otherPlatforms: "macOS 和 Linux",
    },
    downloadWindows: "下载 Windows 版",
    app: {
        alt: "DataBridge 正在显示 PostgreSQL 数据库中的 users 表",
        search: "搜索",
        range: "1-50，共 24,812",
        page: "第 1 / 497 页",
        run: "运行",
        rows: "12 行 · 24 ms",
        table: "表格",
        chart: "图表",
        executed: "已执行",
        needsConfirm: "需要确认",
    },
    databases: { title: "26 种数据库。", title2: "同样的架构树、表格和编辑器。" },
    editor: {
        title: "用 SQL 提问，用图表回答",
        text: [
            "自动补全了解你的架构，会补全表名和列名。运行光标所在的语句，再把结果从表格切换为图表。",
            "耗时的查询可以随时停止；驱动支持时，服务器也会停止执行。",
        ],
    },
    diagram: {
        title: "看清表与表之间的关系",
        text: "外键会变成一张关系图，可以拖动、缩放和重新排列。选中一张表，与它相关的一切都会高亮。",
    },
    assistant: {
        title: "删除之前，助手会先问你",
        text: ["让它编写 SQL，由你来运行；也可以切换到“自动”模式，由它执行自己的查询并读取结果。", "DROP、TRUNCATE，以及不带 WHERE 的 UPDATE 或 DELETE，始终需要你确认。"],
        question: "清空 sessions 表",
        answer: "我先统计了行数。TRUNCATE 会删除全部 9,221 行，并让所有用户退出登录，所以这条语句需要由你来运行。",
    },
    statement: { lead: "无需账号。没有遥测。", rest: "密码保存在系统钥匙串中，查询从你的电脑直接发往你的服务器。" },
    more: {
        title: "还有这些",
        items: [
            { title: "SSH 隧道", text: "使用密码或密钥连接内网服务器。" },
            { title: "表格内编辑", text: "直接插入、修改和删除行或文档。" },
            { title: "导出 CSV", text: "查看进度，数据够用时随时取消。" },
            { title: "自定义快捷键", text: "从 DataGrip / DBeaver 或 VS Code 方案开始，再按习惯修改。" },
            { title: "Redis Pub/Sub", text: "订阅频道和模式，并在同一标签页中发布消息。" },
            { title: "八种语言", text: "界面语言跟随系统。" },
        ],
    },
    faq: {
        title: "常见问题",
        items: [
            { q: "它是免费的吗？", a: "是的。所有版本都可以从 GitHub Releases 免费下载，应用也从不要求注册账号。" },
            { q: "支持 macOS 和 Linux 吗？", a: "每次发布都会提供这两个平台的版本，并通过单元测试。只有 Windows x64 经过人工测试，如果遇到问题，请告诉我们。" },
            { q: "为什么首次启动时 Windows 会发出警告？", a: "安装程序还没有数字签名，因此 SmartScreen 会要求确认。每个安装程序旁边都附有 SHA256 校验和。" },
            { q: "我的密码保存在哪里？", a: "保存在操作系统的钥匙串中，绝不会写入设置文件。" },
            { q: "可以使用哪些 AI 模型？", a: "任何兼容 OpenAI 协议的服务器：OpenAI、OpenRouter、Groq，或 Ollama、LM Studio、llama.cpp 等本地服务器。" },
            { q: "AI 模型能看到什么？", a: "表名、列名和类型。在聊天中运行查询时，模型还会读取最多 20 行结果。使用本地模型时，这些内容都留在你的电脑上。" },
        ],
    },
    download: {
        title: "连接你的数据库",
        text: "粘贴连接字符串，即可开始查看数据。",
        arch: { mac: "Apple 芯片和 Intel", linux: "x86_64 和 aarch64" },
        files: { windows: "安装程序、便携版 zip", mac: "dmg，macOS 11 或更高版本", linux: "AppImage、deb、rpm、tar.gz" },
    },
    footer: { label: "页脚", source: "源代码", releases: "版本发布", issue: "报告问题" },
} satisfies Strings;
