# waagh

> Verfügbare Sprachen: [English](README.md) · [Русский](README.ru.md) · [Deutsch](README.de.md)

Eine Konsolen-**Waagh CLI** für Markdown-basierte semantische Suche, geschrieben in Rust.

`waagh` indiziert Markdown-Dokumentation in einen Vektor-Speicher und bietet eine Grundlage für semantische Suche. Es unterstützt zwei Vektordatenbanken — **Qdrant** und **pgvector** — sowie eine externe Reranker-API (Jina, Cohere oder eine lokale). Markdown-Dateien sind die einzige Quelle der Wahrheit.

## Funktionen

- Datenquelle: nur `.md`-Dateien.
- Zwei Vektor-Backends: **Qdrant** (REST) und **pgvector** (PostgreSQL).
- Chunking-Strategien: `markdown-headers` und `recursive`.
- Deterministische Chunk-IDs via BLAKE3.
- OpenAI-kompatible Embeddings-API mit Batching, Parallelitätslimits und Retries.
- Voll funktionsfähiges `query`-Subkommando: embed → vector search → rerank → JSON/markdown/table/raw.
- DSL-Payload-Filter (`category == "api" && year >= 2023`).
- Reranker mit graceful Fallback, falls die API nicht verfügbar ist.
- YAML-Frontmatter-Extraktion in die Payload.
- Inkrementelle Builds (`--incremental`) und Watch-Modus (`--watch`).
- Atomare Statusdatei `.waagh/state.json`.
- Keine native TLS-Abhängigkeit — verwendet `rustls`.

## Build

```bash
cargo build --release
```

Die Binärdatei ist unter `target/release/waagh` verfügbar.

```bash
# Optional: in ~/.cargo/bin installieren
cargo install --path .
```

## Konfigurationsauflösung

Die Konfiguration wird in folgender Reihenfolge angewendet (späteres überschreibt früheres):

1. Standardwerte.
2. `waagh.toml` (gesucht in `--config`, dann im aktuellen Verzeichnis, dann in Elternverzeichnissen).
3. CLI-Flags.
4. Umgebungsvariablen (überschreiben alles).

`source_dir` aus der Konfiguration wird immer relativ zum Verzeichnis aufgelöst, das `waagh.toml` enthält (Projektroot). Dadurch kann `waagh build` aus beliebigen Unterverzeichnissen des Projekts ausgeführt werden.

### Umgebungsvariablen

| Variable | Beispiel | Was überschrieben wird |
|----------|----------|------------------------|
| `WAGH_DB_PROVIDER` | `qdrant` oder `pgvector` | `[db].provider` / `--db-provider` |
| `WAGH_DB_URL` | `http://localhost:6333` oder `postgres://...` | `[db].url` / `--db-url` |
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

## Projektinitialisierung

```bash
waagh init ./my-docs --source docs
```

Erstellt die Struktur:

```text
my-docs/
├── waagh.toml
├── docs/
└── .waagh/
```

## waagh.toml Beispiele

### Qdrant + Ollama (lokales Embedding-Modell)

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

### Lokale Embeddings: Ollama mit anderen Modellen

```toml
[embedding]
api_url = "http://localhost:11434/v1"
api_key = "ollama"
model = "mxbai-embed-large"
dimensions = 1024
request_timeout_sec = 120
```

Verfügbare Ollama-Alternativen:

| Modell | Dimensionen | Anmerkungen |
|--------|-------------|-------------|
| `nomic-embed-text` | 768 | Schnell, gute Qualität |
| `mxbai-embed-large` | 1024 | Genauer |
| `bge-m3` | 1024 | Mehrsprachig |
| `snowflake-arctic-embed` | 1024 | Optimiert für kurze Queries |

Modell vor Verwendung herunterladen:

```bash
ollama pull mxbai-embed-large
```

### Lokale Embeddings: llama.cpp server

```bash
# Server mit Embedding-Modell starten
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

### Lokale Embeddings: text-embeddings-inference (Hugging Face)

```bash
# Über Docker mit CPU-Unterstützung ausführen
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

### OpenAI / Azure-style Embeddings

```toml
[embedding]
api_url = "https://api.openai.com/v1"
api_key = "[REDACTED]"
model = "text-embedding-3-small"
dimensions = 1536
request_timeout_sec = 120
```

### Jina / Cohere Reranker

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

### Lokaler Reranker: Jina API-kompatibel

Wenn kein Cloud-Reranker verfügbar ist, kann ein minimaler lokaler Server in Python/FastAPI betrieben werden:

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
    # Stub: je mehr Query-Wörter im Dokument vorkommen, desto höher der Score.
    # Für Produktion durch sentence-transformers.CrossEncoder oder ONNX-Modell ersetzen.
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

Ausführung:

```bash
pip install fastapi uvicorn pydantic
python local_reranker.py
```

### Lokaler Reranker: michaelf34/infinity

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

## CLI-Hilfe

```text
waagh [OPTIONS] <COMMAND>

Commands:
  init   Neues Waagh-Projekt initialisieren
  build  Index bauen
  query  Index abfragen
  help   Diese Nachricht oder die Hilfe eines Subkommandos ausgeben

Options:
      --config <CONFIG>                        Pfad zu waagh.toml
      --db-provider <DB_PROVIDER>              qdrant | pgvector
      --db-url <DB_URL>                        Vektor-Datenbank-URL
      --db-table <DB_TABLE>                    pgvector-Tabellenname
      --collection <COLLECTION>                Sammlungs- oder Aliasname
      --embedding-api-url <EMBEDDING_API_URL>  Embeddings-API-URL
      --embedding-api-key <EMBEDDING_API_KEY>  Embeddings-API-Key
      --embedding-model <EMBEDDING_MODEL>      Embedding-Modell
      --chunk-strategy <CHUNK_STRATEGY>        recursive | markdown-headers
      --chunk-size <CHUNK_SIZE>                Chunk-Größe
      --overlap <OVERLAP>                      Chunk-Überlappung
      --reranker-api-url <RERANKER_API_URL>    Reranker-API-URL
      --reranker-api-key <RERANKER_API_KEY>    Reranker-API-Key
      --reranker-model <RERANKER_MODEL>        Reranker-Modell
      --reranker-top-k <RERANKER_TOP_K>        Reranker top-k
  -v, --verbose                                Ausführliche Logs
  -h, --help                                   Hilfe anzeigen
  -V, --version                                Version anzeigen
```

### `waagh build`

```text
waagh build [OPTIONS] [PATH]

Arguments:
  [PATH]  Verzeichnis mit .md-Dateien (Standard: source_dir aus waagh.toml)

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
  <QUERY>  Query-Text (Leerzeichen innerhalb von Anführungszeichen erlaubt)

Options:
      --config <PATH>
      --db-provider <PROVIDER>        qdrant | pgvector
      --db-url <URL>
      --db-table <TABLE>              Für pgvector
      --collection <NAME>             Sammlung/Alias (Standard aus state.json)
      --embedding-api-url <URL>
      --embedding-api-key <KEY>
      --embedding-model <MODEL>       Gegen state.json geprüft
  -n, --top-k <N>                     Anzahl der zurückgegebenen Ergebnisse [default: 10]
      --filter <FILTER>               DSL-Filter: key op value [&& key op value ...]
      --format <FORMAT>               json | markdown | table | raw [default: markdown]
      --min-score <SCORE>             Minimale Kosinus-Score für ein Ergebnis [default: 0.5]
      --reranker-api-url <URL>
      --reranker-api-key <KEY>
      --reranker-model <MODEL>
      --reranker-top-k <N>            Anzahl der an Reranker gesendeten Dokumente [default: 20]
      --no-rerank                     Reranker deaktivieren
      --context-window <N>            Max. Kontext-Tokens [default: 4000]
      --system-prompt <TEXT>          System-Prompt für zukünftige LLM-Integrationen
  -v, --verbose
```

Unterstützte Filteroperatoren: `==`/`=`, `!=`, `>`, `>=`, `<`, `<=`, `~=` (Regex).

Das Standardformat `markdown` gibt nur Rang, Score, Quelle, Abschnitt und eine kompakte Vorschauzeile aus. Der vollständige Text ist über `--format raw` (zum Pipelining) oder `--format json` verfügbar. Ergebnisse mit einer Kosinus-Score unter `--min-score` werden ausgefiltert (Standard 0.5).

## Nutzungsbeispiele

### Qdrant

```bash
# Qdrant auf localhost:6333 starten
docker run -p 6333:6333 qdrant/qdrant

# Index bauen
waagh build --db-provider qdrant --db-url http://localhost:6333

# Einfache Abfrage
waagh query "how to deploy the api"

# JSON für Skripte
waagh query "authentication error" --format json --top-k 5 | jq '.[].source'

# Nach Kategorie und Jahr filtern
waagh query "timeout issues" \
  --filter 'category == "api" && year >= 2023'

# Ohne Reranker
waagh query "database migration" --no-rerank --top-k 5

# Niedrigerer Relevanzschwellenwert
waagh query "rare term" --min-score 0.3 --top-k 10

# An LLM pipen (Ollama): nur Chunk-Text
waagh query "how to deploy" --format raw --top-k 3 | \
  ollama run llama3.2 "Based on these documents: how do I deploy the API?"
```

### pgvector

```bash
# PostgreSQL mit pgvector starten
docker run -e POSTGRES_USER=waagh -e POSTGRES_PASSWORD=[REDACTED] -e POSTGRES_DB=waaghdb -p 5432:5432 ankane/pgvector

# Index bauen
waagh build \
  --db-provider pgvector \
  --db-url "postgres://waagh:[REDACTED]@localhost:5432/waaghdb" \
  --db-table knowledge_base

# Abfrage
waagh query "how to deploy the api"

# Tabellenausgabe
waagh query "performance analysis" --format table --top-k 10
```

### Embedding-Modell via CLI überschreiben

```bash
waagh build \
  --embedding-model "nomic-embed-text:latest" \
  --embedding-api-url http://127.0.0.1:11434/v1
```

### Inkrementeller Rebuild

```bash
waagh build --incremental
```

Nachfolgende Läufe überspringen unveränderte Dateien anhand von Prüfsumme und mtime. Wenn sich nichts geändert hat, dauert der Build weniger als eine Sekunde.

### Watch-Modus

```bash
waagh build --watch
```

Baut den Index alle 5 Sekunden neu auf.

### Abfrage mit Payload-Filter

```bash
# Exakte Übereinstimmung
waagh query "api errors" --filter 'source == "guides.md"' --top-k 5

# Mehrere Bedingungen (AND)
waagh query "api errors" \
  --filter 'category == "api" && year >= 2023 && priority > 5'

# Regulärer Ausdruck
waagh query "errors" --filter 'source ~= "^api.*"'

# Negation
waagh query "errors" --filter 'status != "archived"'
```

## Markdown-Verarbeitung

Es werden nur Dateien mit der Erweiterung `.md` indiziert.

- YAML-Frontmatter zwischen `---`-Trennzeichen wird geparst und als JSON in die Payload jedes Chunks gespeichert.
- Wiki-Links `[[Target]]` werden extrahiert und für zukünftige Verlinkungsfeatures reserviert.
- Die Strategie `markdown-headers` teilt nach `#` bis zu `header_depth`. Tabellen verbleiben innerhalb ihres übergeordneten Abschnitts.
- Die Strategie `recursive` teilt nach Zeilenanzahl mit Überlappung.

### Beispiel-Quelldatei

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

Die resultierenden Payload-Felder eines Chunks umfassen:

- `text` — Chunk-Body
- `source` — relativer Dateipfad
- `section` — nächste Überschrift
- `line_start`, `line_end` — Zeilennummern
- `title`, `type` — aus Frontmatter
- `embedding_model` — verwendetes Modell

## Pipeline-Überblick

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

### Query-Pipeline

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

Wenn Modell oder Dimensionen nicht übereinstimmen, beendet sich `waagh query` mit Code 1 und einer klaren Meldung.

## Statusdatei

`.waagh/state.json` speichert Metadaten nach jedem erfolgreichen Build:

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

Die Datei wird atomar via `tmp → rename` geschrieben.

## Modularchitektur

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

## Fehlerbehandlung

- `anyhow` auf oberster Ebene.
- `thiserror` in jedem Modul für typisierte Fehler.
- Geschäftslogik verwendet `?` und explizite `context`-Aufrufe.
- Kein `unwrap()` in der Geschäftslogik; wo angebracht, werden Fallback-Werte oder geloggte Warnungen verwendet.

## Fehlerbehebung

### pgvector-Tabelle existiert bereits mit anderen Dimensionen

Wird automatisch erkannt: die Tabelle wird neu erstellt. Falls alte Daten erhalten bleiben sollen, ändern Sie `project.name` oder `db.table`.

### Verbindung zur Embeddings-API nicht möglich

Verfügbarkeit prüfen:

```bash
curl http://localhost:11434/v1/embeddings \
  -H "Authorization: Bearer ollama" \
  -H "Content-Type: application/json" \
  -d '{"model":"nomic-embed-text","input":["hello"]}'
```

### Reranker nicht verfügbar

Falls die Reranker-API fehlschlägt, protokolliert `waagh query` eine Warnung und gibt die Vektor-Suchergebnisse unverändert zurück — ohne Panik.

### Leere Abfrageergebnisse

- Stellen Sie sicher, dass der Alias auf die neueste Sammlung zeigt: führen Sie `waagh build` erneut aus.
- Prüfen Sie, dass `dimensions` zum Modell passen.
- Aktivieren Sie ausführliches Logging: `waagh -v query "..."`.

## Lizenz

MIT
