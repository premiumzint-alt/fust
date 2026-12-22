use std::io::{self, BufRead, Read, Write};
use fust_diagnostics::Diagnostic;

pub fn run_lsp() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = io::BufReader::new(stdin.lock());
    let mut writer = io::BufWriter::new(stdout.lock());

    loop {
        let mut content_length: usize = 0;
        let mut line = String::new();
        loop {
            line.clear();
            let n = match reader.read_line(&mut line) {
                Ok(n) => n,
                Err(_) => return,
            };
            if n == 0 {
                return;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                break;
            }
            if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
                if let Ok(len) = rest.trim().parse::<usize>() {
                    content_length = len;
                }
            }
        }
        if content_length == 0 {
            continue;
        }
        let mut body = vec![0u8; content_length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let msg = String::from_utf8_lossy(&body);

        let method = extract_json_str(&msg, "method").unwrap_or_default();
        let id = extract_json_id(&msg);

        match method.as_str() {
            "initialize" => {
                if let Some(req_id) = id {
                    let resp = format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{req_id},\"result\":{{\"capabilities\":{{\"textDocumentSync\":1}},\"serverInfo\":{{\"name\":\"fust-lsp\",\"version\":\"0.5.0\"}}}}}}"
                    );
                    send_lsp(&mut writer, &resp);
                }
            }
            "shutdown" => {
                if let Some(req_id) = id {
                    let resp = format!("{{\"jsonrpc\":\"2.0\",\"id\":{req_id},\"result\":null}}");
                    send_lsp(&mut writer, &resp);
                }
            }
            "exit" => return,
            "textDocument/didOpen" | "textDocument/didChange" => {
                if let (Some(uri), Some(text)) =
                    (extract_json_str(&msg, "uri"), extract_json_str(&msg, "text"))
                {
                    let diags = check_source(&text);
                    let diag_json: Vec<String> = diags
                        .iter()
                        .map(|d| diag_to_lsp_json(&text, d))
                        .collect();
                    let notif = format!(
                        "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{{\"uri\":\"{}\",\"diagnostics\":[{}]}}}}",
                        escape_json(&uri),
                        diag_json.join(",")
                    );
                    send_lsp(&mut writer, &notif);
                }
            }
            _ => {
                if let Some(req_id) = id {
                    let resp = format!("{{\"jsonrpc\":\"2.0\",\"id\":{req_id},\"result\":null}}");
                    send_lsp(&mut writer, &resp);
                }
            }
        }
    }
}

fn check_source(source: &str) -> Vec<Diagnostic> {
    let tokens = match fust_lexer::tokenize(source) {
        Ok(t) => t,
        Err(e) => return e,
    };
    let ast = match fust_parser::parse(&tokens) {
        Ok(a) => a,
        Err(e) => return e,
    };
    match fust_typeck::check(&ast) {
        Ok(_) => Vec::new(),
        Err(e) => e,
    }
}

fn diag_to_lsp_json(source: &str, d: &Diagnostic) -> String {
    let (sl, sc) = offset_to_line_col(source, d.span.start);
    let (el, ec) = offset_to_line_col(source, d.span.end.max(d.span.start + 1));
    format!(
        "{{\"range\":{{\"start\":{{\"line\":{sl},\"character\":{sc}}},\"end\":{{\"line\":{el},\"character\":{ec}}}}},\"severity\":1,\"source\":\"fust\",\"message\":\"{}\"}}",
        escape_json(&d.message)
    )
}

fn offset_to_line_col(source: &str, offset: usize) -> (usize, usize) {
    let clamped = offset.min(source.len());
    let prefix = &source[..clamped];
    let line = prefix.bytes().filter(|&b| b == b'\n').count();
    let line_start = prefix.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let col = source[line_start..clamped].chars().count();
    (line, col)
}

fn send_lsp<W: Write>(w: &mut W, payload: &str) {
    let _ = write!(w, "Content-Length: {}\r\n\r\n{}", payload.len(), payload);
    let _ = w.flush();
}

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn extract_json_id(json: &str) -> Option<String> {
    let pat = "\"id\":";
    let pos = json.find(pat)?;
    let rest = json[pos + pat.len()..].trim_start();
    if let Some(stripped) = rest.strip_prefix('"') {
        let end = stripped.find('"')?;
        Some(format!("\"{}\"", &stripped[..end]))
    } else {
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        if end == 0 {
            None
        } else {
            Some(rest[..end].to_string())
        }
    }
}

fn extract_json_str(json: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\":");
    let pos = json.find(&pat)?;
    let rest = json[pos + pat.len()..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            return Some(out);
        }
        if ch == '\\' {
            if let Some(esc) = chars.next() {
                match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '\\' => out.push('\\'),
                    '"' => out.push('"'),
                    other => out.push(other),
                }
            }
        } else {
            out.push(ch);
        }
    }
    None
}
