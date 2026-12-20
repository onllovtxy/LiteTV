use ego_tree::{NodeId, NodeRef};
use scraper::{Html, Node};
use std::collections::HashSet;

#[derive(Debug, Clone)]
pub enum XPathValue {
    Node(NodeId),
    Text(String),
}

/// Evaluate an XPath expression against a full HTML document.
pub fn select_doc(html: &Html, expr: &str) -> Vec<XPathValue> {
    let root = html.tree.root();
    eval_union(root, expr, false)
}

/// Evaluate an XPath expression relative to an element node (e.g., a search result item or chapter road container).
/// Matches Kazumi's rule semantics: leading `//` searches descendants of the context element,
/// while `ancestor::` / `parent::` still navigate the real HTML DOM tree.
pub fn select_from_node(html: &Html, context_id: NodeId, expr: &str) -> Vec<XPathValue> {
    if let Some(node) = html.tree.get(context_id) {
        eval_union(node, expr, true)
    } else {
        Vec::new()
    }
}

pub fn node_text(html: &Html, val: &XPathValue) -> String {
    match val {
        XPathValue::Text(s) => normalize_ws(s),
        XPathValue::Node(id) => {
            if let Some(node) = html.tree.get(*id) {
                match node.value() {
                    Node::Text(t) => normalize_ws(t),
                    Node::Element(_) => {
                        let mut out = String::new();
                        collect_text(node, &mut out);
                        normalize_ws(&out)
                    }
                    _ => String::new(),
                }
            } else {
                String::new()
            }
        }
    }
}

pub fn node_attr(html: &Html, val: &XPathValue, attr: &str) -> Option<String> {
    match val {
        XPathValue::Node(id) => html
            .tree
            .get(*id)
            .and_then(|n| n.value().as_element())
            .and_then(|e| e.attr(attr))
            .map(|s| s.to_string()),
        XPathValue::Text(_) => None,
    }
}

pub fn node_id(val: &XPathValue) -> Option<NodeId> {
    match val {
        XPathValue::Node(id) => Some(*id),
        XPathValue::Text(_) => None,
    }
}

fn collect_text(node: NodeRef<'_, Node>, out: &mut String) {
    for child in node.children() {
        match child.value() {
            Node::Text(t) => out.push_str(t),
            Node::Element(_) => collect_text(child, out),
            _ => {}
        }
    }
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn eval_union(context: NodeRef<'_, Node>, expr: &str, scoped: bool) -> Vec<XPathValue> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let branches = split_top_level(trimmed, '|');
    let mut results = Vec::new();
    let mut seen_nodes: HashSet<NodeId> = HashSet::new();

    for branch in branches {
        let b = branch.trim();
        if b.is_empty() {
            continue;
        }
        for v in eval_path(context, b, scoped) {
            match v {
                XPathValue::Node(id) => {
                    if seen_nodes.insert(id) {
                        results.push(XPathValue::Node(id));
                    }
                }
                XPathValue::Text(t) => {
                    if !t.trim().is_empty() {
                        results.push(XPathValue::Text(t));
                    }
                }
            }
        }
    }
    results
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Axis {
    Child,
    Descendant,
    DescendantOrSelf,
    SelfAxis,
    Parent,
    Ancestor,
    FollowingSibling,
    PrecedingSibling,
    Attribute,
}

#[derive(Debug, Clone)]
enum NodeTest {
    Tag(String),
    Any,
    Text,
    NodeFn,
    Attr(String),
}

#[derive(Debug, Clone)]
struct Step {
    axis: Axis,
    test: NodeTest,
    predicates: Vec<String>,
}

fn parse_steps(expr: &str, scoped: bool) -> Vec<Step> {
    let chars: Vec<char> = expr.trim().chars().collect();
    let mut i = 0;
    let mut steps = Vec::new();
    let len = chars.len();

    while i < len {
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= len {
            break;
        }

        let mut is_double_slash = false;
        let mut is_single_slash = false;
        if chars[i] == '/' {
            if i + 1 < len && chars[i + 1] == '/' {
                is_double_slash = true;
                i += 2;
            } else {
                is_single_slash = true;
                i += 1;
            }
        }

        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= len {
            break;
        }

        // Handle `.` and `..` shorthand
        if chars[i] == '.' {
            if i + 1 < len && chars[i + 1] == '.' {
                i += 2;
                steps.push(Step {
                    axis: Axis::Parent,
                    test: NodeTest::NodeFn,
                    predicates: Vec::new(),
                });
                continue;
            } else if i + 1 == len || chars[i + 1] == '/' || chars[i + 1] == '[' {
                i += 1;
                let mut preds = Vec::new();
                while i < len && chars[i] == '[' {
                    let (p, next_i) = read_balanced(&chars, i, '[', ']');
                    preds.push(p);
                    i = next_i;
                }
                steps.push(Step {
                    axis: Axis::SelfAxis,
                    test: NodeTest::NodeFn,
                    predicates: preds,
                });
                continue;
            }
        }

        // Read segment up to next top-level `/` or `[`
        let start = i;
        let mut paren_depth = 0usize;
        let mut quote: Option<char> = None;
        while i < len {
            let ch = chars[i];
            if let Some(q) = quote {
                if ch == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if ch == q {
                    quote = None;
                }
                i += 1;
                continue;
            }
            match ch {
                '\'' | '"' => quote = Some(ch),
                '(' => paren_depth += 1,
                ')' => paren_depth = paren_depth.saturating_sub(1),
                '/' | '[' if paren_depth == 0 => break,
                _ => {}
            }
            i += 1;
        }
        let raw_test: String = chars[start..i].iter().collect();
        let raw_test = raw_test.trim();

        let mut preds = Vec::new();
        while i < len && chars[i] == '[' {
            let (p, next_i) = read_balanced(&chars, i, '[', ']');
            preds.push(p);
            i = next_i;
            while i < len && chars[i].is_whitespace() {
                i += 1;
            }
        }

        // Determine axis and node test
        let (explicit_axis, test_str) = if let Some(pos) = raw_test.find("::") {
            let ax = match raw_test[..pos].trim() {
                "child" => Some(Axis::Child),
                "descendant" => Some(Axis::Descendant),
                "descendant-or-self" => Some(Axis::DescendantOrSelf),
                "self" => Some(Axis::SelfAxis),
                "parent" => Some(Axis::Parent),
                "ancestor" => Some(Axis::Ancestor),
                "following-sibling" => Some(Axis::FollowingSibling),
                "preceding-sibling" => Some(Axis::PrecedingSibling),
                "attribute" => Some(Axis::Attribute),
                _ => None,
            };
            (ax, raw_test[pos + 2..].trim())
        } else {
            (None, raw_test)
        };

        let axis = if let Some(ax) = explicit_axis {
            ax
        } else if test_str.starts_with('@') {
            Axis::Attribute
        } else if is_double_slash {
            Axis::Descendant
        } else if is_single_slash && steps.is_empty() && !scoped {
            Axis::Child
        } else {
            Axis::Child
        };

        let test = if let Some(attr) = test_str.strip_prefix('@') {
            NodeTest::Attr(attr.trim().to_string())
        } else if axis == Axis::Attribute {
            NodeTest::Attr(test_str.to_string())
        } else if test_str == "*" {
            NodeTest::Any
        } else if test_str == "text()" {
            NodeTest::Text
        } else if test_str == "node()" {
            NodeTest::NodeFn
        } else {
            NodeTest::Tag(test_str.to_ascii_lowercase())
        };

        // For descendant-axis with a leading `//` on non-root, note that if someone writes `//a`
        // in `AGE` / `DM84` relative to a context element, we search descendants of context.
        // If `steps` is empty, `is_single_slash && !scoped` starts from document root.
        let _ = is_single_slash;
        steps.push(Step {
            axis,
            test,
            predicates: preds,
        });
    }

    steps
}

fn eval_path<'a>(context: NodeRef<'a, Node>, expr: &str, scoped: bool) -> Vec<XPathValue> {
    let steps = parse_steps(expr, scoped);
    if steps.is_empty() {
        return Vec::new();
    }

    let mut current: Vec<NodeRef<'a, Node>> = vec![context];
    let mut final_values: Option<Vec<XPathValue>> = None;

    for (step_idx, step) in steps.iter().enumerate() {
        // When an expression starts with `//` inside a non-scoped doc query, `context` is tree root.
        // When `scoped` is true (evaluating relative to an item node) and the expression is e.g.
        // `//div/a`, `current` starts at that item node and descends into it.
        match &step.test {
            NodeTest::Attr(attr_name) => {
                let mut out = Vec::new();
                for node in &current {
                    if let Some(el) = node.value().as_element() {
                        if let Some(val) = el.attr(attr_name) {
                            out.push(XPathValue::Text(val.to_string()));
                        }
                    }
                }
                final_values = Some(out);
                break;
            }
            NodeTest::Text => {
                let mut out = Vec::new();
                let mut seen = HashSet::new();
                for node in &current {
                    let candidates: Vec<NodeRef<'a, Node>> = match step.axis {
                        Axis::Descendant | Axis::DescendantOrSelf => node
                            .descendants()
                            .filter(|n| matches!(n.value(), Node::Text(_)))
                            .collect(),
                        _ => node
                            .children()
                            .filter(|n| matches!(n.value(), Node::Text(_)))
                            .collect(),
                    };
                    let filtered = filter_text_nodes(candidates, &step.predicates);
                    for tn in filtered {
                        if seen.insert(tn.id()) {
                            if let Node::Text(t) = tn.value() {
                                let txt = normalize_ws(t);
                                if !txt.is_empty() {
                                    out.push(XPathValue::Text(txt));
                                }
                            }
                        }
                    }
                }
                final_values = Some(out);
                break;
            }
            _ => {
                let mut next_nodes: Vec<NodeRef<'a, Node>> = Vec::new();
                let mut seen: HashSet<NodeId> = HashSet::new();

                for node in &current {
                    let candidates = collect_axis(*node, step.axis, &step.test);
                    let filtered = filter_predicates(candidates, &step.predicates);
                    for cand in filtered {
                        if seen.insert(cand.id()) {
                            next_nodes.push(cand);
                        }
                    }
                }

                // If expression was `/html/...` against doc root, note HTML5 parser already has `html` child of root.
                let _ = step_idx;
                current = next_nodes;
                if current.is_empty() {
                    break;
                }
            }
        }
    }

    if let Some(vals) = final_values {
        vals
    } else {
        current.into_iter().map(|n| XPathValue::Node(n.id())).collect()
    }
}

fn collect_axis<'a>(
    node: NodeRef<'a, Node>,
    axis: Axis,
    test: &NodeTest,
) -> Vec<NodeRef<'a, Node>> {
    match axis {
        Axis::Child => node.children().filter(|n| matches_test(*n, test)).collect(),
        Axis::Descendant => node
            .descendants()
            .skip(1) // ego_tree descendants() yields self first!
            .filter(|n| matches_test(*n, test))
            .collect(),
        Axis::DescendantOrSelf => node
            .descendants()
            .filter(|n| matches_test(*n, test))
            .collect(),
        Axis::SelfAxis => {
            if matches_test(node, test) {
                vec![node]
            } else {
                Vec::new()
            }
        }
        Axis::Parent => node
            .parent()
            .filter(|n| matches_test(*n, test))
            .into_iter()
            .collect(),
        Axis::Ancestor => node
            .ancestors()
            .filter(|n| matches_test(*n, test))
            .collect(),
        Axis::FollowingSibling => node
            .next_siblings()
            .filter(|n| matches_test(*n, test))
            .collect(),
        Axis::PrecedingSibling => node
            .prev_siblings()
            .filter(|n| matches_test(*n, test))
            .collect(),
        Axis::Attribute => Vec::new(),
    }
}

fn matches_test(node: NodeRef<'_, Node>, test: &NodeTest) -> bool {
    match test {
        NodeTest::NodeFn => true,
        NodeTest::Any => matches!(node.value(), Node::Element(_)),
        NodeTest::Tag(tag) => node
            .value()
            .as_element()
            .is_some_and(|e| e.name().eq_ignore_ascii_case(tag)),
        NodeTest::Text => matches!(node.value(), Node::Text(_)),
        NodeTest::Attr(_) => false,
    }
}

fn filter_text_nodes<'a>(
    nodes: Vec<NodeRef<'a, Node>>,
    predicates: &[String],
) -> Vec<NodeRef<'a, Node>> {
    let mut cur = nodes;
    for pred in predicates {
        let p = pred.trim();
        let total = cur.len();
        if let Ok(idx) = p.parse::<usize>() {
            cur = cur
                .into_iter()
                .enumerate()
                .filter_map(|(i, n)| if i + 1 == idx { Some(n) } else { None })
                .collect();
        } else if p == "last()" && total > 0 {
            cur = vec![cur.into_iter().last().unwrap()];
        }
    }
    cur
}

fn filter_predicates<'a>(
    nodes: Vec<NodeRef<'a, Node>>,
    predicates: &[String],
) -> Vec<NodeRef<'a, Node>> {
    let mut cur = nodes;
    for pred in predicates {
        let p = pred.trim();
        if p.is_empty() {
            continue;
        }
        // Pure positional predicate `[n]` or `[last()]`: evaluate per-parent among matching element siblings!
        // That matches standard XPath `//div[2]/div/section` (used in Kazumi AGE & 7sefun rules).
        if let Ok(idx) = p.parse::<usize>() {
            cur = cur
                .into_iter()
                .filter(|n| sibling_position_of_same_tag(*n) == idx)
                .collect();
            continue;
        }
        if p == "last()" {
            cur = cur
                .into_iter()
                .filter(|n| {
                    let (pos, count) = sibling_position_and_total(*n);
                    pos == count
                })
                .collect();
            continue;
        }
        let len = cur.len();
        cur = cur
            .into_iter()
            .enumerate()
            .filter(|(i, n)| eval_predicate(*n, p, i + 1, len))
            .map(|(_, n)| n)
            .collect();
        if cur.is_empty() {
            break;
        }
    }
    cur
}

fn sibling_position_of_same_tag(node: NodeRef<'_, Node>) -> usize {
    sibling_position_and_total(node).0
}

fn sibling_position_and_total(node: NodeRef<'_, Node>) -> (usize, usize) {
    let Some(el) = node.value().as_element() else {
        return (1, 1);
    };
    let tag = el.name();
    let Some(parent) = node.parent() else {
        return (1, 1);
    };
    let mut pos = 0usize;
    let mut count = 0usize;
    for child in parent.children() {
        if let Some(ce) = child.value().as_element() {
            if ce.name().eq_ignore_ascii_case(tag) {
                count += 1;
                if child.id() == node.id() {
                    pos = count;
                }
            }
        }
    }
    (pos, count)
}

fn eval_predicate(node: NodeRef<'_, Node>, expr: &str, pos: usize, last: usize) -> bool {
    let s = expr.trim();
    if s.is_empty() {
        return true;
    }

    // Strip redundant outer parentheses
    if s.starts_with('(') && s.ends_with(')') {
        let chars: Vec<char> = s.chars().collect();
        let (_, end) = read_balanced(&chars, 0, '(', ')');
        if end == chars.len() {
            return eval_predicate(node, &s[1..s.len() - 1], pos, last);
        }
    }

    // Handle `or`
    let or_parts = split_keyword(s, "or");
    if or_parts.len() > 1 {
        return or_parts.iter().any(|p| eval_predicate(node, p, pos, last));
    }

    // Handle `and`
    let and_parts = split_keyword(s, "and");
    if and_parts.len() > 1 {
        return and_parts.iter().all(|p| eval_predicate(node, p, pos, last));
    }

    // Handle `not(...)`
    if let Some(inner) = strip_func_call(s, "not") {
        return !eval_predicate(node, inner, pos, last);
    }

    // Handle `contains(a, b)`
    if let Some(inner) = strip_func_call(s, "contains") {
        let args = split_top_level(inner, ',');
        if args.len() == 2 {
            let lhs = eval_string_expr(node, args[0].trim());
            let rhs = eval_string_expr(node, args[1].trim());
            return lhs.contains(&rhs);
        }
        return false;
    }

    // Handle `starts-with(a, b)`
    if let Some(inner) = strip_func_call(s, "starts-with") {
        let args = split_top_level(inner, ',');
        if args.len() == 2 {
            let lhs = eval_string_expr(node, args[0].trim());
            let rhs = eval_string_expr(node, args[1].trim());
            return lhs.starts_with(&rhs);
        }
        return false;
    }

    // Handle `!=` and `=`
    if let Some((lhs, rhs)) = split_operator(s, "!=") {
        return eval_string_expr(node, lhs) != eval_string_expr(node, rhs);
    }
    if let Some((lhs, rhs)) = split_operator(s, "=") {
        if lhs.trim() == "position()" {
            return rhs.trim().parse::<usize>().ok() == Some(pos);
        }
        return eval_string_expr(node, lhs) == eval_string_expr(node, rhs);
    }

    // Handle bare numeric index / last()
    if let Ok(idx) = s.parse::<usize>() {
        return pos == idx;
    }
    if s == "last()" {
        return pos == last;
    }

    // Handle bare `@attr` existence check
    if let Some(attr) = s.strip_prefix('@') {
        return node
            .value()
            .as_element()
            .and_then(|e| e.attr(attr.trim()))
            .is_some();
    }

    // Fallback: sub-path existence check
    !eval_path(node, s, true).is_empty()
}

fn eval_string_expr(node: NodeRef<'_, Node>, expr: &str) -> String {
    let s = expr.trim();
    if (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
        || (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
    {
        return s[1..s.len() - 1].to_string();
    }
    if let Some(inner) = strip_func_call(s, "normalize-space") {
        return normalize_ws(&eval_string_expr(node, inner));
    }
    if s == "text()" {
        let mut out = String::new();
        for child in node.children() {
            if let Node::Text(t) = child.value() {
                out.push_str(t);
            }
        }
        let norm = normalize_ws(&out);
        if norm.is_empty() {
            let mut deep = String::new();
            collect_text(node, &mut deep);
            return normalize_ws(&deep);
        }
        return norm;
    }
    if s == "." {
        let mut out = String::new();
        collect_text(node, &mut out);
        return normalize_ws(&out);
    }
    if let Some(attr) = s.strip_prefix('@') {
        return node
            .value()
            .as_element()
            .and_then(|e| e.attr(attr.trim()))
            .unwrap_or("")
            .to_string();
    }
    s.to_string()
}

fn strip_func_call<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let rest = s.strip_prefix(name)?.trim_start();
    if !rest.starts_with('(') || !rest.ends_with(')') {
        return None;
    }
    let chars: Vec<char> = rest.chars().collect();
    let (_, end) = read_balanced(&chars, 0, '(', ')');
    if end == chars.len() {
        Some(&rest[1..rest.len() - 1])
    } else {
        None
    }
}

fn read_balanced(chars: &[char], start: usize, open: char, close: char) -> (String, usize) {
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut i = start;
    while i < chars.len() {
        let ch = chars[i];
        if let Some(q) = quote {
            if ch == '\\' && i + 1 < chars.len() {
                i += 2;
                continue;
            }
            if ch == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if ch == '\'' || ch == '"' {
            quote = Some(ch);
        } else if ch == open {
            depth += 1;
        } else if ch == close {
            depth -= 1;
            if depth == 0 {
                let inner: String = chars[start + 1..i].iter().collect();
                return (inner, i + 1);
            }
        }
        i += 1;
    }
    let inner: String = chars[start + 1..].iter().collect();
    (inner, chars.len())
}

fn split_top_level(s: &str, sep: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut quote: Option<char> = None;

    for (idx, ch) in s.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '(' => paren += 1,
            ')' => paren = paren.saturating_sub(1),
            '[' => bracket += 1,
            ']' => bracket = bracket.saturating_sub(1),
            c if c == sep && paren == 0 && bracket == 0 => {
                parts.push(&s[start..idx]);
                start = idx + ch.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts
}

fn split_keyword<'a>(s: &'a str, kw: &str) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut quote: Option<char> = None;
    let bytes = s.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let ch = bytes[i] as char;
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '(' => paren += 1,
            ')' => paren = paren.saturating_sub(1),
            '[' => bracket += 1,
            ']' => bracket = bracket.saturating_sub(1),
            _ if paren == 0 && bracket == 0 && s[i..].starts_with(kw) => {
                let prev_ok = i == 0 || (bytes[i - 1] as char).is_whitespace() || bytes[i - 1] == b')';
                let next_idx = i + kw.len();
                let next_ok = next_idx >= bytes.len()
                    || (bytes[next_idx] as char).is_whitespace()
                    || bytes[next_idx] == b'(';
                if prev_ok && next_ok {
                    parts.push(&s[start..i]);
                    start = next_idx;
                    i = next_idx;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(&s[start..]);
    parts
}

fn split_operator<'a>(s: &'a str, op: &str) -> Option<(&'a str, &'a str)> {
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut quote: Option<char> = None;
    let bytes = s.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let ch = bytes[i] as char;
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '(' => paren += 1,
            ')' => paren = paren.saturating_sub(1),
            '[' => bracket += 1,
            ']' => bracket = bracket.saturating_sub(1),
            _ if paren == 0 && bracket == 0 && s[i..].starts_with(op) => {
                // Avoid matching `=` inside `!=`
                if op == "=" && i > 0 && bytes[i - 1] == b'!' {
                    i += 1;
                    continue;
                }
                return Some((&s[..i], &s[i + op.len()..]));
            }
            _ => {}
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dm84_and_union_and_sibling_axes() {
        let doc = Html::parse_document(
            r#"
            <html><body>
              <ul class="v_list">
                <li><a class="title" href="/v/101.html">仙逆</a></li>
                <li><a class="title" href="/v/202.html">葬送的芙莉莲</a></li>
              </ul>
              <div id="play_list">
                <ul>
                  <li><a href="/p/1-1.html">1</a></li>
                  <li><a href="/p/1-2.html">2</a></li>
                  <li><a href="/p/1-3.html">3</a></li>
                </ul>
              </div>
            </body></html>
            "#,
        );

        let items = select_doc(&doc, "//ul[@class='v_list']/li");
        assert_eq!(items.len(), 2);
        let id0 = node_id(&items[0]).unwrap();
        let name_nodes = select_from_node(&doc, id0, "//a[@class='title']");
        assert_eq!(node_text(&doc, &name_nodes[0]), "仙逆");
        assert_eq!(
            node_attr(&doc, &name_nodes[0], "href").as_deref(),
            Some("/v/101.html")
        );

        let roads = select_doc(&doc, "//div[@id='play_list']/ul");
        assert_eq!(roads.len(), 1);
        let rid = node_id(&roads[0]).unwrap();
        let eps = select_from_node(
            &doc,
            rid,
            "//a[text()='1']/parent::li/a | //a[text()='1']/parent::li/following-sibling::li/a | //a[text()='1']/parent::li/preceding-sibling::li/a | //li/a",
        );
        let names: Vec<_> = eps.iter().map(|v| node_text(&doc, v)).collect();
        assert_eq!(names, vec!["1", "2", "3"]);
    }

    #[test]
    fn test_chained_predicates_and_positional() {
        let doc = Html::parse_document(
            r#"
            <html><body>
              <div>header</div>
              <div>
                <div id="playlist1" class="lists-box">
                  <a href="/index.php/vod/play/1.html">第1集</a>
                  <a href="/ignore.html">忽略</a>
                </div>
              </div>
            </body></html>
            "#,
        );

        let second_div = select_doc(&doc, "//div[2]");
        assert_eq!(second_div.len(), 1);

        let roads = select_doc(
            &doc,
            "//div[starts-with(@id, 'playlist')][contains(@class, 'lists-box')]",
        );
        assert_eq!(roads.len(), 1);
        let rid = node_id(&roads[0]).unwrap();
        let eps = select_from_node(&doc, rid, ".//a[contains(@href, '/index.php/vod/play/')]");
        assert_eq!(eps.len(), 1);
        assert_eq!(node_text(&doc, &eps[0]), "第1集");
    }

    #[test]
    fn test_mutefun_self_dot() {
        let doc = Html::parse_document(
            r#"
            <html><body>
              <section class="search-results-section">
                <a class="video-card" href="/anime/42">
                  <span class="video-card-title">凡人修仙传</span>
                </a>
              </section>
            </body></html>
            "#,
        );
        let cards = select_doc(
            &doc,
            "//section[contains(@class,'search-results-section')]//a[contains(@class,'video-card')]",
        );
        assert_eq!(cards.len(), 1);
        let cid = node_id(&cards[0]).unwrap();
        let link = select_from_node(&doc, cid, ".");
        assert_eq!(
            node_attr(&doc, &link[0], "href").as_deref(),
            Some("/anime/42")
        );
        let title = select_from_node(&doc, cid, "//span[contains(@class,'video-card-title')]");
        assert_eq!(node_text(&doc, &title[0]), "凡人修仙传");
    }

    #[test]
    fn test_text_step() {
        let doc = Html::parse_document(
            r#"
            <html><body>
              <div class="card"><div>img</div><div>命运石之门</div></div>
            </body></html>
            "#,
        );
        let cards = select_doc(&doc, "//div[@class='card']");
        let cid = node_id(&cards[0]).unwrap();
        let txt = select_from_node(&doc, cid, "//div[2]/text()");
        assert_eq!(node_text(&doc, &txt[0]), "命运石之门");
    }
}
