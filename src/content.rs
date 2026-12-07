use std::collections::HashSet;

use serde_json::{Value, json};
use uuid::Uuid;

pub const MAX_CONTENT_BYTES: usize = 256 * 1024;
pub const MAX_TEXT_CHARS: usize = 50_000;
pub const MAX_NODES: usize = 4_000;
pub const MAX_DEPTH: usize = 32;
pub const PREVIEW_CHARS: usize = 320;

#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedContent {
    pub json: Value,
    pub text: String,
    pub preview: String,
    pub cover_image_url: Option<String>,
    pub attachment_ids: Vec<Uuid>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ContentError {
    #[error("this note is too large")]
    TooLarge,
    #[error("{0}")]
    Invalid(&'static str),
    #[error("the note content is not valid")]
    Malformed,
}

pub fn empty_doc() -> Value {
    json!({"type": "doc", "content": []})
}

pub fn parse_and_validate(input: &str) -> Result<ValidatedContent, ContentError> {
    if input.len() > MAX_CONTENT_BYTES {
        return Err(ContentError::TooLarge);
    }
    let value: Value = if input.trim().is_empty() {
        empty_doc()
    } else {
        serde_json::from_str(input).map_err(|_| ContentError::Malformed)?
    };

    let mut budget = Budget {
        nodes: 0,
        text_chars: 0,
        text: String::new(),
    };
    let mut first_image = None;
    let mut attachment_ids = Vec::new();

    let root = value.as_object().ok_or(ContentError::Malformed)?;
    if root.get("type").and_then(Value::as_str) != Some("doc") {
        return Err(ContentError::Invalid(
            "the note must be a rich text document",
        ));
    }
    let mut normalized = Vec::new();
    if let Some(children) = root.get("content") {
        let children = children.as_array().ok_or(ContentError::Malformed)?;
        for child in children {
            normalized.push(normalize_node(
                child,
                1,
                &mut budget,
                &mut first_image,
                &mut attachment_ids,
            )?);
        }
    }

    let text = collapse_whitespace(&budget.text);
    let preview: String = text.chars().take(PREVIEW_CHARS).collect();
    let mut seen = HashSet::new();
    attachment_ids.retain(|id| seen.insert(*id));

    Ok(ValidatedContent {
        json: json!({"type": "doc", "content": normalized}),
        text,
        preview,
        cover_image_url: first_image,
        attachment_ids,
    })
}

struct Budget {
    nodes: usize,
    text_chars: usize,
    text: String,
}

fn normalize_node(
    value: &Value,
    depth: usize,
    budget: &mut Budget,
    first_image: &mut Option<String>,
    attachment_ids: &mut Vec<Uuid>,
) -> Result<Value, ContentError> {
    if depth > MAX_DEPTH {
        return Err(ContentError::Invalid("the note is nested too deeply"));
    }
    budget.nodes += 1;
    if budget.nodes > MAX_NODES {
        return Err(ContentError::TooLarge);
    }
    let node = value.as_object().ok_or(ContentError::Malformed)?;
    let node_type = node
        .get("type")
        .and_then(Value::as_str)
        .ok_or(ContentError::Malformed)?;

    match node_type {
        "text" => normalize_text_node(node, budget),
        "paragraph" => normalize_container(
            node,
            "paragraph",
            depth,
            budget,
            first_image,
            attachment_ids,
            None,
        ),
        "heading" => {
            let attrs = node.get("attrs").and_then(Value::as_object);
            let level = attrs
                .and_then(|attrs| attrs.get("level"))
                .and_then(Value::as_u64)
                .unwrap_or(2);
            if !(1..=6).contains(&level) {
                return Err(ContentError::Invalid("the heading level is not valid"));
            }
            normalize_container(
                node,
                "heading",
                depth,
                budget,
                first_image,
                attachment_ids,
                Some(json!({"level": level})),
            )
        }
        "bulletList" => normalize_container(
            node,
            "bulletList",
            depth,
            budget,
            first_image,
            attachment_ids,
            None,
        ),
        "orderedList" => {
            let start = node
                .get("attrs")
                .and_then(Value::as_object)
                .and_then(|attrs| attrs.get("start"))
                .and_then(Value::as_u64)
                .unwrap_or(1);
            if !(1..=10_000).contains(&start) {
                return Err(ContentError::Invalid("the list start is not valid"));
            }
            normalize_container(
                node,
                "orderedList",
                depth,
                budget,
                first_image,
                attachment_ids,
                Some(json!({"start": start})),
            )
        }
        "listItem" => normalize_container(
            node,
            "listItem",
            depth,
            budget,
            first_image,
            attachment_ids,
            None,
        ),
        "blockquote" => normalize_container(
            node,
            "blockquote",
            depth,
            budget,
            first_image,
            attachment_ids,
            None,
        ),
        "codeBlock" => {
            let language = node
                .get("attrs")
                .and_then(Value::as_object)
                .and_then(|attrs| attrs.get("language"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if language.chars().count() > 32 {
                return Err(ContentError::Invalid("the code language is too long"));
            }
            let attrs = (!language.is_empty()).then(|| json!({"language": language}));
            normalize_container(
                node,
                "codeBlock",
                depth,
                budget,
                first_image,
                attachment_ids,
                attrs,
            )
        }
        "hardBreak" => Ok(json!({"type": "hardBreak"})),
        "horizontalRule" => Ok(json!({"type": "horizontalRule"})),
        "image" => {
            let attrs = node
                .get("attrs")
                .and_then(Value::as_object)
                .ok_or(ContentError::Invalid("an image is missing its source"))?;
            let src = attrs
                .get("src")
                .and_then(Value::as_str)
                .ok_or(ContentError::Invalid("an image is missing its source"))?;
            let id = attachment_id_from_url(src).ok_or(ContentError::Invalid(
                "an image must be uploaded to this workspace",
            ))?;
            attachment_ids.push(id);
            if first_image.is_none() {
                *first_image = Some(format!("/media/{id}"));
            }
            let alt = attrs.get("alt").and_then(Value::as_str).unwrap_or("");
            let title = attrs.get("title").and_then(Value::as_str).unwrap_or("");
            if alt.chars().count() > 500 || title.chars().count() > 500 {
                return Err(ContentError::Invalid("the image description is too long"));
            }
            let mut image_attrs = json!({"src": format!("/media/{id}")});
            if !alt.is_empty() {
                image_attrs["alt"] = Value::String(alt.to_string());
            }
            if !title.is_empty() {
                image_attrs["title"] = Value::String(title.to_string());
            }
            Ok(json!({"type": "image", "attrs": image_attrs}))
        }
        _ => Err(ContentError::Invalid(
            "the note contains an unsupported block",
        )),
    }
}

fn normalize_container(
    node: &serde_json::Map<String, Value>,
    node_type: &'static str,
    depth: usize,
    budget: &mut Budget,
    first_image: &mut Option<String>,
    attachment_ids: &mut Vec<Uuid>,
    attrs: Option<Value>,
) -> Result<Value, ContentError> {
    let mut normalized = Vec::new();
    if let Some(children) = node.get("content") {
        let children = children.as_array().ok_or(ContentError::Malformed)?;
        for child in children {
            normalized.push(normalize_node(
                child,
                depth + 1,
                budget,
                first_image,
                attachment_ids,
            )?);
        }
    }
    if matches!(
        node_type,
        "paragraph" | "heading" | "listItem" | "blockquote" | "codeBlock"
    ) {
        budget.text.push(' ');
    }
    let mut result = json!({"type": node_type, "content": normalized});
    if let Some(attrs) = attrs {
        result["attrs"] = attrs;
    }
    Ok(result)
}

fn normalize_text_node(
    node: &serde_json::Map<String, Value>,
    budget: &mut Budget,
) -> Result<Value, ContentError> {
    let text = node
        .get("text")
        .and_then(Value::as_str)
        .ok_or(ContentError::Malformed)?;
    budget.text_chars += text.chars().count();
    if budget.text_chars > MAX_TEXT_CHARS {
        return Err(ContentError::TooLarge);
    }
    if budget.text.len() < MAX_TEXT_CHARS * 4 + 32 {
        budget.text.push_str(text);
    }

    let mut result = json!({"type": "text", "text": text});
    if let Some(marks) = node.get("marks") {
        let marks = marks.as_array().ok_or(ContentError::Malformed)?;
        if marks.len() > 20 {
            return Err(ContentError::Invalid("too many text styles"));
        }
        let mut normalized_marks = Vec::new();
        for mark in marks {
            let mark = mark.as_object().ok_or(ContentError::Malformed)?;
            let mark_type = mark
                .get("type")
                .and_then(Value::as_str)
                .ok_or(ContentError::Malformed)?;
            match mark_type {
                "bold" | "italic" | "strike" | "code" | "underline" => {
                    normalized_marks.push(json!({"type": mark_type}));
                }
                "link" => {
                    let href = mark
                        .get("attrs")
                        .and_then(Value::as_object)
                        .and_then(|attrs| attrs.get("href"))
                        .and_then(Value::as_str)
                        .ok_or(ContentError::Invalid("a link is missing its address"))?;
                    let href = normalize_link(href)?;
                    normalized_marks.push(json!({
                        "type": "link",
                        "attrs": {
                            "href": href,
                            "target": "_blank",
                            "rel": "noopener noreferrer nofollow"
                        }
                    }));
                }
                _ => {
                    return Err(ContentError::Invalid(
                        "the note uses an unsupported text style",
                    ));
                }
            }
        }
        if !normalized_marks.is_empty() {
            result["marks"] = Value::Array(normalized_marks);
        }
    }
    Ok(result)
}

fn normalize_link(href: &str) -> Result<String, ContentError> {
    let href = href.trim();
    if href.is_empty() || href.chars().count() > 2048 {
        return Err(ContentError::Invalid("a link address is not valid"));
    }
    if href.chars().any(char::is_control) || href.chars().any(char::is_whitespace) {
        return Err(ContentError::Invalid("a link address is not valid"));
    }
    if href.starts_with("https://") || href.starts_with("http://") {
        if reqwest::Url::parse(href).is_err() {
            return Err(ContentError::Invalid("a link address is not valid"));
        }
        return Ok(href.to_string());
    }
    if let Some(address) = href.strip_prefix("mailto:")
        && !address.is_empty()
        && address.contains('@')
    {
        return Ok(href.to_string());
    }
    Err(ContentError::Invalid(
        "links may only use http, https or mailto",
    ))
}

pub fn attachment_id_from_url(url: &str) -> Option<Uuid> {
    let id = url.strip_prefix("/media/")?;
    if id.contains('/') || id.contains('?') || id.contains('#') {
        return None;
    }
    Uuid::parse_str(id).ok()
}

pub fn clean_title(raw: &str) -> Result<String, ContentError> {
    let mut title = String::new();
    for character in raw.trim().chars() {
        if character.is_control() {
            title.push(' ');
        } else {
            title.push(character);
        }
    }
    let title = title.trim().to_string();
    if title.chars().count() > 200 {
        return Err(ContentError::Invalid(
            "the title must be 200 characters or fewer",
        ));
    }
    Ok(title)
}

fn collapse_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut previous_space = true;
    for character in text.chars() {
        if character.is_whitespace() {
            if !previous_space {
                out.push(' ');
                previous_space = true;
            }
        } else {
            out.push(character);
            previous_space = false;
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(content: Value) -> String {
        json!({"type": "doc", "content": content}).to_string()
    }

    #[test]
    fn accepts_rich_text_and_extracts_text() {
        let input = document(json!([
            {"type": "heading", "attrs": {"level": 2}, "content": [{"type": "text", "text": "Plan"}]},
            {"type": "paragraph", "content": [
                {"type": "text", "text": "Buy "},
                {"type": "text", "text": "milk", "marks": [{"type": "bold"}]},
                {"type": "text", "text": " and eggs."}
            ]}
        ]));
        let valid = parse_and_validate(&input).unwrap();
        assert!(valid.text.contains("Plan"));
        assert_eq!(valid.text, "Plan Buy milk and eggs.");
        assert!(!valid.preview.is_empty());
    }

    #[test]
    fn drops_unknown_attributes_and_normalizes_links() {
        let input = document(json!([
            {"type": "paragraph", "content": [{
                "type": "text",
                "text": "site",
                "marks": [{"type": "link", "attrs": {
                    "href": "https://example.com",
                    "onclick": "alert(1)"
                }}]
            }]}
        ]));
        let valid = parse_and_validate(&input).unwrap();
        let rendered = valid.json.to_string();
        assert!(rendered.contains("https://example.com"));
        assert!(!rendered.contains("onclick"));
        assert!(rendered.contains("noopener"));
    }

    #[test]
    fn rejects_javascript_links() {
        let input = document(json!([
            {"type": "paragraph", "content": [{
                "type": "text",
                "text": "bad",
                "marks": [{"type": "link", "attrs": {"href": "javascript:alert(1)"}}]
            }]}
        ]));
        assert_eq!(
            parse_and_validate(&input),
            Err(ContentError::Invalid(
                "links may only use http, https or mailto"
            ))
        );
    }

    #[test]
    fn rejects_external_and_malformed_images() {
        for src in ["https://example.com/tracker.png", "/media/not-a-uuid"] {
            let input = document(json!([
                {"type": "image", "attrs": {"src": src}}
            ]));
            assert!(parse_and_validate(&input).is_err());
        }
    }

    #[test]
    fn accepts_owned_media_images() {
        let id = Uuid::new_v4();
        let input = document(json!([
            {"type": "image", "attrs": {
                "src": format!("/media/{id}"),
                "alt": "a sketch <script>",
                "onerror": "alert(1)"
            }}
        ]));
        let valid = parse_and_validate(&input).unwrap();
        assert_eq!(valid.attachment_ids, vec![id]);
        assert_eq!(
            valid.cover_image_url.as_deref(),
            Some(format!("/media/{id}").as_str())
        );
        assert!(!valid.json.to_string().contains("onerror"));
    }

    #[test]
    fn rejects_unknown_blocks_and_limit_overruns() {
        let input = document(json!([{"type": "iframe"}]));
        assert!(parse_and_validate(&input).is_err());

        let too_long = document(json!([
            {"type": "paragraph", "content": [{"type": "text", "text": "x".repeat(MAX_TEXT_CHARS + 1)}]}
        ]));
        assert_eq!(parse_and_validate(&too_long), Err(ContentError::TooLarge));
    }

    #[test]
    fn normalizes_titles() {
        assert_eq!(clean_title("  hello\nworld  ").unwrap(), "hello world");
        assert!(clean_title(&"x".repeat(201)).is_err());
    }

    #[test]
    fn empty_editor_input_is_a_valid_empty_document() {
        let valid = parse_and_validate("").unwrap();
        assert_eq!(valid.json, empty_doc());
        assert!(valid.text.is_empty());
    }
}
