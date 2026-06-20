use blake3::Hasher;
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

const ID_NAMESPACE: Uuid = Uuid::from_u128(0x6ba7b8109dad11d180b400c04fd430c8);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Chunk {
    pub id: String,
    pub text: String,
    pub source: String,
    pub section: Option<String>,
    pub line_start: usize,
    pub line_end: usize,
    pub metadata: HashMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Frontmatter {
    pub data: HashMap<String, serde_json::Value>,
}

#[derive(Debug, thiserror::Error)]
pub enum ChunkerError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Frontmatter parse error: {0}")]
    Frontmatter(String),
}

pub fn parse_frontmatter(content: &str) -> (Frontmatter, String) {
    let mut data = HashMap::new();
    let body = if content.starts_with("---") {
        if let Some(end) = content.find("\n---\n") {
            let fm = &content[3..end];
            if let Ok(value) = serde_yaml::from_str::<serde_yaml::Value>(fm) {
                if let serde_yaml::Value::Mapping(map) = value {
                    for (k, v) in map {
                        if let serde_yaml::Value::String(key) = k {
                            if let Ok(json_val) = serde_json::to_value(&v) {
                                data.insert(key, json_val);
                            }
                        }
                    }
                }
            }
            content[end + 5..].to_string()
        } else {
            content.to_string()
        }
    } else {
        content.to_string()
    };
    (Frontmatter { data }, body)
}

pub fn extract_wiki_links(text: &str) -> Vec<String> {
    // [[Target|Display]] or [[Target]]
    lazy_static::lazy_static! {
        static ref RE: Regex = Regex::new(r"\[\[([^\]|]+)(?:\|[^\]]+)?\]\]").unwrap();
    }
    RE.captures_iter(text)
        .filter_map(|c| c.get(1).map(|m| m.as_str().trim().to_string()))
        .collect()
}

fn make_id(path: &str, index: usize, text: &str, version: &str) -> String {
    let mut hasher = Hasher::new();
    hasher.update(path.as_bytes());
    hasher.update(&index.to_le_bytes());
    hasher.update(text.as_bytes());
    hasher.update(version.as_bytes());
    let name = hasher.finalize().to_hex().to_string();
    Uuid::new_v5(&ID_NAMESPACE, name.as_bytes()).to_string()
}

fn line_number(content: &str, byte_pos: usize) -> usize {
    content[..byte_pos.min(content.len())].lines().count()
}

pub fn chunk_markdown_headers(
    source: &str,
    content: &str,
    header_depth: usize,
    base_metadata: HashMap<String, serde_json::Value>,
) -> Vec<Chunk> {
    let mut chunks = Vec::new();
    let mut current_section: Option<String> = None;
    let mut current_lines: Vec<String> = Vec::new();
    let mut current_start_line: usize = 1;
    let mut chunk_index = 0;

    let max_level = header_depth.max(1).min(6);
    let mut line_no: usize = 1;

    fn flush_chunk(
        chunks: &mut Vec<Chunk>,
        source: &str,
        section: &Option<String>,
        lines: &mut Vec<String>,
        start_line: usize,
        end_line: usize,
        base_metadata: &HashMap<String, serde_json::Value>,
        index: &mut usize,
        version: &str,
    ) {
        let body = lines.join("\n").trim().to_string();
        if body.is_empty() {
            lines.clear();
            return;
        }
        let mut metadata = base_metadata.clone();
        metadata.insert("chunk_index".to_string(), serde_json::json!(*index));
        let id = make_id(source, *index, &body, version);
        chunks.push(Chunk {
            id,
            text: body,
            source: source.to_string(),
            section: section.clone(),
            line_start: start_line,
            line_end: end_line,
            metadata,
        });
        *index += 1;
        lines.clear();
    }

    for line in content.lines() {
        let trimmed = line.trim();
        let is_header = trimmed.starts_with('#') && {
            let hashes: usize = trimmed.chars().take_while(|&c| c == '#').count();
            hashes > 0
                && hashes <= max_level
                && trimmed
                    .chars()
                    .nth(hashes)
                    .map_or(false, |c| c.is_whitespace())
        };

        if is_header {
            flush_chunk(
                &mut chunks,
                source,
                &current_section,
                &mut current_lines,
                current_start_line,
                line_no.saturating_sub(1).max(1),
                &base_metadata,
                &mut chunk_index,
                "v1",
            );
            current_section = Some(trimmed.trim_start_matches('#').trim().to_string());
            current_start_line = line_no;
        }

        current_lines.push(line.to_string());
        line_no += 1;
    }

    flush_chunk(
        &mut chunks,
        source,
        &current_section,
        &mut current_lines,
        current_start_line,
        line_no.saturating_sub(1).max(1),
        &base_metadata,
        &mut chunk_index,
        "v1",
    );

    chunks
}

pub fn chunk_recursive(
    source: &str,
    content: &str,
    size: usize,
    overlap: usize,
    base_metadata: HashMap<String, serde_json::Value>,
) -> Vec<Chunk> {
    let lines: Vec<&str> = content.lines().collect();
    let effective_size = size.max(100);
    let effective_overlap = overlap.min(effective_size / 2);
    let step = effective_size.saturating_sub(effective_overlap).max(1);

    let mut chunks = Vec::new();
    let mut index = 0;
    let mut start = 0;

    while start < lines.len() {
        let end = (start + effective_size).min(lines.len());
        let slice = &lines[start..end];
        let body = slice.join("\n").trim().to_string();
        if !body.is_empty() {
            let mut metadata = base_metadata.clone();
            metadata.insert("chunk_index".to_string(), serde_json::json!(index));
            let id = make_id(source, index, &body, "v1");
            chunks.push(Chunk {
                id,
                text: body,
                source: source.to_string(),
                section: None,
                line_start: start + 1,
                line_end: end,
                metadata,
            });
            index += 1;
        }
        start += step;
        if end >= lines.len() {
            break;
        }
    }

    chunks
}

// Lightweight AST-based extraction: tables are kept inside their header section.
// We leave tables untouched because header chunking already groups by section.
pub struct MarkdownAstSummary {
    pub headers: Vec<(usize, String)>,
    pub wiki_links: Vec<String>,
}

pub fn summarize_ast(content: &str) -> MarkdownAstSummary {
    let parser = Parser::new(content);
    let mut headers = Vec::new();
    let mut in_header = false;
    let mut header_level = 0usize;
    let mut header_text = String::new();

    for event in parser {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                in_header = true;
                header_level = level as usize;
                header_text.clear();
            }
            Event::End(TagEnd::Heading(_)) => {
                if in_header {
                    headers.push((header_level, header_text.trim().to_string()));
                    in_header = false;
                    header_text.clear();
                }
            }
            Event::Text(t) => {
                if in_header {
                    header_text.push_str(&t);
                }
            }
            _ => {}
        }
    }

    let wiki_links = extract_wiki_links(content);
    MarkdownAstSummary {
        headers,
        wiki_links,
    }
}
