# waagh

> Доступные языки: [English](README.md) · [Русский](README.ru.md) · [Deutsch](README.de.md)

Консольный **Waagh CLI** для семантического поиска на основе Markdown, написанный на Rust.

`waagh` индексирует Markdown-документацию в векторное хранилище и предоставляет основу для семантического поиска. Поддерживаются два векторные базы данных — **Qdrant** и **pgvector** — и внешний API реранкинга (Jina, Cohere или локальный). Markdown-файлы являются единственным источником истины.

## Возможности

- Источник данных: только `.md` файлы.
- Два векторных бэкенда: **Qdrant** (REST) и **pgvector** (PostgreSQL).
- Стратегии разбиения на чанки: `markdown-headers` и `recursive`.
- Детерминированные идентификаторы чанков через BLAKE3.
- OpenAI-совместимое API эмбеддингов с батчингом, ограничениями параллелизма и повторными попытками.
- Полнофункциональная подкоманда `query`: эмбеддинг → векторный поиск → реранкинг → JSON/markdown/table/raw.
- DSL-фильтры по полезной нагрузке (`category == "api" && year >= 2023`).
- Реранкер с корректным откатом, если API недоступно.
- Извлечение YAML frontmatter в полезную нагрузку.
- Инкрементальные сборки (`--incremental`) и режим наблюдения (`--watch`).
- Атомарный файл состояния `.waagh/state.json`.
- Без нативной зависимости TLS — используется `rustls`.

## Сборка

```bash
cargo build --release
```

Бинарный файл будет доступен по пути `target/release/waagh`.

```bash
# Опционально: установить в ~/.cargo/bin
cargo install --path .
```

## Разрешение конфигурации

Конфигурация применяется в следующем порядке (позднее переопределяет раннее):

1. Значения по умолчанию.
2. `waagh.toml` (ищется в `--config`, затем в текущей директории, затем в родительских).
3. CLI-флаги.
4. Переменные окружения (переопределяют всё).

`source_dir` из конфига всегда разрешается относительно директории, содержащей `waagh.toml` (корень проекта). Это позволяет запускать `waagh build` из любой поддиректории проекта.

### Переменные окружения

| Переменная | Пример | Что переопределяет |
|------------|--------|--------------------|
| `WAGH_DB_PROVIDER` | `qdrant` или `pgvector` | `[db].provider` / `--db-provider` |
| `WAGH_DB_URL` | `http://localhost:6333` или `postgres://...` | `[db].url` / `--db-url` |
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

## Инициализация проекта

```bash
waagh init ./my-docs --source docs
```

Создаёт структуру:

```text
my-docs/
├── waagh.toml
├── docs/
└── .waagh/
```

## Примеры waagh.toml

### Qdrant + Ollama (локальная модель эмбеддингов)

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

### Локальные эмбеддинги: Ollama с другими моделями

```toml
[embedding]
api_url = "http://localhost:11434/v1"
api_key = "ollama"
model = "mxbai-embed-large"
dimensions = 1024
request_timeout_sec = 120
```

Доступные альтернативы Ollama:

| Модель | Размерность | Примечания |
|--------|-------------|------------|
| `nomic-embed-text` | 768 | Быстрая, хорошее качество |
| `mxbai-embed-large` | 1024 | Более точная |
| `bge-m3` | 1024 | Многоязычная |
| `snowflake-arctic-embed` | 1024 | Оптимизирована для коротких запросов |

Загрузите модель перед использованием:

```bash
ollama pull mxbai-embed-large
```

### Локальные эмбеддинги: llama.cpp server

```bash
# Запустите сервер с моделью эмбеддингов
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

### Локальные эмбеддинги: text-embeddings-inference (Hugging Face)

```bash
# Запуск через Docker с поддержкой CPU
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

### OpenAI / Azure-style эмбеддинги

```toml
[embedding]
api_url = "https://api.openai.com/v1"
api_key = "[REDACTED]"
model = "text-embedding-3-small"
dimensions = 1536
request_timeout_sec = 120
```

### Jina / Cohere реранкер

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

### Локальный реранкер: совместимый с Jina API

Если у вас нет облачного реранкера, вы можете запустить минимальный локальный сервер на Python/FastAPI:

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
    # Заглушка: чем больше слов запроса встречается в документе, тем выше оценка.
    # Для продакшена замените на sentence-transformers.CrossEncoder или ONNX-модель.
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

Запуск:

```bash
pip install fastapi uvicorn pydantic
python local_reranker.py
```

### Локальный реранкер: michaelf34/infinity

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

## Справка по CLI

```text
waagh [OPTIONS] <COMMAND>

Commands:
  init   Инициализировать новый проект Waagh
  build  Собрать индекс
  query  Выполнить запрос к индексу
  help   Вывести это сообщение или справку по подкоманде

Options:
      --config <CONFIG>                        Путь к waagh.toml
      --db-provider <DB_PROVIDER>              qdrant | pgvector
      --db-url <DB_URL>                        URL векторной базы данных
      --db-table <DB_TABLE>                    Имя таблицы pgvector
      --collection <COLLECTION>                Имя коллекции или алиаса
      --embedding-api-url <EMBEDDING_API_URL>  URL API эмбеддингов
      --embedding-api-key <EMBEDDING_API_KEY>  Ключ API эмбеддингов
      --embedding-model <EMBEDDING_MODEL>      Модель эмбеддингов
      --chunk-strategy <CHUNK_STRATEGY>        recursive | markdown-headers
      --chunk-size <CHUNK_SIZE>                Размер чанка
      --overlap <OVERLAP>                      Перекрытие чанков
      --reranker-api-url <RERANKER_API_URL>    URL API реранкера
      --reranker-api-key <RERANKER_API_KEY>    Ключ API реранкера
      --reranker-model <RERANKER_MODEL>        Модель реранкера
      --reranker-top-k <RERANKER_TOP_K>        Top-k реранкера
  -v, --verbose                                Подробное логирование
  -h, --help                                   Показать справку
  -V, --version                                Показать версию
```

### `waagh build`

```text
waagh build [OPTIONS] [PATH]

Arguments:
  [PATH]  Директория с .md файлами (по умолчанию: source_dir из waagh.toml)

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
  <QUERY>  Текст запроса (поддерживаются пробелы внутри кавычек)

Options:
      --config <PATH>
      --db-provider <PROVIDER>        qdrant | pgvector
      --db-url <URL>
      --db-table <TABLE>              Для pgvector
      --collection <NAME>             Коллекция/алиас (по умолчанию из state.json)
      --embedding-api-url <URL>
      --embedding-api-key <KEY>
      --embedding-model <MODEL>       Проверяется по state.json
  -n, --top-k <N>                     Количество возвращаемых результатов [default: 10]
      --filter <FILTER>               DSL-фильтр: key op value [&& key op value ...]
      --format <FORMAT>               json | markdown | table | raw [default: markdown]
      --min-score <SCORE>             Минимальная косинусная оценка результата [default: 0.5]
      --reranker-api-url <URL>
      --reranker-api-key <KEY>
      --reranker-model <MODEL>
      --reranker-top-k <N>            Количество документов, отправляемых реранкеру [default: 20]
      --no-rerank                     Отключить реранкер
      --context-window <N>            Максимальное число токенов контекста [default: 4000]
      --system-prompt <TEXT>          Системный промпт для будущих интеграций с LLM
  -v, --verbose
```

Поддерживаемые операторы фильтров: `==`/`=`, `!=`, `>`, `>=`, `<`, `<=`, `~=` (регулярное выражение).

Формат `markdown` по умолчанию выводит только ранг, оценку, источник, раздел и одну компактную строку превью. Полный текст доступен через `--format raw` (для пайпинга) или `--format json`. Результаты с косинусной оценкой ниже `--min-score` отбрасываются (по умолчанию 0.5).

## Примеры использования

### Qdrant

```bash
# Запустите Qdrant на localhost:6333
docker run -p 6333:6333 qdrant/qdrant

# Соберите индекс
waagh build --db-provider qdrant --db-url http://localhost:6333

# Базовый запрос
waagh query "how to deploy the api"

# JSON для скриптов
waagh query "authentication error" --format json --top-k 5 | jq '.[].source'

# Фильтр по категории и году
waagh query "timeout issues" \
  --filter 'category == "api" && year >= 2023'

# Без реранкера
waagh query "database migration" --no-rerank --top-k 5

# Более низкий порог релевантности
waagh query "rare term" --min-score 0.3 --top-k 10

# Передача в LLM (Ollama): только текст чанков
waagh query "how to deploy" --format raw --top-k 3 | \
  ollama run llama3.2 "Based on these documents: how do I deploy the API?"
```

### pgvector

```bash
# Запустите PostgreSQL с pgvector
docker run -e POSTGRES_USER=waagh -e POSTGRES_PASSWORD=[REDACTED] -e POSTGRES_DB=waaghdb -p 5432:5432 ankane/pgvector

# Соберите индекс
waagh build \
  --db-provider pgvector \
  --db-url "postgres://waagh:[REDACTED]@localhost:5432/waaghdb" \
  --db-table knowledge_base

# Запрос
waagh query "how to deploy the api"

# Вывод в виде таблицы
waagh query "performance analysis" --format table --top-k 10
```

### Переопределение модели эмбеддингов через CLI

```bash
waagh build \
  --embedding-model "nomic-embed-text:latest" \
  --embedding-api-url http://127.0.0.1:11434/v1
```

### Инкрементальная пересборка

```bash
waagh build --incremental
```

Последующие запуски пропускают неизменённые файлы по контрольной сумме и времени модификации. Если ничего не изменилось, сборка занимает менее секунды.

### Режим наблюдения

```bash
waagh build --watch
```

Пересобирает индекс каждые 5 секунд.

### Запрос с фильтром по полезной нагрузке

```bash
# Точное совпадение
waagh query "api errors" --filter 'source == "guides.md"' --top-k 5

# Несколько условий (И)
waagh query "api errors" \
  --filter 'category == "api" && year >= 2023 && priority > 5'

# Регулярное выражение
waagh query "errors" --filter 'source ~= "^api.*"'

# Отрицание
waagh query "errors" --filter 'status != "archived"'
```

## Обработка Markdown

Индексируются только файлы с расширением `.md`.

- YAML frontmatter между ограждениями `---` парсится и сохраняется в полезной нагрузке каждого чанка как JSON.
- Wiki-ссылки `[[Target]]` извлекаются и зарезервированы для будущих функций связывания.
- Стратегия `markdown-headers` разбивает по `#` до `header_depth`. Таблицы остаются внутри родительского раздела.
- Стратегия `recursive` разбивает по количеству строк с перекрытием.

### Пример исходного файла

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

Результирующие поля полезной нагрузки чанка включают:

- `text` — тело чанка
- `source` — относительный путь файла
- `section` — ближайший заголовок
- `line_start`, `line_end` — номера строк
- `title`, `type` — из frontmatter
- `embedding_model` — использованная модель

## Обзор пайплайна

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

### Пайплайн запроса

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

Если модель или размерность не совпадают, `waagh query` завершается с кодом 1 и понятным сообщением.

## Файл состояния

`.waagh/state.json` хранит метаданные после каждой успешной сборки:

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

Файл записывается атомарно через `tmp → rename`.

## Архитектура модулей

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

## Обработка ошибок

- `anyhow` на верхнем уровне.
- `thiserror` в каждом модуле для типизированных ошибок.
- Бизнес-логика использует `?` и явные вызовы `context`.
- Нет `unwrap()` в бизнес-логике; где уместно, используются fallback-значения или записанные предупреждения.

## Устранение неполадок

### Таблица pgvector уже существует с другой размерностью

Обнаруживается автоматически: таблица пересоздаётся. Если нужно сохранить старые данные, измените `project.name` или `db.table`.

### Невозможно подключиться к API эмбеддингов

Проверьте доступность:

```bash
curl http://localhost:11434/v1/embeddings \
  -H "Authorization: Bearer ollama" \
  -H "Content-Type: application/json" \
  -d '{"model":"nomic-embed-text","input":["hello"]}'
```

### Реранкер недоступен

Если API реранкера падает, `waagh query` записывает предупреждение и возвращает результаты векторного поиска без изменений — без паники.

### Пустые результаты запроса

- Убедитесь, что алиас указывает на последнюю коллекцию: запустите `waagh build` снова.
- Проверьте, что `dimensions` соответствуют модели.
- Включите подробное логирование: `waagh -v query "..."`.

## Лицензия

MIT
