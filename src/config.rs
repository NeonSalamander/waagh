use crate::cli::{Cli, Command};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::env;
use std::path::{Path, PathBuf};

fn default_as_true() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectConfig {
    pub name: String,
    pub source_dir: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DbConfig {
    pub provider: String,
    pub url: String,
    pub table: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EmbeddingConfig {
    pub api_url: String,
    pub api_key: String,
    pub model: String,
    pub dimensions: usize,
    #[serde(default = "default_timeout_120")]
    pub request_timeout_sec: u64,
}

fn default_timeout_120() -> u64 {
    120
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ChunkingConfig {
    pub strategy: String,
    #[serde(default = "default_chunk_size")]
    pub size: usize,
    #[serde(default = "default_overlap")]
    pub overlap: usize,
    #[serde(default = "default_header_depth")]
    pub header_depth: usize,
}

fn default_chunk_size() -> usize {
    800
}

fn default_overlap() -> usize {
    100
}

fn default_header_depth() -> usize {
    2
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RerankerConfig {
    #[serde(default = "default_as_true")]
    pub enabled: bool,
    pub api_url: String,
    pub api_key: String,
    pub model: String,
    #[serde(default = "default_top_k")]
    pub top_k: usize,
    #[serde(default = "default_timeout_60")]
    pub request_timeout_sec: u64,
}

fn default_top_k() -> usize {
    20
}

fn default_timeout_60() -> u64 {
    60
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MetadataConfig {
    #[serde(default)]
    pub extract_frontmatter: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WaaghConfig {
    #[serde(default)]
    pub project: Option<ProjectConfig>,
    #[serde(default)]
    pub db: Option<DbConfig>,
    #[serde(default)]
    pub embedding: Option<EmbeddingConfig>,
    #[serde(default)]
    pub chunking: Option<ChunkingConfig>,
    #[serde(default)]
    pub reranker: Option<RerankerConfig>,
    #[serde(default)]
    pub metadata: MetadataConfig,
}

#[derive(Clone, Debug)]
pub struct ResolvedConfig {
    pub project_name: String,
    pub project_root: PathBuf,
    pub source_dir: PathBuf,
    pub db_provider: String,
    pub db_url: String,
    pub db_table: Option<String>,
    pub collection: Option<String>,
    pub embedding_api_url: String,
    pub embedding_api_key: String,
    pub embedding_model: String,
    pub embedding_dimensions: usize,
    pub embedding_timeout_sec: u64,
    pub chunk_strategy: String,
    pub chunk_size: usize,
    pub chunk_overlap: usize,
    pub chunk_header_depth: usize,
    pub reranker_enabled: bool,
    pub reranker_api_url: String,
    pub reranker_api_key: String,
    pub reranker_model: String,
    pub reranker_top_k: usize,
    pub reranker_timeout_sec: u64,
    pub extract_frontmatter: bool,
    pub incremental: bool,
    pub watch: bool,
    pub config_path: PathBuf,
}

impl ResolvedConfig {
    pub fn db_collection_or_table(&self) -> String {
        self.collection
            .clone()
            .or_else(|| self.db_table.clone())
            .unwrap_or_else(|| self.project_name.clone())
    }
}

pub fn find_config(start: &Path) -> Option<PathBuf> {
    let mut current = Some(start);
    while let Some(dir) = current {
        let candidate = dir.join("waagh.toml");
        if candidate.is_file() {
            return Some(candidate);
        }
        current = dir.parent();
    }
    None
}

fn load_config_file(path: &Path) -> Result<WaaghConfig> {
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read config {}", path.display()))?;
    let config: WaaghConfig = toml::from_str(&content)
        .with_context(|| format!("Failed to parse config {}", path.display()))?;
    Ok(config)
}

fn env_or(key: &str, value: Option<String>) -> Option<String> {
    value.or_else(|| env::var(key).ok())
}

fn env_or_bool(key: &str, value: Option<bool>) -> Option<bool> {
    value.or_else(|| {
        env::var(key)
            .ok()
            .map(|s| s == "1" || s.eq_ignore_ascii_case("true"))
    })
}

fn env_or_usize(key: &str, value: Option<usize>) -> Option<usize> {
    value.or_else(|| env::var(key).ok().and_then(|s| s.parse().ok()))
}

pub fn resolve(cli: &Cli) -> Result<ResolvedConfig> {
    let mut config_path = cli.config.clone();

    if config_path.is_none() {
        let cwd = env::current_dir().context("Failed to get current directory")?;
        config_path = find_config(&cwd);
    }

    if let Some(ref mut p) = config_path {
        if !p.is_absolute() {
            let cwd = env::current_dir().context("Failed to get current directory")?;
            *p = cwd.join(&*p);
        }
    }

    let file_config = config_path
        .as_ref()
        .map(|p| load_config_file(p))
        .transpose()?
        .unwrap_or_default();

    let (command_path, incremental, watch) = match &cli.command {
        Command::Build {
            path,
            incremental,
            watch,
        } => (path.clone(), *incremental, *watch),
        Command::Query { .. } => (None, false, false),
        Command::Init { .. } => (None, false, false),
    };

    let project_name = file_config
        .project
        .as_ref()
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "waagh".to_string());

    let cwd = env::current_dir().context("Failed to get current directory")?;

    let project_root = config_path
        .as_ref()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| cwd.clone());

    fn resolve_relative(path: PathBuf, root: &Path) -> PathBuf {
        if path.is_absolute() {
            path
        } else {
            root.join(path)
        }
    }

    let source_dir = command_path
        .map(|p| resolve_relative(p, &cwd))
        .or_else(|| {
            file_config
                .project
                .as_ref()
                .map(|p| resolve_relative(PathBuf::from(&p.source_dir), &project_root))
        })
        .unwrap_or_else(|| project_root.join("sources"));

    let db_provider = env_or(
        "WAGH_DB_PROVIDER",
        cli.db_provider
            .clone()
            .or_else(|| file_config.db.as_ref().map(|d| d.provider.clone())),
    )
    .unwrap_or_else(|| "qdrant".to_string());

    let db_url = env_or(
        "WAGH_DB_URL",
        cli.db_url
            .clone()
            .or_else(|| file_config.db.as_ref().map(|d| d.url.clone())),
    )
    .unwrap_or_else(|| "http://localhost:6333".to_string());

    let db_table = env_or(
        "WAGH_DB_TABLE",
        cli.db_table
            .clone()
            .or_else(|| file_config.db.as_ref().and_then(|d| d.table.clone())),
    );

    let collection = cli.collection.clone();

    let embedding = file_config.embedding.unwrap_or_default();
    let embedding_api_url = env_or(
        "WAGH_EMBEDDING_API_URL",
        cli.embedding_api_url
            .clone()
            .or(Some(embedding.api_url))
            .filter(|s| !s.is_empty()),
    )
    .unwrap_or_else(|| "http://localhost:11434/v1".to_string());

    let embedding_api_key = env_or(
        "WAGH_EMBEDDING_API_KEY",
        cli.embedding_api_key.clone().or(Some(embedding.api_key)),
    )
    .unwrap_or_else(|| "ollama".to_string());

    let embedding_model = env_or(
        "WAGH_EMBEDDING_MODEL",
        cli.embedding_model.clone().or(Some(embedding.model)),
    )
    .unwrap_or_else(|| "nomic-embed-text".to_string());

    let embedding_dimensions =
        env_or_usize("WAGH_EMBEDDING_DIMENSIONS", Some(embedding.dimensions)).unwrap_or(768);

    let embedding_timeout_sec = embedding.request_timeout_sec;

    let chunking = file_config.chunking.unwrap_or_default();
    let chunk_strategy = cli
        .chunk_strategy
        .clone()
        .or(Some(chunking.strategy))
        .unwrap_or_else(|| "markdown-headers".to_string());
    let chunk_size =
        env_or_usize("WAGH_CHUNK_SIZE", cli.chunk_size.or(Some(chunking.size))).unwrap_or(800);
    let chunk_overlap =
        env_or_usize("WAGH_CHUNK_OVERLAP", cli.overlap.or(Some(chunking.overlap))).unwrap_or(100);
    let chunk_header_depth = chunking.header_depth;

    let reranker = file_config.reranker.unwrap_or_default();
    let reranker_enabled =
        env_or_bool("WAGH_RERANKER_ENABLED", Some(reranker.enabled)).unwrap_or(true);
    let reranker_api_url = env_or(
        "WAGH_RERANKER_API_URL",
        cli.reranker_api_url.clone().or(Some(reranker.api_url)),
    )
    .unwrap_or_else(|| "http://localhost:11434/v1".to_string());

    let reranker_api_key = env_or(
        "WAGH_RERANKER_API_KEY",
        cli.reranker_api_key.clone().or(Some(reranker.api_key)),
    )
    .unwrap_or_else(|| "ollama".to_string());

    let reranker_model = env_or(
        "WAGH_RERANKER_MODEL",
        cli.reranker_model.clone().or(Some(reranker.model)),
    )
    .unwrap_or_else(|| "jina-reranker-v2".to_string());

    let reranker_top_k = env_or_usize(
        "WAGH_RERANKER_TOP_K",
        cli.reranker_top_k.or(Some(reranker.top_k)),
    )
    .unwrap_or(20);

    let reranker_timeout_sec = reranker.request_timeout_sec;

    Ok(ResolvedConfig {
        project_name,
        project_root,
        source_dir,
        db_provider,
        db_url,
        db_table,
        collection,
        embedding_api_url,
        embedding_api_key,
        embedding_model,
        embedding_dimensions,
        embedding_timeout_sec,
        chunk_strategy,
        chunk_size,
        chunk_overlap,
        chunk_header_depth,
        reranker_enabled,
        reranker_api_url,
        reranker_api_key,
        reranker_model,
        reranker_top_k,
        reranker_timeout_sec,
        extract_frontmatter: file_config.metadata.extract_frontmatter,
        incremental,
        watch,
        config_path: config_path.unwrap_or_else(|| PathBuf::from("waagh.toml")),
    })
}

pub fn default_config(source_dir: &str) -> String {
    format!(
        r#"[project]
name = "waagh"
source_dir = "{source_dir}"

[db]
provider = "qdrant"
url = "http://localhost:6333"

[embedding]
api_url = "http://localhost:11434/v1"
api_key = "ollama"
model = "nomic-embed-text"
dimensions = 768
request_timeout_sec = 120

[chunking]
strategy = "markdown-headers"
size = 800
overlap = 100
header_depth = 2

[reranker]
enabled = true
api_url = "http://localhost:11434/v1"
api_key = "ollama"
model = "jina-reranker-v2"
top_k = 20
request_timeout_sec = 60

[metadata]
extract_frontmatter = true
"#
    )
}
