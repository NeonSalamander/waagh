use crate::db::{sanitize_table_name, Condition, Filter, MatchValue, Point, ScoredPoint, VectorDb};
use anyhow::{Context, Result};
use async_trait::async_trait;
use sqlx::{postgres::PgPoolOptions, Executor, Pool, Postgres, Row, Transaction};
use std::collections::HashMap;
use std::time::Duration;
use tracing::{debug, info, warn};

#[derive(Debug, thiserror::Error)]
pub enum PgvectorError {
    #[error("SQLx error: {0}")]
    Sqlx(#[from] sqlx::Error),
    #[error("Dimension mismatch: table {table} has {existing} dimensions, expected {expected}")]
    DimensionMismatch {
        table: String,
        existing: i32,
        expected: usize,
    },
}

#[derive(Clone, Debug)]
pub struct PgvectorDb {
    pool: Pool<Postgres>,
    alias_table: String,
}

impl PgvectorDb {
    pub async fn new(database_url: &str, timeout_sec: u64) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(10)
            .acquire_timeout(Duration::from_secs(timeout_sec))
            .connect(database_url)
            .await
            .context("Failed to connect to PostgreSQL")?;

        sqlx::query("CREATE EXTENSION IF NOT EXISTS vector")
            .execute(&pool)
            .await
            .context("Failed to create pgvector extension")?;

        let alias_table = "waagh_aliases".to_string();
        let create_alias = format!(
            "CREATE TABLE IF NOT EXISTS {} (
                alias TEXT PRIMARY KEY,
                target_table TEXT NOT NULL,
                updated_at TIMESTAMPTZ DEFAULT NOW()
            )",
            alias_table
        );
        sqlx::query(&create_alias)
            .execute(&pool)
            .await
            .context("Failed to create aliases table")?;

        Ok(Self { pool, alias_table })
    }

    fn table_name(&self, name: &str) -> String {
        sanitize_table_name(name)
    }

    async fn ensure_alias(&self, alias: &str, target: &str) -> Result<()> {
        let sql = format!(
            "INSERT INTO {} (alias, target_table) VALUES ($1, $2)
             ON CONFLICT (alias) DO UPDATE SET target_table = EXCLUDED.target_table, updated_at = NOW()",
            self.alias_table
        );
        sqlx::query(&sql)
            .bind(alias)
            .bind(target)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn get_existing_dimension(&self, table: &str) -> Result<Option<i32>> {
        let sql = "SELECT atttypmod FROM pg_attribute 
                   WHERE attrelid = $1::regclass AND attname = 'vector'";
        let row = sqlx::query(sql)
            .bind(table)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|r| r.get::<i32, _>("atttypmod")))
    }
}

fn match_value_sql(value: &MatchValue) -> String {
    match value {
        MatchValue::String(s) => format!("'{}'", s.replace('\'', "''")),
        MatchValue::Integer(i) => i.to_string(),
        MatchValue::Float(f) => f.to_string(),
        MatchValue::Bool(b) => b.to_string(),
    }
}

fn value_is_numeric(value: &MatchValue) -> bool {
    matches!(value, MatchValue::Integer(_) | MatchValue::Float(_))
}

fn condition_to_sql(cond: &Condition) -> Result<String> {
    match cond {
        Condition::Eq { key, value } => Ok(format!(
            "(payload->>'{}') = {}",
            key.replace('\'', "''"),
            match_value_sql(value)
        )),
        Condition::Ne { key, value } => {
            let cast = if value_is_numeric(value) {
                "::float"
            } else {
                "::text"
            };
            Ok(format!(
                "(payload->>'{}'){} <> {}",
                key.replace('\'', "''"),
                cast,
                match_value_sql(value)
            ))
        }
        Condition::Gt { key, value } => {
            if !value_is_numeric(value) {
                anyhow::bail!(
                    "String value '{}' cannot be compared with >",
                    match_value_sql(value)
                );
            }
            Ok(format!(
                "(payload->>'{}')::float > {}",
                key.replace('\'', "''"),
                match_value_sql(value)
            ))
        }
        Condition::Gte { key, value } => {
            if !value_is_numeric(value) {
                anyhow::bail!(
                    "String value '{}' cannot be compared with >=",
                    match_value_sql(value)
                );
            }
            Ok(format!(
                "(payload->>'{}')::float >= {}",
                key.replace('\'', "''"),
                match_value_sql(value)
            ))
        }
        Condition::Lt { key, value } => {
            if !value_is_numeric(value) {
                anyhow::bail!(
                    "String value '{}' cannot be compared with <",
                    match_value_sql(value)
                );
            }
            Ok(format!(
                "(payload->>'{}')::float < {}",
                key.replace('\'', "''"),
                match_value_sql(value)
            ))
        }
        Condition::Lte { key, value } => {
            if !value_is_numeric(value) {
                anyhow::bail!(
                    "String value '{}' cannot be compared with <=",
                    match_value_sql(value)
                );
            }
            Ok(format!(
                "(payload->>'{}')::float <= {}",
                key.replace('\'', "''"),
                match_value_sql(value)
            ))
        }
        Condition::Regex { key, pattern } => Ok(format!(
            "(payload->>'{}') ~ '{}'",
            key.replace('\'', "''"),
            pattern.replace('\'', "''")
        )),
    }
}

#[async_trait]
impl VectorDb for PgvectorDb {
    async fn create_collection(&self, name: &str, dimensions: usize) -> Result<()> {
        let table = self.table_name(name);

        // If table exists with different dimensions, drop and recreate
        if let Some(existing) = self.get_existing_dimension(&table).await? {
            if existing as usize != dimensions {
                warn!(
                    table = %table,
                    existing = existing,
                    expected = dimensions,
                    "Recreating pgvector table due to dimension mismatch"
                );
                let drop = format!("DROP TABLE IF EXISTS {}", table);
                sqlx::query(&drop).execute(&self.pool).await?;
            } else {
                // Same dimensions: truncate for full rebuild
                let truncate = format!("TRUNCATE TABLE {}", table);
                sqlx::query(&truncate).execute(&self.pool).await?;
                info!(table = %table, "Existing pgvector table cleared");
                return Ok(());
            }
        }

        let create_table = format!(
            "CREATE TABLE IF NOT EXISTS {} (
                id TEXT PRIMARY KEY,
                vector VECTOR({}),
                payload JSONB,
                source TEXT,
                created_at TIMESTAMPTZ DEFAULT NOW()
            )",
            table, dimensions
        );
        let create_index = format!(
            "CREATE INDEX IF NOT EXISTS idx_{}_vector ON {} USING ivfflat (vector vector_cosine_ops) WITH (lists = 100)",
            table, table
        );
        let mut tx = self.pool.begin().await?;
        tx.execute(create_table.as_str()).await?;
        tx.execute(create_index.as_str()).await?;
        tx.commit().await?;
        info!(table = %table, dimensions, "pgvector table created");
        Ok(())
    }

    async fn upsert_points(&self, collection: &str, points: Vec<Point>) -> Result<()> {
        if points.is_empty() {
            return Ok(());
        }
        let table = self.table_name(collection);
        let mut tx: Transaction<'_, Postgres> = self.pool.begin().await?;
        let sql = format!(
            "INSERT INTO {} (id, vector, payload, source)
             VALUES ($1, $2::vector, $3::jsonb, $4)
             ON CONFLICT (id) DO UPDATE SET
                 vector = EXCLUDED.vector,
                 payload = EXCLUDED.payload,
                 source = EXCLUDED.source,
                 created_at = NOW()",
            table
        );
        for p in points {
            let vector_str = format!(
                "[{}]",
                p.vector
                    .iter()
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            );
            let payload_json =
                serde_json::to_value(&p.payload).context("Failed to serialize payload")?;
            let source = p
                .payload
                .get("source")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            debug!(id = %p.id, table = %table, "Uploading point to pgvector");
            sqlx::query(&sql)
                .bind(&p.id)
                .bind(&vector_str)
                .bind(&payload_json)
                .bind(&source)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn delete_points(&self, collection: &str, ids: Vec<String>) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let table = self.table_name(collection);
        let sql = format!("DELETE FROM {} WHERE id = ANY($1)", table);
        let ids: Vec<String> = ids;
        sqlx::query(&sql).bind(&ids).execute(&self.pool).await?;
        Ok(())
    }

    async fn search(
        &self,
        collection: &str,
        vector: &[f32],
        filter: Filter,
        top_k: usize,
    ) -> Result<Vec<ScoredPoint>> {
        let table = self.table_name(collection);
        let vector_str = format!(
            "[{}]",
            vector
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(",")
        );

        let where_clause = if filter.must.is_empty() {
            String::new()
        } else {
            let parts: Result<Vec<String>> = filter.must.iter().map(condition_to_sql).collect();
            let parts = parts.context("Invalid filter")?;
            format!("WHERE {}", parts.join(" AND "))
        };

        let sql = format!(
            "SELECT id, payload, 1 - (vector <=> $1::vector) AS score
             FROM {}
             {}
             ORDER BY vector <=> $1::vector
             LIMIT $2",
            table, where_clause
        );
        debug!(sql = %sql, table = %table, top_k, "pgvector search");

        let query = sqlx::query(&sql).bind(&vector_str).bind(top_k as i64);
        let rows = query.fetch_all(&self.pool).await?;
        let mut results = Vec::with_capacity(rows.len());
        for row in rows {
            let id: String = row.get("id");
            let payload: serde_json::Value = row.get("payload");
            let payload: HashMap<String, serde_json::Value> =
                serde_json::from_value(payload).unwrap_or_default();
            let score: f64 = row.get("score");
            results.push(ScoredPoint {
                id,
                score: score as f32,
                payload,
            });
        }
        Ok(results)
    }

    async fn update_alias(&self, alias: &str, target: &str) -> Result<()> {
        self.ensure_alias(alias, &self.table_name(target)).await?;
        info!(alias, target, "pgvector alias updated");
        Ok(())
    }

    async fn get_collection_by_alias(&self, alias: &str) -> Result<String> {
        let sql = format!(
            "SELECT target_table FROM {} WHERE alias = $1",
            self.alias_table
        );
        let row = sqlx::query(&sql)
            .bind(alias)
            .fetch_optional(&self.pool)
            .await?;
        match row {
            Some(r) => Ok(r.get::<String, _>("target_table")),
            None => Ok(self.table_name(alias)),
        }
    }

    async fn count(&self, collection: &str) -> Result<u64> {
        let table = self.table_name(collection);
        let sql = format!("SELECT COUNT(*) as cnt FROM {}", table);
        let row = sqlx::query(&sql).fetch_one(&self.pool).await?;
        let cnt: i64 = row.get("cnt");
        Ok(cnt as u64)
    }

    async fn collection_exists(&self, name: &str) -> Result<bool> {
        let table = self.table_name(name);
        let sql = "SELECT EXISTS (
            SELECT 1 FROM information_schema.tables
            WHERE table_schema = 'public' AND table_name = $1
        ) AS exists";
        let row = sqlx::query(sql).bind(&table).fetch_one(&self.pool).await?;
        Ok(row.get::<bool, _>("exists"))
    }
}
