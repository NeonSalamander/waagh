use crate::db::ScoredPoint;
use anyhow::{Context, Result};
use comfy_table::{ContentArrangement, Table};
use serde_json::json;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub enum OutputFormat {
    Json,
    Markdown,
    Table,
    Raw,
}

impl From<crate::cli::OutputFormat> for OutputFormat {
    fn from(f: crate::cli::OutputFormat) -> Self {
        match f {
            crate::cli::OutputFormat::Json => OutputFormat::Json,
            crate::cli::OutputFormat::Markdown => OutputFormat::Markdown,
            crate::cli::OutputFormat::Table => OutputFormat::Table,
            crate::cli::OutputFormat::Raw => OutputFormat::Raw,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RankedResult {
    pub rank: usize,
    pub score: f32,
    pub id: String,
    pub source: String,
    pub section: Option<String>,
    pub line_start: usize,
    pub line_end: usize,
    pub metadata: HashMap<String, serde_json::Value>,
    pub text: String,
}

impl RankedResult {
    pub fn from_scored(rank: usize, point: ScoredPoint) -> Self {
        let payload = point.payload.clone();
        let source = payload
            .get("source")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let section = payload
            .get("section")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let line_start = payload
            .get("line_start")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as usize;
        let line_end = payload
            .get("line_end")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as usize;
        let text = payload
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let mut metadata = payload.clone();
        metadata.remove("text");
        metadata.remove("source");
        metadata.remove("section");
        metadata.remove("line_start");
        metadata.remove("line_end");
        RankedResult {
            rank,
            score: point.score,
            id: point.id,
            source,
            section,
            line_start,
            line_end,
            metadata,
            text,
        }
    }
}

pub fn render(results: &[RankedResult], format: OutputFormat, query: &str) -> Result<()> {
    match format {
        OutputFormat::Json => render_json(results),
        OutputFormat::Markdown => render_markdown(results, query),
        OutputFormat::Table => render_table(results),
        OutputFormat::Raw => render_raw(results),
    }
}

fn render_json(results: &[RankedResult]) -> Result<()> {
    let json: Vec<serde_json::Value> = results
        .iter()
        .map(|r| {
            json!({
                "rank": r.rank,
                "score": round_score(r.score),
                "id": r.id,
                "source": r.source,
                "section": r.section,
                "line_start": r.line_start,
                "line_end": r.line_end,
                "metadata": r.metadata,
                "text": r.text
            })
        })
        .collect();
    let text = serde_json::to_string_pretty(&json).context("Failed to serialize JSON")?;
    println!("{}", text);
    Ok(())
}

fn render_markdown(results: &[RankedResult], query: &str) -> Result<()> {
    println!("# Search results: \"{}\"\n", query);
    if results.is_empty() {
        println!("_No results found._");
        return Ok(());
    }
    for r in results {
        let section_line = r
            .section
            .as_ref()
            .map(|s| format!(" / {}", s))
            .unwrap_or_default();
        println!(
            "## {}. [{:.2}] {}{}",
            r.rank, r.score, r.source, section_line
        );
        let loc = if r.line_start > 0 {
            format!(" (lines {}–{})", r.line_start, r.line_end)
        } else {
            String::new()
        };
        let preview = compact_preview(&r.text, 240);
        println!("{}{}\n", preview, loc);
    }
    println!("_Full text: `--format raw`_");
    Ok(())
}

fn render_table(results: &[RankedResult]) -> Result<()> {
    if results.is_empty() {
        println!("No results found.");
        return Ok(());
    }
    let mut table = Table::new();
    table.set_content_arrangement(ContentArrangement::Dynamic);
    table.set_header(vec!["Rank", "Score", "Source", "Preview"]);
    for r in results {
        let preview = if r.text.chars().count() > 80 {
            format!("{}...", truncate_chars(&r.text, 80))
        } else {
            r.text.clone()
        };
        table.add_row(vec![
            r.rank.to_string(),
            format!("{:.2}", r.score),
            r.source.clone(),
            preview,
        ]);
    }
    println!("{}", table);
    Ok(())
}

fn render_raw(results: &[RankedResult]) -> Result<()> {
    if results.is_empty() {
        return Ok(());
    }
    let texts: Vec<&str> = results.iter().map(|r| r.text.as_str()).collect();
    println!("{}", texts.join("\n\n---\n\n"));
    Ok(())
}

fn round_score(s: f32) -> f32 {
    (s * 100.0).round() / 100.0
}

fn compact_preview(text: &str, limit: usize) -> String {
    let single = text.lines().next().unwrap_or("").trim();
    truncate_chars(single, limit)
}

fn truncate_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(limit).collect::<String>())
    }
}
