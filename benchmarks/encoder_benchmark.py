"""Compare local retrieval encoders on a frozen, published skill corpus."""
import argparse
import hashlib
import importlib.metadata
import json
import math
import os
import platform
import shutil
import statistics
import sys
import time
from datetime import datetime, timezone
from pathlib import Path, PurePosixPath, PureWindowsPath

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_MODELS = ["sentence-transformers/all-MiniLM-L6-v2", "BAAI/bge-small-en-v1.5", "BAAI/bge-base-en-v1.5"]
BGE_PREFIX = "Represent this sentence for searching relevant passages: "
EXPANDED_MODELS = [
    "BAAI/bge-base-en-v1.5", "BAAI/bge-large-en-v1.5", "mixedbread-ai/mxbai-embed-large-v1",
    "snowflake/snowflake-arctic-embed-m", "snowflake/snowflake-arctic-embed-m-long",
    "snowflake/snowflake-arctic-embed-l", "jinaai/jina-embeddings-v2-base-en",
    "jinaai/jina-embeddings-v2-base-code", "jinaai/jina-embeddings-v3", "thenlper/gte-base",
    "thenlper/gte-large", "nomic-ai/nomic-embed-text-v1.5", "intfloat/multilingual-e5-large",
    "google/embeddinggemma-300m", "Qwen/Qwen3-Embedding-0.6B",
]


def input_prompts(name):
    """Return model-card retrieval prompts; task adapters are selected by encode methods."""
    if name.startswith(("BAAI/bge-", "snowflake/snowflake-arctic-embed-", "mixedbread-ai/mxbai-embed-")):
        return BGE_PREFIX, ""
    if name.startswith("nomic-ai/nomic-embed-text-"):
        return "search_query: ", "search_document: "
    if name == "intfloat/multilingual-e5-large":
        return "query: ", "passage: "
    if name == "google/embeddinggemma-300m":
        return "task: search result | query: ", "title: none | text: "
    if name.startswith("Qwen/Qwen3-Embedding-"):
        return "Instruct: Given a request, retrieve relevant agent skills that help complete the task\nQuery: ", ""
    return "", ""


def encode_query(model, text, prefix):
    return next(iter(model.query_embed([prefix + text])))


def encode_documents(model, texts, prefix, batch_size):
    return model.passage_embed([prefix + text for text in texts], batch_size=batch_size)


def read_json(path):
    return json.loads(Path(path).read_text(encoding="utf-8-sig"))


def digest(data):
    return hashlib.sha256(data).hexdigest()


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def validate_cases(cases, records):
    """Resolve judgments by unique name, rejecting stale or conflicting labels."""
    names = [record["name"] for record in records]
    if not cases or len({case["id"] for case in cases}) != len(cases):
        raise ValueError("Cases are empty or have duplicate IDs. Supply uniquely identified cases.")
    for case in cases:
        validate_case(case, names)


def validate_case(case, names):
    relevant = case["relevant"]
    negatives = case.get("hard_negatives", [])
    if not relevant or any(type(grade) is not int or grade not in (1, 2) for grade in relevant.values()):
        raise ValueError(f"Case {case['id']} needs relevance grades 1 or 2. Correct its judgments.")
    if set(relevant) & set(negatives):
        raise ValueError(f"Case {case['id']} has conflicting judgments. Remove overlapping labels.")
    for name in set(relevant) | set(negatives):
        if names.count(name) != 1:
            raise ValueError(f"Case {case['id']} label {name} is missing or ambiguous. Choose a unique corpus name.")
    query = case["query"]
    if not query or query != " ".join(query.lower().split()) or any(c in query for c in "#*_`|[]"):
        raise ValueError(f"Case {case['id']} needs plain normalized query text. Use lowercase prose without Markdown.")


def evaluate(names, case, k):
    """Calculate cutoff metrics using grades, plus full-ranking distractor pairs."""
    relevant = case["relevant"]
    top = names[:k]
    found = [i + 1 for i, name in enumerate(top) if name in relevant]
    dcg = sum((2 ** relevant.get(name, 0) - 1) / math.log2(i + 2) for i, name in enumerate(top))
    ideal = sum((2 ** grade - 1) / math.log2(i + 2) for i, grade in enumerate(sorted(relevant.values(), reverse=True)[:k]))
    positions = {name: i for i, name in enumerate(names)}
    pairs = [positions[p] < positions[n] for p in relevant for n in case.get("hard_negatives", [])]
    result = {"hit@1": int(bool(top) and top[0] in relevant), f"hit@{k}": int(bool(found)),
              f"recall@{k}": len(found) / len(relevant), f"mrr@{k}": 1 / found[0] if found else 0,
              f"ndcg@{k}": dcg / ideal}
    if pairs:
        result["hard_negative_pair_accuracy"] = statistics.mean(pairs)
    return result


def unit_matrix(vectors):
    import numpy as np
    values = np.asarray(vectors, dtype=np.float64)
    if values.ndim != 2 or not np.isfinite(values).all():
        raise ValueError("Model output is malformed or nonfinite. Check the encoder and corpus.")
    norms = np.linalg.norm(values, axis=1, keepdims=True)
    if (norms == 0).any():
        raise ValueError("Model output contains a zero vector. Check the encoder and corpus.")
    return values / norms


def rank_vectors(query, vectors, records):
    """Rank by actual cosine with the same deterministic tie order as the finder."""
    matrix = unit_matrix(vectors)
    q = unit_matrix([query])[0]
    if matrix.shape != (len(records), len(q)):
        raise ValueError("Embedding dimensions or record counts differ. Re-encode the frozen corpus.")
    scores = (matrix @ q).clip(0, 1).tolist()
    ranking = sorted(range(len(records)), key=lambda i: (-scores[i], records[i]["name"], records[i]["file"]))
    return ranking, scores


def read_legacy_snapshot(index_dir):
    """Read a schema-1/2 pair, retaining its original metadata and checksum guard."""
    raw = (index_dir / "skills.json").read_bytes()
    manifest = read_json(index_dir / "manifest.json")
    if manifest.get("schema_version") not in (1, 2) or hashlib.md5(raw).hexdigest() != manifest["skills_md5"]:
        raise ValueError("Index schema or checksum is invalid. Run skill-indexer rebuild before snapshotting.")
    return raw, manifest, json.loads(raw)


def read_snapshot_source(source):
    """Prefer a directory's index.json; an explicit file never falls back to a pair."""
    if source.is_dir():
        path = source / "index.json"
        if not path.exists():
            return read_legacy_snapshot(source)
    else:
        path = source
    raw = path.read_bytes()
    value = json.loads(raw)
    if not isinstance(value, dict):
        raise ValueError(f"Index {path} is not a schema-3 object. Rebuild the selected index.")
    if type(value.get("schema_version")) is not int or value["schema_version"] != 3:
        raise ValueError(f"Index {path} has an unsupported schema. Rebuild it with schema version 3.")
    return raw, {key: item for key, item in value.items() if key != "skills"}, value.get("skills")


def valid_source_path(path):
    """Recognize published absolute paths from either platform without reading skill files."""
    if not isinstance(path, str) or "\\" in path:
        return False
    return PurePosixPath(path).is_absolute() or PureWindowsPath(path).is_absolute()


def validate_snapshot_count(records, manifest, source):
    """Require a nonempty record array and an exact integer count before freezing."""
    count = manifest.get("skill_count")
    if not isinstance(records, list) or not records:
        raise ValueError(f"Index {source} has an invalid or empty record count. Rebuild a nonempty index.")
    if type(count) is not int or len(records) != count:
        raise ValueError(f"Index {source} has an invalid skill_count. Rebuild the selected index.")


def validate_snapshot_records(records, manifest, source):
    """Reject empty or inconsistent records before writing any frozen corpus."""
    validate_snapshot_count(records, manifest, source)
    if len({r["file"] for r in records}) != len(records) or any(not r.get("embedding_text") for r in records):
        raise ValueError(f"Index {source} has duplicate paths or missing prepared text. Rebuild the index.")


def snapshot(index_dir, output):
    """Freeze exact text/vectors from one schema-3 file or a legacy schema-1/2 pair."""
    raw, manifest, records = read_snapshot_source(index_dir)
    validate_snapshot_records(records, manifest, index_dir)
    if manifest["schema_version"] == 3 and any(not valid_source_path(r["file"]) for r in records):
        raise ValueError(f"Index {index_dir} has nonabsolute or backslash paths. Rebuild with absolute forward-slash paths.")
    value = {"source_index_sha256": digest(raw), "manifest": manifest, "records": records}
    output.parent.mkdir(parents=True, exist_ok=True)
    try:
        with output.open("x", encoding="utf-8") as handle:
            handle.write(json.dumps(value, indent=2, ensure_ascii=False) + "\n")
    except FileExistsError as error:
        raise ValueError(f"Snapshot {output} already exists. Use a new path to preserve reproducibility.") from error
    print(f"Frozen {len(records)} skills at {output}", flush=True)


def token_statistics(model, texts):
    """Count untruncated input lengths on a tokenizer copy, leaving inference intact."""
    from tokenizers import Tokenizer
    tokenizer = Tokenizer.from_str(model.model.tokenizer.to_str())
    truncation = tokenizer.truncation
    tokenizer.no_truncation()
    tokenizer.no_padding()
    lengths = [len(item.ids) for item in tokenizer.encode_batch(texts)]
    limit = truncation["max_length"] if truncation else None
    return {"limit": limit, "truncated_documents": sum(n > limit for n in lengths) if limit else 0,
            "max_input_tokens": max(lengths), "median_input_tokens": statistics.median(lengths)}


def mean_metrics(results):
    keys = {key for result in results for key in result["metrics"]}
    return {key: statistics.mean(r["metrics"][key] for r in results if key in r["metrics"]) for key in sorted(keys)}


def model_artifacts(model):
    """Fingerprint the actual ONNX and tokenizer files, including the cached revision."""
    folder = Path(model.model._model_dir)
    files = {}
    for path in sorted(folder.rglob("*")):
        if path.is_file():
            with path.open("rb") as handle:
                files[str(path.relative_to(folder)).replace("\\", "/")] = hashlib.file_digest(handle, "sha256").hexdigest()
    return {"snapshot": folder.name, "files_sha256": files}


def baseline_parity(vectors, records):
    """Measure agreement with the vectors published by the Rust indexer."""
    import numpy as np
    actual = np.asarray(vectors, dtype=np.float64)
    published = np.asarray([r["embedding"] for r in records], dtype=np.float64)
    if actual.shape != published.shape:
        raise ValueError("MiniLM baseline dimensions differ from the frozen index. Check the snapshot model.")
    return {"max_absolute_vector_difference": float(np.max(np.abs(actual - published))),
            "minimum_same_document_cosine": float(np.min(np.sum(unit_matrix(actual) * unit_matrix(published), axis=1)))}


def timing_summary(values):
    """Summarize individual millisecond observations using nearest-rank p95."""
    ordered = sorted(values)
    return {"samples": len(values), "median_ms": statistics.median(values),
            "p95_ms": ordered[math.ceil(0.95 * len(ordered)) - 1]}


def measure_query(model, records, vectors, text, prefix, repeats):
    encode_times, search_times = [], []
    for _ in range(repeats):
        started = time.perf_counter()
        query = encode_query(model, text, prefix)
        embedded = time.perf_counter()
        ranking, scores = rank_vectors(query, vectors, records)
        finished = time.perf_counter()
        encode_times.append((embedded - started) * 1000)
        search_times.append((finished - started) * 1000)
    return ranking, scores, encode_times, search_times


def score_cases(model, records, vectors, cases, prefix, k, repeats):
    results = []
    # Warm the session before measuring sequential single-query latency.
    for _ in range(3):
        encode_query(model, cases[0]["query"], prefix)
    for case in cases:
        ranking, scores, encode_times, search_times = measure_query(model, records, vectors, case["query"], prefix, repeats)
        ordered = [records[i]["name"] for i in ranking]
        judged = set(case["relevant"]) | set(case.get("hard_negatives", []))
        results.append({"id": case["id"], "group": case.get("group", "other"), "query": case["query"],
                        "metrics": evaluate(ordered, case, k), "query_encode_ms": statistics.median(encode_times),
                        "query_and_rank_ms": statistics.median(search_times),
                        "query_encode_samples_ms": encode_times, "query_and_rank_samples_ms": search_times,
                        "judged_ranks": {name: ordered.index(name) + 1 for name in sorted(judged)},
                        "top": [{"name": records[i]["name"], "file": records[i]["file"], "score": scores[i]} for i in ranking[:k]]})
    return results


def run_model(name, corpus, cases, args):
    from fastembed import TextEmbedding
    prefix, document_prefix = input_prompts(name)
    print(f"Loading {name}", flush=True)
    acquisition_started = time.perf_counter()
    descriptor = TextEmbedding(name, cache_dir=str(args.cache), threads=args.threads,
                               providers=["CPUExecutionProvider"], local_files_only=args.offline, lazy_load=True)
    folder = str(descriptor.model._model_dir)
    started = time.perf_counter()
    model = TextEmbedding(name, cache_dir=str(args.cache), threads=args.threads,
                          providers=["CPUExecutionProvider"], local_files_only=True, specific_model_path=folder)
    loaded = time.perf_counter()
    records = corpus["records"]
    texts = [record["embedding_text"] for record in records]
    # Single-document inference avoids quadratic attention on batch padding for long models.
    batch_size = args.batch_size or (1 if model.model.tokenizer.truncation["max_length"] > 512 else 8)
    vectors = []
    for vector in encode_documents(model, texts, document_prefix, batch_size):
        vectors.append(vector)
        if len(vectors) % 16 == 0:
            print(f"{name}: encoded {len(vectors)}/{len(texts)} skills", flush=True)
    encoded = time.perf_counter()
    unit_matrix(vectors)
    results = score_cases(model, records, vectors, cases, prefix, args.k, args.query_repeats)
    evaluated = time.perf_counter()
    result = {"model": name, "query_prefix": prefix, "document_prefix": document_prefix,
            "encoding_methods": ["query_embed", "passage_embed"], "batch_size": batch_size,
            "dimensions": len(vectors[0]),
            "artifacts": model_artifacts(model),
            "load_seconds_including_acquisition": loaded - started, "corpus_encode_seconds": encoded - loaded,
            "truncation": token_statistics(model, [document_prefix + text for text in texts]), "metrics": mean_metrics(results),
            "groups": {group: mean_metrics([r for r in results if r["group"] == group]) for group in sorted({r["group"] for r in results})},
            "median_query_encode_ms": statistics.median(r["query_encode_ms"] for r in results),
            "median_query_and_rank_ms": statistics.median(r["query_and_rank_ms"] for r in results), "cases": results}
    result["query_encoding_latency"] = timing_summary([t for r in results for t in r["query_encode_samples_ms"]])
    result["query_and_rank_latency"] = timing_summary([t for r in results for t in r["query_and_rank_samples_ms"]])
    identity = corpus["manifest"]["embedding_parameters"]
    if name == DEFAULT_MODELS[0] and identity["provider"] == "local" and identity["model"] in (name, "all-MiniLM-L6-v2"):
        result["published_baseline_parity"] = baseline_parity(vectors, records)
    finished = time.perf_counter()
    result["timing_seconds"] = {"acquisition": started - acquisition_started, "model_load": loaded - started,
                                "corpus_encode": encoded - loaded, "query_evaluation": evaluated - encoded,
                                "diagnostics": finished - evaluated, "total_excluding_acquisition": finished - started,
                                "total_including_acquisition": finished - acquisition_started}
    result["load_seconds_including_acquisition"] = loaded - acquisition_started
    return result


def markdown_report(report):
    k = report["k"]
    lines = ["# Encoder benchmark", "", f"Run status: {report['status']}.", "", "Provisional assistant-authored development judgments; review labels before selecting a model.",
             "Unjudged skills are treated as nonrelevant. This is not a held-out evaluation.", "",
             f"Corpus: {report['corpus_count']} skills. Queries: {report['query_count']}. CPU threads: {report['threads']}. Trials per query: {report['query_repeats']}.",
             "", "| Encoder | Dimensions | Relevant first | CV-review rank for code review | Corpus s | Query median ms | Query p95 ms | Total min |",
             "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"]
    for result in report["models"]:
        m = result["metrics"]
        review = next((c for c in result["cases"] if c["id"] == "code-review-short"), {})
        cv_rank = review.get("judged_ranks", {}).get("cv-review", "n/a")
        latency, timing = result["query_and_rank_latency"], result["timing_seconds"]
        lines.append(f"| {result['model']} | {result['dimensions']} | {round(m['hit@1'] * report['query_count'])}/{report['query_count']} | {cv_rank} | {timing['corpus_encode']:.1f} | {latency['median_ms']:.1f} | {latency['p95_ms']:.1f} | {timing['total_excluding_acquisition'] / 60:.2f} |")
    lines += ["", "Query latency includes encoding and ranking, after three warmups. p95 uses nearest rank over all individual trials.",
              "Total excludes model acquisition/network access; it includes local model load, corpus encoding, evaluation, and diagnostics.",
              "Models may have different token limits. All receive identical full prepared document text; truncation is reported.",
              "Model-specific query/document instructions and retrieval adapters are recorded in JSON.", "",
              "## Timing phases", "", "| Encoder | Acquisition s | Load s | Encode corpus s | Evaluate queries s | Diagnostics s |", "| --- | ---: | ---: | ---: | ---: | ---: |"]
    for result in report["models"]:
        t = result["timing_seconds"]
        lines.append(f"| {result['model']} | {t['acquisition']:.1f} | {t['model_load']:.1f} | {t['corpus_encode']:.1f} | {t['query_evaluation']:.1f} | {t['diagnostics']:.1f} |")
    lines += ["", "## Retrieval quality", "", f"| Encoder | Recall@{k} | nDCG@{k} | MRR@{k} | Negative pairs correct | Effective token limit | Truncated skills |", "| --- | ---: | ---: | ---: | ---: | ---: | ---: |"]
    for result in report["models"]:
        m = result["metrics"]
        lines.append(f"| {result['model']} | {m[f'recall@{k}']:.3f} | {m[f'ndcg@{k}']:.3f} | {m[f'mrr@{k}']:.3f} | {m.get('hard_negative_pair_accuracy', 0):.3f} | {result['truncation']['limit']} | {result['truncation']['truncated_documents']} |")
    lines += ["", "## Per-query rankings", ""]
    for result in report["models"]:
        lines += [f"### {result['model']}", ""]
        for case in result["cases"]:
            top = ", ".join(item["name"] for item in case["top"][:3])
            lines.append(f"- `{case['id']}`: {top}. Judged ranks: `{json.dumps(case['judged_ranks'])}`")
        lines.append("")
    for error in report.get("errors", []):
        lines += [f"### Failed: {error['model']}", "", error["error"], ""]
    return "\n".join(lines) + "\n"


def run(args):
    if args.output.exists():
        raise ValueError(f"Report {args.output} already exists. Choose a new output path.")
    corpus_bytes = args.corpus.read_bytes()
    case_bytes = args.cases.read_bytes()
    corpus, suite = json.loads(corpus_bytes), json.loads(case_bytes)
    validate_cases(suite["cases"], corpus["records"])
    args.cache.mkdir(parents=True, exist_ok=True)
    if args.seed_minilm_cache:
        seed_cache(args.seed_minilm_cache, args.cache)
    report = {"created_at": datetime.now(timezone.utc).isoformat(), "runner_sha256": digest(Path(__file__).read_bytes()),
              "requested_models": args.models, "corpus_sha256": digest(corpus_bytes),
              "cases_sha256": digest(case_bytes), "source_index_sha256": corpus["source_index_sha256"],
              "corpus_count": len(corpus["records"]), "query_count": len(suite["cases"]), "judgment_status": suite["judgment_status"],
              "python": platform.python_version(), "platform": platform.platform(),
              "packages": {p: importlib.metadata.version(p) for p in ("fastembed", "numpy", "onnxruntime", "tokenizers")},
              "threads": args.threads, "logical_cpus": os.cpu_count(), "query_repeats": args.query_repeats,
              "query_warmups": 3, "k": args.k, "models": []}
    # Publish a partial report after each completed model; failure never looks like a full run.
    report["status"] = "incomplete"
    report["errors"] = []
    for name in args.models:
        try:
            result = run_model(name, corpus, suite["cases"], args)
        except Exception as error:
            report["errors"].append({"model": name, "error": f"{type(error).__name__}: {error}"})
            write_json(args.output, report)
            if not args.continue_on_error:
                raise
            print(f"Failed {name}: {type(error).__name__}: {error}", flush=True)
            continue
        report["models"].append(result)
        write_json(args.output, report)
        args.output.with_suffix(".md").write_text(markdown_report(report), encoding="utf-8")
        print(json.dumps({"model": name, "metrics": report["models"][-1]["metrics"]}), flush=True)
    report["status"] = "complete_with_errors" if report["errors"] else "complete"
    write_json(args.output, report)
    args.output.with_suffix(".md").write_text(markdown_report(report), encoding="utf-8")


def seed_cache(source, destination):
    for repository in source.glob("models--*"):
        target = destination / repository.name
        if not target.exists():
            shutil.copytree(repository, target, symlinks=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    freeze = sub.add_parser("snapshot")
    freeze.add_argument("--index-dir", type=Path, required=True,
                        help="Schema-3 index file or directory; directories prefer index.json over a legacy pair.")
    freeze.add_argument("--output", type=Path, required=True)
    compare = sub.add_parser("run")
    compare.add_argument("--corpus", type=Path, required=True)
    compare.add_argument("--cases", type=Path, default=Path(__file__).with_name("cases.json"))
    compare.add_argument("--models", nargs="+", default=DEFAULT_MODELS)
    compare.add_argument("--expanded", action="store_true", help="Run the 15 previously listed 768/1024-dimensional models.")
    compare.add_argument("--continue-on-error", action="store_true", help="Record failed models and attempt the rest.")
    compare.add_argument("--batch-size", type=int, default=0, help="0 uses 8 for <=512-token models and 1 for longer models.")
    compare.add_argument("--cache", type=Path, default=ROOT / "temp/encoder-benchmark/models")
    compare.add_argument("--output", type=Path, required=True)
    compare.add_argument("--seed-minilm-cache", type=Path)
    compare.add_argument("--offline", action="store_true", help="Require models already present in the benchmark cache.")
    compare.add_argument("--threads", type=int, default=4)
    compare.add_argument("--query-repeats", type=int, default=5, help="Measured trials per query after three warmups.")
    compare.add_argument("--k", type=int, default=10)
    args = parser.parse_args()
    if args.command == "snapshot":
        snapshot(args.index_dir, args.output)
        return
    if args.expanded:
        args.models = EXPANDED_MODELS
    if args.batch_size < 0:
        parser.error("Use a nonnegative batch size.")
    if args.k < 2 or args.threads < 1 or args.query_repeats < 1 or len(set(args.models)) != len(args.models):
        parser.error("Use k >= 2, threads >= 1, query repeats >= 1, and unique model names.")
    run(args)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, KeyError) as error:
        print(f"Benchmark failed: {error}", file=sys.stderr)
        sys.exit(1)
