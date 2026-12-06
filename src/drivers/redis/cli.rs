//! The query editor's language: redis-cli command lines. One command per
//! line; arguments split on whitespace, `"…"` with C-style escapes
//! (`\n \r \t \b \a \\ \" \xHH`) and `'…'` with only `\'` (redis-cli's
//! `sdssplitargs` rules). Lines starting with `#`, `--` or `//` are
//! comments.

/// The commands of a script with their 1-based line numbers.
pub fn parse_script(text: &str) -> Result<Vec<(usize, Vec<Vec<u8>>)>, String> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with("--") || t.starts_with("//") {
            continue;
        }
        let args = split_args(t).map_err(|e| format!("line {}: {e}", i + 1))?;
        if !args.is_empty() {
            out.push((i + 1, args));
        }
    }
    Ok(out)
}

pub fn split_args(line: &str) -> Result<Vec<Vec<u8>>, String> {
    let b = line.as_bytes();
    let mut args = Vec::new();
    let mut i = 0;
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            return Ok(args);
        }
        let mut cur = Vec::new();
        let mut in_dq = false;
        let mut in_sq = false;
        loop {
            if in_dq {
                match b.get(i) {
                    None => return Err("unbalanced double quotes".into()),
                    Some(b'\\') if b.get(i + 1) == Some(&b'x') => {
                        let hex = b.get(i + 2..i + 4).and_then(|h| std::str::from_utf8(h).ok());
                        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                            Some(v) => {
                                cur.push(v);
                                i += 4;
                            }
                            None => {
                                cur.push(b'\\');
                                i += 1;
                            }
                        }
                    }
                    Some(b'\\') if i + 1 < b.len() => {
                        cur.push(match b[i + 1] {
                            b'n' => b'\n',
                            b'r' => b'\r',
                            b't' => b'\t',
                            b'b' => 8,
                            b'a' => 7,
                            c => c,
                        });
                        i += 2;
                    }
                    Some(b'"') => {
                        if b.get(i + 1).is_some_and(|c| !c.is_ascii_whitespace()) {
                            return Err("closing quote must be followed by a space".into());
                        }
                        i += 1;
                        break;
                    }
                    Some(&c) => {
                        cur.push(c);
                        i += 1;
                    }
                }
            } else if in_sq {
                match b.get(i) {
                    None => return Err("unbalanced single quotes".into()),
                    Some(b'\\') if b.get(i + 1) == Some(&b'\'') => {
                        cur.push(b'\'');
                        i += 2;
                    }
                    Some(b'\'') => {
                        if b.get(i + 1).is_some_and(|c| !c.is_ascii_whitespace()) {
                            return Err("closing quote must be followed by a space".into());
                        }
                        i += 1;
                        break;
                    }
                    Some(&c) => {
                        cur.push(c);
                        i += 1;
                    }
                }
            } else {
                match b.get(i) {
                    None => break,
                    Some(c) if c.is_ascii_whitespace() => break,
                    Some(b'"') if cur.is_empty() => {
                        in_dq = true;
                        i += 1;
                    }
                    Some(b'\'') if cur.is_empty() => {
                        in_sq = true;
                        i += 1;
                    }
                    Some(&c) => {
                        cur.push(c);
                        i += 1;
                    }
                }
            }
        }
        args.push(cur);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        split_args(line)
            .unwrap()
            .into_iter()
            .map(|a| String::from_utf8(a).unwrap())
            .collect()
    }

    #[test]
    fn splits_like_redis_cli() {
        assert_eq!(words("  SET  k  v "), ["SET", "k", "v"]);
        assert_eq!(words(r#"SET "a b" 'it\'s'"#), ["SET", "a b", "it's"]);
        assert_eq!(words(r#"SET k "x\ny\x41\"""#), ["SET", "k", "x\nyA\""]);
        assert_eq!(words(r#"SET k """#), ["SET", "k", ""]);
        assert!(split_args(r#"SET "k"x"#).is_err());
        assert!(split_args(r#"SET "k"#).is_err());
    }

    #[test]
    fn scripts_skip_comments_and_keep_line_numbers() {
        let s = parse_script("# hi\nSELECT 1\n\n-- x\nGET k\n").unwrap();
        assert_eq!(s.iter().map(|(l, _)| *l).collect::<Vec<_>>(), [2, 5]);
        assert!(parse_script("GET \"k").unwrap_err().starts_with("line 1"));
    }
}
