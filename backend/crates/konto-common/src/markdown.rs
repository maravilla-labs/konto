use crate::typst::text;

/// Convert Markdown to Typst markup for PDF rendering.
/// Handles: bold, italic, bullet lists, ordered lists, line breaks.
/// Everything else is shown exactly as written.
pub fn md_to_typst(input: &str) -> String {
    let mut result = Vec::new();

    for line in input.lines() {
        let trimmed = line.trim();

        // Bullet list items: "- text" or "* text"
        if let Some(rest) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            result.push(format!("- {}", inline_md_to_typst(rest)));
            continue;
        }

        // Ordered list items: "1. text", "2. text", etc.
        if let Some(dot_pos) = trimmed.find(". ") {
            let prefix = &trimmed[..dot_pos];
            if prefix.chars().all(|c| c.is_ascii_digit()) && !prefix.is_empty() {
                let rest = &trimmed[dot_pos + 2..];
                result.push(format!("+ {}", inline_md_to_typst(rest)));
                continue;
            }
        }

        // Regular line
        result.push(inline_md_to_typst(trimmed));
    }

    result.join("\\\n")
}

/// Convert inline Markdown formatting to Typst.
fn inline_md_to_typst(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut plain = String::new();
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        // Bold: **text**
        if i + 1 < len
            && chars[i] == '*'
            && chars[i + 1] == '*'
            && let Some(end) = find_closing(&chars, i + 2, &['*', '*'])
        {
            styled(&mut out, &mut plain, "strong", &chars[i + 2..end]);
            i = end + 2;
            continue;
        }

        // Italic: *text*
        if chars[i] == '*'
            && let Some(end) = find_closing_single(&chars, i + 1, '*')
        {
            styled(&mut out, &mut plain, "emph", &chars[i + 1..end]);
            i = end + 1;
            continue;
        }

        plain.push(chars[i]);
        i += 1;
    }

    flush(&mut out, &mut plain);
    out
}

/// Writes the collected plain text.
fn flush(out: &mut String, plain: &mut String) {
    if !plain.is_empty() {
        out.push_str(&text(plain));
        plain.clear();
    }
}

fn styled(out: &mut String, plain: &mut String, function: &str, inner: &[char]) {
    flush(out, plain);
    let inner: String = inner.iter().collect();
    out.push_str(&format!("#{function}[{}];", text(&inner)));
}

fn find_closing(chars: &[char], start: usize, pattern: &[char; 2]) -> Option<usize> {
    let len = chars.len();
    let mut i = start;
    while i + 1 < len {
        if chars[i] == pattern[0] && chars[i + 1] == pattern[1] {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn find_closing_single(chars: &[char], start: usize, ch: char) -> Option<usize> {
    chars[start..]
        .iter()
        .position(|&c| c == ch)
        .map(|p| p + start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text() {
        assert_eq!(md_to_typst("hello world"), "#\"hello world\";");
    }

    #[test]
    fn markup_characters_stay_text() {
        assert_eq!(md_to_typst("a [b] // x"), "#\"a [b] // x\";");
        assert_eq!(md_to_typst("= sum"), "#\"= sum\";");
        assert_eq!(md_to_typst("say \"a\\b\""), "#\"say \\\"a\\\\b\\\"\";");
    }

    #[test]
    fn bold_and_italic() {
        assert_eq!(md_to_typst("a **b** *c*"), "#\"a \";#strong[#\"b\";];#\" \";#emph[#\"c\";];");
    }

    #[test]
    fn lists_and_line_breaks() {
        assert_eq!(md_to_typst("- one\n- two"), "- #\"one\";\\\n- #\"two\";");
        assert_eq!(md_to_typst("1. one"), "+ #\"one\";");
        assert_eq!(md_to_typst("one\ntwo"), "#\"one\";\\\n#\"two\";");
    }
}
