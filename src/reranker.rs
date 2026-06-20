use anyhow::{Context, Result};
use async_trait::async_trait;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tracing::{debug, warn};

#[derive(Debug, thiserror::Error)]
pub enum RerankerError {
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("API error: {message}")]
    Api { message: String },
    #[error("Empty reranker response")]
    EmptyResponse,
}

#[async_trait]
pub trait Reranker: Send + Sync {
    async fn rerank(&self, query: &str, documents: Vec<String>) -> Result<Vec<usize>>;
    fn model_id(&self) -> &str;
    fn is_enabled(&self) -> bool;
}

#[derive(Clone, Debug, Serialize)]
struct JinaRerankRequest {
    model: String,
    query: String,
    documents: Vec<String>,
    top_n: Option<usize>,
}

#[derive(Clone, Debug, Deserialize)]
struct JinaRerankResult {
    index: usize,
    relevance_score: f64,
}

#[derive(Clone, Debug, Deserialize)]
struct JinaRerankResponse {
    results: Vec<JinaRerankResult>,
    #[serde(default)]
    error: Option<ApiError>,
}

#[derive(Clone, Debug, Deserialize)]
struct ApiError {
    message: String,
}

#[derive(Clone, Debug)]
pub struct ApiReranker {
    client: Client,
    api_url: String,
    api_key: String,
    model: String,
    top_k: usize,
    timeout_sec: u64,
}

impl ApiReranker {
    pub fn new(
        api_url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
        top_k: usize,
        timeout_sec: u64,
    ) -> Result<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(timeout_sec))
            .use_rustls_tls()
            .build()
            .context("Failed to create reranker HTTP client")?;
        Ok(Self {
            client,
            api_url: api_url.into().trim_end_matches('/').to_string(),
            api_key: api_key.into(),
            model: model.into(),
            top_k,
            timeout_sec,
        })
    }

    fn endpoint(&self) -> String {
        // Try Jina-style /rerank first, then Cohere-style /v1/rerank
        let candidates = [
            format!("{}/rerank", self.api_url),
            format!("{}/v1/rerank", self.api_url),
        ];
        // Use first preferred endpoint; actual path selection logic is in request
        candidates
            .into_iter()
            .next()
            .unwrap_or_else(|| format!("{}/rerank", self.api_url))
    }

    async fn try_request(
        &self,
        url: &str,
        body: &JinaRerankRequest,
    ) -> Result<JinaRerankResponse, RerankerError> {
        let mut req = self.client.post(url).json(body);
        if !self.api_key.is_empty() && self.api_key != "ollama" {
            req = req.bearer_auth(&self.api_key);
        }
        let resp = req.send().await?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(RerankerError::Api {
                message: format!("HTTP {}: {}", status, text),
            });
        }
        let parsed: JinaRerankResponse = resp.json().await?;
        if let Some(err) = parsed.error {
            return Err(RerankerError::Api {
                message: err.message,
            });
        }
        Ok(parsed)
    }

    async fn request(
        &self,
        query: &str,
        documents: Vec<String>,
    ) -> Result<JinaRerankResponse, RerankerError> {
        let body = JinaRerankRequest {
            model: self.model.clone(),
            query: query.to_string(),
            documents: documents.clone(),
            top_n: Some(documents.len()),
        };

        let endpoints = [
            format!("{}/rerank", self.api_url),
            format!("{}/v1/rerank", self.api_url),
        ];
        let mut last_err: Option<RerankerError> = None;
        for url in endpoints.iter() {
            debug!(url = %url, "Trying reranker endpoint");
            match self.try_request(url, &body).await {
                Ok(resp) => return Ok(resp),
                Err(err) => {
                    warn!(url = %url, error = %err, "Reranker endpoint unavailable");
                    last_err = Some(err);
                }
            }
        }
        Err(last_err.unwrap_or(RerankerError::EmptyResponse))
    }
}

#[async_trait]
impl Reranker for ApiReranker {
    async fn rerank(&self, query: &str, documents: Vec<String>) -> Result<Vec<usize>> {
        if documents.is_empty() {
            return Ok(Vec::new());
        }

        let max_batch = 100;
        let mut all_results: Vec<(usize, f64)> = Vec::new();
        for (batch_idx, chunk) in documents.chunks(max_batch).enumerate() {
            let offset = batch_idx * max_batch;
            let resp = self.request(query, chunk.to_vec()).await?;
            for r in resp.results {
                all_results.push((r.index + offset, r.relevance_score));
            }
        }

        all_results.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        Ok(all_results.into_iter().map(|(idx, _)| idx).collect())
    }

    fn model_id(&self) -> &str {
        &self.model
    }

    fn is_enabled(&self) -> bool {
        true
    }
}

// Null reranker returns the original order.
pub struct NullReranker;

#[async_trait]
impl Reranker for NullReranker {
    async fn rerank(&self, _query: &str, documents: Vec<String>) -> Result<Vec<usize>> {
        Ok((0..documents.len()).collect())
    }

    fn model_id(&self) -> &str {
        "disabled"
    }

    fn is_enabled(&self) -> bool {
        false
    }
}
