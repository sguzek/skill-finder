# Encoder benchmark

Compare local encoders on the same frozen skill corpus and the same 24 labelled queries. The default suite includes MiniLM, BGE-small, and BGE-base; `--expanded` selects the 15 previously listed encoders with 768 or 1024 output dimensions. This is a standalone Python experiment using FastEmbed's ONNX models; it does not change either Rust crate, production configuration, or the published index.

The cases cover code versus CV review, paraphrases, related intents, and Business Central tasks. Labels are **provisional assistant-authored development judgments**, not user-approved ground truth. Review `cases.json` before making a model choice. Relevant grades are 2 (primary) and 1 (useful alternative). Unjudged skills count as nonrelevant. Each labelled name must resolve to exactly one corpus record; stale or ambiguous labels fail before model loading. Queries contain already-normalized plain prose.

From the repository root in PowerShell:

```powershell
python -m pip install -r benchmarks/requirements.txt
python -m unittest discover -s benchmarks -p 'test_*.py'

python benchmarks/encoder_benchmark.py snapshot `
  --index-dir './skills/.index/data' `
  --output temp/encoder-benchmark/corpus.json

python benchmarks/encoder_benchmark.py run `
  --corpus temp/encoder-benchmark/corpus.json `
  --output temp/encoder-benchmark/comparison.json
```

The snapshot accepts a standalone schema-3 JSON file through `--index-dir`, including a copied file with any filename and no companion manifest. When given a directory, it prefers `index.json`; if that file is absent, it accepts the legacy schema-1/2 `skills.json` and `manifest.json` pair and verifies its checksum. An invalid selected file fails without falling back to legacy data. All formats must have a matching nonempty record count, unique paths, and prepared text; schema 3 also requires absolute forward-slash source paths. It copies exact indexed `embedding_text` rather than rereading potentially changed skill files. The frozen corpus retains the existing `manifest` metadata and `records` layout; its `source_index_sha256` fingerprints the complete schema-3 source file or legacy `skills.json` bytes. Existing snapshots and JSON reports are never overwritten. Use a new output filename for each run. Frozen skill text, downloaded models, and reports stay in ignored project `temp/encoder-benchmark/`; downloads contain public model artifacts, while skill text is encoded locally.

To reuse the existing MiniLM cache without modifying it, add `--seed-minilm-cache './skills/.index/models/all-MiniLM-L6-v2'`. This copies the Hugging Face model repository into the experiment cache. Subsequent runs can use `--offline`. Otherwise FastEmbed may download missing models. Use `--models sentence-transformers/all-MiniLM-L6-v2` for a baseline-only run. The default suite uses three models, four CPU threads, and cutoff 10; `--threads` and `--k` override the latter settings.

Run the expanded suite with:

```powershell
python benchmarks/encoder_benchmark.py run --expanded --continue-on-error `
  --corpus temp/encoder-benchmark/corpus.json --threads 8 --query-repeats 5 `
  --output temp/encoder-benchmark/expanded-768-1024.json
```

For a direct comparison with the two earlier 384-dimensional baselines, use the same settings in a separate report (use `--offline` only after these models have been cached):

```powershell
python benchmarks/encoder_benchmark.py run `
  --models sentence-transformers/all-MiniLM-L6-v2 BAAI/bge-small-en-v1.5 `
  --corpus temp/encoder-benchmark/corpus.json --threads 8 --query-repeats 5 `
  --offline --output temp/encoder-benchmark/timed-baselines.json
```

All models re-encode every frozen document. Models with limits of at most 512 tokens use batch size eight; longer-context models use batch size one to avoid padding long documents unnecessarily. `--batch-size` overrides this choice. The report records batch size. Query latency always measures one query at a time. Downloads and long-context CPU inference can take considerably longer for the expanded suite.

Query timing measures this Python FastEmbed/NumPy harness with an already loaded model and corpus. It excludes Rust CLI process startup, index loading, and checksum validation. Local model loading has a separate timer; warmed query latency is not an end-to-end finder latency measurement.

The benchmark uses `query_embed` and `passage_embed` so that Jina v3 selects its separate retrieval query/passage adapters. Explicit prompts follow the model guidance:

| Family | Query prefix | Document prefix |
| --- | --- | --- |
| BGE, Snowflake Arctic, Mixedbread | `Represent this sentence for searching relevant passages: ` | None |
| Nomic | `search_query: ` | `search_document: ` |
| E5 | `query: ` | `passage: ` |
| EmbeddingGemma | `task: search result \| query: ` | `title: none \| text: ` |
| Qwen3 | `Instruct: Given a request, retrieve relevant agent skills that help complete the task` followed by a newline and `Query: ` | None |
| MiniLM, GTE, Jina v2/v3 | None | None |

Sources: [BGE](https://bge-model.com/Introduction/retrieval_demo.html), [Snowflake](https://huggingface.co/Snowflake/snowflake-arctic-embed-m), [Mixedbread](https://huggingface.co/mixedbread-ai/mxbai-embed-large-v1), [Nomic](https://huggingface.co/nomic-ai/nomic-embed-text-v1.5), [E5](https://huggingface.co/intfloat/multilingual-e5-large), [Jina v3](https://huggingface.co/jinaai/jina-embeddings-v3), [EmbeddingGemma ONNX](https://huggingface.co/onnx-community/embeddinggemma-300m-ONNX), [Qwen ONNX](https://huggingface.co/Qdrant/Qwen3-Embedding-0.6B-onnx).

The benchmark uses cosine similarity and deterministic name/path ties, matching finder ranking behavior. Effective FastEmbed tokenizer limits differ and are reported rather than forced equal. These can be below the advertised upstream context: the tested Snowflake `m-long` export has both `model_max_length: 8192` and `max_length: 512`, and FastEmbed 0.9.0 chooses 512. The benchmark leaves those defaults intact and reports the actual limit. No text summarization, chunking, reranker, or threshold is applied in this experiment. Results characterize the recorded FastEmbed/ONNX exports and their built-in pooling, not every possible implementation of the upstream models.

The JSON report contains:

- Hit@1 and Hit@10, Recall@10, MRR@10, and graded nDCG@10, plus group breakdowns. These are [standard retrieval evaluation measures](https://www.sbert.net/docs/package_reference/sentence_transformer/evaluation.html).
- Hard-negative pair accuracy: the fraction of labelled relevant/negative pairs in the correct order, computed over the full ranking. Aggregate values are query-macro averages.
- Top ten results per query and full-ranking positions for every judged skill, including distractors outside the top ten.
- Five measured trials per query after three warmups (120 observations for the 24-query suite), recording every trial and median/nearest-rank p95 latency for both encoding and encoding-plus-ranking. `--query-repeats` changes the trial count.
- Separate acquisition, local model load, corpus encoding, query evaluation, and diagnostic times, plus total wall time with and without acquisition. Downloads/cache lookup happen before local load and inference timers; the inference instance loads from the acquired directory without network access. Total includes diagnostic hashing and token counting, while the dedicated inference phase timings exclude them.
- Unpadded, untruncated input token lengths and the number of skills exceeding each model's limit, measured on a tokenizer copy.
- Corpus, cases, runner, and actual model artifact SHA-256 hashes; package versions, CPU thread setting, model snapshot revision, and query prefixes. MiniLM also reports vector agreement with the Rust-published baseline when applicable.

A Markdown table is updated alongside the JSON report after each completed model. Its status remains `incomplete` until the requested suite finishes; only `complete` runs represent a successful full comparison. With `--continue-on-error`, every requested model is attempted and failures are retained in `errors`; such a run ends as `complete_with_errors` and lists failed models in Markdown too. Review per-query regressions and label coverage alongside aggregate scores. This small development set cannot establish a general model winner; add independent held-out queries before deployment. Timing is sequential on one machine, not a controlled cross-machine performance study; comparisons retain the models' differing effective context limits and exports.

## Rerank and asymmetric encoder benchmark

`rerank_benchmark.py` extends this experiment without changing `encoder_benchmark.py`. It compares four kinds of candidate on the same frozen corpus:

- **dense**: asymmetric bi-encoders, where the request and the description get different prefixes or instructions. The list includes BGE-small (baseline), Snowflake Arctic xs and s, quantized Nomic, Granite small, EmbeddingGemma and the quantized Qwen3-Embedding-0.6B. Qwen accepts a named instruction through `@match-skill`.
- **rerank**: cross-encoders that read the request and one description together. They rescore the dense top 20 (`--rerank-n`) and need no index time.
- **late**: ColBERT-style token-level matching over the whole corpus. This makes indexing slower and the index larger.
- **bm25**: a keyword control fused with the dense ranking.
- **judge** (optional, `--llm-rerank`): the small Qwen3 reranker, scored through yes/no probabilities. It needs `torch` and `transformers`, which are not in `requirements.txt`.

Each second-stage candidate reports its own order and a reciprocal-rank-fusion order with the dense ranking (`+rrf`).

Steps, from the repository root:

```powershell
python -m pip install -r benchmarks/requirements.txt
python -m unittest discover -s benchmarks -p 'test_*.py'

# Freeze a corpus from a published SQLite index (opened read-only), plus the fixture skills.
python benchmarks/rerank_benchmark.py snapshot-sqlite `
  --db <path-to>/skill-finder.index.sqlite `
  --fixtures benchmarks/fixtures/user_reported_skills.json `
  --output temp/encoder-benchmark/corpus-rerank.json

# Dry run: probe each candidate on a few skills and print an execution estimate.
python benchmarks/rerank_benchmark.py run --dry-run --continue-on-error `
  --corpus temp/encoder-benchmark/corpus-rerank.json --threads 8 `
  --output temp/encoder-benchmark/rerank-1.json

# Full run. Defaults to cases.json plus cases_rerank.json.
python benchmarks/rerank_benchmark.py run --continue-on-error --max-estimated-seconds 300 `
  --corpus temp/encoder-benchmark/corpus-rerank.json --threads 8 `
  --output temp/encoder-benchmark/rerank-2.json
```

`snapshot-sqlite` keeps root-level, non-duplicate skills by default; `--include-nested` also keeps nested skills whose name is unique. The fixture holds five skills copied from a search run on a fresh-install test machine (`C:/skills`, not a real library). They reproduce the reported `evaluate my chatbot` result.

**Estimate before the full run.** Every run first probes each candidate on `min(5, ceil(5% of the corpus))` skills, which is always fewer than six, after one warmup. It prints load time, seconds per skill, estimated index time for the corpus and for `--target-skills` (default 500), estimated evaluation time, memory, and whether the candidate fits the budgets (`--index-budget-seconds` 120, `--memory-budget-mb` 4096). `--dry-run` stops after this and writes only `<output>.dryrun.json`. `--max-estimated-seconds` skips a candidate whose estimated corpus index time is above the limit and records the skip. Rerankers are probed on five request and description pairs. Estimates extrapolate linearly from a few skills, so use them to rank candidates by cost and to catch unusable ones, not to predict exact times. In the recorded run, measured indexing took 1.1 to 1.7 times the estimate for the slower dense models, about 4 to 5 times for the fastest small models, and about 9 to 10 times for the late-interaction models.

**Cases.** `cases_rerank.json` adds 53 provisional, assistant-authored cases: vague short requests, topic versus intent, paraphrases with no shared words, multi-intent requests, asymmetry probes (very long and one-word requests) and six no-match requests. No-match cases list no relevant skill and feed only the cutoff measurement. Review the labels before choosing a model.

**Cutoff.** For each candidate the report picks the score threshold that best keeps relevant results and drops filler results, and shows how many no-match requests then return nothing. The threshold is tuned on the same cases, so treat it as a direction, not a setting. Reciprocal-rank-fusion views have no comparable score and show `n/a`.

**Memory** is the process's resident memory after loading and indexing. It can include memory not yet returned by an earlier candidate, so run one candidate alone with `--models` for a clean figure.
