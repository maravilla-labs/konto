//! Putting user text into Typst source.

/// `s` as markup that shows exactly this text, in markup mode and inside `[...]`.
///
/// It becomes a Typst string: nothing in it is read as markup, quotes stay straight
/// and line breaks stay line breaks. Do not use it inside a `"..."` literal.
pub fn text(s: &str) -> String {
    format!(
        "#\"{}\";",
        s.replace('\\', "\\\\").replace('"', "\\\"").replace("\r\n", "\n")
    )
}
