//! Headless AI chat (`databridge --ai`): one user message through the same
//! round the chat panel runs (`ui::ai_chat`), printed to stdout — for
//! trying models and prompts on a real database from a terminal or a
//! script, without the window.
//!
//! Same parts as the panel: the active provider and mode from `ai.json`
//! (key from the keyring), a remembered connection (password from the
//! keyring), `ai::wire` for the request, `ai::plan_auto` for what Auto
//! mode runs, `ai::describe_outcome` for what the model sees back. After
//! a successful DDL statement the schema is re-read, as
//! `DataBridge::data_changed` does for the panel. Statements that
//! `ai::needs_confirmation` are never run here: they are printed as held.
//!
//! The conversation is saved to `ai_history.json` after every step, so it
//! shows up in the panel's history and `--conv <id>` / `--conv last`
//! continues it (the panel re-reads the file before saving, see
//! `ai::store_conversation`).
//!
//! Output is plain UTF-8 text. Release builds on Windows are GUI-subsystem
//! executables: run a debug build, or redirect stdout to a file.

use std::io::{Read, Write};
use std::time::Instant;

use crate::core::ai::{self, AiEvent, AiMode, AutoHold, Conversation, Entry, Reasoning};
use crate::core::model::{DbConnection, SchemaMeta};
use crate::core::session::{CancelToken, SessionHandle};
use crate::core::{registry, runtime, storage};

/// Rows fetched per statement (the panel uses the query tab's limit).
const RESULT_LIMIT: u64 = 500;

pub const USAGE: &str = "\
Usage: databridge --ai <connection> [--conv <id>|last] [--auto|--manual] [message…]

  <connection>   name or id of a remembered connection
  --conv <id>    continue a saved conversation (`last` = the newest one)
  --auto         run the assistant's statements and continue (default: ai.json mode)
  --manual       only print the answer
  message        the user's message; read from stdin when absent or `-`";

struct Args {
    conn: String,
    conv: Option<String>,
    mode: Option<AiMode>,
    message: Option<String>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut it = args.iter().filter(|a| *a != "--ai" && *a != "--mock");
    let mut conn = None;
    let mut conv = None;
    let mut mode = None;
    let mut words = Vec::new();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--conv" => conv = Some(it.next().ok_or("--conv needs an id")?.clone()),
            "--auto" => mode = Some(AiMode::Auto),
            "--manual" => mode = Some(AiMode::Manual),
            _ if conn.is_none() => conn = Some(a.clone()),
            _ => words.push(a.clone()),
        }
    }
    let conn = conn.ok_or("missing <connection>")?;
    let message = match words.as_slice() {
        [] => None,
        [w] if w == "-" => None,
        _ => Some(words.join(" ")),
    };
    Ok(Args { conn, conv, mode, message })
}

/// Entry point from `main`; returns the process exit code.
pub fn run(args: &[String]) -> i32 {
    let args = match parse(args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("databridge --ai: {e}\n\n{USAGE}");
            return 2;
        }
    };
    runtime::init();
    match runtime::handle().block_on(chat(args)) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("\nerror: {e}");
            1
        }
    }
}

fn find_conn(name: &str) -> Result<DbConnection, String> {
    let list = storage::load_connections();
    list.iter()
        .find(|c| c.id == name || c.name.eq_ignore_ascii_case(name))
        .cloned()
        .ok_or_else(|| {
            let names: Vec<&str> = list.iter().map(|c| c.name.as_str()).collect();
            format!("no remembered connection {name:?} (have: {})", names.join(", "))
        })
}

async fn schemas_of(session: &SessionHandle) -> Result<Vec<SchemaMeta>, String> {
    session
        .list_schemas()
        .await
        .map_err(|_| "the database runtime went away".to_string())?
        .map_err(|e| format!("cannot read the schema: {}", e.message()))
}

fn save(conv_id: &str, entries: &[Entry]) {
    if entries.is_empty() {
        return;
    }
    ai::store_conversation(Conversation {
        id: conv_id.to_string(),
        title: Conversation::derive_title(entries),
        updated: ai::now_ms(),
        entries: entries.to_vec(),
    });
}

async fn chat(args: Args) -> Result<(), String> {
    let conn = find_conn(&args.conn)?;
    let mut cfg = ai::load_settings().config();
    if let Some(m) = args.mode {
        cfg.mode = m;
    }
    let message = match args.message {
        Some(m) => m,
        None => {
            let mut s = String::new();
            std::io::stdin().read_to_string(&mut s).map_err(|e| format!("cannot read stdin: {e}"))?;
            s
        }
    };
    let message = message.trim().to_string();
    if message.is_empty() {
        return Err("empty message".into());
    }

    let (conv_id, mut entries) = match args.conv.as_deref() {
        None => (uuid::Uuid::new_v4().to_string(), Vec::new()),
        Some(id) => {
            let history = ai::load_history();
            let c = if id == "last" { history.first() } else { history.iter().find(|c| c.id == id) };
            let c = c.ok_or_else(|| format!("no saved conversation {id:?}"))?;
            (c.id.clone(), c.entries.clone())
        }
    };

    let session = registry::open(&conn).map_err(|e| e.message().to_string())?;
    let mut schemas = schemas_of(&session).await?;
    let tables: usize = schemas.iter().map(|s| s.tables.len()).sum();
    println!(
        "# {} ({:?}) · {} table(s) · model {} · {:?} · conv {conv_id}",
        conn.name, conn.db_type, tables, cfg.model, cfg.mode
    );

    println!("\n## user\n{message}");
    entries.push(Entry::User { text: message });
    let mut steps = 0;
    loop {
        // --- the answer ---
        let wire = ai::wire(Some(conn.db_type), &schemas, &entries);
        println!("\n## assistant");
        let started = Instant::now();
        let mut first: Option<f32> = None;
        let mut text = String::new();
        let mut rx = ai::stream_chat(cfg.clone(), wire);
        let mut failed = None;
        let mut stats = None;
        let mut reasoning = None;
        while let Some(ev) = rx.recv().await {
            match ev {
                AiEvent::Delta(s) => {
                    first.get_or_insert_with(|| started.elapsed().as_secs_f32());
                    print!("{s}");
                    let _ = std::io::stdout().flush();
                    text.push_str(&s);
                }
                AiEvent::Reasoning(s) => Reasoning::push(&mut reasoning, &s, started),
                AiEvent::Usage(s) => stats = Some(s),
                AiEvent::Done => break,
                AiEvent::Error(e) => {
                    failed = Some(e);
                    break;
                }
            }
        }
        let total = started.elapsed().as_secs_f32();
        println!(
            "\n[{total:.1} s, first text after {:.1} s, {} chars]",
            first.unwrap_or(total),
            text.chars().count()
        );
        if let Some(s) = &stats {
            let prompt = s.prompt.map_or("?".to_string(), |n| n.to_string());
            let approx = if s.estimated { "~" } else { "" };
            print!("[{prompt} -> {approx}{} tokens", s.completion);
            if s.cache_read + s.cache_write > 0 {
                print!(", cache {} read / {} written", s.cache_read, s.cache_write);
            }
            if s.reasoning > 0 {
                print!(" ({approx}{} reasoning)", s.reasoning);
            }
            if let Some(v) = s.speed {
                print!(", {approx}{v:.1} tok/s");
            }
            if let Some(ms) = s.first_ms {
                print!(", first token after {:.1} s", ms as f32 / 1000.);
            }
            println!("]");
        }
        if !text.is_empty() {
            entries.push(Entry::Assistant { text, stats, reasoning });
        }
        save(&conv_id, &entries);
        if let Some(e) = failed {
            return Err(e);
        }
        if cfg.mode != AiMode::Auto {
            break;
        }

        // --- Auto: run what the answer proposed ---
        let plan = ai::plan_auto(&entries, steps);
        match plan.hold {
            Some(AutoHold::StepLimit) => println!("\n[held: {} auto rounds reached]", ai::MAX_AUTO_STEPS),
            Some(AutoHold::Repeat) => println!("\n[held: a statement that already failed was proposed again]"),
            Some(AutoHold::Destructive) => {
                let held = ai::sql_of(match entries.last() {
                    Some(Entry::Assistant { text, .. }) => text,
                    _ => "",
                });
                println!("\n[held: needs confirmation, not run]");
                for s in held.iter().skip(plan.run.len()) {
                    println!("```sql\n{s}\n```");
                }
            }
            None => {}
        }
        if plan.run.is_empty() {
            break;
        }
        steps += 1;
        let mut ddl = false;
        for sql in plan.run {
            let res = session
                .execute(sql.clone(), RESULT_LIMIT, CancelToken::new())
                .await
                .map_err(|_| "the database runtime went away".to_string())?;
            let (ok, outcome) = ai::describe_outcome(&res);
            ddl |= ok && crate::core::model::changes_schema(&sql);
            println!("\n## exec [{}]\n{sql}\n--\n{outcome}", if ok { "ok" } else { "error" });
            entries.push(Entry::Exec { sql, ok, outcome });
            if !ok {
                break;
            }
        }
        save(&conv_id, &entries);
        if ddl {
            schemas = schemas_of(&session).await?;
        }
    }
    println!("\n# conv {conv_id}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &[&str]) -> Vec<String> {
        s.iter().map(|a| a.to_string()).collect()
    }

    #[test]
    fn parses_connection_flags_and_message() {
        let a = parse(&args(&["--ai", "pg", "--conv", "last", "--auto", "show", "tables"])).unwrap();
        assert_eq!(a.conn, "pg");
        assert_eq!(a.conv.as_deref(), Some("last"));
        assert_eq!(a.mode, Some(AiMode::Auto));
        assert_eq!(a.message.as_deref(), Some("show tables"));
        assert!(parse(&args(&["--ai", "pg", "-"])).unwrap().message.is_none());
        assert!(parse(&args(&["--ai"])).is_err());
    }
}
