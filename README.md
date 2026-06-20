# waagh

> Available languages: [English](README.md) · [Русский](README.ru.md) · [Deutsch](README.de.md)

A console **Waagh CLI** for Markdown-first semantic search, written in Rust.

`waagh` indexes Markdown documentation into a vector store and provides a foundation for semantic search. It supports two vector databases — **Qdrant** and **pgvector** — and an external reranker API (Jina, Cohere, or a local one). Markdown files are the single source of truth.

## Features

- Data source: only `.md` files.
- Two vector backends: **Qdrant** (REST) and **pgvector** (PostgreSQL).
- Chunking strategies: `markdown-headers` and `recursive`.
- Deterministic chunk IDs via BLAKE3.
- OpenAI-compatible embeddings API with batching, parallelism limits, and retries.
- Full-featured `query` subcommand: embed → vector search → rerank → JSON/markdown/table/raw.
- DSL payload filters (`category == "api" && year >= 2023`).
- Reranker with graceful fallback if the API is unavailable.
- YAML frontmatter extraction into payload.
- Incremental builds (`--incremental`) and watch mode (`--watch`).
- Atomic state file `.waagh/state.json`.
- No native TLS dependency — uses `rustls`.

## Build

```bash
cargo build --release
```

The binary will be available at `target/release/waagh`.

```bash
# Optional: install into ~/.cargo/bin
cargo install --path .
```

## Configuration Resolution

Configuration is applied in the following order (later overrides earlier):

1. Defaults.
2. `waagh.toml` (searched in `--config`, then the current directory, then parents).
3. CLI flags.
4. Environment variables (override everything).

`source_dir` from the config is always resolved relative to the directory containing `waagh.toml` (the project root). This allows running `waagh build` from any project subdirectory.

### Environment Variables

| Variable | Example | What it overrides |
|----------|---------|-------------------|
| `WAGH_DB_PROVIDER` | `qdrant` or `pgvector` | `[db].provider` / `--db-provider` |
| `WAGH_DB_URL` | `http://localhost:6333` or `postgres://...` | `[db].url` / `--db-url` |
| `WAGH_DB_TABLE` | `knowledge_base` | `[db].table` / `--db-table` |
| `WAGH_EMBEDDING_API_URL` | `http://localhost:11434/v1` | `[embedding].api_url` |
| `WAGH_EMBEDDING_API_KEY` | `ollama` | `[embedding].api_key` |
| `WAGH_EMBEDDING_MODEL` | `nomic-embed-text` | `[embedding].model` |
| `WAGH_EMBEDDING_DIMENSIONS` | `768` | `[embedding].dimensions` |
| `WAGH_CHUNK_SIZE` | `800` | `[chunking].size` |
| `WAGH_CHUNK_OVERLAP` | `100` | `[chunking].overlap` |
| `WAGH_RERANKER_ENABLED` | `true` / `1` | `[reranker].enabled` |
| `WAGH_RERANKER_API_URL` | `http://localhost:11434/v1` | `[reranker].api_url` |
| `WAGH_RERANKER_API_KEY` | `ollama` | `[reranker].api_key` |
| `WAGH_RERANKER_MODEL` | `jina-reranker-v2` | `[reranker].model` |
| `WAGH_RERANKER_TOP_K` | `20` | `[reranker].top_k` |

## Project Initialization

```bash
waagh init ./my-docs --source docs
```

Creates the structure:

```text
my-docs/
├── waagh.toml
├── docs/
└── .waagh/
```

## waagh.toml Examples

### Qdrant + Ollama (local embedding model)

```toml
[project]
name = "waagh"
source_dir = "docs"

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
```

### pgvector + Ollama

```toml
[project]
name = "docs"
source_dir = "docs"

[db]
provider = "pgvector"
url = "postgres://waagh:[REDACTED]@localhost:5432/waaghdb"
table = "knowledge_base"

[embedding]
api_url = "http://localhost:11434/v1"
api_key = "ollama"
model = "nomic-embed-text"
dimensions = 768

[chunking]
strategy = "recursive"
size = 800
overlap = 100

[reranker]
enabled = true
api_url = "http://localhost:11434/v1"
api_key = "ollama"
model = "jina-reranker-v2"
top_k = 20
```

### Local embeddings: Ollama with other models

```toml
[embedding]
api_url = "http://localhost:11434/v1"
api_key = "ollama"
model = "mxbai-embed-large"
dimensions = 1024
request_timeout_sec = 120
```

Available Ollama alternatives:

| Model | Dimensions | Notes |
|-------|------------|-------|
| `nomic-embed-text` | 768 | Fast, good quality |
| `mxbai-embed-large` | 1024 | More accurate |
| `bge-m3` | 1024 | Multilingual |
| `snowflake-arctic-embed` | 1024 | Optimized for short queries |

Pull the model before use:

```bash
ollama pull mxbai-embed-large
```

### Local embeddings: llama.cpp server

```bash
# Start server with an embedding model
./server -m models/nomic-embed-text-v1.5.Q4_K_M.gguf --embedding --port 8012
```

```toml
[embedding]
api_url = "http://localhost:8012/v1"
api_key = "none"
model = "nomic-embed-text-v1.5-Q4_K_M"
dimensions = 768
request_timeout_sec = 120
```

### Local embeddings: text-embeddings-inference (Hugging Face)

```bash
# Run via Docker with CPU support
model=BAAI/bge-base-en-v1.5
docker run -p 8080:80 -v "$PWD/data:/data" \
  ghcr.io/huggingface/text-embeddings-inference:cpu-latest \
  --model-id "$model"
```

```toml
[embedding]
api_url = "http://localhost:8080/v1"
api_key = "none"
model = "BAAI/bge-base-en-v1.5"
dimensions = 768
```

### OpenAI / Azure-style embeddings

```toml
[embedding]
api_url = "https://api.openai.com/v1"
api_key = "[REDACTED]"
model = "text-embedding-3-small"
dimensions = 1536
request_timeout_sec = 120
```

### Jina / Cohere reranker

```toml
[reranker]
enabled = true
api_url = "https://api.jina.ai"          # Jina: /rerank
# api_url = "https://api.cohere.com"     # Cohere: /v1/rerank
api_key = "[REDACTED]"
model = "jina-reranker-v2"
# model = "cohere-rerank-v3"
top_k = 20
request_timeout_sec = 60
```

### Local reranker: Jina API-compatible

If you don't have a cloud reranker, you can run a minimal local server in Python/FastAPI:

```python
# local_reranker.py
import sys
from fastapi import FastAPI
from pydantic import BaseModel

app = FastAPI()

class RerankReq(BaseModel):
    model: str
    query: str
    documents: list[str]
    top_n: int | None = None

@app.post("/rerank")
def rerank(req: RerankReq):
    # Stub: the more query words appear in the document, the higher the score.
    # For production, replace with sentence-transformers.CrossEncoder or an ONNX model.
    q = req.query.lower().split()
    scores = []
    for i, doc in enumerate(req.documents):
        d = doc.lower()
        score = sum(1 for w in q if w in d) / max(len(q), 1)
        scores.append((i, score))
    scores.sort(key=lambda x: x[1], reverse=True)
    top_n = req.top_n or len(req.documents)
    return {
        "results": [
            {"index": i, "relevance_score": score}
            for i, score in scores[:top_n]
        ]
    }

if __name__ == "__main__":
    import uvicorn
    uvicorn.run(app, host="0.0.0.0", port=8081)
```

```toml
[reranker]
enabled = true
api_url = "http://localhost:8081"
api_key = "none"
model = "local-reranker"
top_k = 20
request_timeout_sec = 60
```

Run:

```bash
pip install fastapi uvicorn pydantic
python local_reranker.py
```

### Local reranker: michaelf34/infinity

```bash
docker run -p 8082:8080 michaelf34/infinity:latest \
  reranker --model-name jina-reranker-v2-base-en --port 8080
```

```toml
[reranker]
enabled = true
api_url = "http://localhost:8082"
api_key = "none"
model = "jina-reranker-v2-base-en"
top_k = 20
```

## CLI Help

```text
waagh [OPTIONS] <COMMAND>

Commands:
  init   Initialize a new Waagh project
  build  Build the index
  query  Query the index
  help   Print this message or the help of the given subcommand(s)

Options:
      --config <CONFIG>                        Path to waagh.toml
      --db-provider <DB_PROVIDER>              qdrant | pgvector
      --db-url <DB_URL>                        Vector database URL
      --db-table <DB_TABLE>                    pgvector table name
      --collection <COLLECTION>                Collection or alias name
      --embedding-api-url <EMBEDDING_API_URL>  Embeddings API URL
      --embedding-api-key <EMBEDDING_API_KEY>  Embeddings API key
      --embedding-model <EMBEDDING_MODEL>      Embedding model
      --chunk-strategy <CHUNK_STRATEGY>        recursive | markdown-headers
      --chunk-size <CHUNK_SIZE>                Chunk size
      --overlap <OVERLAP>                      Chunk overlap
      --reranker-api-url <RERANKER_API_URL>    Reranker API URL
      --reranker-api-key <RERANKER_API_KEY>    Reranker API key
      --reranker-model <RERANKER_MODEL>        Reranker model
      --reranker-top-k <RERANKER_TOP_K>        Reranker top-k
  -v, --verbose                                Verbose logging
  -h, --help                                   Print help
  -V, --version                                Print version
```

### `waagh build`

```text
waagh build [OPTIONS] [PATH]

Arguments:
  [PATH]  Directory with .md files (default: source_dir from waagh.toml)

Options:
      --config <PATH>
      --db-provider <PROVIDER>
      --db-url <URL>
      --db-table <TABLE>
      --collection <NAME>
      --embedding-api-url <URL>
      --embedding-api-key <KEY>
      --embedding-model <MODEL>
      --chunk-strategy <STRATEGY>
      --chunk-size <N>
      --overlap <N>
      --reranker-api-url <URL>
      --reranker-api-key <KEY>
      --reranker-model <MODEL>
      --reranker-top-k <N>
      --incremental
      --watch
  -v, --verbose
```

### `waagh query`

```text
waagh query [OPTIONS] <QUERY>

Arguments:
  <QUERY>  Query text (supports spaces inside quotes)

Options:
      --config <PATH>
      --db-provider <PROVIDER>        qdrant | pgvector
      --db-url <URL>
      --db-table <TABLE>              For pgvector
      --collection <NAME>             Collection/alias (default from state.json)
      --embedding-api-url <URL>
      --embedding-api-key <KEY>
      --embedding-model <MODEL>       Checked against state.json
  -n, --top-k <N>                     Number of results to return [default: 10]
      --filter <FILTER>               DSL filter: key op value [&& key op value ...]
      --format <FORMAT>               json | markdown | table | raw [default: markdown]
      --min-score <SCORE>             Minimum cosine score for a result [default: 0.5]
      --reranker-api-url <URL>
      --reranker-api-key <KEY>
      --reranker-model <MODEL>
      --reranker-top-k <N>            Number of documents to send to reranker [default: 20]
      --no-rerank                     Disable reranker
      --context-window <N>            Max context tokens [default: 4000]
      --system-prompt <TEXT>          System prompt for future LLM integrations
  -v, --verbose
```

Supported filter operators: `==`/`=`, `!=`, `>`, `>=`, `<`, `<=`, `~=` (regex).

The default `markdown` format prints only rank, score, source, section, and one compact preview line. Full text is available via `--format raw` (for piping) or `--format json`. Results with a cosine score below `--min-score` are dropped (default 0.5).

## Usage Examples

### Qdrant

```bash
# Start Qdrant on localhost:6333
docker run -p 6333:6333 qdrant/qdrant

# Build the index
waagh build --db-provider qdrant --db-url http://localhost:6333

# Basic query
waagh query "how to deploy the api"

# JSON for scripts
waagh query "authentication error" --format json --top-k 5 | jq '.[].source'

# Filter by category and year
waagh query "timeout issues" \
  --filter 'category == "api" && year >= 2023'

# Without reranker
waagh query "database migration" --no-rerank --top-k 5

# Lower relevance threshold
waagh query "rare term" --min-score 0.3 --top-k 10

# Pipe into LLM (Ollama): chunk text only
waagh query "how to deploy" --format raw --top-k 3 | \
  ollama run llama3.2 "Based on these documents: how do I deploy the API?"
```

### pgvector

```bash
# Start PostgreSQL with pgvector
docker run -e POSTGRES_USER=waagh -e POSTGRES_PASSWORD=[REDACTED] -e POSTGRES_DB=waaghdb -p 5432:5432 ankane/pgvector

# Build the index
waagh build \
  --db-provider pgvector \
  --db-url "postgres://waagh:[REDACTED]@localhost:5432/waaghdb" \
  --db-table knowledge_base

# Query
waagh query "how to deploy the api"

# Table output
waagh query "performance analysis" --format table --top-k 10
```

### Override embedding model via CLI

```bash
waagh build \
  --embedding-model "nomic-embed-text:latest" \
  --embedding-api-url http://127.0.0.1:11434/v1
```

### Incremental Rebuild

```bash
waagh build --incremental
```

Subsequent runs skip unchanged files by checksum and mtime. If nothing changed, the build takes less than a second.

### Watch Mode

```bash
waagh build --watch
```

Rebuilds the index every 5 seconds.

### Query with Payload Filter

```bash
# Exact match
waagh query "api errors" --filter 'source == "guides.md"' --top-k 5

# Multiple conditions (AND)
waagh query "api errors" \
  --filter 'category == "api" && year >= 2023 && priority > 5'

# Regular expression
waagh query "errors" --filter 'source ~= "^api.*"'

# Negation
waagh query "errors" --filter 'status != "archived"'
```

## Markdown Processing

Only files with the `.md` extension are indexed.

- YAML frontmatter between `---` fences is parsed and stored in each chunk's payload as JSON.
- Wiki links `[[Target]]` are extracted and reserved for future linking features.
- The `markdown-headers` strategy splits by `#` up to `header_depth`. Tables remain inside their parent section.
- The `recursive` strategy splits by line count with overlap.

### Example Source File

```markdown
---
title: "API Authentication Guide"
type: "guide"
category: "api"
year: 2023
---

# Overview

This guide covers authentication methods.

## Token Expiry

Access tokens expire after one hour. Refresh them using the `/refresh` endpoint.

## Error Codes

| Code | Meaning |
|------|---------|
| 401  | Unauthorized |
```

The resulting chunk payload fields include:

- `text` — chunk body
- `source` — relative file path
- `section` — nearest heading
- `line_start`, `line_end` — line numbers
- `title`, `type` — from frontmatter
- `embedding_model` — model used

## Pipeline Overview

```text
Scan .md files
    ↓
Parse frontmatter + Markdown AST (pulldown-cmark)
    ↓
Chunking (markdown-headers / recursive) → deterministic UUIDv5 ID
    ↓
Embedding (OpenAI-compatible API) → batch ≤100, semaphore=5, retries ×3
    ↓
Upload to vector store
    Qdrant:  create collection → upsert → atomic alias switch
    pgvector: CREATE TABLE + ivfflat index → INSERT … ON CONFLICT → waagh_aliases
    ↓
Atomic state.json write
```

### Query Pipeline

```text
Load state.json
    ↓
Validate contract: embedding_model, dimensions, alias/table
    ↓
Embed query (with "query: " prefix for E5 models)
    ↓
Vector search (top_k = max(reranker.top_k, query.top_k))
    ↓
Apply DSL filter (in DB + client-side safeguard)
    ↓
Rerank if enabled
    Jina: /rerank
    Cohere: /v1/rerank
    Fallback to raw vector results if reranker fails
    ↓
Trim to query.top_k and format (json/markdown/table/raw)
```

If the model or dimensions do not match, `waagh query` exits with code 1 and a clear message.

## State File

`.waagh/state.json` stores metadata after each successful build:

```json
{
  "last_build": "2026-06-19T04:13:00+00:00",
  "active_collection": "waagh_20260619_041300",
  "embedding_model": "nomic-embed-text",
  "embedding_dimensions": 768,
  "files": {
    "docs/authentication.md": {
      "checksum": "abc123...",
      "mtime": 1750300000,
      "chunks": ["id1", "id2"]
    }
  }
}
```

The file is written atomically via `tmp → rename`.

## Module Architecture

```text
src/
├── main.rs              // tokio runtime, tracing subscriber
├── cli.rs               // clap
├── config.rs            // waagh.toml / CLI / env resolution
├── state.rs             // atomic state.json
├── embedder.rs          // OpenAI-compatible embedder trait
├── chunker.rs           // chunking strategies + deterministic IDs
├── reranker.rs          // reranker trait + API implementation
├── build_cmd.rs         // build pipeline
├── query_cmd.rs         // query subcommand entry point
└── query/
    ├── pipeline.rs       // orchestration: embed → search → rerank → format
    ├── filter.rs         // DSL filters
    ├── formatter.rs      // json/markdown/table/raw
    └── context_builder.rs // context assembly for LLM
└── db/
    ├── mod.rs           // VectorDb trait, Point, ScoredPoint, Filter
    ├── qdrant.rs        // Qdrant REST implementation
    └── pgvector.rs      // pgvector SQL implementation
```

## Error Handling

- `anyhow` at the top level.
- `thiserror` in each module for typed errors.
- Business logic uses `?` and explicit `context` calls.
- No `unwrap()` in business logic; where appropriate, fallback values or logged warnings are used.

## Troubleshooting

### pgvector table already exists with different dimensions

Detected automatically: the table is recreated. If you need to keep old data, change `project.name` or `db.table`.

### Cannot connect to embeddings API

Check availability:

```bash
curl http://localhost:11434/v1/embeddings \
  -H "Authorization: Bearer ollama" \
  -H "Content-Type: application/json" \
  -d '{"model":"nomic-embed-text","input":["hello"]}'
```

### Reranker unavailable

If the reranker API fails, `waagh query` logs a warning and returns the vector search results unchanged — without panicking.

### Empty query results

- Make sure the alias points to the latest collection: run `waagh build` again.
- Check that `dimensions` match the model.
- Enable verbose logging: `waagh -v query "..."`.

## License

MIT
