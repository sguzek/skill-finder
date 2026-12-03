# Encoder benchmark results and measurement guide

**Information only — non-normative benchmark appendix.**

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
| Encode corpus (seconds) | Time to turn all 153 skills into vectors. This is preparation work for indexing, rather than the cost of every search. Lower is faster. |
| Query median (milliseconds) | The middle measured search time: half were faster and half slower. One thousand milliseconds equal one second. |
| Query p95 (milliseconds) | The time within which at least 95% of observations finished, using nearest-rank p95. It shows a typical slower search rather than the single worst observation. |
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

The Snowflake M-long export contains both `model_max_length: 8192` and `max_length: 512`; FastEmbed 0.9.0 selected 512. The benchmark preserved that effective default. The agent consuming finder results can use any language model; only index/query embedding spaces need compatibility.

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

The measured BGE-small baseline uses the Qdrant quantized BGE-small-en-v1.5 ONNX export, with CLS pooling, cosine similarity, and the recommended query prefix. The local default selects that same export. Per-query rankings, raw observations, and individual model-file hashes are retained in the project-local `temp/encoder-benchmark/timed-all-models.json` evidence artifact.
