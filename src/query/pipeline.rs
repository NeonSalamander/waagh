use crate::config::ResolvedConfig;
use crate::db::{ScoredPoint, VectorDb};
use crate::embedder::Embedder;
use crate::query::filter;
use crate::query::formatter::{render, OutputFormat, RankedResult};
use crate::reranker::{ApiReranker, Reranker};
use crate::state::load_state;
use anyhow::{bail, Context, Result};
use std::sync::Arc;
use tracing::{info, warn};

#[derive(Clone, Debug)]
pub struct Options {
    pub query: String,
    pub top_k: usize,
    pub filter_raw: Vec<String>,
    pub format: OutputFormat,
    pub no_rerank: bool,
    pub reranker_top_k: Option<usize>,
    pub context_window: Option<usize>,
    pub min_score: f32,
    pub system_prompt: Option<String>,
}

pub async fn run(
    config: &ResolvedConfig,
    opts: Options,
    db: Arc<dyn VectorDb>,
    embedder: Arc<dyn Embedder>,
) -> Result<()> {
    let query = opts.query.trim();
    if query.is_empty() {
        bail!("Query cannot be empty");
    }

    let state = load_state(&config.project_root)
        .with_context(|| "Index not found. Run `waagh build` first.")?;
    if state.last_build.is_none() {
        bail!("Index not found. Run `waagh build` first.");
    }

    let state_model = state
        .embedding_model
        .as_deref()
        .unwrap_or(&config.embedding_model);
    if state_model != config.embedding_model {
        bail!(
            "Model mismatch: index was built with '{}', but query uses '{}'. \
             Run `waagh build` to rebuild.",
            state_model,
            config.embedding_model
        );
    }

    let state_dims = state
        .embedding_dimensions
        .unwrap_or(config.embedding_dimensions);
    if state_dims != config.embedding_dimensions {
        bail!(
            "Dimension mismatch: index {}, configuration {}.",
            state_dims,
            config.embedding_dimensions
        );
    }

    let collection = config
        .collection
        .clone()
        .or_else(|| state.active_collection.clone())
        .unwrap_or_else(|| config.db_collection_or_table());

    let target = db
        .get_collection_by_alias(&collection)
        .await
        .with_context(|| {
            format!(
                "Collection/table '{}' not found in the database. Run `waagh build`.",
                collection
            )
        })?;

    if !db
        .collection_exists(&target)
        .await
        .with_context(|| "Failed to check collection existence")?
    {
        bail!(
            "Collection '{}' not found in the database. Run `waagh build`.",
            target
        );
    }

    info!(collection = %collection, target = %target, "Searching collection");

    let query_vector = embedder.embed_query(query).await?;

    let db_filter = filter::parse(&opts.filter_raw)?;

    let search_k = if config.reranker_enabled && !opts.no_rerank {
        opts.reranker_top_k
            .unwrap_or(config.reranker_top_k)
            .max(opts.top_k)
    } else {
        opts.top_k
    };

    let mut candidates = db
        .search(&target, &query_vector, db_filter.clone(), search_k)
        .await?;

    // Additional client-side filtering (safeguard for Qdrant + Ne/Regex).
    candidates.retain(|p| filter::matches_payload(&p.payload, &db_filter));

    // Min-score cutoff (cosine similarity).
    candidates.retain(|p| p.score >= opts.min_score);

    let reranked = if config.reranker_enabled && !opts.no_rerank && !candidates.is_empty() {
        rerank_results(query, &candidates, config)
            .await
            .unwrap_or_else(|e| {
                warn!(
                    "Reranker unavailable: {}. Returning vector search results.",
                    e
                );
                candidates.clone()
            })
    } else {
        candidates
    };

    let results: Vec<RankedResult> = reranked
        .into_iter()
        .filter(|p| p.score >= opts.min_score)
        .take(opts.top_k)
        .enumerate()
        .map(|(i, p)| RankedResult::from_scored(i + 1, p))
        .collect();

    info!("Found {} results", results.len());
    render(&results, opts.format, query)?;

    if opts.system_prompt.is_some() {
        let _ctx = crate::query::context_builder::build_context(
            &results,
            opts.context_window.unwrap_or(4000),
        );
    }

    Ok(())
}

async fn rerank_results(
    query: &str,
    candidates: &[ScoredPoint],
    config: &ResolvedConfig,
) -> Result<Vec<ScoredPoint>> {
    let reranker = ApiReranker::new(
        &config.reranker_api_url,
        &config.reranker_api_key,
        &config.reranker_model,
        config.reranker_top_k,
        config.reranker_timeout_sec,
    )?;

    if candidates.is_empty() {
        return Ok(Vec::new());
    }

    let docs: Vec<String> = candidates
        .iter()
        .map(|p| {
            p.payload
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        })
        .collect();

    let order = reranker.rerank(query, docs).await?;
    let mut reranked = Vec::with_capacity(candidates.len());
    for &idx in &order {
        if let Some(point) = candidates.get(idx) {
            reranked.push(point.clone());
        }
    }
    Ok(reranked)
}
