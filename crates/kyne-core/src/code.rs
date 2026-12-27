//! Zero-dependency 8-language syntax highlighter, line-focus spotlight, and diff parser
//! for animated developer launch videos and AI coding tutorials (`code_block` / `code_diff`).

use crate::color::Rgba8;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodeLanguage {
    #[default]
    Rust,
    Python,
    TypeScript,
    Go,
    Sql,
    Bash,
    Json,
    Yaml,
    Plain,
}

impl CodeLanguage {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "rust" | "rs" => Self::Rust,
            "python" | "py" => Self::Python,
            "typescript" | "ts" | "tsx" | "javascript" | "js" | "jsx" => Self::TypeScript,
            "go" | "golang" => Self::Go,
            "sql" | "postgres" | "sqlite" => Self::Sql,
            "bash" | "sh" | "zsh" | "shell" => Self::Bash,
            "json" | "jsonc" => Self::Json,
            "yaml" | "yml" => Self::Yaml,
            _ => Self::Plain,
        }
    }

    pub fn badge_label(self) -> &'static str {
        match self {
            Self::Rust => "RUST",
            Self::Python => "PYTHON",
            Self::TypeScript => "TS",
            Self::Go => "GO",
            Self::Sql => "SQL",
            Self::Bash => "BASH",
            Self::Json => "JSON",
            Self::Yaml => "YAML",
            Self::Plain => "CODE",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Plain,
    Keyword,
    Type,
    String,
    Number,
    Comment,
    Function,
    Macro,
    Property,
    Punct,
}

impl TokenKind {
    /// Studio high-contrast dark-theme token colors (WCAG-safe on `#0B1120` dark glass).
    pub fn color(self) -> Rgba8 {
        match self {
            Self::Plain => Rgba8::new(226, 232, 240, 255),    // #E2E8F0
            Self::Keyword => Rgba8::new(192, 132, 252, 255),  // #C084FC
            Self::Type => Rgba8::new(56, 189, 248, 255),      // #38BDF8
            Self::String => Rgba8::new(52, 211, 153, 255),    // #34D399
            Self::Number => Rgba8::new(251, 146, 60, 255),    // #FB923C
            Self::Comment => Rgba8::new(148, 163, 184, 255),  // #94A3B8
            Self::Function => Rgba8::new(96, 165, 250, 255),  // #60A5FA
            Self::Macro => Rgba8::new(244, 114, 182, 255),    // #F472B6
            Self::Property => Rgba8::new(125, 211, 252, 255), // #7DD3FC
            Self::Punct => Rgba8::new(165, 180, 200, 255),    // #A5B4C8
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffMark {
    Context,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeToken {
    pub text: String,
    pub kind: TokenKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighlightedLine {
    pub line_number: usize,
    pub diff: DiffMark,
    pub focused: bool,
    pub tokens: Vec<CodeToken>,
}

pub type LineRange = (usize, usize);

/// Parse 1-based line ranges like `"3..6"` or `"1,3..5,8"`.
pub fn parse_line_ranges(spec: &str) -> Vec<LineRange> {
    let mut out = Vec::new();
    for part in spec.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        if let Some((a, b)) = p.split_once("..").or_else(|| p.split_once('-')) {
            if let (Ok(s), Ok(e)) = (a.trim().parse::<usize>(), b.trim().parse::<usize>())
                && s >= 1
                && e >= s
            {
                out.push((s, e));
            }
        } else if let Ok(n) = p.parse::<usize>()
            && n >= 1
        {
            out.push((n, n));
        }
    }
    out
}

/// Parse explicit diff spec such as `"+3..5,-1..2"` into `(added_ranges, removed_ranges)`.
pub fn parse_diff_spec(spec: &str) -> (Vec<LineRange>, Vec<LineRange>) {
    let mut added = Vec::new();
    let mut removed = Vec::new();
    for part in spec.split(',') {
        let p = part.trim();
        if let Some(rest) = p.strip_prefix('+') {
            added.extend(parse_line_ranges(rest));
        } else if let Some(rest) = p.strip_prefix('-') {
            removed.extend(parse_line_ranges(rest));
        }
    }
    (added, removed)
}

fn line_in_ranges(line_no: usize, ranges: &[(usize, usize)]) -> bool {
    ranges.iter().any(|&(s, e)| line_no >= s && line_no <= e)
}

/// Tokenize & annotate an entire code block with syntax colors, focus spotlight, and diff marks.
pub fn highlight_code(
    code: &str,
    lang: CodeLanguage,
    focus_spec: Option<&str>,
    diff_mode: bool,
    diff_spec: Option<&str>,
) -> Vec<HighlightedLine> {
    let focus_ranges = focus_spec.map(parse_line_ranges).unwrap_or_default();
    let has_focus = !focus_ranges.is_empty();
    let (added_ranges, removed_ranges) = diff_spec.map(parse_diff_spec).unwrap_or_default();

    code.replace("\r\n", "\n")
        .split('\n')
        .enumerate()
        .map(|(idx, raw_line)| {
            let line_number = idx + 1;
            let (diff, body) = if line_in_ranges(line_number, &added_ranges) {
                (DiffMark::Added, raw_line)
            } else if line_in_ranges(line_number, &removed_ranges) {
                (DiffMark::Removed, raw_line)
            } else if diff_mode {
                if let Some(rest) = raw_line.strip_prefix('+') {
                    (DiffMark::Added, rest)
                } else if let Some(rest) = raw_line.strip_prefix('-') {
                    (DiffMark::Removed, rest)
                } else if let Some(rest) = raw_line.strip_prefix(' ') {
                    (DiffMark::Context, rest)
                } else {
                    (DiffMark::Context, raw_line)
                }
            } else {
                (DiffMark::Context, raw_line)
            };

            let focused = !has_focus || line_in_ranges(line_number, &focus_ranges);
            let tokens = tokenize_line(body, lang);
            HighlightedLine {
                line_number,
                diff,
                focused,
                tokens,
            }
        })
        .collect()
}

/// Count total displayable characters across highlighted lines (for smooth `type_progress`).
pub fn count_code_chars(lines: &[HighlightedLine]) -> usize {
    lines
        .iter()
        .map(|l| l.tokens.iter().map(|t| t.text.chars().count()).sum::<usize>() + 1)
        .sum::<usize>()
        .saturating_sub(1)
}

/// Tokenize a single source line for one of the 8 supported languages.
pub fn tokenize_line(line: &str, lang: CodeLanguage) -> Vec<CodeToken> {
    if lang == CodeLanguage::Plain {
        return if line.is_empty() {
            Vec::new()
        } else {
            vec![CodeToken {
                text: line.to_string(),
                kind: TokenKind::Plain,
            }]
        };
    }

    if lang == CodeLanguage::Yaml {
        return tokenize_yaml_line(line);
    }

    let chars: Vec<char> = line.chars().collect();
    let n = chars.len();
    let mut i = 0usize;
    let mut out = Vec::new();

    while i < n {
        let ch = chars[i];

        // Whitespace preserved verbatim
        if ch.is_whitespace() {
            let start = i;
            while i < n && chars[i].is_whitespace() {
                i += 1;
            }
            push_tok(&mut out, &chars[start..i], TokenKind::Plain);
            continue;
        }

        // Line comments
        let is_slash_comment = matches!(
            lang,
            CodeLanguage::Rust | CodeLanguage::TypeScript | CodeLanguage::Go | CodeLanguage::Json
        ) && ch == '/'
            && i + 1 < n
            && chars[i + 1] == '/';
        let is_hash_comment =
            matches!(lang, CodeLanguage::Python | CodeLanguage::Bash) && ch == '#';
        let is_sql_comment =
            lang == CodeLanguage::Sql && ch == '-' && i + 1 < n && chars[i + 1] == '-';

        if is_slash_comment || is_hash_comment || is_sql_comment {
            push_tok(&mut out, &chars[i..n], TokenKind::Comment);
            break;
        }

        // Block comment on single line `/* ... */`
        if ch == '/' && i + 1 < n && chars[i + 1] == '*' {
            let start = i;
            i += 2;
            while i + 1 < n && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(n);
            push_tok(&mut out, &chars[start..i], TokenKind::Comment);
            continue;
        }

        // Strings (`"`, `'`, `` ` ``) — distinguish Rust lifetimes `'a` from char literals `'x'`
        let is_rust_lifetime = lang == CodeLanguage::Rust
            && ch == '\''
            && i + 1 < n
            && (chars[i + 1].is_ascii_alphabetic() || chars[i + 1] == '_')
            && (i + 2 >= n || chars[i + 2] != '\'');
        if is_rust_lifetime {
            let start = i;
            i += 1;
            while i < n && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            push_tok(&mut out, &chars[start..i], TokenKind::Type);
            continue;
        }

        if ch == '"' || ch == '\'' || (ch == '`' && matches!(lang, CodeLanguage::TypeScript | CodeLanguage::Go | CodeLanguage::Bash)) {
            let quote = ch;
            let start = i;
            i += 1;
            while i < n {
                if chars[i] == '\\' && i + 1 < n {
                    i += 2;
                    continue;
                }
                if chars[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            // In JSON, `"key":` is a property key
            let kind = if lang == CodeLanguage::Json {
                let mut k = i;
                while k < n && chars[k].is_whitespace() {
                    k += 1;
                }
                if k < n && chars[k] == ':' {
                    TokenKind::Property
                } else {
                    TokenKind::String
                }
            } else {
                TokenKind::String
            };
            push_tok(&mut out, &chars[start..i], kind);
            continue;
        }

        // Decorators / Bash env variables (`@decorator`, `$VAR`, `--flag`)
        if ch == '@' && matches!(lang, CodeLanguage::Python | CodeLanguage::TypeScript) {
            let start = i;
            i += 1;
            while i < n && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.') {
                i += 1;
            }
            push_tok(&mut out, &chars[start..i], TokenKind::Macro);
            continue;
        }
        if ch == '$' && lang == CodeLanguage::Bash {
            let start = i;
            i += 1;
            if i < n && chars[i] == '{' {
                while i < n && chars[i] != '}' {
                    i += 1;
                }
                if i < n {
                    i += 1;
                }
            } else {
                while i < n && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
            }
            push_tok(&mut out, &chars[start..i], TokenKind::Property);
            continue;
        }
        if lang == CodeLanguage::Bash
            && ch == '-'
            && i + 1 < n
            && (chars[i + 1].is_ascii_alphanumeric() || chars[i + 1] == '-')
            && (i == 0 || chars[i - 1].is_whitespace())
        {
            let start = i;
            i += 1;
            while i < n && (chars[i].is_ascii_alphanumeric() || chars[i] == '-' || chars[i] == '_') {
                i += 1;
            }
            push_tok(&mut out, &chars[start..i], TokenKind::Property);
            continue;
        }

        // Numbers (hex, float, underscores, suffixes)
        if ch.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < n
                && (chars[i].is_ascii_alphanumeric()
                    || chars[i] == '_'
                    || (chars[i] == '.' && i + 1 < n && chars[i + 1].is_ascii_digit()))
            {
                i += 1;
            }
            push_tok(&mut out, &chars[start..i], TokenKind::Number);
            continue;
        }

        // Identifiers, keywords, types, macros, function calls
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            i += 1;
            while i < n && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            // Rust macro `foo!`
            if lang == CodeLanguage::Rust && i < n && chars[i] == '!' {
                i += 1;
                push_tok(&mut out, &chars[start..i], TokenKind::Macro);
                continue;
            }
            let word: String = chars[start..i].iter().collect();
            let next_non_ws = {
                let mut k = i;
                while k < n && chars[k].is_whitespace() {
                    k += 1;
                }
                chars.get(k).copied()
            };
            let kind = classify_word(&word, lang, next_non_ws);
            out.push(CodeToken { text: word, kind });
            continue;
        }

        // Punctuation / operators
        push_tok(&mut out, &chars[i..i + 1], TokenKind::Punct);
        i += 1;
    }

    out
}

fn tokenize_yaml_line(line: &str) -> Vec<CodeToken> {
    let mut out = Vec::new();
    let trimmed = line.trim_start();
    let lead_len = line.len() - trimmed.len();
    if lead_len > 0 {
        out.push(CodeToken {
            text: line[..lead_len].to_string(),
            kind: TokenKind::Plain,
        });
    }
    if trimmed.starts_with('#') {
        out.push(CodeToken {
            text: trimmed.to_string(),
            kind: TokenKind::Comment,
        });
        return out;
    }
    let rest = if let Some(after_dash) = trimmed.strip_prefix("- ") {
        out.push(CodeToken {
            text: "- ".to_string(),
            kind: TokenKind::Punct,
        });
        after_dash
    } else {
        trimmed
    };
    if let Some((key, val)) = rest.split_once(':')
        && !key.is_empty()
        && !key.contains('"')
        && !key.contains('\'')
    {
        out.push(CodeToken {
            text: key.to_string(),
            kind: TokenKind::Property,
        });
        out.push(CodeToken {
            text: ":".to_string(),
            kind: TokenKind::Punct,
        });
        if !val.is_empty() {
            out.extend(tokenize_line(val, CodeLanguage::Json));
        }
        return out;
    }
    out.extend(tokenize_line(rest, CodeLanguage::Json));
    out
}

fn push_tok(out: &mut Vec<CodeToken>, slice: &[char], kind: TokenKind) {
    let text: String = slice.iter().collect();
    if let Some(last) = out.last_mut()
        && last.kind == kind
    {
        last.text.push_str(&text);
        return;
    }
    out.push(CodeToken { text, kind });
}

fn classify_word(word: &str, lang: CodeLanguage, next_non_ws: Option<char>) -> TokenKind {
    match lang {
        CodeLanguage::Rust => {
            if matches!(
                word,
                "fn" | "let"
                    | "mut"
                    | "pub"
                    | "struct"
                    | "enum"
                    | "impl"
                    | "trait"
                    | "use"
                    | "mod"
                    | "crate"
                    | "async"
                    | "await"
                    | "match"
                    | "if"
                    | "else"
                    | "for"
                    | "while"
                    | "loop"
                    | "in"
                    | "return"
                    | "const"
                    | "static"
                    | "type"
                    | "where"
                    | "ref"
                    | "move"
                    | "unsafe"
                    | "as"
                    | "break"
                    | "continue"
                    | "self"
                    | "super"
                    | "true"
                    | "false"
            ) {
                return TokenKind::Keyword;
            }
            if matches!(
                word,
                "Self"
                    | "String"
                    | "str"
                    | "Vec"
                    | "Option"
                    | "Result"
                    | "Arc"
                    | "Box"
                    | "HashMap"
                    | "bool"
                    | "u8"
                    | "u16"
                    | "u32"
                    | "u64"
                    | "usize"
                    | "i32"
                    | "i64"
                    | "f32"
                    | "f64"
                    | "Ok"
                    | "Err"
                    | "Some"
                    | "None"
            ) || word.starts_with(|c: char| c.is_ascii_uppercase())
            {
                return TokenKind::Type;
            }
        }
        CodeLanguage::Python => {
            if matches!(
                word,
                "def" | "class"
                    | "import"
                    | "from"
                    | "as"
                    | "return"
                    | "yield"
                    | "async"
                    | "await"
                    | "if"
                    | "elif"
                    | "else"
                    | "for"
                    | "while"
                    | "in"
                    | "not"
                    | "and"
                    | "or"
                    | "is"
                    | "with"
                    | "try"
                    | "except"
                    | "finally"
                    | "raise"
                    | "pass"
                    | "break"
                    | "continue"
                    | "lambda"
                    | "True"
                    | "False"
                    | "None"
            ) {
                return TokenKind::Keyword;
            }
            if matches!(
                word,
                "int" | "float" | "str" | "bool" | "list" | "dict" | "tuple" | "set" | "Any"
            ) || word.starts_with(|c: char| c.is_ascii_uppercase())
            {
                return TokenKind::Type;
            }
        }
        CodeLanguage::TypeScript => {
            if matches!(
                word,
                "const"
                    | "let"
                    | "var"
                    | "function"
                    | "export"
                    | "default"
                    | "import"
                    | "from"
                    | "return"
                    | "async"
                    | "await"
                    | "interface"
                    | "type"
                    | "enum"
                    | "class"
                    | "extends"
                    | "implements"
                    | "new"
                    | "if"
                    | "else"
                    | "for"
                    | "while"
                    | "of"
                    | "in"
                    | "switch"
                    | "case"
                    | "try"
                    | "catch"
                    | "throw"
                    | "true"
                    | "false"
                    | "null"
                    | "undefined"
            ) {
                return TokenKind::Keyword;
            }
            if matches!(
                word,
                "string" | "number" | "boolean" | "void" | "unknown" | "never" | "Promise" | "Record"
            ) || word.starts_with(|c: char| c.is_ascii_uppercase())
            {
                return TokenKind::Type;
            }
        }
        CodeLanguage::Go => {
            if matches!(
                word,
                "func" | "package"
                    | "import"
                    | "type"
                    | "struct"
                    | "interface"
                    | "var"
                    | "const"
                    | "return"
                    | "go"
                    | "defer"
                    | "chan"
                    | "select"
                    | "range"
                    | "map"
                    | "if"
                    | "else"
                    | "for"
                    | "switch"
                    | "case"
                    | "default"
                    | "nil"
                    | "true"
                    | "false"
            ) {
                return TokenKind::Keyword;
            }
            if matches!(
                word,
                "string"
                    | "int"
                    | "int64"
                    | "uint32"
                    | "float32"
                    | "float64"
                    | "bool"
                    | "byte"
                    | "error"
                    | "any"
            ) || word.starts_with(|c: char| c.is_ascii_uppercase())
            {
                return TokenKind::Type;
            }
        }
        CodeLanguage::Sql => {
            let up = word.to_ascii_uppercase();
            if matches!(
                up.as_str(),
                "SELECT"
                    | "FROM"
                    | "WHERE"
                    | "JOIN"
                    | "LEFT"
                    | "RIGHT"
                    | "INNER"
                    | "OUTER"
                    | "ON"
                    | "GROUP"
                    | "ORDER"
                    | "BY"
                    | "HAVING"
                    | "LIMIT"
                    | "OFFSET"
                    | "AS"
                    | "AND"
                    | "OR"
                    | "NOT"
                    | "IN"
                    | "IS"
                    | "NULL"
                    | "ASC"
                    | "DESC"
                    | "INSERT"
                    | "INTO"
                    | "VALUES"
                    | "UPDATE"
                    | "SET"
                    | "DELETE"
                    | "CREATE"
                    | "TABLE"
                    | "INDEX"
                    | "PRIMARY"
                    | "KEY"
                    | "DISTINCT"
                    | "WITH"
                    | "UNION"
                    | "CASE"
                    | "WHEN"
                    | "THEN"
                    | "ELSE"
                    | "END"
            ) {
                return TokenKind::Keyword;
            }
            if matches!(
                up.as_str(),
                "INT" | "BIGINT" | "TEXT" | "VARCHAR" | "BOOLEAN" | "FLOAT" | "TIMESTAMP" | "JSONB"
            ) {
                return TokenKind::Type;
            }
        }
        CodeLanguage::Bash => {
            if matches!(
                word,
                "if" | "then"
                    | "else"
                    | "elif"
                    | "fi"
                    | "for"
                    | "in"
                    | "do"
                    | "done"
                    | "while"
                    | "case"
                    | "esac"
                    | "export"
                    | "local"
                    | "set"
                    | "return"
                    | "exit"
                    | "true"
                    | "false"
            ) {
                return TokenKind::Keyword;
            }
            if matches!(
                word,
                "kyne" | "curl" | "cargo" | "git" | "sh" | "bash" | "echo" | "tar" | "npm" | "npx" | "docker"
            ) {
                return TokenKind::Function;
            }
        }
        CodeLanguage::Json | CodeLanguage::Yaml => {
            if matches!(word, "true" | "false" | "null") {
                return TokenKind::Keyword;
            }
        }
        CodeLanguage::Plain => {}
    }

    if next_non_ws == Some('(') {
        return TokenKind::Function;
    }
    TokenKind::Plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_all_eight_languages_cleanly() {
        let cases = [
            (CodeLanguage::Rust, "pub fn render(fps: u32) -> Result<()> { println!(\"ok\"); }", TokenKind::Macro),
            (CodeLanguage::Python, "@cache\ndef compute(n: int) -> str: return 'ok' # fast", TokenKind::Keyword),
            (CodeLanguage::TypeScript, "export const render = async (fps: number): Promise<void> => {};", TokenKind::Type),
            (CodeLanguage::Go, "func main() { go runServer(8080) // listen }", TokenKind::Comment),
            (CodeLanguage::Sql, "SELECT id, COUNT(*) FROM renders WHERE fps >= 60 ORDER BY fps DESC;", TokenKind::Keyword),
            (CodeLanguage::Bash, "curl -fsSL https://example.com/install.sh | sh # $HOME", TokenKind::Property),
            (CodeLanguage::Json, "{\"fps\": 60, \"gpu\": true, \"name\": \"kyne\"}", TokenKind::Property),
            (CodeLanguage::Yaml, "engine: kyne\n  - gpu: true # fast", TokenKind::Property),
        ];
        for (lang, src, expected_kind) in cases {
            let lines = highlight_code(src, lang, None, false, None);
            let has_expected = lines
                .iter()
                .flat_map(|l| l.tokens.iter())
                .any(|t| t.kind == expected_kind);
            assert!(
                has_expected,
                "language {:?} failed to emit expected token kind {:?}: {:?}",
                lang, expected_kind, lines
            );
        }
    }

    #[test]
    fn parses_focus_spotlight_and_code_diff_marks() {
        let diff_src = "- old_chromium_render()\n+ kyne_gpu_render()\n  verify_output()";
        let lines = highlight_code(diff_src, CodeLanguage::Rust, Some("2..3"), true, None);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].diff, DiffMark::Removed);
        assert!(!lines[0].focused);
        assert_eq!(lines[1].diff, DiffMark::Added);
        assert!(lines[1].focused);
        assert_eq!(lines[2].diff, DiffMark::Context);
        assert!(lines[2].focused);
        assert!(count_code_chars(&lines) > 30);
    }
}
