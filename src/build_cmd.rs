use crate::chunker::{chunk_markdown_headers, chunk_recursive, parse_frontmatter, Chunk};
use crate::config::ResolvedConfig;
use crate::db::{Point, VectorDb};
use crate::embedder::Embedder;
use crate::state::{load_state, save_state, FileState};
use anyhow::{Context, Result};
use blake3::Hasher;
use chrono::Utc;
use indicatif::{ProgressBar, ProgressStyle};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::{debug, info};

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error("Source directory not found: {0}")]
    SourceNotFound(PathBuf),
    #[error("Markdown files not found in {0}")]
    NoFiles(PathBuf),
}

pub async fn run(
    config: &ResolvedConfig,
    db: Arc<dyn VectorDb>,
    embedder: Arc<dyn Embedder>,
) -> Result<()> {
    let source_dir = config.source_dir.clone();
    if !source_dir.exists() {
        return Err(BuildError::SourceNotFound(source_dir).into());
    }

    let state_root = config.project_root.clone();
    let mut state = load_state(&state_root)?;

    info!(source = %source_dir.display(), "Scanning Markdown files");
    let files = scan_markdown_files(&source_dir)?;
    if files.is_empty() {
        return Err(BuildError::NoFiles(source_dir).into());
    }

    let pb = ProgressBar::new(files.len() as u64);
    pb.set_style(
        ProgressStyle::default_bar()
            .template(
                "{spinner:.green} [{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} {msg}",
            )?
            .progress_chars("#>-"),
    );

    let mut all_chunks: Vec<Chunk> = Vec::new();
    let mut changed_files: HashMap<String, FileState> = HashMap::new();
    let mut unchanged_files: HashSet<String> = HashSet::new();

    for path in files {
        let rel = strip_prefix(&path, &source_dir);
        let content = fs::read_to_string(&path)
            .with_context(|| format!("Failed to read {}", path.display()))?;
        let checksum = compute_checksum(&content);
        let metadata = fs::metadata(&path)?;
        let mtime = metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        if config.incremental {
            if let Some(existing) = state.files.get(&rel) {
                if existing.checksum == checksum && existing.mtime == mtime {
                    unchanged_files.insert(rel.clone());
                    pb.set_message(format!("skip {}", rel));
                    pb.inc(1);
                    continue;
                }
            }
        }

        pb.set_message(format!("chunks {}", rel));
        let (frontmatter, body) = parse_frontmatter(&content);
        let mut base_metadata = frontmatter.data.clone();
        base_metadata.insert("source".to_string(), serde_json::json!(&rel));
        base_metadata.insert(
            "embedding_model".to_string(),
            serde_json::json!(config.embedding_model),
        );

        let chunks = if config.chunk_strategy == "recursive" {
            chunk_recursive(
                &rel,
                &body,
                config.chunk_size,
                config.chunk_overlap,
                base_metadata,
            )
        } else {
            chunk_markdown_headers(&rel, &body, config.chunk_header_depth, base_metadata)
        };

        let chunk_ids: Vec<String> = chunks.iter().map(|c| c.id.clone()).collect();
        changed_files.insert(
            rel.clone(),
            FileState {
                checksum,
                mtime,
                chunks: chunk_ids,
            },
        );
        all_chunks.extend(chunks);
        pb.inc(1);
    }
    pb.finish_with_message("scan complete");

    info!(chunks = all_chunks.len(), "Embedding chunks");
    let texts: Vec<String> = all_chunks.iter().map(|c| c.text.clone()).collect();
    let embed_pb = ProgressBar::new_spinner();
    embed_pb.set_message("Computing embeddings...");
    let embeddings = embedder.embed_batch(&texts).await?;
    embed_pb.finish_with_message(format!("Finished embedding {} chunks", embeddings.len()));

    if embeddings.len() != all_chunks.len() {
        return Err(anyhow::anyhow!(
            "Embedding count mismatch: {} chunks, {} embeddings",
            all_chunks.len(),
            embeddings.len()
        ));
    }

    let points: Vec<Point> = all_chunks
        .into_iter()
        .zip(embeddings.into_iter())
        .map(|(chunk, vector)| {
            let mut payload = chunk.metadata.clone();
            payload.insert("text".to_string(), serde_json::json!(chunk.text));
            payload.insert("source".to_string(), serde_json::json!(chunk.source));
            payload.insert(
                "line_start".to_string(),
                serde_json::json!(chunk.line_start),
            );
            payload.insert("line_end".to_string(), serde_json::json!(chunk.line_end));
            if let Some(section) = &chunk.section {
                payload.insert("section".to_string(), serde_json::json!(section));
            }
            Point {
                id: chunk.id,
                vector,
                payload,
            }
        })
        .collect();

    let collection_name = format!(
        "{}_{}",
        config.db_collection_or_table(),
        Utc::now().format("%Y%m%d_%H%M%S")
    );
    let alias = config.db_collection_or_table();

    info!(collection = %collection_name, dimensions = config.embedding_dimensions, "Creating collection");
    db.create_collection(&collection_name, config.embedding_dimensions)
        .await?;

    let upload_pb = ProgressBar::new(points.len() as u64);
    upload_pb.set_style(
        ProgressStyle::default_bar()
            .template(
                "{spinner:.green} [{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} upload",
            )?
            .progress_chars("#>-"),
    );

    let batch_size = 100;
    for chunk in points.chunks(batch_size) {
        db.upsert_points(&collection_name, chunk.to_vec()).await?;
        upload_pb.inc(chunk.len() as u64);
    }
    upload_pb.finish_with_message("upload complete");

    info!(alias = %alias, target = %collection_name, "Switching alias");
    db.update_alias(&alias, &collection_name).await?;

    if config.incremental {
        let mut ids_to_delete: Vec<String> = Vec::new();
        for (rel, new_state) in &changed_files {
            if let Some(old) = state.files.get(rel) {
                for old_id in &old.chunks {
                    if !new_state.chunks.contains(old_id) {
                        ids_to_delete.push(old_id.clone());
                    }
                }
            }
        }
        if !ids_to_delete.is_empty() {
            debug!(count = ids_to_delete.len(), "Deleting stale chunks");
            db.delete_points(&alias, ids_to_delete).await.ok();
        }
    }

    for rel in unchanged_files {
        if let Some(existing) = state.files.get(&rel) {
            changed_files.insert(rel, existing.clone());
        }
    }
    state.files = changed_files;
    state.last_build = Some(Utc::now().to_rfc3339());
    state.active_collection = Some(collection_name.clone());
    state.embedding_model = Some(config.embedding_model.clone());
    state.embedding_dimensions = Some(config.embedding_dimensions);
    save_state(&state_root, &state)?;

    let count = db.count(&collection_name).await.unwrap_or(0);
    info!(collection = %collection_name, points = count, "Build complete");
    Ok(())
}

fn scan_markdown_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in walkdir::WalkDir::new(dir).follow_links(false) {
        let entry = entry?;
        if entry.file_type().is_file() {
            if let Some(ext) = entry.path().extension() {
                if ext.eq_ignore_ascii_case("md") {
                    files.push(entry.path().to_path_buf());
                }
            }
        }
    }
    files.sort();
    Ok(files)
}

fn strip_prefix(path: &Path, base: &Path) -> String {
    path.strip_prefix(base)
        .unwrap_or(path)
        .to_string_lossy()
        .to_string()
}

fn compute_checksum(content: &str) -> String {
    let mut hasher = Hasher::new();
    hasher.update(content.as_bytes());
    hasher.finalize().to_hex().to_string()
}
