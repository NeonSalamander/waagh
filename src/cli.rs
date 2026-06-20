use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(name = "waagh")]
#[command(about = "Waagh CLI for Markdown")]
#[command(version)]
#[command(help_template = "\
{about}\n\n\
Usage: {usage}\n\n\
Commands:\n{subcommands}\n\n\
Options:\n{options}\n")]
pub struct Cli {
    #[arg(long, global = true, help = "Path to waagh.toml")]
    pub config: Option<PathBuf>,

    #[arg(long, global = true, help = "Vector database provider")]
    pub db_provider: Option<String>,

    #[arg(long, global = true, help = "Vector database URL")]
    pub db_url: Option<String>,

    #[arg(long, global = true, help = "pgvector table name")]
    pub db_table: Option<String>,

    #[arg(long, global = true, help = "Collection or alias name")]
    pub collection: Option<String>,

    #[arg(long, global = true, help = "Embeddings API URL")]
    pub embedding_api_url: Option<String>,

    #[arg(long, global = true, help = "Embeddings API key")]
    pub embedding_api_key: Option<String>,

    #[arg(long, global = true, help = "Embedding model")]
    pub embedding_model: Option<String>,

    #[arg(long, global = true, help = "Chunking strategy")]
    pub chunk_strategy: Option<String>,

    #[arg(long, global = true, help = "Chunk size")]
    pub chunk_size: Option<usize>,

    #[arg(long, global = true, help = "Chunk overlap")]
    pub overlap: Option<usize>,

    #[arg(long, global = true, help = "Reranker API URL")]
    pub reranker_api_url: Option<String>,

    #[arg(long, global = true, help = "Reranker API key")]
    pub reranker_api_key: Option<String>,

    #[arg(long, global = true, help = "Reranker model")]
    pub reranker_model: Option<String>,

    #[arg(long, global = true, help = "Reranker top-k")]
    pub reranker_top_k: Option<usize>,

    #[arg(short, long, global = true, help = "Verbose logging")]
    pub verbose: bool,

    #[command(subcommand)]
    pub command: Command,
}

const HELP_TEMPLATE: &str = "\
{about}\n\n\
Usage: {usage}\n\n\
Arguments:\n{positionals}\n\n\
Options:\n{options}\n";

#[derive(Subcommand, Debug)]
pub enum Command {
    #[command(about = "Initialize a new Waagh project", help_template = HELP_TEMPLATE)]
    Init {
        #[arg(help = "Project directory")]
        path: Option<PathBuf>,
        #[arg(long, help = "Source directory")]
        source: Option<PathBuf>,
    },
    #[command(about = "Build the index", help_template = HELP_TEMPLATE)]
    Build {
        #[arg(help = "Directory with .md files")]
        path: Option<PathBuf>,
        #[arg(long, help = "Incremental rebuild")]
        incremental: bool,
        #[arg(long, help = "Watch for changes")]
        watch: bool,
    },
    #[command(about = "Query the index", help_template = HELP_TEMPLATE)]
    Query {
        #[arg(help = "Query text (supports spaces inside quotes)")]
        query: String,

        #[arg(short = 'n', long = "top-k", help = "Number of results to return")]
        top_k: Option<usize>,

        #[arg(long, help = "DSL filter: key op value [&& ...]")]
        filter: Vec<String>,

        #[arg(long, value_enum, help = "Output format")]
        format: Option<OutputFormat>,

        #[arg(long, help = "Force disable reranker")]
        no_rerank: bool,

        #[arg(long, help = "Number of documents to send to reranker")]
        reranker_top_k: Option<usize>,

        #[arg(long, help = "Maximum context tokens")]
        context_window: Option<usize>,

        #[arg(
            long = "min-score",
            default_value = "0.5",
            help = "Minimum score for a result"
        )]
        min_score: f32,

        #[arg(long, help = "System prompt")]
        system_prompt: Option<String>,
    },
}

#[derive(Clone, Debug, ValueEnum)]
pub enum OutputFormat {
    Json,
    Markdown,
    Table,
    Raw,
}
