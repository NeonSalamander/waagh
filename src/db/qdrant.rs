use crate::db::{Condition, Filter, MatchValue, Point, ScoredPoint, VectorDb};
use anyhow::{Context, Result};
use async_trait::async_trait;
use reqwest::Client;
use serde_json::json;
use std::collections::HashMap;
use std::time::Duration;
use tracing::{debug, info};

#[derive(Debug, thiserror::Error)]
pub enum QdrantError {
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("API error: {message}, status: {status:?}")]
    Api {
        message: String,
        status: Option<u16>,
    },
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

fn match_value_to_json(value: &MatchValue) -> serde_json::Value {
    match value {
        MatchValue::String(s) => json!(s),
        MatchValue::Integer(i) => json!(i),
        MatchValue::Float(f) => json!(f),
        MatchValue::Bool(b) => json!(b),
    }
}

fn condition_to_qdrant(cond: &Condition) -> Option<serde_json::Value> {
    match cond {
        Condition::Eq { key, value } => Some(json!({
            "key": key,
            "match": { "value": match_value_to_json(value) }
        })),
        Condition::Gt { key, value } => Some(json!({
            "key": key,
            "range": { "gt": match_value_to_json(value) }
        })),
        Condition::Gte { key, value } => Some(json!({
            "key": key,
            "range": { "gte": match_value_to_json(value) }
        })),
        Condition::Lt { key, value } => Some(json!({
            "key": key,
            "range": { "lt": match_value_to_json(value) }
        })),
        Condition::Lte { key, value } => Some(json!({
            "key": key,
            "range": { "lte": match_value_to_json(value) }
        })),
        // Qdrant RocksDB payload does not support regex/not-equal as-is — filter client-side.
        Condition::Ne { .. } | Condition::Regex { .. } => None,
    }
}

#[derive(Clone, Debug)]
pub struct QdrantClient {
    client: Client,
    base_url: String,
    api_key: Option<String>,
}

impl QdrantClient {
    pub fn new(
        base_url: impl Into<String>,
        api_key: Option<String>,
        timeout_sec: u64,
    ) -> Result<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(timeout_sec))
            .use_rustls_tls()
            .build()
            .context("Failed to create Qdrant HTTP client")?;
        Ok(Self {
            client,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_key,
        })
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        let mut builder = self.client.request(method, self.url(path));
        if let Some(key) = &self.api_key {
            builder = builder.header("api-key", key.clone());
        }
        builder.header("Content-Type", "application/json")
    }

    async fn check_response(
        &self,
        response: reqwest::Response,
    ) -> Result<serde_json::Value, QdrantError> {
        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            return Err(QdrantError::Api {
                message: text,
                status: Some(status.as_u16()),
            });
        }
        if text.trim().is_empty() {
            return Ok(json!({"status": "ok"}));
        }
        Ok(serde_json::from_str(&text)?)
    }
}

#[async_trait]
impl VectorDb for QdrantClient {
    async fn create_collection(&self, name: &str, dimensions: usize) -> Result<()> {
        let body = json!({
            "vectors": {
                "size": dimensions,
                "distance": "Cosine"
            }
        });
        let resp = self
            .request(reqwest::Method::PUT, &format!("/collections/{}", name))
            .json(&body)
            .send()
            .await
            .map_err(QdrantError::Http)?;
        self.check_response(resp).await?;
        info!(collection = name, dimensions, "Qdrant collection created");
        Ok(())
    }

    async fn upsert_points(&self, collection: &str, points: Vec<Point>) -> Result<()> {
        if points.is_empty() {
            return Ok(());
        }
        let batch_size = 100;
        for chunk in points.chunks(batch_size) {
            let batch: Vec<serde_json::Value> = chunk
                .iter()
                .map(|p| {
                    json!({
                        "id": p.id,
                        "vector": p.vector,
                        "payload": p.payload
                    })
                })
                .collect();
            let body = json!({ "points": batch });
            debug!(
                collection,
                batch_len = chunk.len(),
                "Uploading batch to Qdrant"
            );
            let resp = self
                .request(
                    reqwest::Method::PUT,
                    &format!("/collections/{}/points?wait=true", collection),
                )
                .json(&body)
                .send()
                .await
                .map_err(QdrantError::Http)?;
            self.check_response(resp).await?;
        }
        Ok(())
    }

    async fn delete_points(&self, collection: &str, ids: Vec<String>) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let body = json!({"points": ids});
        let resp = self
            .request(
                reqwest::Method::POST,
                &format!("/collections/{}/points/delete", collection),
            )
            .json(&body)
            .send()
            .await
            .map_err(QdrantError::Http)?;
        self.check_response(resp).await?;
        Ok(())
    }

    async fn search(
        &self,
        collection: &str,
        vector: &[f32],
        filter: Filter,
        top_k: usize,
    ) -> Result<Vec<ScoredPoint>> {
        let mut body = json!({
            "vector": vector,
            "limit": top_k,
            "with_payload": true
        });
        if !filter.must.is_empty() {
            let conditions: Vec<serde_json::Value> =
                filter.must.iter().filter_map(condition_to_qdrant).collect();
            if !conditions.is_empty() {
                body["filter"] = json!({ "must": conditions });
            }
        }
        let resp = self
            .request(
                reqwest::Method::POST,
                &format!("/collections/{}/points/search", collection),
            )
            .json(&body)
            .send()
            .await
            .map_err(QdrantError::Http)?;
        let json = self.check_response(resp).await?;
        let results: Vec<serde_json::Value> =
            serde_json::from_value(json["result"].clone()).unwrap_or_default();
        let mut scored = Vec::new();
        for r in results {
            let payload: HashMap<String, serde_json::Value> =
                serde_json::from_value(r.get("payload").cloned().unwrap_or_default())
                    .unwrap_or_default();
            let id = extract_id(r.get("id"));
            let score = r["score"].as_f64().unwrap_or(0.0) as f32;
            scored.push(ScoredPoint { id, score, payload });
        }
        Ok(scored)
    }

    async fn update_alias(&self, alias: &str, target: &str) -> Result<()> {
        let body = json!({
            "actions": [
                {
                    "create_alias": {
                        "alias_name": alias,
                        "collection_name": target
                    }
                }
            ]
        });
        let resp = self
            .request(reqwest::Method::POST, "/collections/aliases")
            .json(&body)
            .send()
            .await
            .map_err(QdrantError::Http)?;
        self.check_response(resp).await?;
        info!(alias, target, "Qdrant alias updated");
        Ok(())
    }

    async fn get_collection_by_alias(&self, alias: &str) -> Result<String> {
        let resp = self
            .request(reqwest::Method::GET, &format!("/collections/{}", alias))
            .send()
            .await
            .map_err(QdrantError::Http)?;
        let json = self.check_response(resp).await?;
        let name = json["result"]["name"].as_str().unwrap_or(alias).to_string();
        Ok(name)
    }

    async fn count(&self, collection: &str) -> Result<u64> {
        let resp = self
            .request(
                reqwest::Method::GET,
                &format!("/collections/{}/points/count", collection),
            )
            .send()
            .await
            .map_err(QdrantError::Http)?;
        let json = self.check_response(resp).await?;
        let count = json["result"]["count"].as_u64().unwrap_or(0);
        Ok(count)
    }

    async fn collection_exists(&self, name: &str) -> Result<bool> {
        let resp = self
            .request(reqwest::Method::GET, &format!("/collections/{}", name))
            .send()
            .await
            .map_err(QdrantError::Http)?;
        match resp.status() {
            status if status.is_success() => Ok(true),
            reqwest::StatusCode::NOT_FOUND => Ok(false),
            _ => {
                let status = resp.status();
                let text = resp.text().await.unwrap_or_default();
                Err(anyhow::anyhow!(
                    "Qdrant collection check failed: {} - {}",
                    status,
                    text
                ))
            }
        }
    }
}

fn extract_id(value: Option<&serde_json::Value>) -> String {
    match value {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
        None => String::new(),
    }
}
