mod build_cmd;
mod chunker;
mod cli;
mod config;
mod db;
mod embedder;
mod query;
mod query_cmd;
mod reranker;
mod state;

use crate::cli::Cli as WaaghCli;
use crate::db::VectorDb;
use crate::embedder::OpenAiEmbedder;
use anyhow::{Context, Result};
use clap::Parser;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use tracing::{info, level_filters::LevelFilter};
use tracing_subscriber::{fmt, layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

#[tokio::main]
async fn main() -> Result<()> {
    let cli = WaaghCli::parse();

    let level = if cli.verbose {
        LevelFilter::DEBUG
    } else {
        LevelFilter::INFO
    };

    let env_filter = EnvFilter::from_default_env().add_directive(level.into());
    tracing_subscriber::registry()
        .with(fmt::layer().with_target(false))
        .with(env_filter)
        .init();

    let config = config::resolve(&cli).context("Failed to resolve configuration")?;
    if config.config_path.is_file() {
        info!(config = %config.config_path.display(), "Configuration loaded");
    } else {
        info!("Configuration not found, using defaults");
    }

    match &cli.command {
        cli::Command::Init { path, source } => {
            let target = path.clone().unwrap_or_else(|| PathBuf::from("."));
            fs::create_dir_all(&target)?;
            let source_dir = source.clone().unwrap_or_else(|| PathBuf::from("sources"));
            fs::create_dir_all(target.join(&source_dir))?;
            fs::create_dir_all(target.join(".waagh"))?;
            fs::write(
                target.join("waagh.toml"),
                config::default_config(&source_dir.to_string_lossy()),
            )?;
            info!(project = %target.display(), source = %source_dir.display(), "Waagh project initialized");
            return Ok(());
        }
        _ => {}
    }

    let client_timeout = config.embedding_timeout_sec.max(5);
    let embedder: Arc<dyn embedder::Embedder> = Arc::new(OpenAiEmbedder::new(
        &config.embedding_api_url,
        &config.embedding_api_key,
        &config.embedding_model,
        config.embedding_dimensions,
        client_timeout,
    )?);

    let db: Arc<dyn VectorDb> = match config.db_provider.as_str() {
        "qdrant" => Arc::new(
            db::qdrant::QdrantClient::new(
                &config.db_url,
                Some(config.embedding_api_key.clone()),
                client_timeout,
            )
            .context("Failed to create Qdrant client")?,
        ),
        "pgvector" => Arc::new(
            db::pgvector::PgvectorDb::new(&config.db_url, client_timeout)
                .await
                .context("Failed to create pgvector client")?,
        ),
        other => anyhow::bail!("Unknown database provider: {}", other),
    };

    match cli.command {
        cli::Command::Build {
            path,
            incremental,
            watch,
        } => {
            let mut cfg = config.clone();
            cfg.source_dir = path.unwrap_or_else(|| cfg.source_dir.clone());
            cfg.incremental = incremental;
            cfg.watch = watch;
            if cfg.watch {
                loop {
                    build_cmd::run(&cfg, db.clone(), embedder.clone()).await?;
                    info!("Waiting for changes (5s pause)");
                    tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
                }
            } else {
                build_cmd::run(&cfg, db.clone(), embedder.clone()).await?;
            }
        }
        cli::Command::Query {
            query,
            top_k,
            filter,
            format,
            no_rerank,
            reranker_top_k,
            context_window,
            min_score,
            system_prompt,
        } => {
            query_cmd::run_query_command(
                &config,
                query,
                top_k,
                filter,
                format,
                no_rerank,
                reranker_top_k,
                context_window,
                min_score,
                system_prompt,
                db,
                embedder,
            )
            .await?;
        }
        cli::Command::Init { .. } => {}
    }

    Ok(())
}
