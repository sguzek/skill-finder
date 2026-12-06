"""Behavior checks for the rerank benchmark helpers, probe estimate and case data."""
import json
import sqlite3
import tempfile
import unittest
from argparse import Namespace
from pathlib import Path

import rerank_benchmark as rb

ROOT = Path(__file__).resolve().parents[1]


def args(**overrides):
    values = dict(target_skills=500, index_budget_seconds=120.0, memory_budget_mb=4096.0, rerank_n=20, with_name=False,
                  cache=ROOT / "temp", threads=1, offline=True, k=10, max_estimated_seconds=None, dry_run=True,
                  continue_on_error=True)
    values.update(overrides)
    return Namespace(**values)


class FakeIndexed(rb.Candidate):
    kind = "dense"

    def __init__(self, delay=0.0):
        super().__init__("fake")
        self.delay, self.indexed = delay, []

    def load(self, _):
        self.load_seconds = 0.0

    def index(self, texts):
        self.indexed.append(len(texts))
        return texts

    def query_vector(self, query):
        return query


class HelperTests(unittest.TestCase):
    def test_probe_size_is_five_percent_below_six(self):
        for count, expected in ((1, 1), (20, 1), (40, 2), (100, 5), (153, 5), (204, 5), (10000, 5)):
            with self.subTest(count=count):
                self.assertEqual(rb.probe_size(count), expected)
                self.assertLess(rb.probe_size(count), 6)
        with self.assertRaises(ValueError):
            rb.probe_size(0)

    def test_extrapolate(self):
        self.assertAlmostEqual(rb.extrapolate(0.25, 500), 125.0)

    def test_rrf_prefers_items_high_in_both_rankings(self):
        order, scores = rb.rrf([[5, 1, 2, 3], [5, 3, 2, 1]])
        self.assertEqual(order[0], 5)  # first in both lists
        self.assertEqual(sorted(order), [1, 2, 3, 5])
        self.assertEqual(scores, sorted(scores, reverse=True))
        # An item missing from one list still appears, below items present in both.
        order, _ = rb.rrf([[0, 1], [1, 2]])
        self.assertEqual(order[0], 1)
        self.assertEqual(set(order), {0, 1, 2})

    def test_merge_rerank_keeps_tail_order(self):
        dense = [4, 2, 7, 1, 9, 0]
        self.assertEqual(rb.merge_rerank(dense, [0.1, 0.9, 0.5], 3), [2, 7, 4, 1, 9, 0])
        self.assertEqual(rb.merge_rerank(dense, [0.5, 0.5, 0.5], 3), [4, 2, 7, 1, 9, 0])  # ties keep dense order

    def test_maxsim(self):
        query = [[1.0, 0.0], [0.0, 1.0]]
        documents = [[[1.0, 0.0], [0.0, 1.0]], [[1.0, 0.0]]]
        self.assertAlmostEqual(rb.maxsim(query, documents)[0], 1.0)
        self.assertAlmostEqual(rb.maxsim(query, documents)[1], 0.5)

    def test_sparse_dot(self):
        import numpy as np
        query = Namespace(indices=np.array([1, 5]), values=np.array([1.0, 1.0]))
        document = Namespace(indices=np.array([5, 9]), values=np.array([2.0, 3.0]))
        self.assertAlmostEqual(rb.sparse_dot(query, document), 2.0)

    def test_centering_removes_a_shared_offset(self):
        import numpy as np
        # Every document shares a large common component; only the small differences carry meaning.
        offset = np.array([10.0, 0.0, 0.0])
        docs = [offset + [0.0, 1.0, 0.0], offset + [0.0, 0.0, 1.0], offset + [0.0, -1.0, 0.0]]
        mean, matrix = rb.center_vectors(docs)
        self.assertTrue(np.allclose(np.linalg.norm(matrix, axis=1), 1.0))
        self.assertTrue(np.allclose(mean, offset + [0.0, 0.0, 0.0] + np.array([0.0, 0.0, 1 / 3])))
        query = offset + [0.0, 1.0, 0.0]
        centered = rb.centered_scores(query, mean, matrix)
        self.assertEqual(int(np.argmax(centered)), 0)
        self.assertLess(min(centered), 0)  # negative cosines are kept, not clipped
        raw = [float(np.dot(query, d) / np.linalg.norm(query) / np.linalg.norm(d)) for d in docs]
        self.assertGreater(min(raw), 0.97)  # without centering all documents look alike

    def test_csls_penalizes_hub_documents(self):
        import numpy as np
        # Document 0 is a hub: close to many documents. Documents 1 and 2 are equally close to the query.
        docs = [[1.0, 0.0, 0.0], [0.9, 0.1, 0.0], [0.9, 0.0, 0.1], [0.9, 0.1, 0.1], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
        unit = rb.unit_rows(docs)
        hub = rb.hubness(unit, 2)
        self.assertEqual(int(np.argmax(hub)), 3)  # the document in the middle of the cluster
        self.assertLess(hub[5], hub[3])
        query = [1.0, 0.0, 0.0]
        raw = [float(unit[i] @ rb.unit_rows([query])[0]) for i in range(len(docs))]
        csls = rb.csls_scores(query, unit, hub)
        self.assertGreater(raw[3], raw[4])
        self.assertAlmostEqual(csls[4], 2 * raw[4] - hub[4])
        # The penalty is exactly twice the cosine minus the hubness, so a hub loses ground to a non-hub.
        self.assertLess(csls[3] - raw[3] * 2, csls[4] - raw[4] * 2)

    def test_hubness_handles_tiny_corpus(self):
        import numpy as np
        self.assertEqual(rb.hubness(rb.unit_rows([[1.0, 0.0]]), 5).tolist(), [0.0])
        self.assertEqual(len(rb.hubness(rb.unit_rows([[1.0, 0.0], [0.0, 1.0]]), 5)), 2)

    def test_dense_state_stores_mean_with_vectors(self):
        state = rb.DenseState([[1.0, 2.0], [3.0, 4.0]])
        self.assertEqual(list(state.mean), [2.0, 3.0])
        self.assertEqual(state.stored_extra_floats, 2 + 2 * 2)  # mean plus one hubness number per skill for each k
        self.assertEqual(len(state), 2)

    def test_order_by_scores_uses_name_then_path(self):
        records = [{"name": "b", "file": "1"}, {"name": "a", "file": "2"}, {"name": "c", "file": "3"}]
        self.assertEqual(rb.order_by_scores([0.5, 0.5, 0.9], records), [2, 1, 0])

    def test_threshold_drops_filler_and_clears_no_match(self):
        cases = [{"no_match": False, "top": [(0.9, 2), (0.3, 0), (0.2, 0)]},
                 {"no_match": False, "top": [(0.8, 1), (0.25, 0)]},
                 {"no_match": True, "top": [(0.35, 0), (0.1, 0)]}]
        report = rb.threshold_report(cases)
        self.assertGreater(report["threshold"], 0.35)
        self.assertLessEqual(report["threshold"], 0.8)
        self.assertEqual(report["recall_kept"], 1.0)
        self.assertEqual(report["filler_kept_rate"], 0.0)
        self.assertEqual(report["no_match_cleared"], 1.0)

    def test_threshold_ignores_unscored_results(self):
        self.assertIsNone(rb.threshold_report([{"no_match": False, "top": [(None, 2), (None, 0)]}]))
        report = rb.threshold_report([{"no_match": False, "top": [(0.7, 2), (None, 0)]}])
        self.assertEqual(report["recall_kept"], 1.0)

    def test_budget_status(self):
        ok = rb.budget_status(60.0, 1000.0, args())
        self.assertTrue(ok["pass"])
        self.assertFalse(rb.budget_status(121.0, 1000.0, args())["pass"])
        self.assertFalse(rb.budget_status(60.0, 5000.0, args())["pass"])
        self.assertTrue(rb.budget_status(60.0, None, args())["pass"])

    def test_parse_spec(self):
        self.assertEqual(rb.parse_spec("dense:Qwen/Qwen3-Embedding-0.6B-Q@match-skill"), ("dense", "Qwen/Qwen3-Embedding-0.6B-Q", "match-skill"))
        self.assertEqual(rb.parse_spec("bm25")[0], "bm25")
        for bad in ("nothing", "dense:", "other:x"):
            with self.assertRaises(ValueError):
                rb.parse_spec(bad)

    def test_prompts_are_asymmetric_for_listed_models(self):
        query, document = rb.prompts_for("snowflake/snowflake-arctic-embed-s")
        self.assertTrue(query.startswith("Represent this sentence"))
        self.assertEqual(document, "")
        self.assertEqual(rb.prompts_for("nomic-ai/nomic-embed-text-v1.5-Q"), ("search_query: ", "search_document: "))
        self.assertEqual(rb.prompts_for("ibm-granite/granite-embedding-small-english-r2"), ("", ""))
        default, _ = rb.prompts_for("Qwen/Qwen3-Embedding-0.6B-Q")
        variant, _ = rb.prompts_for("Qwen/Qwen3-Embedding-0.6B-Q", "match-skill")
        self.assertNotEqual(default, variant)
        self.assertTrue(variant.endswith("Query: "))
        with self.assertRaises(ValueError):
            rb.prompts_for("BAAI/bge-small-en-v1.5", "match-skill")
        with self.assertRaises(ValueError):
            rb.prompts_for("Qwen/Qwen3-Embedding-0.6B-Q", "unknown")

    def test_no_match_validation(self):
        rb.validate_no_match({"id": "x", "query": "bake bread", "relevant": {}, "hard_negatives": []})
        with self.assertRaises(ValueError):
            rb.validate_no_match({"id": "x", "query": "bake bread", "relevant": {"a": 1}})
        with self.assertRaises(ValueError):
            rb.validate_no_match({"id": "x", "query": "Bake  Bread", "relevant": {}})


class ProbeTests(unittest.TestCase):
    def test_probe_encodes_only_a_few_skills_and_extrapolates(self):
        texts = [f"text {i}" for i in range(204)]
        ctx = rb.Context([{"name": str(i), "file": str(i), "embedding_text": t} for i, t in enumerate(texts)],
                         [{"id": "c", "query": "q", "relevant": {"0": 1}}], args())
        candidate = FakeIndexed()
        estimate = candidate.probe(texts, "q", ctx, args())
        self.assertEqual(estimate["probe_skills"], 5)
        self.assertEqual(candidate.indexed, [1, 5])  # one warmup skill, then the probe sample
        self.assertAlmostEqual(estimate["estimated_index_seconds"], estimate["per_skill_seconds"] * 204)
        self.assertAlmostEqual(estimate["estimated_index_seconds_target"], estimate["per_skill_seconds"] * 500)

    def test_dry_run_writes_only_the_estimate_file(self):
        original = rb.build_candidate
        rb.build_candidate = lambda spec: FakeIndexed()
        try:
            with tempfile.TemporaryDirectory(dir=ROOT / "temp") as directory:
                folder = Path(directory)
                corpus = {"source_index_sha256": "x", "manifest": {}, "records": [{"name": f"s{i}", "file": f"/s{i}", "embedding_text": f"t{i}"} for i in range(30)]}
                (folder / "corpus.json").write_text(json.dumps(corpus), encoding="utf-8")
                cases = {"cases": [{"id": "a", "query": "t one", "relevant": {"s1": 2}, "hard_negatives": ["s2"]}]}
                (folder / "cases.json").write_text(json.dumps(cases), encoding="utf-8")
                options = args(corpus=folder / "corpus.json", cases=[folder / "cases.json"], models=["dense:fake"], preset="all",
                               llm_rerank=False, output=folder / "report.json")
                rb.run(options)
                self.assertEqual(sorted(p.name for p in folder.iterdir()), ["cases.json", "corpus.json", "report.dryrun.json"])
                report = json.loads((folder / "report.dryrun.json").read_text(encoding="utf-8"))
                self.assertEqual(report["status"], "dry_run")
                self.assertEqual(report["probe_skills"], 2)  # 5% of 30 skills rounds up to two
                self.assertEqual(report["results"], [])
                with self.assertRaisesRegex(ValueError, "already exists"):
                    rb.run(options)
        finally:
            rb.build_candidate = original

    def test_max_estimated_seconds_skips_slow_candidate(self):
        original = rb.build_candidate

        class Slow(FakeIndexed):
            def probe(self, texts, query, ctx, options):
                estimate = super().probe(texts, query, ctx, options)
                estimate["estimated_index_seconds"] = 999.0
                return estimate

        rb.build_candidate = lambda spec: Slow()
        try:
            with tempfile.TemporaryDirectory(dir=ROOT / "temp") as directory:
                folder = Path(directory)
                corpus = {"source_index_sha256": "x", "manifest": {}, "records": [{"name": f"s{i}", "file": f"/s{i}", "embedding_text": f"t{i}"} for i in range(30)]}
                (folder / "corpus.json").write_text(json.dumps(corpus), encoding="utf-8")
                (folder / "cases.json").write_text(json.dumps({"cases": [{"id": "a", "query": "one", "relevant": {"s1": 2}}]}), encoding="utf-8")
                options = args(corpus=folder / "corpus.json", cases=[folder / "cases.json"], models=["dense:fake"], preset="all",
                               llm_rerank=False, output=folder / "report.json", dry_run=False, max_estimated_seconds=60.0)
                rb.run(options)
                report = json.loads((folder / "report.json").read_text(encoding="utf-8"))
                self.assertEqual(report["status"], "complete_with_errors")
                self.assertEqual(report["results"], [])
                self.assertIn("exceeds", report["skipped"][0]["reason"])
        finally:
            rb.build_candidate = original


class CorpusTests(unittest.TestCase):
    def test_snapshot_sqlite_keeps_root_unique_and_adds_fixtures(self):
        with tempfile.TemporaryDirectory(dir=ROOT / "temp") as directory:
            folder = Path(directory)
            db = folder / "index.sqlite"
            connection = sqlite3.connect(db)
            connection.execute("create table skills(name, file, embedding_text, nested, duplicate)")
            connection.execute("create table metadata(key, value)")
            connection.execute("insert into metadata values('embedding_parameters', '{\"model\":\"m\"}')")
            connection.executemany("insert into skills values(?,?,?,?,?)", [
                ("root", "/a", "root text", 0, 0), ("nested", "/b", "nested text", 1, 0), ("root", "/c", "copy", 0, 1)])
            connection.commit()
            connection.close()
            fixture = folder / "fixture.json"
            fixture.write_text(json.dumps({"records": [{"name": "extra", "file": "/x", "embedding_text": "extra text"}]}), encoding="utf-8")
            output = folder / "corpus.json"
            rb.snapshot_sqlite(db, output, [fixture], False)
            names = [r["name"] for r in json.loads(output.read_text(encoding="utf-8"))["records"]]
            self.assertEqual(names, ["root", "extra"])
            with self.assertRaisesRegex(ValueError, "already exists"):
                rb.snapshot_sqlite(db, output, [fixture], False)

    def test_new_cases_are_wellformed(self):
        suite = json.loads((ROOT / "benchmarks/cases_rerank.json").read_text(encoding="utf-8"))
        cases = suite["cases"]
        self.assertGreaterEqual(len(cases), 50)
        self.assertEqual(len({c["id"] for c in cases}), len(cases))
        self.assertGreaterEqual(sum(1 for c in cases if c.get("no_match")), 5)
        for case in cases:
            rb.validate_no_match(case) if case.get("no_match") else None
        self.assertIn("r-chatbot-eval", {c["id"] for c in cases})

    def test_every_label_resolves_in_the_frozen_corpus_when_present(self):
        corpus = ROOT / "temp/encoder-benchmark/corpus-rerank.json"
        if not corpus.exists():
            self.skipTest("Freeze a corpus with snapshot-sqlite to check labels.")
        records = json.loads(corpus.read_text(encoding="utf-8"))["records"]
        cases = rb.load_cases([ROOT / "benchmarks/cases.json", ROOT / "benchmarks/cases_rerank.json"], records)
        self.assertGreaterEqual(len(cases), 77)


if __name__ == "__main__":
    unittest.main()
