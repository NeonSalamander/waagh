use anyhow::{Context, Result};
use async_trait::async_trait;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use tracing::{debug, warn};

const BATCH_SIZE: usize = 100;
const MAX_CONCURRENT: usize = 5;
const MAX_RETRIES: usize = 3;

#[derive(Debug, thiserror::Error)]
pub enum EmbedderError {
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("API error: {message} (type: {code:?})")]
    Api {
        message: String,
        code: Option<String>,
    },
    #[error("Invalid embedding dimensions: expected {expected}, got {got}")]
    InvalidDimensions { expected: usize, got: usize },
    #[error("Batch returned no embeddings")]
    EmptyBatch,
}

#[derive(Clone, Debug, Serialize)]
struct EmbeddingRequest {
    model: String,
    input: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct EmbeddingObject {
    embedding: Vec<f32>,
    index: usize,
}

#[derive(Clone, Debug, Deserialize)]
struct EmbeddingUsage {
    prompt_tokens: Option<u64>,
    total_tokens: Option<u64>,
}

#[derive(Clone, Debug, Deserialize)]
struct EmbeddingResponse {
    data: Vec<EmbeddingObject>,
    usage: Option<EmbeddingUsage>,
    error: Option<ApiError>,
}

#[derive(Clone, Debug, Deserialize)]
struct ApiError {
    message: String,
    #[serde(rename = "type", default)]
    code: Option<String>,
}

#[async_trait]
pub trait Embedder: Send + Sync {
    async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>>;

    async fn embed_query(&self, query: &str) -> Result<Vec<f32>> {
        let res = self.embed_batch(&[query.to_string()]).await?;
        res.into_iter().next().context("Empty query embedding")
    }

    fn model_id(&self) -> &str;
    fn dimensions(&self) -> usize;
}

#[derive(Clone, Debug)]
pub struct OpenAiEmbedder {
    client: Client,
    api_url: String,
    api_key: String,
    model: String,
    dimensions: usize,
    prefix_passage: Option<String>,
    prefix_query: Option<String>,
}

impl OpenAiEmbedder {
    pub fn new(
        api_url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
        dimensions: usize,
        timeout_sec: u64,
    ) -> Result<Self> {
        let model = model.into();
        let is_e5 = model.to_lowercase().contains("e5");
        let prefix_passage = if is_e5 {
            Some("passage: ".to_string())
        } else {
            None
        };
        let prefix_query = if is_e5 {
            Some("query: ".to_string())
        } else {
            None
        };

        let client = Client::builder()
            .timeout(Duration::from_secs(timeout_sec))
            .use_rustls_tls()
            .build()
            .context("Failed to create HTTP client")?;

        Ok(Self {
            client,
            api_url: api_url.into(),
            api_key: api_key.into(),
            model,
            dimensions,
            prefix_passage,
            prefix_query,
        })
    }

    fn prepare_texts(&self, texts: &[String], is_query: bool) -> Vec<String> {
        let prefix = if is_query {
            self.prefix_query.as_deref()
        } else {
            self.prefix_passage.as_deref()
        };
        texts
            .iter()
            .map(|t| match prefix {
                Some(p) => format!("{}{}", p, t),
                None => t.clone(),
            })
            .collect()
    }

    async fn request_embeddings(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>, EmbedderError> {
        let url = format!("{}/embeddings", self.api_url.trim_end_matches('/'));
        let req_body = EmbeddingRequest {
            model: self.model.clone(),
            input: texts,
        };

        debug!(url = %url, batch = req_body.input.len(), "Sending embeddings request");

        let response = self
            .client
            .post(&url)
            .bearer_auth(&self.api_key)
            .json(&req_body)
            .send()
            .await?;

        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(EmbedderError::Api {
                message: format!("HTTP {}: {}", status, text),
                code: None,
            });
        }

        let parsed: EmbeddingResponse = response.json().await?;
        if let Some(err) = parsed.error {
            return Err(EmbedderError::Api {
                message: err.message,
                code: err.code,
            });
        }

        let mut embeddings = parsed.data;
        embeddings.sort_by_key(|e| e.index);

        let dims_check = embeddings.first().map(|e| e.embedding.len()).unwrap_or(0);
        if dims_check != self.dimensions && dims_check != 0 {
            if self.dimensions == 0 {
                // first load, dimensions unknown — allow
            } else {
                return Err(EmbedderError::InvalidDimensions {
                    expected: self.dimensions,
                    got: dims_check,
                });
            }
        }

        if embeddings.len() != req_body.input.len() {
            return Err(EmbedderError::Api {
                message: format!(
                    "Embedding count mismatch: sent {}, received {}",
                    req_body.input.len(),
                    embeddings.len()
                ),
                code: None,
            });
        }

        Ok(embeddings.into_iter().map(|e| e.embedding).collect())
    }
}

#[async_trait]
impl Embedder for OpenAiEmbedder {
    async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }

        let prepared = self.prepare_texts(texts, false);
        let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT));

        let mut handles = Vec::new();
        for chunk in prepared.chunks(BATCH_SIZE) {
            let chunk = chunk.to_vec();
            let this = self.clone();
            let permit = semaphore.clone().acquire_owned().await?;
            handles.push(tokio::spawn(async move {
                let _permit = permit;
                let mut last_err: Option<EmbedderError> = None;
                for attempt in 0..MAX_RETRIES {
                    match this.request_embeddings(chunk.clone()).await {
                        Ok(res) => return Ok(res),
                        Err(err) => {
                            warn!(attempt = attempt + 1, error = %err, "Embeddings request failed");
                            last_err = Some(err);
                            tokio::time::sleep(Duration::from_millis(500 * (attempt as u64 + 1))).await;
                        }
                    }
                }
                Err(last_err.unwrap_or_else(|| EmbedderError::EmptyBatch))
            }));
        }

        let mut all: Vec<Vec<Vec<f32>>> = Vec::new();
        for handle in handles {
            let batch = handle
                .await
                .map_err(|e| anyhow::anyhow!("Join error: {}", e))??;
            all.push(batch);
        }

        Ok(all.into_iter().flatten().collect())
    }

    async fn embed_query(&self, query: &str) -> Result<Vec<f32>> {
        if query.is_empty() {
            anyhow::bail!("Query cannot be empty");
        }
        let prepared = self.prepare_texts(&[query.to_string()], true);
        let embeddings = self.request_embeddings(prepared).await?;
        embeddings
            .into_iter()
            .next()
            .context("Empty query embedding")
    }

    fn model_id(&self) -> &str {
        &self.model
    }

    fn dimensions(&self) -> usize {
        self.dimensions
    }
}
