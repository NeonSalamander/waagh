use crate::config::ResolvedConfig;
use crate::db::VectorDb;
use crate::embedder::Embedder;
use crate::query::formatter::OutputFormat;
use crate::query::pipeline::{run, Options};
use anyhow::{Context, Result};
use std::sync::Arc;

pub async fn run_query_command(
    config: &ResolvedConfig,
    query: String,
    top_k: Option<usize>,
    filter: Vec<String>,
    format: Option<crate::cli::OutputFormat>,
    no_rerank: bool,
    reranker_top_k: Option<usize>,
    context_window: Option<usize>,
    min_score: f32,
    system_prompt: Option<String>,
    db: Arc<dyn VectorDb>,
    embedder: Arc<dyn Embedder>,
) -> Result<()> {
    let format = format.map(Into::into).unwrap_or(OutputFormat::Markdown);
    let opts = Options {
        query,
        top_k: top_k.unwrap_or(10),
        filter_raw: filter,
        format,
        no_rerank,
        reranker_top_k,
        context_window,
        min_score,
        system_prompt,
    };
    run(config, opts, db, embedder)
        .await
        .with_context(|| "Query execution failed")?;
    Ok(())
}
