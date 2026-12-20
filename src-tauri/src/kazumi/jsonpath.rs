use serde_json::Value;

/// Clean JSONPath subset evaluator tailored to Kazumi API rules.
/// Supports:
/// - `$` root
/// - `.field` / `['field']` / `["field"]`
/// - `[0]`, `[-1]`
/// - `[*]` wildcard over array elements or object values
pub fn select<'a>(root: &'a Value, path: &str) -> Vec<&'a Value> {
    let p = path.trim();
    if p.is_empty() {
        return Vec::new();
    }
    let tokens = tokenize(p);
    let mut current = vec![root];

    for token in tokens {
        let mut next = Vec::new();
        for node in current {
            match &token {
                Token::Field(name) => {
                    if let Value::Object(map) = node {
                        if let Some(val) = map.get(name) {
                            next.push(val);
                        }
                    }
                }
                Token::Index(idx) => {
                    if let Value::Array(arr) = node {
                        let resolved = if *idx < 0 {
                            let pos = arr.len() as isize + *idx;
                            if pos >= 0 {
                                Some(pos as usize)
                            } else {
                                None
                            }
                        } else {
                            Some(*idx as usize)
                        };
                        if let Some(i) = resolved {
                            if let Some(val) = arr.get(i) {
                                next.push(val);
                            }
                        }
                    }
                }
                Token::Wildcard => match node {
                    Value::Array(arr) => {
                        for val in arr {
                            next.push(val);
                        }
                    }
                    Value::Object(map) => {
                        for val in map.values() {
                            next.push(val);
                        }
                    }
                    _ => {}
                },
            }
        }
        current = next;
        if current.is_empty() {
            break;
        }
    }

    current
}

pub fn select_first_string(root: &Value, path: &str) -> Option<String> {
    select(root, path).into_iter().find_map(value_to_string)
}

pub fn value_to_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Null => None,
        _ => None,
    }
}

#[derive(Debug, PartialEq)]
enum Token {
    Field(String),
    Index(isize),
    Wildcard,
}

fn tokenize(path: &str) -> Vec<Token> {
    let mut chars = path.chars().peekable();
    let mut tokens = Vec::new();

    if chars.peek() == Some(&'$') {
        chars.next();
    }

    while let Some(&c) = chars.peek() {
        match c {
            '.' => {
                chars.next();
                if chars.peek() == Some(&'*') {
                    chars.next();
                    tokens.push(Token::Wildcard);
                    continue;
                }
                let mut name = String::new();
                while let Some(&ch) = chars.peek() {
                    if ch == '.' || ch == '[' {
                        break;
                    }
                    name.push(ch);
                    chars.next();
                }
                if !name.is_empty() {
                    tokens.push(Token::Field(name));
                }
            }
            '[' => {
                chars.next();
                // Skip whitespace
                while chars.peek().is_some_and(|ch| ch.is_whitespace()) {
                    chars.next();
                }
                match chars.peek().copied() {
                    Some('*') => {
                        chars.next();
                        while chars.peek().is_some_and(|ch| *ch != ']') {
                            chars.next();
                        }
                        chars.next();
                        tokens.push(Token::Wildcard);
                    }
                    Some('\'') | Some('"') => {
                        let quote = chars.next().unwrap();
                        let mut name = String::new();
                        while let Some(ch) = chars.next() {
                            if ch == '\\' {
                                if let Some(esc) = chars.next() {
                                    name.push(esc);
                                }
                            } else if ch == quote {
                                break;
                            } else {
                                name.push(ch);
                            }
                        }
                        while chars.peek().is_some_and(|ch| *ch != ']') {
                            chars.next();
                        }
                        chars.next();
                        tokens.push(Token::Field(name));
                    }
                    _ => {
                        let mut inner = String::new();
                        while let Some(&ch) = chars.peek() {
                            if ch == ']' {
                                chars.next();
                                break;
                            }
                            inner.push(ch);
                            chars.next();
                        }
                        let trimmed = inner.trim();
                        if let Ok(idx) = trimmed.parse::<isize>() {
                            tokens.push(Token::Index(idx));
                        } else if !trimmed.is_empty() {
                            tokens.push(Token::Field(trimmed.to_string()));
                        }
                    }
                }
            }
            _ => {
                let mut name = String::new();
                while let Some(&ch) = chars.peek() {
                    if ch == '.' || ch == '[' {
                        break;
                    }
                    name.push(ch);
                    chars.next();
                }
                if !name.is_empty() {
                    tokens.push(Token::Field(name));
                }
            }
        }
    }

    tokens
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_kazumi_api_paths() {
        let data = json!({
            "info": {
                "rows": [
                    {"vod_id": 101, "vod_name": "葬送的芙莉莲"},
                    {"vod_id": 202, "vod_name": "仙逆"}
                ]
            },
            "list": [
                {"vod_play_from": "liangzi$$$lzm3u8", "vod_play_url": "ep1$u1$$$ep1$m1"}
            ]
        });

        let rows = select(&data, "$.info.rows[*]");
        assert_eq!(rows.len(), 2);
        assert_eq!(select_first_string(rows[0], "$.vod_name").as_deref(), Some("葬送的芙莉莲"));
        assert_eq!(select_first_string(rows[1], "$.vod_id").as_deref(), Some("202"));
        assert_eq!(
            select_first_string(&data, "$.list[0].vod_play_from").as_deref(),
            Some("liangzi$$$lzm3u8")
        );
    }

    #[test]
    fn test_quoted_and_negative_index() {
        let data = json!({"a-b": [{"k": "v1"}, {"k": "v2"}]});
        assert_eq!(select_first_string(&data, "$['a-b'][-1].k").as_deref(), Some("v2"));
    }
}
