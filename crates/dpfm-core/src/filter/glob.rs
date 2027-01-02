use super::*;

pub(super) fn compile_glob(prepared: &str) -> Result<regex::Regex, FilterError> {
    if prepared.len() > 4096 {
        return Err(FilterError::InvalidGlob);
    }
    let mut expression = String::from(r"\A");
    let mut groups = Vec::new();
    let mut chars = prepared.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' => expression.push_str(".*"),
            '?' => expression.push('.'),
            '{' => {
                if groups.len() >= 16 {
                    return Err(FilterError::InvalidGlob);
                }
                expression.push_str("(?:");
                groups.push((expression.len(), false));
            },
            ',' if !groups.is_empty() => {
                let (start, alternatives) = groups.last_mut().ok_or(FilterError::InvalidGlob)?;
                if *start == expression.len() {
                    return Err(FilterError::InvalidGlob);
                }
                expression.push('|');
                *start = expression.len();
                *alternatives = true;
            },
            '}' => {
                let (start, alternatives) = groups.pop().ok_or(FilterError::InvalidGlob)?;
                if !alternatives || start == expression.len() {
                    return Err(FilterError::InvalidGlob);
                }
                expression.push(')');
            },
            '[' => {
                expression.push('[');
                if chars.next_if(|c| matches!(c, '!' | '^')).is_some() {
                    expression.push('^');
                }
                let mut first = true;
                loop {
                    let start = chars.next().ok_or(FilterError::InvalidGlob)?;
                    if start == ']' && !first {
                        break;
                    }
                    first = false;
                    expression.push_str(&format!(r"\x{{{:x}}}", u32::from(start)));
                    if chars.next_if_eq(&'-').is_some() {
                        if chars.peek() == Some(&']') {
                            expression.push_str(r"\x{2d}");
                        } else {
                            let end = chars.next().ok_or(FilterError::InvalidGlob)?;
                            if end < start {
                                return Err(FilterError::InvalidGlob);
                            }
                            expression.push_str(&format!(r"-\x{{{:x}}}", u32::from(end)));
                        }
                    }
                }
                expression.push(']');
            },
            literal => expression.push_str(&regex::escape(&literal.to_string())),
        }
    }
    if !groups.is_empty() {
        return Err(FilterError::InvalidGlob);
    }
    expression.push_str(r"\z");
    regex::RegexBuilder::new(&expression)
        .dot_matches_new_line(true)
        .size_limit(1_000_000)
        .dfa_size_limit(1_000_000)
        .build()
        .map_err(|_| FilterError::InvalidGlob)
}
