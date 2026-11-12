"""Behavior checks for ranking metrics and benchmark data integrity."""
import math
import hashlib
import json
import shutil
from pathlib import Path
import tempfile
import unittest

from encoder_benchmark import evaluate, validate_cases, rank_vectors, snapshot, baseline_parity, token_statistics, input_prompts, encode_query, encode_documents, timing_summary


def write_index(folder):
    """Create a standalone schema-3 fixture without a companion manifest."""
    record = {"name": "a", "file": "D:/skills/a/SKILL.md", "embedding_text": "passage: exact  text\n",
              "embedding": [0.6, 0.8]}
    value = {"schema_version": 3, "embedding_parameters": {"provider": "local", "model": "fixture"},
             "built_at": "2026-11-12T12:00:00Z", "skill_count": 1,
             "file_md5": {record["file"]: "fixture-digest"}, "skills": [record]}
    path = folder / "index.json"
    path.write_text(json.dumps(value), encoding="utf-8")
    return path, value


class BenchmarkTests(unittest.TestCase):
    def test_snapshot_copied_index(self):
        # A copied single file must retain exact records, metadata, and source-byte identity.
        with tempfile.TemporaryDirectory(dir=Path(__file__).resolve().parents[1] / "temp") as directory:
            folder = Path(directory)
            source, value = write_index(folder)
            copied = folder / "copied.json"
            shutil.copyfile(source, copied)
            source.unlink()
            output = folder / "corpus.json"
            snapshot(copied, output)
            corpus = json.loads(output.read_text(encoding="utf-8"))
            self.assertEqual(corpus["records"], value.pop("skills"))
            self.assertEqual(corpus["manifest"], value)
            self.assertEqual(corpus["source_index_sha256"], hashlib.sha256(copied.read_bytes()).hexdigest())
            self.assertEqual(set(corpus), {"source_index_sha256", "manifest", "records"})

    def test_snapshot_prefers_index_file(self):
        # A directory's complete index takes precedence over an invalid legacy pair.
        with tempfile.TemporaryDirectory(dir=Path(__file__).resolve().parents[1] / "temp") as directory:
            folder = Path(directory)
            _, value = write_index(folder)
            (folder / "skills.json").write_text("invalid legacy data")
            (folder / "manifest.json").write_text("invalid legacy metadata")
            output = folder / "corpus.json"
            snapshot(folder, output)
            self.assertEqual(json.loads(output.read_text())["records"], value["skills"])

    def test_snapshot_rejects_bad_count(self):
        # Noninteger, mismatched, and empty counts must fail before a corpus is created.
        with tempfile.TemporaryDirectory(dir=Path(__file__).resolve().parents[1] / "temp") as directory:
            folder = Path(directory)
            source, value = write_index(folder)
            for count in (0, 2, True, 1.0, "1", None):
                with self.subTest(count=count):
                    value["skill_count"] = count
                    source.write_text(json.dumps(value))
                    output = folder / "corpus.json"
                    with self.assertRaisesRegex(ValueError, "count"):
                        snapshot(source, output)
                    self.assertFalse(output.exists())
            value.update(skill_count=0, skills=[])
            source.write_text(json.dumps(value))
            with self.assertRaisesRegex(ValueError, "count"):
                snapshot(source, output)

    def test_snapshot_rejects_bad_records(self):
        # Prepared text and unique absolute paths remain necessary for repeatable retrieval.
        with tempfile.TemporaryDirectory(dir=Path(__file__).resolve().parents[1] / "temp") as directory:
            folder = Path(directory)
            source, value = write_index(folder)
            original = value["skills"][0]
            invalid = [[original, original], [dict(original, embedding_text="")],
                       [dict(original, file="relative/SKILL.md")],
                       [dict(original, file="D:\\skills\\a\\SKILL.md")]]
            for records in invalid:
                with self.subTest(records=records):
                    value.update(skills=records, skill_count=len(records))
                    source.write_text(json.dumps(value))
                    output = folder / "corpus.json"
                    with self.assertRaises(ValueError):
                        snapshot(source, output)
                    self.assertFalse(output.exists())

    def test_snapshot_unknown_index_fails(self):
        # An unsupported preferred file must not silently select an unrelated legacy corpus.
        with tempfile.TemporaryDirectory(dir=Path(__file__).resolve().parents[1] / "temp") as directory:
            folder = Path(directory)
            source, value = write_index(folder)
            raw = json.dumps(value["skills"]).encode()
            (folder / "skills.json").write_bytes(raw)
            (folder / "manifest.json").write_text(json.dumps(
                {"schema_version": 2, "skill_count": 1, "skills_md5": hashlib.md5(raw).hexdigest()}))
            for version in (1, 2, 4, True, 3.0, "3"):
                with self.subTest(version=version):
                    value["schema_version"] = version
                    source.write_text(json.dumps(value))
                    with self.assertRaisesRegex(ValueError, "schema"):
                        snapshot(folder, folder / "corpus.json")
                    self.assertFalse((folder / "corpus.json").exists())

    def test_snapshot_keeps_existing_corpus(self):
        # New-format snapshots must preserve an existing output just like legacy snapshots.
        with tempfile.TemporaryDirectory(dir=Path(__file__).resolve().parents[1] / "temp") as directory:
            folder = Path(directory)
            source, _ = write_index(folder)
            output = folder / "corpus.json"
            output.write_text("existing corpus")
            with self.assertRaisesRegex(ValueError, "already exists"):
                snapshot(source, output)
            self.assertEqual(output.read_text(), "existing corpus")

    def test_snapshot_accepts_posix_paths(self):
        # Snapshots copied across platforms retain valid published POSIX source paths.
        with tempfile.TemporaryDirectory(dir=Path(__file__).resolve().parents[1] / "temp") as directory:
            folder = Path(directory)
            source, value = write_index(folder)
            value["skills"][0]["file"] = "/skills/a/SKILL.md"
            value["file_md5"] = {"/skills/a/SKILL.md": "fixture-digest"}
            source.write_text(json.dumps(value))
            output = folder / "corpus.json"
            snapshot(source, output)
            self.assertEqual(json.loads(output.read_text())["records"], value["skills"])

    def test_snapshot_missing_file_fails(self):
        # A missing explicit selection never redirects to a valid neighboring index.
        with tempfile.TemporaryDirectory(dir=Path(__file__).resolve().parents[1] / "temp") as directory:
            folder = Path(directory)
            write_index(folder)
            output = folder / "corpus.json"
            with self.assertRaises(FileNotFoundError):
                snapshot(folder / "missing.json", output)
            self.assertFalse(output.exists())

    def test_timing_summary_reports_median_and_nearest_rank_p95(self):
        # Tail latency must describe individual observations, not per-query medians.
        summary = timing_summary(list(range(1, 21)))
        self.assertEqual(summary["samples"], 20)
        self.assertEqual(summary["median_ms"], 10.5)
        self.assertEqual(summary["p95_ms"], 19)

    def test_retrieval_prompts_distinguish_queries_and_documents(self):
        # Required task prefixes must be applied on the correct side, exactly once.
        self.assertEqual(input_prompts("intfloat/multilingual-e5-large"), ("query: ", "passage: "))
        self.assertEqual(input_prompts("nomic-ai/nomic-embed-text-v1.5"), ("search_query: ", "search_document: "))
        self.assertEqual(input_prompts("google/embeddinggemma-300m"), ("task: search result | query: ", "title: none | text: "))
        self.assertEqual(input_prompts("thenlper/gte-base"), ("", ""))

    def test_task_aware_methods_receive_the_correct_input(self):
        # Jina v3 must use separate query/passage adapters rather than generic embed.
        class Encoder:
            def query_embed(self, texts):
                self.query = texts
                return iter([[1, 0]])
            def passage_embed(self, texts, batch_size):
                self.documents = texts
                return iter([[0, 1]])
        model = Encoder()
        self.assertEqual(encode_query(model, "review", "query: "), [1, 0])
        self.assertEqual(list(encode_documents(model, ["skill"], "passage: ", 1)), [[0, 1]])
        self.assertEqual(model.query, ["query: review"])
        self.assertEqual(model.documents, ["passage: skill"])

    def test_metrics_reward_relevant_results_in_order(self):
        # The first relevant item is second; recall and discounted gains differ.
        case = {"id": "q", "query": "review code", "relevant": {"a": 2, "b": 1},
                "hard_negatives": ["wrong"]}
        result = evaluate(["wrong", "b", "a"], case, 2)
        self.assertEqual(result["hit@1"], 0)
        self.assertEqual(result["hit@2"], 1)
        self.assertEqual(result["recall@2"], 0.5)
        self.assertEqual(result["mrr@2"], 0.5)
        self.assertAlmostEqual(result["ndcg@2"], (1 / math.log2(3)) / (3 + 1 / math.log2(3)))
        self.assertEqual(result["hard_negative_pair_accuracy"], 0)

    def test_perfect_ranking_has_unit_scores(self):
        # A fully correct ordering must have perfect graded nDCG and pair accuracy.
        case = {"relevant": {"a": 2, "b": 1}, "hard_negatives": ["wrong"]}
        result = evaluate(["a", "b", "wrong"], case, 3)
        for value in result.values():
            self.assertEqual(value, 1)

    def test_pair_accuracy_checks_every_positive_negative_pair(self):
        # A strong first hit must not hide another positive below the distractor.
        case = {"relevant": {"a": 2, "b": 1}, "hard_negatives": ["wrong"]}
        self.assertEqual(evaluate(["a", "wrong", "b"], case, 3)["hard_negative_pair_accuracy"], 0.5)

    def test_unknown_or_ambiguous_labels_fail_before_model_loading(self):
        # Stale labels and duplicate names must not silently change the task.
        cases = [{"id": "q", "query": "code review", "relevant": {"missing": 2}, "hard_negatives": []}]
        with self.assertRaises(ValueError):
            validate_cases(cases, [{"name": "known", "file": "a"}])
        cases[0]["relevant"] = {"known": 2}
        with self.assertRaises(ValueError):
            validate_cases(cases, [{"name": "known", "file": "a"}, {"name": "known", "file": "b"}])

    def test_conflicting_judgments_are_rejected(self):
        # A skill cannot be both relevant and a hard negative for one request.
        cases = [{"id": "q", "query": "code review", "relevant": {"a": 2}, "hard_negatives": ["a"]}]
        with self.assertRaises(ValueError):
            validate_cases(cases, [{"name": "a", "file": "a"}])

    def test_cosine_uses_direction_and_breaks_ties_by_name_then_file(self):
        # Vector magnitudes must not alter cosine rankings or deterministic ties.
        rows = [{"name": "b", "file": "b"}, {"name": "a", "file": "z"}, {"name": "a", "file": "a"}]
        ranking, scores = rank_vectors([1, 0], [[10, 0], [1, 0], [2, 0]], rows)
        self.assertEqual(ranking, [2, 1, 0])
        self.assertEqual(scores, [1, 1, 1])

    def test_invalid_vectors_fail_instead_of_producing_rankings(self):
        # Corrupt model outputs must never yield a plausible report.
        rows = [{"name": "a", "file": "a"}]
        for vector in ([0, 0], [float("nan"), 1], [1]):
            with self.assertRaises(ValueError):
                rank_vectors([1, 0], [vector], rows)

    def test_snapshot_rejects_checksum_failure_and_preserves_existing_snapshot(self):
        # A torn publication must not become a benchmark corpus or replace a prior one.
        temporary_root = Path(__file__).resolve().parents[1] / "temp"
        temporary_root.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=temporary_root) as directory:
            folder = Path(directory)
            raw = json.dumps([{"name": "a", "file": "a", "embedding_text": "text"}]).encode()
            (folder / "skills.json").write_bytes(raw)
            manifest = {"schema_version": 1, "skill_count": 1, "skills_md5": "wrong"}
            (folder / "manifest.json").write_text(json.dumps(manifest))
            output = folder / "corpus.json"
            with self.assertRaises(ValueError):
                snapshot(folder, output)
            self.assertFalse(output.exists())
            manifest["skills_md5"] = hashlib.md5(raw).hexdigest()
            (folder / "manifest.json").write_text(json.dumps(manifest))
            output.write_text("existing")
            with self.assertRaises(ValueError):
                snapshot(folder, output)
            self.assertEqual(output.read_text(), "existing")

    def test_snapshot_legacy_schemas(self):
        # The benchmark can freeze new BGE indexes without losing old report reproducibility.
        temporary_root = Path(__file__).resolve().parents[1] / "temp"
        with tempfile.TemporaryDirectory(dir=temporary_root) as directory:
            folder = Path(directory)
            raw = json.dumps([{"name": "a", "file": "a", "embedding_text": "text"}]).encode()
            (folder / "skills.json").write_bytes(raw)
            for version in (1, 2, 3):
                manifest = {"schema_version": version, "skill_count": 1, "skills_md5": hashlib.md5(raw).hexdigest()}
                (folder / "manifest.json").write_text(json.dumps(manifest))
                output = folder / f"corpus-{version}.json"
                if version == 3:
                    with self.assertRaises(ValueError):
                        snapshot(folder, output)
                else:
                    snapshot(folder, output)
                    corpus = json.loads(output.read_text())
                    self.assertEqual(corpus["manifest"], manifest)
                    self.assertEqual(corpus["records"], json.loads(raw))
                    self.assertEqual(corpus["source_index_sha256"], hashlib.sha256(raw).hexdigest())

    def test_baseline_parity_detects_embedding_changes(self):
        # Baseline agreement must distinguish the same direction from a changed encoder.
        rows = [{"embedding": [1, 0]}, {"embedding": [0, 1]}]
        same = baseline_parity([[1, 0], [0, 1]], rows)
        changed = baseline_parity([[0, 1], [1, 0]], rows)
        self.assertEqual(same["minimum_same_document_cosine"], 1)
        self.assertEqual(same["max_absolute_vector_difference"], 0)
        self.assertEqual(changed["minimum_same_document_cosine"], 0)

    def test_truncation_counts_ignore_batch_padding(self):
        # Padding short inputs to a long neighbor must not label them truncated.
        from tokenizers import Tokenizer, models, pre_tokenizers
        from types import SimpleNamespace
        tokenizer = Tokenizer(models.WordLevel({"[UNK]": 0, "a": 1}, unk_token="[UNK]"))
        tokenizer.pre_tokenizer = pre_tokenizers.Whitespace()
        tokenizer.enable_padding()
        tokenizer.enable_truncation(max_length=3)
        model = SimpleNamespace(model=SimpleNamespace(tokenizer=tokenizer))
        stats = token_statistics(model, ["a", "a a", "a a a a a"])
        self.assertEqual(stats["truncated_documents"], 1)
        self.assertEqual(stats["median_input_tokens"], 2)
        self.assertIsNotNone(tokenizer.padding)
        self.assertIsNotNone(tokenizer.truncation)


if __name__ == "__main__":
    unittest.main()
