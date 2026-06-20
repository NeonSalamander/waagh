pub mod pgvector;
pub mod qdrant;

use anyhow::Result;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum MatchValue {
    String(String),
    Integer(i64),
    Float(f64),
    Bool(bool),
}

#[derive(Clone, Debug)]
pub enum Condition {
    Eq { key: String, value: MatchValue },
    Ne { key: String, value: MatchValue },
    Gt { key: String, value: MatchValue },
    Gte { key: String, value: MatchValue },
    Lt { key: String, value: MatchValue },
    Lte { key: String, value: MatchValue },
    Regex { key: String, pattern: String },
}

#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub must: Vec<Condition>,
}

#[derive(Clone, Debug)]
pub struct Point {
    pub id: String,
    pub vector: Vec<f32>,
    pub payload: HashMap<String, serde_json::Value>,
}

#[derive(Clone, Debug)]
pub struct ScoredPoint {
    pub id: String,
    pub score: f32,
    pub payload: HashMap<String, serde_json::Value>,
}

#[async_trait]
pub trait VectorDb: Send + Sync {
    async fn create_collection(&self, name: &str, dimensions: usize) -> Result<()>;
    async fn upsert_points(&self, collection: &str, points: Vec<Point>) -> Result<()>;
    async fn delete_points(&self, collection: &str, ids: Vec<String>) -> Result<()>;
    async fn search(
        &self,
        collection: &str,
        vector: &[f32],
        filter: Filter,
        top_k: usize,
    ) -> Result<Vec<ScoredPoint>>;
    async fn update_alias(&self, alias: &str, target: &str) -> Result<()>;
    async fn get_collection_by_alias(&self, alias: &str) -> Result<String>;
    async fn count(&self, collection: &str) -> Result<u64>;
    async fn collection_exists(&self, name: &str) -> Result<bool>;
}

pub async fn create_db(
    provider: &str,
    url: &str,
    api_key: Option<String>,
    timeout_sec: u64,
) -> Result<Arc<dyn VectorDb>> {
    match provider {
        "qdrant" => Ok(Arc::new(qdrant::QdrantClient::new(
            url,
            api_key,
            timeout_sec,
        )?)),
        "pgvector" => Ok(Arc::new(pgvector::PgvectorDb::new(url, timeout_sec).await?)),
        other => Err(anyhow::anyhow!("Unknown database provider: {}", other)),
    }
}

pub fn sanitize_table_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}
