//! Submodule converting the pattern of SQL's `SIMILAR TO` into the regular
//! expression PostgreSQL matches it with.

/// Returns the advanced regular expression PostgreSQL's `similar_to_escape`
/// makes of `pattern`, with `escape` as its escape character, or `None` when
/// PostgreSQL refuses the pattern.
///
/// The expression matches the whole text. Outside a bracket expression `%`
/// becomes `.*`, `_` becomes `.`, a group becomes non-capturing and `.`, `^`,
/// `$` and a backslash become literal. An escaped character keeps its
/// regular expression escape, an escaped `"` outside a bracket expression
/// separates the parts `SUBSTRING` returns, and an escape ending the pattern
/// is dropped.
pub(super) fn regular_expression(pattern: &str, escape: Option<char>) -> Option<String> {
    let mut expression = String::with_capacity(pattern.len() + 6);
    expression.push_str("^(?:");
    let mut escaped = false;
    let mut separators = 0;
    let mut bracket_depth = 0_usize;
    // Inside a bracket expression, 1 right after its `[`, 2 right after a `^`
    // following it, where a `]` is still literal, and 3 or more further in.
    let mut class_position = 0_usize;
    for character in pattern.chars() {
        if escaped {
            escaped = false;
            if character == '"' && bracket_depth == 0 {
                expression.push_str(match separators {
                    0 => "){1,1}?(",
                    1 => "){1,1}(?:",
                    _ => return None,
                });
                separators += 1;
            } else {
                expression.push('\\');
                expression.push(character);
                class_position = 3;
            }
        } else if Some(character) == escape {
            escaped = true;
        } else if bracket_depth > 0 {
            if character == '\\' {
                expression.push('\\');
            }
            expression.push(character);
            match character {
                ']' if class_position > 2 => bracket_depth -= 1,
                '[' => {
                    bracket_depth += 1;
                    class_position = 3;
                }
                '^' => class_position += 1,
                _ => class_position = 3,
            }
        } else {
            match character {
                '[' => {
                    expression.push('[');
                    bracket_depth = 1;
                    class_position = 1;
                }
                '%' => expression.push_str(".*"),
                '_' => expression.push('.'),
                '(' => expression.push_str("(?:"),
                '\\' | '.' | '^' | '$' => {
                    expression.push('\\');
                    expression.push(character);
                }
                _ => expression.push(character),
            }
        }
    }
    expression.push_str(")$");
    Some(expression)
}
