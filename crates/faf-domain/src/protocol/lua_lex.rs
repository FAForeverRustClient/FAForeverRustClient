//! Low-level lexical scanning primitives for Supreme Commander's Moho Lua 5.0.
//!
//! Shared across Lua readers (`blueprint`, `map_bounds`, scenario parsing) so
//! Moho Lua syntax quirks (`#` line comments, long brackets `[[...]]` /
//! `[=[...]=]`, and newline-bounded quoted strings) live in one place.

/// Whether `b` may start a Lua identifier.
fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

/// Whether `b` may continue a Lua identifier.
pub fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Byte index immediately after a Lua identifier starting at `bytes[i]`, or
/// `None` if `bytes[i]` cannot start one.
pub fn scan_ident(bytes: &[u8], i: usize) -> Option<usize> {
    if !bytes.get(i).is_some_and(|b| is_ident_start(*b)) {
        return None;
    }
    let mut j = i + 1;
    while bytes.get(j).is_some_and(|b| is_ident_byte(*b)) {
        j += 1;
    }
    Some(j)
}

/// The `=` count of a Lua long-bracket opener (`[[` -> `0`, `[==[` -> `2`)
/// starting at `bytes[i]`, or `None` if `bytes[i..]` does not open one.
pub fn long_bracket_level(bytes: &[u8], i: usize) -> Option<usize> {
    if bytes.get(i) != Some(&b'[') {
        return None;
    }
    let mut level = 0;
    while bytes.get(i + 1 + level) == Some(&b'=') {
        level += 1;
    }
    (bytes.get(i + 1 + level) == Some(&b'[')).then_some(level)
}

/// Byte index where the matching `]={level}]` closer starts at or after
/// `body_start`, or `None` if unclosed.
pub fn find_long_bracket_close(bytes: &[u8], body_start: usize, level: usize) -> Option<usize> {
    let mut j = body_start;
    while j < bytes.len() {
        if bytes[j] == b']' {
            let mut matched = 0;
            while matched < level && bytes.get(j + 1 + matched) == Some(&b'=') {
                matched += 1;
            }
            if matched == level && bytes.get(j + 1 + matched) == Some(&b']') {
                return Some(j);
            }
        }
        j += 1;
    }
    None
}

/// Advance past a Lua long-bracket literal (`[[...]]`, `[=[...]=]`) starting at
/// `bytes[i]`, or return `None` if `bytes[i..]` does not begin one.
pub fn skip_long_bracket(bytes: &[u8], i: usize) -> Option<usize> {
    let level = long_bracket_level(bytes, i)?;
    let body = i + level + 2;
    Some(find_long_bracket_close(bytes, body, level).map_or(bytes.len(), |end| end + level + 2))
}

/// Advance to the next `\n` (without consuming it) or EOF.
pub fn skip_line(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
    }
    i
}

/// Advance past a Moho Lua comment (`-- ...`, `--[[ ... ]]`, or `# ...`)
/// starting at `bytes[i]`, or return `None`.
pub fn skip_comment(bytes: &[u8], i: usize) -> Option<usize> {
    match bytes.get(i) {
        Some(&b'-') if bytes.get(i + 1) == Some(&b'-') => {
            Some(skip_long_bracket(bytes, i + 2).unwrap_or_else(|| skip_line(bytes, i + 2)))
        }
        // Moho Lua 5.0 also takes `#` as a line comment.
        Some(&b'#') => Some(skip_line(bytes, i + 1)),
        _ => None,
    }
}

/// Advance past ASCII whitespace and Moho Lua comments starting at `bytes[i]`.
pub fn skip_ws_and_comments(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
        } else if let Some(next) = skip_comment(bytes, i) {
            i = next;
        } else {
            break;
        }
    }
    i
}

/// Advance past a single- or double-quoted Lua string starting at `bytes[i]`.
/// Stops at an unescaped newline because Lua quoted strings cannot span lines.
pub fn skip_quoted_string(bytes: &[u8], i: usize) -> Option<usize> {
    let quote = *bytes.get(i)?;
    if quote != b'\'' && quote != b'"' {
        return None;
    }
    let mut j = i + 1;
    while j < bytes.len() {
        match bytes[j] {
            b'\\' => j = (j + 2).min(bytes.len()),
            b'\n' => return Some(j),
            b if b == quote => return Some(j + 1),
            _ => j += 1,
        }
    }
    Some(bytes.len())
}

/// Advance past a quoted or long-bracket Lua string literal.
pub fn skip_string(bytes: &[u8], i: usize) -> Option<usize> {
    skip_quoted_string(bytes, i).or_else(|| skip_long_bracket(bytes, i))
}

/// Find the next occurrence of identifier `keyword` at or after `i`, skipping
/// Lua comments and string literals and enforcing identifier boundaries.
pub fn find_lua_keyword(bytes: &[u8], mut i: usize, keyword: &[u8]) -> Option<usize> {
    while i < bytes.len() {
        if let Some(next) = skip_comment(bytes, i) {
            i = next;
            continue;
        }
        if let Some(next) = skip_string(bytes, i) {
            i = next;
            continue;
        }
        if bytes[i..].starts_with(keyword)
            && (i == 0 || !is_ident_byte(bytes[i - 1]))
            && !bytes
                .get(i + keyword.len())
                .is_some_and(|b| is_ident_byte(*b))
        {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Extract the contents inside a balanced `open`..`close` pair starting at
/// `start`, skipping Lua comments and string literals, returning
/// `(inner, index_after_close)`.
pub fn balanced_delim(text: &str, start: usize, open: u8, close: u8) -> Option<(&str, usize)> {
    let bytes = text.as_bytes();
    if bytes.get(start) != Some(&open) {
        return None;
    }
    let mut depth = 1usize;
    let mut i = start + 1;
    while i < bytes.len() {
        if let Some(next) = skip_comment(bytes, i) {
            i = next;
            continue;
        }
        if let Some(next) = skip_string(bytes, i) {
            i = next;
            continue;
        }
        if bytes[i] == open {
            depth += 1;
        } else if bytes[i] == close {
            depth -= 1;
            if depth == 0 {
                return Some((&text[start + 1..i], i + 1));
            }
        }
        i += 1;
    }
    None
}

/// Find the next `keyword = { ... }` table assignment at or after `start`,
/// skipping Lua comments and string literals, returning `(inner, index_after_close)`.
///
/// A table that is never closed ends the search: the file is broken from there
/// on, and looking for another one inside it would read the rest of the file
/// again for every assignment in it.
pub fn find_table_assignment<'a>(
    text: &'a str,
    start: usize,
    keyword: &[u8],
) -> Option<(&'a str, usize)> {
    let bytes = text.as_bytes();
    let mut pos = start;
    while let Some(idx) = find_lua_keyword(bytes, pos, keyword) {
        pos = idx + keyword.len();
        let j = skip_ws_and_comments(bytes, pos);
        if bytes.get(j) != Some(&b'=') {
            continue;
        }
        let j = skip_ws_and_comments(bytes, j + 1);
        if bytes.get(j) == Some(&b'{') {
            return balanced_delim(text, j, b'{', b'}');
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unclosed_table_ends_the_search() {
        // Looking on inside the unclosed table is what read the rest of the
        // file once per assignment.
        assert_eq!(
            find_table_assignment("size = { size = { 1, 2 }", 0, b"size"),
            None
        );
        let decoys = "size = 5 -- size = {\nsize = { 1, 2 } x";
        let (inner, end) = find_table_assignment(decoys, 0, b"size").unwrap();
        assert_eq!((inner, &decoys[end..]), (" 1, 2 ", " x"));
    }
}
