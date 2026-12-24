# Indexer embedding module

## Responsibility

Obtain a semantic vector for each valid skill using the built-in encoder. The encoder is built into the application and is not configurable. The index records its identity as `model`, `dimensions` and `preprocessing_version` (see the [data contract](data-contract.md)). When the recorded identity differs from the built-in identity, search fails with the "Index built by a different encoder" error of the [finder protocol module](skill-finder-protocol.md), `rebuild` re-embeds every skill that is still recorded and valid, and `build` re-embeds every discovered skill. Otherwise a vector is reused only when the [change key](skill-indexer-preprocess.md#change-key) of the new embedding text equals that of the stored text.

## Text preparation

Normalize each description or query under the [preprocessing module](skill-indexer-preprocess.md). At inference, prepend the exact string `Document: ` to a normalized description or `Query: ` to a normalized query. The tokenizer receives the prefix and text together and truncates on the right to 8192 tokens, including the prefix and special tokens. The prefixes belong to the encoder recipe. The application embeds queries and descriptions in their original languages.

## Required behavior

- Both runtimes run the pinned model locally through ONNX Runtime. The native executable uses the `fastembed` crate. The indexer acquires the model files when required and the executable reuses them offline afterward.
- A skill that passes validation but whose embedding cannot be obtained is an embedding failure. The rebuild stops as described in the [lifecycle module](skill-indexer-index.md).
- The change key drops symbols and punctuation, so "C++" and "C#" both become "c". This is a known limit of the [change key](skill-indexer-preprocess.md#change-key).
- Never include skill content in errors or logs. Skill text never leaves the computer.

## Model file location and acquisition

The application stores model files at `{models_folder}/{sanitised_model_name}/`. `{models_folder}` is the `model.location` setting of the [configuration contract](config-contract.md#model-location), or `models/` at the application root when the setting is absent. The release zip contains the complete model folder there; the repository does not. Sanitisation has three steps in this order: replace every `/` with `_`; replace every `\` with `_`; remove every character not in `[A-Za-z0-9_.-]`. The built-in model folder is `jinaai_jina-embeddings-v5-text-nano-retrieval`. All operations use this rule to resolve the same cache path.

Acquisition downloads into `{model_folder}.partial/` and renames it to `{model_folder}` only after all files are written. A model folder is complete whenever it exists, because the rename happens only after all files are written. When `build` or `rebuild` starts, it deletes any `{model_folder}.partial` folder first, under the model lock. If the complete model folder exists, it is kept and used and nothing is downloaded. If it does not exist, the model counts as "model not available" and is downloaded again. The finder never deletes or changes anything and never downloads a model. When the complete model folder exists, search uses it and ignores a leftover `.partial` sibling. When only a `.partial` folder exists, search reports "model not available".

On Windows, paths longer than 260 characters must work; use the `\\?\` extended-length prefix where needed.

## Application-owned local encoder

The application has one built-in encoder. It has no setting, option or environment variable to choose another model, prefix, dimension or batch size. Its identity is `model` `jinaai/jina-embeddings-v5-text-nano-retrieval`, `dimensions` 768 and `preprocessing_version` 2.

Use the publisher's quantized ONNX export with the retrieval adapter included, pinned to revision `ac5d898c8d382b17167c33e5c8af644a3519b47d`. Load `onnx/model_quantized.onnx` with its external weights `onnx/model_quantized.onnx_data` and the tokenizer files `tokenizer.json` and `tokenizer_config.json` from that revision. The publisher licenses these model assets under CC BY-NC 4.0. [Pinned model release](https://huggingface.co/jinaai/jina-embeddings-v5-text-nano-retrieval/tree/ac5d898c8d382b17167c33e5c8af644a3519b47d)

The graph performs last-token pooling in its `sentence_embedding` output. Use this output for both queries and descriptions. Each result is one vector of 768 finite `f32` values. The application stores the output as returned and ranks by cosine similarity under the [storage contract](sqlite-storage-contract.md#metadata-dictionary-and-dense-profile).

Acquire the built-in model on `build` or `rebuild` only when the complete model folder is missing. This is the case after a checkout of the repository, which holds no model, or when `model.location` names an empty folder. A user who extracted the release model package acquires nothing; reuse its completed artifacts offline afterward. Report acquisition start/completion and report unavailable network or artifacts as the cause. Failures preserve the prior published index. Search never acquires a model. When the model files are missing at search time, search returns the "Local model not downloaded" error of the [finder protocol module](skill-finder-protocol.md).

Hold the selected destination's exclusive lock across acquisition and publication. Serialize shared acquisition with `{models_folder}/.lock` for all indexes. This lock follows the same rules as the destination lock in the [lifecycle module](skill-indexer-index.md): an operating-system file lock, never waited for. If a running build holds it, change nothing, log a `WARN`, exit nonzero, and print `Another skill-finder build is downloading the model (lock file {path}). Nothing was changed. Wait for it to finish, then run again.` Search never takes this lock.

## Acceptance conditions

Equivalent input yields element-wise identical vectors across repeated calls in one process. Interrupted model acquisition or an unusable encoder result stops publication and identifies the failing dependency. Prior published data remains available. The model file path is identical whether resolved by the indexer or the finder. Indexes in different directories use the same models folder.

Given the same source text on each side, test that the indexer and finder send the distinct document and query prefixes after normalization. An input over the token limit retains its prefix and fits the limit. The stored document vector and debug query vector each contain 768 finite `f32` values from `sentence_embedding`.
