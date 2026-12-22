use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    pub fn merge(self, other: Span) -> Span {
        Span {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub severity: Severity,
    pub message: String,
    pub span: Span,
    pub note: Option<String>,
}

impl Diagnostic {
    pub fn error(message: impl Into<String>, span: Span) -> Self {
        Self {
            severity: Severity::Error,
            message: message.into(),
            span,
            note: None,
        }
    }

    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }

    pub fn render(&self, filename: &str, source: &str) -> String {
        let (line_no, col_no, line_text) = locate(source, self.span.start);
        let label = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        let highlight_len = self
            .span
            .end
            .saturating_sub(self.span.start)
            .max(1)
            .min(line_text.len().saturating_sub(col_no - 1).max(1));

        let gutter_width = line_no.to_string().len();
        let pad = " ".repeat(gutter_width);
        let carets = format!("{}{}", " ".repeat(col_no - 1), "^".repeat(highlight_len));

        let mut out = format!(
            "{label}: {}\n {pad}--> {filename}:{line_no}:{col_no}\n {pad} |\n {line_no} | {line_text}\n {pad} | {carets}\n",
            self.message
        );
        if let Some(note) = &self.note {
            out.push_str(&format!(" {pad} = note: {note}\n"));
        }
        out
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

fn locate(source: &str, offset: usize) -> (usize, usize, &str) {
    let clamped = offset.min(source.len());
    let prefix = &source[..clamped];
    let line_start = prefix.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_end = source[line_start..]
        .find('\n')
        .map(|i| line_start + i)
        .unwrap_or(source.len());
    let line_no = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let col_no = source[line_start..clamped].chars().count() + 1;
    (line_no, col_no, &source[line_start..line_end])
}
