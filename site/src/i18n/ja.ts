import type { Strings } from ".";

export default {
    meta: {
        title: "DataBridge：26 種類のデータベースに対応するネイティブクライアント",
        description:
            "PostgreSQL、MySQL、MongoDB、Redis、ClickHouse など 26 種類のデータベースを、ひとつのネイティブアプリで閲覧、編集、クエリ、グラフ化できます。",
    },
    skip: "本文へ移動",
    language: "言語",
    nav: { main: "メインナビゲーション", databases: "データベース", editor: "エディター", assistant: "アシスタント", faq: "よくある質問" },
    hero: {
        title: "すべてのデータベースを、ひとつのネイティブな窓で",
        text: "PostgreSQL や MySQL から Redis、ClickHouse まで、26 種類のデータベースを閲覧、編集、クエリ、グラフ化。Rust で書かれ、GPU で描画されます。",
        otherPlatforms: "macOS と Linux",
    },
    downloadWindows: "Windows 版をダウンロード",
    app: {
        alt: "PostgreSQL データベースの users テーブルを表示している DataBridge",
        search: "検索",
        range: "1-50 / 24,812",
        page: "ページ 1 / 497",
        run: "実行",
        rows: "12 行 · 24 ms",
        table: "表",
        chart: "グラフ",
        executed: "実行済み",
        needsConfirm: "確認が必要",
    },
    databases: { title: "26 種類のデータベース。", title2: "ツリーも表もエディターも共通。" },
    editor: {
        title: "SQL で尋ねて、グラフで読む",
        text: [
            "補完はスキーマを理解し、テーブル名や列名を補います。カーソル位置のステートメントを実行し、結果を表からグラフに切り替えられます。",
            "時間のかかるクエリは停止できます。ドライバーが対応していれば、サーバー側の処理も止まります。",
        ],
    },
    diagram: {
        title: "テーブルのつながりが見える",
        text: "外部キーが図になり、移動、ズーム、並べ替えができます。テーブルを選ぶと、関連するものがすべてハイライトされます。",
    },
    assistant: {
        title: "削除の前に、必ず確認するアシスタント",
        text: [
            "SQL を書かせて自分で実行することも、「自動」に切り替えてクエリの実行と結果の読み取りまで任せることもできます。",
            "DROP、TRUNCATE、WHERE のない UPDATE や DELETE は、必ず確認を待ちます。",
        ],
        question: "sessions テーブルを空にして",
        answer: "先に行数を数えました。TRUNCATE を実行すると 9,221 行がすべて削除され、全員がログアウトされます。そのため、実行はご自身でお願いします。",
    },
    statement: {
        lead: "アカウント不要。テレメトリーなし。",
        rest: "パスワードはシステムのキーチェーンに保存され、クエリは手元のマシンからサーバーへ直接送られます。",
    },
    more: {
        title: "ほかの機能",
        items: [
            { title: "SSH トンネル", text: "パスワードまたは鍵で非公開サーバーに接続できます。" },
            { title: "表の中で編集", text: "行やドキュメントをその場で追加、変更、削除できます。" },
            { title: "CSV エクスポート", text: "進捗を確認しながら、いつでもキャンセルできます。" },
            { title: "ショートカットの変更", text: "DataGrip / DBeaver または VS Code の配列から始めて、自由に変更できます。" },
            { title: "Redis Pub/Sub", text: "チャンネルやパターンを購読し、同じタブから送信できます。" },
            { title: "8 つの言語", text: "表示言語はシステムに合わせて切り替わります。" },
        ],
    },
    faq: {
        title: "よくある質問",
        items: [
            { q: "無料ですか？", a: "はい。すべてのビルドを GitHub のリリースから無料でダウンロードできます。アカウントを求めることもありません。" },
            {
                q: "macOS や Linux でも動きますか？",
                a: "リリースごとに両方のビルドを公開し、ユニットテストも通しています。手動で確認しているのは Windows x64 だけなので、問題があればご報告ください。",
            },
            {
                q: "初回起動時に Windows の警告が出るのはなぜですか？",
                a: "インストーラーにまだデジタル署名がないため、SmartScreen が確認を求めます。各インストーラーには SHA256 チェックサムが付属します。",
            },
            { q: "パスワードはどこに保存されますか？", a: "お使いの OS のキーチェーンに保存されます。設定ファイルに書き込まれることはありません。" },
            {
                q: "どの AI モデルを使えますか？",
                a: "OpenAI プロトコルに対応する任意のサーバーを使えます。OpenAI、OpenRouter、Groq のほか、Ollama、LM Studio、llama.cpp などのローカルサーバーにも対応します。",
            },
            {
                q: "AI モデルには何が見えますか？",
                a: "テーブル名、列名、型です。チャットでクエリを実行すると、結果のうち最大 20 行もモデルに渡されます。ローカルモデルなら、すべて手元のマシンに留まります。",
            },
        ],
    },
    download: {
        title: "データベースにつなぐ",
        text: "接続文字列を貼り付ければ、すぐに読み始められます。",
        arch: { mac: "Apple シリコンと Intel", linux: "x86_64 と aarch64" },
        files: { windows: "インストーラー、ポータブル zip", mac: "dmg、macOS 11 以降", linux: "AppImage、deb、rpm、tar.gz" },
    },
    footer: { label: "フッター", source: "ソースコード", releases: "リリース", issue: "問題を報告" },
} satisfies Strings;
