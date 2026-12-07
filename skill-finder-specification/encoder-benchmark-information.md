# Encoder benchmark results and measurement guide

**Information only — non-normative benchmark appendix.**

This appendix has two parts. The first part records the original 17-encoder benchmark, which chose BGE-small as the development default. The [second benchmark](#second-benchmark-granite-selection) selected IBM Granite before the first release. The first-part results are kept as background and are background.

## What was measured

The experiment compared 17 encoders on the same 153 frozen skill records and 24 practice requests. Each request ran five measured times after three model warmups: 120 observations per encoder, 2,040 in total. Inference used Python FastEmbed/ONNX Runtime on this Windows machine with eight ONNX Runtime threads. Skill text stayed local.

The relevance judgments are an assistant-authored development set. Unjudged skills count as nonrelevant. The set is small and has not been independently reviewed or held out for final model selection. Models retain their effective tokenizer limits, so they may see different amounts of the same prepared skill text. These results characterize the recorded model exports and input preparation.

## The measurements, explained simply

Imagine a librarian choosing the right instruction book for a request.

| Measurement | Meaning |
| --- | --- |
| Encoder | The reading brain that turns text into numbers representing meaning. |
| Dimensions | The number of numbers describing each text. A 768-dimensional vector has 768 numbers; more numbers do not automatically mean better understanding. |
| Relevant first | How often a useful skill was the first choice out of 24 requests. A result of 23/24 means 23 first choices matched the practice labels. Higher is better. |
| CV-review rank | The position of the unwanted CV-review skill when searching for “code review”. Fourth means it appeared fourth; sixteenth means it appeared sixteenth. A larger number puts this unwanted result farther down. |
| Encode corpus (seconds) | Time to turn all 153 skills into vectors. This is preparation work for indexing. Lower is faster. |
| Query median (milliseconds) | The middle measured search time: half were faster and half slower. One thousand milliseconds equal one second. |
| Query p95 (milliseconds) | The time within which at least 95% of observations finished, using nearest-rank p95. It shows a typical slower search. |
| Total (minutes) | Local model loading, document encoding, query evaluation, and diagnostics together. Model acquisition is timed separately. |

Query latency includes warmed query encoding plus Python/NumPy cosine ranking. The model and corpus are already loaded. Rust CLI startup, index-file loading, and checksum validation are outside this query measurement.

## Results

| Encoder | Dimensions | Relevant first | CV-review rank | Encode corpus (s) | Query median (ms) | Query p95 (ms) | Total (min) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| sentence-transformers/all-MiniLM-L6-v2 | 384 | 21/24 | 7 | 3.0 | 2.7 | 3.1 | 0.06 |
| BAAI/bge-small-en-v1.5 | 384 | 22/24 | 16 | 17.0 | 6.4 | 7.0 | 0.30 |
| BAAI/bge-base-en-v1.5 | 768 | 23/24 | 4 | 51.0 | 20.6 | 23.7 | 0.91 |
| BAAI/bge-large-en-v1.5 | 1024 | 23/24 | 5 | 149.3 | 63.1 | 68.5 | 2.70 |
| mixedbread-ai/mxbai-embed-large-v1 | 1024 | 22/24 | 13 | 149.1 | 63.4 | 69.0 | 2.70 |
| snowflake/snowflake-arctic-embed-m | 768 | 21/24 | 5 | 44.2 | 18.8 | 21.1 | 0.80 |
| snowflake/snowflake-arctic-embed-m-long | 768 | 21/24 | 6 | 60.6 | 26.9 | 30.0 | 1.10 |
| snowflake/snowflake-arctic-embed-l | 1024 | 24/24 | 9 | 147.5 | 59.1 | 65.4 | 2.66 |
| jinaai/jina-embeddings-v2-base-en | 768 | 19/24 | 22 | 493.9 | 19.9 | 21.5 | 8.30 |
| jinaai/jina-embeddings-v2-base-code | 768 | 19/24 | 5 | 430.0 | 20.7 | 23.1 | 7.25 |
| jinaai/jina-embeddings-v3 | 1024 | 19/24 | 8 | 1551.9 | 715.3 | 745.8 | 27.45 |
| thenlper/gte-base | 768 | 22/24 | 7 | 40.8 | 15.4 | 16.8 | 0.74 |
| thenlper/gte-large | 1024 | 22/24 | 12 | 137.7 | 50.7 | 53.9 | 2.47 |
| nomic-ai/nomic-embed-text-v1.5 | 768 | 19/24 | 5 | 361.9 | 23.4 | 26.1 | 6.11 |
| intfloat/multilingual-e5-large | 1024 | 22/24 | 4 | 141.2 | 55.5 | 60.9 | 2.59 |
| google/embeddinggemma-300m | 768 | 23/24 | 5 | 227.8 | 23.0 | 24.6 | 3.94 |
| Qwen/Qwen3-Embedding-0.6B | 1024 | 20/24 | 12 | 1198.9 | 108.4 | 118.8 | 20.32 |

For example, BGE-small v1.5 uses 384 numbers per text, placed a useful skill first for 22 of 24 requests, put CV-review sixteenth for code review, prepared the corpus in 17.0 seconds, and searched in a median 6.4 milliseconds with p95 of 7.0 milliseconds.

## Detailed retrieval measures

| Measure | Meaning |
| --- | --- |
| Hit@10 | Whether at least one labelled useful skill appeared in the first ten results, averaged over requests. |
| Recall@10 | The share of all labelled useful skills found in the first ten results. |
| MRR@10 | Rewards finding the first useful skill early: first place earns 1, second earns 1/2, third earns 1/3. No useful result in the first ten earns 0. |
| nDCG@10 | Rewards useful skills near the front, giving more credit to primary matches (grade 2) than useful alternatives (grade 1). A perfect ordering earns 1. |
| Negative pairs correct | How often each labelled useful skill outranked each labelled distractor. The full ranking is checked, then request-level fractions are averaged. |

| Encoder | Hit@10 | Recall@10 | MRR@10 | nDCG@10 | Negative pairs correct | Effective token limit | Truncated skills |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| sentence-transformers/all-MiniLM-L6-v2 | 1.000 | 0.979 | 0.925 | 0.936 | 0.979 | 256 | 151 |
| BAAI/bge-small-en-v1.5 | 1.000 | 0.958 | 0.951 | 0.946 | 0.979 | 512 | 140 |
| BAAI/bge-base-en-v1.5 | 1.000 | 0.979 | 0.979 | 0.959 | 1.000 | 512 | 140 |
| BAAI/bge-large-en-v1.5 | 1.000 | 0.958 | 0.972 | 0.963 | 0.979 | 512 | 140 |
| mixedbread-ai/mxbai-embed-large-v1 | 1.000 | 0.979 | 0.948 | 0.954 | 0.979 | 512 | 140 |
| snowflake/snowflake-arctic-embed-m | 1.000 | 0.958 | 0.911 | 0.921 | 0.958 | 512 | 140 |
| snowflake/snowflake-arctic-embed-m-long | 1.000 | 0.979 | 0.918 | 0.925 | 1.000 | 512 | 140 |
| snowflake/snowflake-arctic-embed-l | 1.000 | 0.979 | 1.000 | 0.984 | 0.979 | 512 | 140 |
| jinaai/jina-embeddings-v2-base-en | 0.917 | 0.896 | 0.847 | 0.855 | 0.979 | 8192 | 0 |
| jinaai/jina-embeddings-v2-base-code | 0.917 | 0.896 | 0.829 | 0.842 | 0.885 | 8192 | 1 |
| jinaai/jina-embeddings-v3 | 1.000 | 0.938 | 0.867 | 0.866 | 1.000 | 8194 | 1 |
| thenlper/gte-base | 1.000 | 0.958 | 0.958 | 0.955 | 0.993 | 512 | 140 |
| thenlper/gte-large | 1.000 | 0.958 | 0.951 | 0.953 | 1.000 | 512 | 140 |
| nomic-ai/nomic-embed-text-v1.5 | 1.000 | 0.958 | 0.872 | 0.879 | 0.969 | 8192 | 0 |
| intfloat/multilingual-e5-large | 1.000 | 0.958 | 0.946 | 0.934 | 0.979 | 512 | 143 |
| google/embeddinggemma-300m | 1.000 | 0.979 | 0.979 | 0.976 | 0.979 | 2048 | 52 |
| Qwen/Qwen3-Embedding-0.6B | 1.000 | 1.000 | 0.917 | 0.908 | 1.000 | 32768 | 0 |

The Snowflake M-long export contains both `model_max_length: 8192` and `max_length: 512`; FastEmbed 0.9.0 selected 512. The benchmark preserved that effective default. The agent consuming finder results can use any language model; the index and the query must use the same embedding space.

## Timing phases

Acquisition covers public model download/cache lookup. Load covers local model initialization. Query evaluation covers warmups, all measured trials, and ranking/evaluation bookkeeping. Diagnostics covers model-file hashing and token-length inspection. All phase timings below are wall-clock seconds.

| Encoder | Acquisition | Load | Corpus encoding | Query evaluation | Diagnostics |
| --- | ---: | ---: | ---: | ---: | ---: |
| sentence-transformers/all-MiniLM-L6-v2 | 0.0 | 0.1 | 3.0 | 0.3 | 0.3 |
| BAAI/bge-small-en-v1.5 | 0.0 | 0.2 | 17.0 | 0.8 | 0.2 |
| BAAI/bge-base-en-v1.5 | 0.0 | 0.5 | 51.0 | 2.6 | 0.5 |
| BAAI/bge-large-en-v1.5 | 0.0 | 1.9 | 149.3 | 7.8 | 2.7 |
| mixedbread-ai/mxbai-embed-large-v1 | 0.0 | 2.1 | 149.1 | 7.8 | 2.8 |
| snowflake/snowflake-arctic-embed-m | 0.0 | 0.6 | 44.2 | 2.3 | 0.9 |
| snowflake/snowflake-arctic-embed-m-long | 0.0 | 1.2 | 60.6 | 3.3 | 1.2 |
| snowflake/snowflake-arctic-embed-l | 0.0 | 2.0 | 147.5 | 7.3 | 2.6 |
| jinaai/jina-embeddings-v2-base-en | 0.0 | 0.8 | 493.9 | 2.4 | 1.1 |
| jinaai/jina-embeddings-v2-base-code | 0.0 | 1.2 | 430.0 | 2.6 | 1.5 |
| jinaai/jina-embeddings-v3 | 0.0 | 1.7 | 1551.9 | 88.5 | 4.8 |
| thenlper/gte-base | 6.5 | 0.6 | 40.8 | 1.9 | 0.9 |
| thenlper/gte-large | 14.2 | 1.8 | 137.7 | 6.2 | 2.6 |
| nomic-ai/nomic-embed-text-v1.5 | 9.3 | 0.7 | 361.9 | 2.9 | 1.2 |
| intfloat/multilingual-e5-large | 23.4 | 2.3 | 141.2 | 6.8 | 4.9 |
| google/embeddinggemma-300m | 9.8 | 1.8 | 227.8 | 2.8 | 3.7 |
| Qwen/Qwen3-Embedding-0.6B | 19.4 | 2.3 | 1198.9 | 13.3 | 5.0 |

## Provenance

- Benchmark started: `2026-11-11T21:46:13.749901+00:00`.
- Consolidated: `2026-11-11T23:20:19.180631+00:00`.
- Python: `3.14.6`; packages: `{"fastembed": "0.9.0", "numpy": "2.5.2", "onnxruntime": "1.31.0", "tokenizers": "0.23.3"}`.
- Frozen corpus SHA-256: `94fff14476abac31ac42f3e353e68cc513d612524efd131dd7c5e7a09b0e31ac`.
- Relevance cases SHA-256: `1da4b9b4d2da0a7c25284e1dd5a4bb1ccd8fa60d58cced8cc72fa29de9d6cb12`.
- Benchmark runner SHA-256 at measurement time: `d303f414ec650f50891f49bca00094ca3b10f54a14c9118492a8c95e16a80050`.
- [Benchmark method and commands](../benchmarks/README.md).
- [Practice requests and judgments](../benchmarks/cases.json).
- [Benchmark runner](../benchmarks/encoder_benchmark.py).

The measured BGE-small baseline uses the Qdrant quantized BGE-small-en-v1.5 ONNX export, with CLS pooling, cosine similarity, and the recommended query prefix. Per-query rankings, raw observations, and individual model-file hashes are retained in the project-local `temp/encoder-benchmark/timed-all-models.json` evidence artifact.

## Second benchmark: Granite selection

**Information only.** This part records the benchmark that selected `ibm-granite/granite-embedding-small-english-r2` over the development default `BAAI/bge-small-en-v1.5`.

### Setup

The runner is [`benchmarks/rerank_benchmark.py`](../benchmarks/rerank_benchmark.py). It used 204 skills and 77 cases: the 24 cases of the first benchmark ([`cases.json`](../benchmarks/cases.json)) and 53 new cases ([`cases_rerank.json`](../benchmarks/cases_rerank.json)), 6 of which have no matching skill. Inference used Python FastEmbed 0.9.0 with ONNX Runtime, eight CPU threads, on the same Windows machine, with cosine similarity. Hit@1 is the share of cases where a labelled useful skill ranks first. MRR@10 and nDCG@10 are the usual rank measures over the first ten results. The budgets were indexing 500 skills within 120 seconds and under 4 GB of memory. Index time is an estimate for 500 skills.

Granite ran with plain text for query and document. These were the conditions measured. Granite vectors are not unit length (a measured vector had length 17.4), which does not affect cosine ranking.

### Results on all 77 cases

| Encoder | Hit@1 | MRR@10 | nDCG@10 | Index 500 skills (s) | Query (ms) | Process memory (MB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| BAAI/bge-small-en-v1.5 (development default) | 0.718 | 0.809 | 0.805 | 17 | 7 | about 330 |
| ibm-granite/granite-embedding-small-english-r2 (selected) | 0.873 | 0.919 | 0.892 | 9 | 7 | about 300 |
| google/embeddinggemma-300m | 0.873 | 0.928 | 0.913 | 29 | 25 | about 650 |
| snowflake/snowflake-arctic-embed-xs | 0.789 | 0.857 | 0.848 | 7 | 4 | about 325 |
| snowflake/snowflake-arctic-embed-s | 0.803 | 0.858 | 0.828 | 14 | 8 | about 370 |
| nomic-ai/nomic-embed-text-v1.5-Q | 0.803 | 0.862 | 0.837 | 23 | 13 | about 330 |
| Qwen/Qwen3-Embedding-0.6B-Q | 0.789 | 0.870 | 0.855 | 470 | 848 | about 1300 |

On the original 24 cases alone, Granite scored Hit@1 0.958, EmbeddingGemma 0.917 and BGE-small 0.833. Every encoder in the table except Qwen3-Embedding fit the budgets. Granite matched EmbeddingGemma on Hit@1 with about half the memory, one third of the index time and a similar query time to BGE-small.

### Other ideas tested and dropped

- Cross-encoder rerankers over the BGE-small top 20 (ms-marco MiniLM L6 and L12, Jina tiny and turbo, bge-reranker-base, bge-reranker-v2-m3-int8). The best was Hit@1 0.82 (v2-m3-int8), at 5.2 seconds per query and 2.3 GB of memory. The cheaper ones reached 0.76 to 0.79. bge-reranker-base scored 0.62. None beat Granite alone.
- Late interaction (ColBERT style). answerai-colbert-small scored 0.775. LateOn scored 0.845 but needed 143 seconds to index 500 skills. colbertv2 scored 0.845 but needed 114 seconds. Both were over the memory budget.
- BM25 keyword search alone scored Hit@1 0.662. Reciprocal rank fusion of BM25 with the dense ranking did not help any candidate.
- Mean-centering of vectors (subtracting the corpus mean). Granite Hit@1 stayed 0.873 and MRR fell from 0.919 to 0.908. It hurt EmbeddingGemma and both Snowflake models. No reliable gain.
- CSLS hubness correction (document-to-document neighbours as a penalty). Granite Hit@1 fell from 0.873 to 0.845. It hurt most models.
- Qwen3-Embedding instruction wording (the "match-skill" variant). No gain.

### Limits

- The relevance labels are provisional and assistant-authored. Unjudged skills count as nonrelevant.
- The set is small (77 cases) and was not held out. Differences of a few cases are within noise.
- Score cutoffs and similar settings were tuned on the same cases that were scored.
- Process memory figures are cumulative within a run, so they overstate what one encoder uses alone. Treat them as upper bounds and as a rough order of size.
- Results describe the recorded exports and input preparation on one machine.

### Granite export facts

The local files show these facts. FastEmbed lists the model as `ibm-granite/granite-embedding-small-english-r2`, source `onnx-community/granite-embedding-small-english-r2-ONNX`, 384 dimensions, about 0.18 GB, 8192 input tokens, prefixes not necessary, embeddings not normalized. The export is `onnx/model.onnx` with external data `onnx/model.onnx_data` (not quantized). The local config states 8192 maximum positions, the tokenizer config states `model_max_length` 8192, and `tokenizer.json` sets no truncation. FastEmbed uses the model's built-in sentence embedding output, so pooling happens inside the ONNX graph. Which pooling type that graph applies was not checked.

### Provenance of the second benchmark

- [Benchmark runner](../benchmarks/rerank_benchmark.py), [new cases](../benchmarks/cases_rerank.json) and [original cases](../benchmarks/cases.json).
- Run outputs are in the project-local `temp/encoder-benchmark/` folder (`rerank-2.json`, `rerank-2.md`, `center-1.*`, `csls-1.*`).

## Multilingual encoder evaluation and English-only rerun

### Screen against English skill descriptions

Eight candidates and the pinned Granite English R2 baseline re-encoded the same 204 English descriptions used in the second benchmark. A first-place hit means the first result was labelled useful. The English column covers the 71 labelled requests. Polish, German, Spanish and Japanese each cover translations of the original 24. The six English requests with no labelled match were used for timing only.

| ONNX encoder | English | Polish | German | Spanish | Japanese | Four translated sets |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Granite English R2 | 62/71 | 4/24 | 7/24 | 11/24 | 6/24 | 28/96 |
| Jina v5 Text Nano | 63/71 | 22/24 | 22/24 | 23/24 | 22/24 | 89/96 |
| Granite Multilingual R2 311M | 57/71 | 19/24 | 20/24 | 21/24 | 19/24 | 79/96 |
| EmbeddingGemma 2 | 58/71 | 19/24 | 18/24 | 18/24 | 20/24 | 75/96 |
| Bekko a8m | 58/71 | 16/24 | 15/24 | 19/24 | 19/24 | 69/96 |
| Harrier OSS v1 270M | 45/71 | 15/24 | 14/24 | 15/24 | 14/24 | 58/96 |
| Granite Multilingual R2 97M | 47/71 | 10/24 | 15/24 | 13/24 | 12/24 | 50/96 |
| Multilingual E5 Small | 51/71 | 14/24 | 10/24 | 16/24 | 16/24 | 56/96 |
| Qwen3 Embedding 0.6B | 58/71 | 7/24 | 11/24 | 14/24 | 12/24 | 44/96 |

### Matched descriptions across seven languages

The matrix covers English, Polish, German, Spanish, Japanese, Simplified Chinese and Hindi. The 60-skill subset contains the 36 skills named in the 24 original relevance judgements or as hard negatives, plus 24 deterministically selected distractors. The English descriptions use up to 48 source words. Local NLLB-200 generated parallel excerpts in the other six languages, with five Business Central descriptions reviewed for terminology. Queries were translated independently of the descriptions. Every combination searched a corpus in one description language.

The left side of each arrow is the query language. The right side is the corpus language. There are 24 queries per cell, 42 different-language pairs and seven same-language controls. The overall cross-language score covers 1,008 comparisons per model.

| Model | English → English | Other → English | English → Other | Other → Different other | Other → Same other | All cross-language | Cross nDCG@10 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Granite English R2 | 100.0% | 33.3% | 41.0% | 19.3% | 48.6% | 24.4% | 0.386 |
| Jina v5 Text Nano | 100.0% | 99.3% | 94.4% | 91.5% | 92.4% | 93.1% | 0.953 |
| Granite Multilingual R2 311M | 100.0% | 94.4% | 88.2% | 80.1% | 81.9% | 83.3% | 0.902 |
| EmbeddingGemma 2 | 95.8% | 88.2% | 85.4% | 78.1% | 82.6% | 80.6% | 0.887 |
| Bekko a8m | 100.0% | 86.1% | 83.3% | 68.6% | 84.0% | 73.2% | 0.833 |
| Harrier OSS v1 270M | 95.8% | 76.4% | 79.9% | 65.4% | 75.0% | 69.0% | 0.808 |
| Granite Multilingual R2 97M | 91.7% | 72.2% | 71.5% | 61.0% | 70.8% | 64.1% | 0.785 |
| Multilingual E5 Small | 95.8% | 66.0% | 71.5% | 53.8% | 69.4% | 58.0% | 0.724 |
| Qwen3 Embedding 0.6B | 95.8% | 62.5% | 69.4% | 46.9% | 70.8% | 52.4% | 0.661 |

| ONNX encoder | EN → ZH | ZH → EN | EN → HI | HI → EN | ZH → HI | HI → ZH | ZH → ZH | HI → HI |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Granite English R2 | 8/24 | 8/24 | 1/24 | 4/24 | 2/24 | 3/24 | 17/24 | 6/24 |
| Jina v5 Text Nano | 23/24 | 24/24 | 23/24 | 24/24 | 22/24 | 23/24 | 23/24 | 23/24 |
| Granite Multilingual R2 311M | 23/24 | 23/24 | 22/24 | 21/24 | 21/24 | 19/24 | 21/24 | 17/24 |

### English-only confirmation

Jina and Granite were rerun on the full 204 English descriptions and all 77 English requests. Ranking has 71 labelled queries. The eight-thread run used three warm single-query encoding trials per request. Timing covers tokenisation and embedding on CPU. Index time covers encoding 204 descriptions. Jina alone had a first-place hit on five queries, and Granite alone had one on four.

| ONNX encoder | Hit@1 | Hit@10 | MRR@10 | nDCG@10 | Index 204 skills (s) | Median encoding (ms) | p95 encoding (ms) | Vector dimensions |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Granite English R2 | 62/71 | 70/71 | 0.919 | 0.892 | 6.12 | 6.6 | 8.4 | 384 |
| Jina v5 Text Nano | 63/71 | 70/71 | 0.927 | 0.917 | 23.17 | 203.5 | 226.1 | 768 |

### Conditions and provenance

- Python 3.12 and ONNX Runtime 1.32.0 on Windows with an Intel Core i7-10700K. Embedding inference and description translation ran locally. The matrix measures cosine ranking quality. Each index uses the same encoder and vector dimension as its queries.
- The measured Jina export is `jinaai/jina-embeddings-v5-text-nano-retrieval` at revision `ac5d898c8d382b17167c33e5c8af644a3519b47d`. It uses the publisher’s INT8 ONNX graph with the retrieval adapter, `Query: ` and `Document: ` prefixes, and 768-dimensional vectors. The model weights use CC BY-NC 4.0. [Model card](https://huggingface.co/jinaai/jina-embeddings-v5-text-nano-retrieval)
- The labels are provisional and the translation choices can affect ranking. The matrix reuses 24 intents across all language pairs. The 204-skill rerun and the 60-skill matrix have different candidate pools.
- Local raw evidence lives in `temp/multilingual-encoder-benchmark/`. It includes `matrix.csv`, each model’s `parallel/*-matrix.json`, and the two `*-english.json` reports. Each matrix report records artifact revisions, file hashes and per-query rankings. The frozen 204-skill corpus SHA-256 is `70fc70388eb336382d4d99d614239edfd84736a5d403c55f22df15885f95fbcd`.
