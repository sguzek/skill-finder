"""Compare asymmetric encoders, rerankers and late-interaction models on a frozen skill corpus.

Extends encoder_benchmark.py without changing it. Every candidate is probed on a few skills
first, so a dry run prints an execution estimate before any full run.
"""
import argparse
import gc
import importlib.metadata
import json
import math
import os
import platform
import sqlite3
import statistics
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

from encoder_benchmark import (BGE_PREFIX, ROOT, digest, encode_documents, encode_query, evaluate,
                               input_prompts, mean_metrics, rank_vectors, read_json, timing_summary,
                               validate_case, write_json)

BASELINE = "BAAI/bge-small-en-v1.5"
QWEN_INSTRUCTIONS = {
    "default": "Instruct: Given a request, retrieve relevant agent skills that help complete the task\nQuery: ",
    "match-skill": "Instruct: Given a user's task description, retrieve the description of the agent skill whose purpose is to perform that kind of task\nQuery: ",
}
PRESETS = {
    "encoders": ["dense:BAAI/bge-small-en-v1.5", "dense:snowflake/snowflake-arctic-embed-xs",
                 "dense:snowflake/snowflake-arctic-embed-s", "dense:nomic-ai/nomic-embed-text-v1.5-Q",
                 "dense:ibm-granite/granite-embedding-small-english-r2", "dense:google/embeddinggemma-300m",
                 "dense:Qwen/Qwen3-Embedding-0.6B-Q", "dense:Qwen/Qwen3-Embedding-0.6B-Q@match-skill"],
    "rerankers": ["rerank:Xenova/ms-marco-MiniLM-L-6-v2", "rerank:Xenova/ms-marco-MiniLM-L-12-v2",
                  "rerank:jinaai/jina-reranker-v1-tiny-en", "rerank:jinaai/jina-reranker-v1-turbo-en",
                  "rerank:BAAI/bge-reranker-v2-m3-int8", "rerank:BAAI/bge-reranker-base"],
    "late": ["late:answerdotai/answerai-colbert-small-v1", "late:lightonai/LateOn", "late:colbert-ir/colbertv2.0"],
    "keyword": ["bm25"],
    "judge": ["judge:Qwen/Qwen3-Reranker-0.6B"],
}
PRESETS["all"] = PRESETS["encoders"] + PRESETS["rerankers"] + PRESETS["late"] + PRESETS["keyword"]
JUDGE_INSTRUCTION = "Given a request, judge whether the skill description describes a skill that performs the requested task"


# ---------------------------------------------------------------- pure helpers

def probe_size(count):
    """Probe 5% of the corpus, never fewer than one or more than five skills."""
    if count < 1:
        raise ValueError("Corpus is empty. Freeze a nonempty corpus first.")
    return min(5, max(1, math.ceil(count * 0.05)))


def extrapolate(seconds_per_item, count):
    return seconds_per_item * count


def parse_spec(spec):
    """Split 'kind:name@variant' into its parts; 'bm25' has no name."""
    kind, _, rest = spec.partition(":")
    name, _, variant = rest.partition("@")
    if kind not in ("dense", "rerank", "late", "judge", "bm25") or (kind != "bm25" and not name):
        raise ValueError(f"Unknown candidate {spec}. Use kind:name, for example dense:BAAI/bge-small-en-v1.5.")
    return kind, name or "Qdrant/bm25", variant or None


def prompts_for(name, variant=None):
    """Query and document prefixes; Qwen embedders accept a named instruction variant."""
    query, document = input_prompts(name)
    if name.startswith("Qwen/Qwen3-Embedding-"):
        if variant and variant not in QWEN_INSTRUCTIONS:
            raise ValueError(f"Unknown instruction variant {variant}. Use one of {sorted(QWEN_INSTRUCTIONS)}.")
        query = QWEN_INSTRUCTIONS[variant or "default"]
    elif variant:
        raise ValueError(f"Model {name} has no variants. Remove @{variant}.")
    return query, document


def rrf(rankings, k=60):
    """Reciprocal rank fusion of full rankings (lists of record indices, best first)."""
    scores, first_seen = {}, {}
    for ranking in rankings:
        for position, index in enumerate(ranking):
            scores[index] = scores.get(index, 0.0) + 1.0 / (k + position + 1)
            first_seen.setdefault(index, len(first_seen))
    order = sorted(scores, key=lambda i: (-scores[i], first_seen[i]))
    return order, [scores[i] for i in order]


def merge_rerank(dense_ranking, rerank_scores, top_n):
    """Reorder the dense top-N by reranker score; the rest keep their dense order below them."""
    head = dense_ranking[:top_n]
    order = sorted(range(len(head)), key=lambda p: (-rerank_scores[p], p))
    return [head[p] for p in order] + dense_ranking[top_n:]


def maxsim(query_tokens, documents):
    """Late-interaction score: mean over query tokens of the best matching document token."""
    import numpy as np
    q = np.asarray(query_tokens, dtype=np.float64)
    return [float(np.mean(np.max(q @ np.asarray(d, dtype=np.float64).T, axis=1))) for d in documents]


def sparse_dot(query, document):
    weights = dict(zip(document.indices.tolist(), document.values.tolist()))
    return sum(float(v) * weights.get(i, 0.0) for i, v in zip(query.indices.tolist(), query.values.tolist()))


def center_vectors(vectors):
    """Mean-center document vectors and scale them to length 1.

    Returns (mean, matrix). The mean is the per-dimension average of all documents; it is computed once at
    index build time and reused to center each query.
    """
    import numpy as np
    values = np.asarray(vectors, dtype=np.float64)
    mean = values.mean(axis=0)
    centered = values - mean
    norms = np.linalg.norm(centered, axis=1, keepdims=True)
    return mean, centered / np.where(norms == 0, 1.0, norms)


def centered_scores(query, mean, matrix):
    """Cosine of the centered query with centered documents, without clipping negative values."""
    import numpy as np
    q = np.asarray(query, dtype=np.float64) - mean
    norm = np.linalg.norm(q)
    return (matrix @ (q / norm if norm else q)).tolist()


HUBNESS_KS = (5, 10)


def unit_rows(vectors):
    import numpy as np
    values = np.asarray(vectors, dtype=np.float64)
    norms = np.linalg.norm(values, axis=1, keepdims=True)
    return values / np.where(norms == 0, 1.0, norms)


def hubness(unit, k):
    """Mean cosine of each document to its k nearest other documents (the CSLS penalty, one number per skill)."""
    import numpy as np
    sims = unit @ unit.T
    np.fill_diagonal(sims, -np.inf)
    k = max(1, min(k, len(unit) - 1))
    return np.sort(sims, axis=1)[:, -k:].mean(axis=1) if len(unit) > 1 else np.zeros(len(unit))


def csls_scores(query, unit, penalty):
    """CSLS ranking score 2*cos(query, doc) - doc hubness; the per-query term is constant and omitted."""
    import numpy as np
    q = unit_rows([query])[0]
    return (2.0 * (unit @ q) - penalty).tolist()


class DenseState(list):
    """Document vectors plus the corpus mean and centered unit matrix built with them."""

    def __init__(self, vectors):
        super().__init__(vectors)
        self.mean, self.centered = center_vectors(list(self))
        self.unit = unit_rows(list(self))
        self.hub = {k: hubness(self.unit, k) for k in HUBNESS_KS}

    @property
    def stored_extra_floats(self):
        return len(self.mean) + len(self.hub) * len(self)


def order_by_scores(scores, records):
    """Descending score with the finder's name/path tie order."""
    return sorted(range(len(scores)), key=lambda i: (-scores[i], records[i]["name"], records[i]["file"]))


def threshold_report(cases, k=5):
    """Pick the score cutoff that keeps relevant results and drops filler; provisional, tuned on the same data.

    Each case is {"no_match": bool, "top": [(score or None, grade)]}; None means unscored, never kept.
    """
    entries = [(case["no_match"], [(s, g) for s, g in case["top"][:k]]) for case in cases]
    scores = sorted({s for _, top in entries for s, _ in top if s is not None})
    if not scores:
        return None
    total_relevant = sum(1 for _, top in entries for _, g in top if g > 0)
    total_other = sum(1 for _, top in entries for _, g in top if g == 0)
    no_match = [top for flag, top in entries if flag]
    best = None
    for t in scores + [scores[-1] + 1e-9]:
        kept = [(g, s is not None and s >= t) for _, top in entries for s, g in top]
        relevant_kept = sum(1 for g, keep in kept if g > 0 and keep)
        other_kept = sum(1 for g, keep in kept if g == 0 and keep)
        recall = relevant_kept / total_relevant if total_relevant else 1.0
        filler = other_kept / total_other if total_other else 0.0
        cleared = (sum(1 for top in no_match if not any(s is not None and s >= t for s, _ in top)) / len(no_match)) if no_match else None
        parts = [recall, 1 - filler] + ([cleared] if cleared is not None else [])
        objective = sum(parts) / len(parts)
        if best is None or objective >= best["objective"]:
            best = {"threshold": t, "objective": objective, "recall_kept": recall, "filler_kept_rate": filler,
                    "no_match_cleared": cleared}
    return best


def budget_status(est_index_target_s, memory_mb, args):
    index_ok = est_index_target_s <= args.index_budget_seconds
    memory_ok = memory_mb is None or memory_mb <= args.memory_budget_mb
    return {"index_within_budget": index_ok, "memory_within_budget": memory_ok, "pass": index_ok and memory_ok}


def validate_no_match(case):
    query = case["query"]
    if case["relevant"] or case.get("hard_negatives"):
        raise ValueError(f"No-match case {case['id']} must not list judgments. Remove them.")
    if not query or query != " ".join(query.lower().split()) or any(c in query for c in "#*_`|[]"):
        raise ValueError(f"Case {case['id']} needs plain normalized query text. Use lowercase prose without Markdown.")


def load_cases(paths, records):
    names = [r["name"] for r in records]
    cases = []
    for path in paths:
        cases += read_json(path)["cases"]
    if not cases or len({c["id"] for c in cases}) != len(cases):
        raise ValueError("Cases are empty or have duplicate IDs. Supply uniquely identified cases.")
    for case in cases:
        validate_no_match(case) if case.get("no_match") else validate_case(case, names)
    return cases


def rss_mb():
    try:
        import psutil
    except ImportError:
        return None
    return psutil.Process().memory_info().rss / 2 ** 20


def peak_mb():
    try:
        import psutil
    except ImportError:
        return None
    info = psutil.Process().memory_info()
    return (getattr(info, "peak_wset", None) or info.rss) / 2 ** 20


# ---------------------------------------------------------------- corpus snapshot

def snapshot_sqlite(db, output, fixtures, include_nested):
    """Freeze records from a published SQLite index (read-only), plus optional fixture records."""
    raw = db.read_bytes()
    connection = sqlite3.connect(db.resolve().as_uri() + "?mode=ro", uri=True)
    try:
        rows = connection.execute("select name, file, embedding_text, nested, duplicate from skills order by name, file").fetchall()
        meta = dict(connection.execute("select key, value from metadata"))
    finally:
        connection.close()
    counts = {}
    for row in rows:
        counts[row[0]] = counts.get(row[0], 0) + 1
    keep = [r for r in rows if (counts[r[0]] == 1 if include_nested else not r[3] and not r[4])]
    records = [{"name": n, "file": f, "embedding_text": t} for n, f, t, _, _ in keep]
    for fixture in fixtures:
        records += read_json(fixture)["records"]
    if not records or len({r["name"] for r in records}) != len(records) or len({r["file"] for r in records}) != len(records):
        raise ValueError("Corpus is empty or has duplicate names or paths. Use a deduplicated index or exclude nested skills.")
    manifest = {"embedding_parameters": json.loads(meta.get("embedding_parameters", "{}")), "skill_count": len(records),
                "source": "sqlite", "include_nested": include_nested, "fixtures": [str(f) for f in fixtures]}
    value = {"source_index_sha256": digest(raw), "manifest": manifest, "records": records}
    output.parent.mkdir(parents=True, exist_ok=True)
    try:
        with output.open("x", encoding="utf-8") as handle:
            handle.write(json.dumps(value, indent=2, ensure_ascii=False) + "\n")
    except FileExistsError as error:
        raise ValueError(f"Snapshot {output} already exists. Use a new path to preserve reproducibility.") from error
    print(f"Frozen {len(records)} skills at {output}", flush=True)


# ---------------------------------------------------------------- candidates

def load_fastembed(cls, name, args):
    """Download or find the model first, then time only the local load."""
    common = dict(cache_dir=str(args.cache), threads=args.threads, providers=["CPUExecutionProvider"])
    descriptor = cls(name, local_files_only=args.offline, lazy_load=True, **common)
    folder = str(descriptor.model._model_dir) if hasattr(descriptor, "model") and hasattr(descriptor.model, "_model_dir") else None
    started = time.perf_counter()
    model = cls(name, local_files_only=True, **({"specific_model_path": folder} if folder else {}), **common)
    return model, time.perf_counter() - started


class Candidate:
    """Interface: load(), index(texts), views(query, state, ctx) and probe helpers."""
    kind = ""
    stage_two = False

    def __init__(self, name, variant=None):
        self.name, self.variant = name, variant
        self.label = f"{self.kind}:{name}" + (f"@{variant}" if variant else "")
        self.load_seconds = 0.0

    def index_bytes(self, state):
        return None

    def query_cost_seconds(self, query):
        started = time.perf_counter()
        self.query_vector(query)
        return time.perf_counter() - started

    def probe(self, texts, query, ctx, args):
        """Estimate cost from a handful of skills; includes one warmup pass."""
        n = probe_size(len(texts))
        rss_before = rss_mb()
        if self.stage_two:
            docs = [ctx.pair_text(t) for t in texts[:n]]
            self.score_pairs(query, docs[:2])
            started = time.perf_counter()
            self.score_pairs(query, docs)
            per_pair = (time.perf_counter() - started) / n
            return {"probe_skills": n, "per_skill_seconds": 0.0, "per_pair_seconds": per_pair,
                    "estimated_index_seconds": 0.0, "estimated_index_seconds_target": 0.0,
                    "estimated_eval_seconds": ctx.case_count * args.rerank_n * per_pair, "rss_mb": rss_mb(),
                    "rss_delta_mb": None if rss_before is None else rss_mb() - rss_before, "peak_mb": peak_mb()}
        self.index(texts[:1])
        started = time.perf_counter()
        self.index(texts[:n])
        per_skill = (time.perf_counter() - started) / n
        self.query_cost_seconds(query)
        per_query = self.query_cost_seconds(query)
        return {"probe_skills": n, "per_skill_seconds": per_skill, "per_pair_seconds": None,
                "estimated_index_seconds": extrapolate(per_skill, len(texts)),
                "estimated_index_seconds_target": extrapolate(per_skill, args.target_skills),
                "estimated_eval_seconds": ctx.case_count * per_query, "rss_mb": rss_mb(),
                "rss_delta_mb": None if rss_before is None else rss_mb() - rss_before, "peak_mb": peak_mb()}


class Dense(Candidate):
    kind = "dense"

    def load(self, args):
        from fastembed import TextEmbedding
        self.model, self.load_seconds = load_fastembed(TextEmbedding, self.name, args)
        self.query_prefix, self.document_prefix = prompts_for(self.name, self.variant)

    def index(self, texts):
        tokenizer = getattr(getattr(self.model, "model", None), "tokenizer", None)
        limit = tokenizer.truncation["max_length"] if tokenizer is not None and tokenizer.truncation else 512
        return DenseState(encode_documents(self.model, texts, self.document_prefix, 1 if limit > 512 else 8))

    def query_vector(self, query):
        return encode_query(self.model, query, self.query_prefix)

    def index_bytes(self, state):
        return (sum(len(v) for v in state) + state.stored_extra_floats) * 4

    def views(self, query, state, ctx):
        vector = self.query_vector(query)
        ranking, scores = rank_vectors(vector, state, ctx.records)
        centered = centered_scores(vector, state.mean, state.centered)
        views = {"": (ranking, scores), "+center": (order_by_scores(centered, ctx.records), centered)}
        for k in HUBNESS_KS:
            csls = csls_scores(vector, state.unit, state.hub[k])
            views[f"+csls{k}"] = (order_by_scores(csls, ctx.records), csls)
        return views


class Late(Candidate):
    kind = "late"

    def load(self, args):
        from fastembed import LateInteractionTextEmbedding
        self.model, self.load_seconds = load_fastembed(LateInteractionTextEmbedding, self.name, args)

    def index(self, texts):
        return [vectors for vectors in self.model.embed(texts)]

    def query_vector(self, query):
        return next(iter(self.model.query_embed([query])))

    def index_bytes(self, state):
        return sum(v.shape[0] * v.shape[1] for v in state) * 4

    def views(self, query, state, ctx):
        scores = maxsim(self.query_vector(query), state)
        ranking = order_by_scores(scores, ctx.records)
        fused, _ = rrf([ctx.dense_stage(query)[0], ranking])
        return {"": (ranking, scores), "+rrf": (fused, None)}


class Bm25(Candidate):
    kind = "bm25"

    def load(self, args):
        from fastembed import SparseTextEmbedding
        self.model, self.load_seconds = load_fastembed(SparseTextEmbedding, self.name, args)

    def index(self, texts):
        return list(self.model.embed(texts))

    def query_vector(self, query):
        return next(iter(self.model.query_embed([query])))

    def views(self, query, state, ctx):
        q = self.query_vector(query)
        scores = [sparse_dot(q, d) for d in state]
        ranking = order_by_scores(scores, ctx.records)
        fused, _ = rrf([ctx.dense_stage(query)[0], ranking])
        return {"": (ranking, scores), "+rrf": (fused, None)}


class Rerank(Candidate):
    kind = "rerank"
    stage_two = True

    def load(self, args):
        from fastembed.rerank.cross_encoder import TextCrossEncoder
        self.model, self.load_seconds = load_fastembed(TextCrossEncoder, self.name, args)

    def index(self, texts):
        return None

    def score_pairs(self, query, docs):
        return [float(s) for s in self.model.rerank(query, docs)]

    def views(self, query, state, ctx):
        dense_ranking = ctx.dense_stage(query)[0]
        top = dense_ranking[:ctx.rerank_n]
        scores = self.score_pairs(query, [ctx.pair_text(ctx.records[i]["embedding_text"], ctx.records[i]["name"]) for i in top])
        ranking = merge_rerank(dense_ranking, scores, ctx.rerank_n)
        by_index = [None] * len(ctx.records)
        for i, s in zip(top, scores):
            by_index[i] = s
        fused, _ = rrf([dense_ranking, ranking])
        return {"": (ranking, by_index), "+rrf": (fused, None)}


class Judge(Rerank):
    """Small Qwen reranker scored through yes/no probabilities (transformers; optional)."""
    kind = "judge"

    def load(self, args):
        import torch
        from transformers import AutoModelForCausalLM, AutoTokenizer
        torch.set_num_threads(args.threads)
        cache = str(args.cache / "huggingface")
        started = time.perf_counter()
        self.torch = torch
        self.tokenizer = AutoTokenizer.from_pretrained(self.name, padding_side="left", cache_dir=cache, local_files_only=args.offline)
        self.model = AutoModelForCausalLM.from_pretrained(self.name, torch_dtype=torch.float32, cache_dir=cache,
                                                          local_files_only=args.offline).eval()
        self.yes = self.tokenizer.convert_tokens_to_ids("yes")
        self.no = self.tokenizer.convert_tokens_to_ids("no")
        self.load_seconds = time.perf_counter() - started

    def score_pairs(self, query, docs):
        prefix = ('<|im_start|>system\nJudge whether the Document meets the requirements based on the Query and the '
                  'Instruct provided. Note that the answer can only be "yes" or "no".<|im_end|>\n<|im_start|>user\n')
        suffix = "<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n"
        prompts = [f"{prefix}<Instruct>: {JUDGE_INSTRUCTION}\n<Query>: {query}\n<Document>: {doc}{suffix}" for doc in docs]
        scores = []
        for start in range(0, len(prompts), 10):
            batch = self.tokenizer(prompts[start:start + 10], padding=True, return_tensors="pt")
            with self.torch.no_grad():
                logits = self.model(**batch).logits[:, -1, :]
            pair = self.torch.stack([logits[:, self.no], logits[:, self.yes]], dim=1)
            scores += self.torch.nn.functional.log_softmax(pair, dim=1)[:, 1].exp().tolist()
        return scores


def build_candidate(spec):
    kind, name, variant = parse_spec(spec)
    if kind == "dense":
        return Dense(name, variant)
    if kind == "rerank":
        return Rerank(name)
    if kind == "judge":
        return Judge(name)
    if kind == "late":
        return Late(name)
    return Bm25(name)


class Context:
    """Shared corpus, cases and the cached BGE-small first stage used by second-stage candidates."""

    def __init__(self, records, cases, args):
        self.records, self.cases, self.args = records, cases, args
        self.case_count = len(cases)
        self.rerank_n = args.rerank_n
        self._dense, self._state, self._cache = None, None, {}

    def pair_text(self, text, name=None):
        return f"{name}: {text}" if self.args.with_name and name else text

    def dense_stage(self, query):
        if query not in self._cache:
            if self._dense is None:
                self._dense = Dense(BASELINE)
                self._dense.load(self.args)
                self._state = self._dense.index([r["embedding_text"] for r in self.records])
            self._cache[query] = self._dense.views(query, self._state, self)[""]
        return self._cache[query]


# ---------------------------------------------------------------- evaluation

def case_result(view, case, records, ranking, scores, latency_ms, k):
    names = [records[i]["name"] for i in ranking]
    judged = set(case["relevant"]) | set(case.get("hard_negatives", []))
    top = [{"name": records[i]["name"], "score": None if scores is None else scores[i]} for i in ranking[:k]]
    result = {"id": case["id"], "group": case.get("group", "other"), "query": case["query"], "no_match": bool(case.get("no_match")),
              "latency_ms": latency_ms, "top": top, "judged_ranks": {n: names.index(n) + 1 for n in sorted(judged)}}
    if not case.get("no_match"):
        result["metrics"] = evaluate(names, case, k)
    return result


def summarize_view(label, results, k):
    scored = [r for r in results if not r["no_match"]]
    cutoff_cases = [{"no_match": r["no_match"], "top": [(item["score"], r["grades"].get(item["name"], 0)) for item in r["top"]]} for r in results]
    chatbot = next((r for r in results if r["id"] == "r-chatbot-eval"), None)
    summary = {"label": label, "metrics": mean_metrics(scored), "groups": {g: mean_metrics([r for r in scored if r["group"] == g]) for g in sorted({r["group"] for r in scored})},
               "cutoff": threshold_report(cutoff_cases), "median_query_ms": statistics.median(r["latency_ms"] for r in results),
               "query_latency": timing_summary([r["latency_ms"] for r in results]), "cases": results}
    if chatbot:
        ranks = chatbot["judged_ranks"]
        t = (summary["cutoff"] or {}).get("threshold")
        filler = next((i for i in chatbot["top"] if i["name"] == "financial-operations-expert"), None)
        summary["chatbot_case"] = {"agentic_eval_rank": ranks.get("agentic-eval"), "financial_rank": ranks.get("financial-operations-expert"),
                                   "financial_kept_by_cutoff": None if filler is None or filler["score"] is None or t is None else filler["score"] >= t}
    return summary


def print_estimates(rows, args):
    header = f"{'candidate':56} {'load s':>7} {'s/skill':>8} {'idx s':>7} {'idx s@' + str(args.target_skills):>9} {'eval s':>7} {'rss MB':>7}  budget"
    print(header, flush=True)
    for label, e in rows:
        if "error" in e:
            print(f"{label:56} failed: {e['error']}", flush=True)
            continue
        rss = "n/a" if e["rss_mb"] is None else f"{e['rss_mb']:.0f}"
        per = e["per_skill_seconds"] if e["per_pair_seconds"] is None else e["per_pair_seconds"]
        print(f"{label:56} {e['load_seconds']:7.1f} {per:8.3f} {e['estimated_index_seconds']:7.1f} "
              f"{e['estimated_index_seconds_target']:9.1f} {e['estimated_eval_seconds']:7.1f} {rss:>7}  {'ok' if e['budget']['pass'] else 'OVER'}", flush=True)


def estimate_candidate(candidate, texts, ctx, args):
    gc.collect()
    candidate.load(args)
    estimate = candidate.probe(texts, ctx.cases[0]["query"], ctx, args)
    estimate["load_seconds"] = candidate.load_seconds
    estimate["budget"] = budget_status(estimate["estimated_index_seconds_target"], estimate["rss_mb"], args)
    if estimate["per_pair_seconds"] is not None:
        estimate["estimated_pairs_per_query"] = args.rerank_n
    return estimate


def evaluate_candidate(candidate, estimate, ctx, args):
    texts = [r["embedding_text"] for r in ctx.records]
    started = time.perf_counter()
    state = candidate.index(texts)
    index_seconds = time.perf_counter() - started
    grades = {}
    views = {}
    first = ctx.cases[0]["query"]
    candidate.views(first, state, ctx)  # warm the session before timed queries
    for case in ctx.cases:
        began = time.perf_counter()
        produced = candidate.views(case["query"], state, ctx)
        latency = (time.perf_counter() - began) * 1000
        for suffix, (ranking, scores) in produced.items():
            result = case_result(suffix, case, ctx.records, ranking, scores, latency, args.k)
            result["grades"] = dict(case["relevant"])
            views.setdefault(suffix, []).append(result)
    out = []
    for suffix, results in views.items():
        entry = summarize_view(candidate.label + suffix, results, args.k)
        entry.update({"index_seconds": index_seconds, "seconds_per_skill": index_seconds / len(texts),
                      "estimated_index_seconds_target": index_seconds / len(texts) * args.target_skills,
                      "index_bytes_estimate": candidate.index_bytes(state), "estimate": estimate, "rss_mb": rss_mb(), "peak_mb": peak_mb()})
        entry["budget"] = budget_status(0.0 if candidate.stage_two else entry["estimated_index_seconds_target"], entry["rss_mb"], args)
        out.append(entry)
    return out


def markdown_report(report):
    lines = ["# Rerank and asymmetric encoder benchmark", "", f"Run status: {report['status']}.", "",
             "Provisional assistant-authored development judgments; unjudged skills count as nonrelevant. Not a held-out evaluation. "
             "Cutoffs are tuned on the same cases.", "",
             f"Corpus: {report['corpus_count']} skills. Cases: {report['case_count']} ({report['no_match_count']} no-match). Threads: {report['threads']}. "
             f"Budgets: {report['index_budget_seconds']:.0f} s to index {report['target_skills']} skills, {report['memory_budget_mb']:.0f} MB memory.", "",
             "| Candidate | Hit@1 | MRR | nDCG | Neg pairs | agentic-eval rank | filler removed by cutoff | no-match cleared | Index s (target) | Query ms | RSS MB | Budget |",
             "| --- | ---: | ---: | ---: | ---: | ---: | --- | ---: | ---: | ---: | ---: | --- |"]
    mrr_key, ndcg_key = f"mrr@{report['k']}", f"ndcg@{report['k']}"
    for r in report["results"]:
        m, c = r["metrics"], r.get("chatbot_case", {})
        cut = r["cutoff"] or {}
        kept = c.get("financial_kept_by_cutoff")
        filler = "n/a" if kept is None else ("yes" if not kept else "no")
        cleared = "n/a" if cut.get("no_match_cleared") is None else f"{cut['no_match_cleared']:.2f}"
        rss = "n/a" if r["rss_mb"] is None else f"{r['rss_mb']:.0f}"
        lines.append(f"| {r['label']} | {m['hit@1']:.3f} | {m[mrr_key]:.3f} | {m[ndcg_key]:.3f} | "
                     f"{m.get('hard_negative_pair_accuracy', 0):.3f} | {c.get('agentic_eval_rank', 'n/a')} | {filler} | {cleared} | "
                     f"{r['estimated_index_seconds_target']:.1f} | {r['median_query_ms']:.1f} | {rss} | {'ok' if r['budget']['pass'] else 'OVER'} |")
    groups = sorted({g for r in report["results"] for g in r["groups"]})
    lines += ["", "## Hit@1 by group", "", "| Candidate | " + " | ".join(groups) + " |", "| --- | " + " | ".join("---:" for _ in groups) + " |"]
    for r in report["results"]:
        lines.append(f"| {r['label']} | " + " | ".join(f"{r['groups'][g]['hit@1']:.2f}" if g in r["groups"] else "n/a" for g in groups) + " |")
    lines += ["", "## Probe estimates", "", "| Candidate | Load s | s/skill | Est. index s | Est. index s (target) | Est. eval s | RSS MB |", "| --- | ---: | ---: | ---: | ---: | ---: | ---: |"]
    for label, e in report["estimates"].items():
        if "error" in e:
            lines.append(f"| {label} | failed: {e['error']} | | | | | |")
            continue
        per = e["per_skill_seconds"] if e["per_pair_seconds"] is None else e["per_pair_seconds"]
        lines.append(f"| {label} | {e['load_seconds']:.1f} | {per:.3f} | {e['estimated_index_seconds']:.1f} | {e['estimated_index_seconds_target']:.1f} | {e['estimated_eval_seconds']:.1f} | {'n/a' if e['rss_mb'] is None else format(e['rss_mb'], '.0f')} |")
    lines += ["", "Memory is process RSS after loading and indexing; it can include memory not yet returned by earlier candidates. Run one candidate alone with --models for a clean figure.", ""]
    for item in report.get("skipped", []):
        lines.append(f"Skipped {item['candidate']}: {item['reason']}")
    for item in report.get("errors", []):
        lines.append(f"Failed {item['candidate']}: {item['error']}")
    return "\n".join(lines) + "\n"


def run(args):
    dry_path = args.output.with_suffix(".dryrun.json")
    for target in ([dry_path] if args.dry_run else [args.output, args.output.with_suffix(".md")]):
        if target.exists():
            raise ValueError(f"Report {target} already exists. Choose a new output path.")
    corpus_bytes = args.corpus.read_bytes()
    corpus = json.loads(corpus_bytes)
    records = corpus["records"]
    cases = load_cases(args.cases, records)
    specs = args.models or (PRESETS[args.preset] + (PRESETS["judge"] if args.llm_rerank else []))
    args.cache.mkdir(parents=True, exist_ok=True)
    ctx = Context(records, cases, args)
    texts = [r["embedding_text"] for r in records]
    report = {"created_at": datetime.now(timezone.utc).isoformat(), "runner_sha256": digest(Path(__file__).read_bytes()),
              "corpus_sha256": digest(corpus_bytes), "corpus_count": len(records), "case_count": len(cases),
              "no_match_count": sum(1 for c in cases if c.get("no_match")), "threads": args.threads, "k": args.k,
              "rerank_n": args.rerank_n, "target_skills": args.target_skills, "index_budget_seconds": args.index_budget_seconds,
              "memory_budget_mb": args.memory_budget_mb, "probe_skills": probe_size(len(records)), "python": platform.python_version(),
              "platform": platform.platform(), "logical_cpus": os.cpu_count(), "dry_run": args.dry_run,
              "packages": {p: _version(p) for p in ("fastembed", "numpy", "onnxruntime", "psutil")},
              "status": "incomplete", "estimates": {}, "results": [], "skipped": [], "errors": []}
    rows = []
    for spec in specs:
        candidate = None
        try:
            candidate = build_candidate(spec)
            estimate = estimate_candidate(candidate, texts, ctx, args)
        except Exception as error:
            report["errors"].append({"candidate": spec, "error": f"{type(error).__name__}: {error}"})
            rows.append((spec, {"error": f"{type(error).__name__}: {error}"}))
            print_estimates(rows[-1:], args)
            if not args.continue_on_error and not args.dry_run:
                raise
            continue
        report["estimates"][candidate.label] = estimate
        rows.append((candidate.label, estimate))
        print_estimates(rows[-1:], args)
        if args.dry_run:
            candidate = None
            gc.collect()
            continue
        if args.max_estimated_seconds is not None and estimate["estimated_index_seconds"] > args.max_estimated_seconds:
            report["skipped"].append({"candidate": candidate.label, "reason": f"estimated index {estimate['estimated_index_seconds']:.0f} s exceeds {args.max_estimated_seconds:.0f} s"})
            continue
        try:
            report["results"] += evaluate_candidate(candidate, estimate, ctx, args)
        except Exception as error:
            report["errors"].append({"candidate": candidate.label, "error": f"{type(error).__name__}: {error}"})
            if not args.continue_on_error:
                write_json(args.output, report)
                raise
        write_json(args.output, report)
        if report["results"]:
            args.output.with_suffix(".md").write_text(markdown_report(report), encoding="utf-8")
        candidate = None
        gc.collect()
    if args.dry_run:
        report["status"] = "dry_run"
        write_json(dry_path, report)
        print(f"Dry run estimate written to {dry_path}", flush=True)
        return
    report["status"] = "complete_with_errors" if report["errors"] or report["skipped"] else "complete"
    write_json(args.output, report)
    if report["results"]:
        args.output.with_suffix(".md").write_text(markdown_report(report), encoding="utf-8")


def _version(package):
    try:
        return importlib.metadata.version(package)
    except importlib.metadata.PackageNotFoundError:
        return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    freeze = sub.add_parser("snapshot-sqlite", help="Freeze records from a published SQLite index (opened read-only).")
    freeze.add_argument("--db", type=Path, required=True)
    freeze.add_argument("--output", type=Path, required=True)
    freeze.add_argument("--fixtures", type=Path, nargs="*", default=[], help="Fixture files with extra records.")
    freeze.add_argument("--include-nested", action="store_true", help="Also keep nested skills whose name is unique.")
    go = sub.add_parser("run")
    go.add_argument("--corpus", type=Path, required=True)
    go.add_argument("--cases", type=Path, nargs="+", default=[Path(__file__).with_name("cases.json"), Path(__file__).with_name("cases_rerank.json")])
    go.add_argument("--models", nargs="+", help="Candidates as kind:name[@variant]; overrides --preset.")
    go.add_argument("--preset", choices=["encoders", "rerankers", "late", "keyword", "judge", "all"], default="all")
    go.add_argument("--llm-rerank", action="store_true", help="Also run the small Qwen reranker judge (needs torch and transformers).")
    go.add_argument("--dry-run", action="store_true", help="Probe each candidate on a few skills, print estimates, and stop.")
    go.add_argument("--max-estimated-seconds", type=float, help="Skip a candidate whose estimated full-corpus index time exceeds this.")
    go.add_argument("--continue-on-error", action="store_true")
    go.add_argument("--offline", action="store_true")
    go.add_argument("--with-name", action="store_true", help="Prefix reranker documents with the skill name.")
    go.add_argument("--cache", type=Path, default=ROOT / "temp/encoder-benchmark/models")
    go.add_argument("--output", type=Path, required=True)
    go.add_argument("--threads", type=int, default=8)
    go.add_argument("--rerank-n", type=int, default=20)
    go.add_argument("--k", type=int, default=10)
    go.add_argument("--target-skills", type=int, default=500)
    go.add_argument("--index-budget-seconds", type=float, default=120.0)
    go.add_argument("--memory-budget-mb", type=float, default=4096.0)
    args = parser.parse_args()
    if args.command == "snapshot-sqlite":
        snapshot_sqlite(args.db, args.output, args.fixtures, args.include_nested)
        return
    if args.threads < 1 or args.k < 2 or args.rerank_n < 2 or args.target_skills < 1:
        parser.error("Use threads >= 1, k >= 2, rerank-n >= 2 and target-skills >= 1.")
    run(args)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, KeyError) as error:
        print(f"Benchmark failed: {error}", file=sys.stderr)
        sys.exit(1)
