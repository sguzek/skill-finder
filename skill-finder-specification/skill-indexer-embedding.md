# Indexer embedding module

## Responsibility

Obtain a semantic vector for each valid skill using the built-in encoder. The encoder is built into the application and is not configurable. The index records its identity as `model`, `dimensions` and `preprocessing_version` (see the [data contract](data-contract.md)). When the recorded identity differs from the built-in identity, search fails with the "Index built by a different encoder" error of the [finder protocol module](skill-finder-protocol.md), `rebuild` re-embeds every skill that is still recorded and valid, and `build` re-embeds every discovered skill. Otherwise a vector is reused only when the [change key](skill-indexer-preprocess.md#change-key) of the new embedding text equals that of the stored text.

## Text preparation

Before embedding, the text is assembled as defined in the [preprocessing module](skill-indexer-preprocess.md). The encoder uses no document prefix and no query prefix. Translation is not part of this version.

## Required behavior

- The encoder runs through the `fastembed` crate. It acquires the model files on first use and reuses them offline afterward.
- A skill that passes validation but whose embedding cannot be obtained is an embedding failure. The rebuild stops as described in the [lifecycle module](skill-indexer-index.md).
- The change key drops symbols and punctuation, so "C++" and "C#" both become "c". This is a known limit of the [change key](skill-indexer-preprocess.md#change-key).
- Never include skill content in errors or logs. Skill text never leaves the computer.

## Model file location and acquisition

The application stores model files at `{index_directory}/models/{sanitised_model_name}/`. Sanitisation has three steps in this order: replace every `/` with `_`; replace every `\` with `_`; remove every character not in `[A-Za-z0-9_.-]`. Example: `ibm-granite/granite-embedding-small-english-r2` becomes `ibm-granite_granite-embedding-small-english-r2`. All operations use this rule to resolve the same cache path.

The `fastembed` cache directory is set to the model folder. Acquisition downloads into `{model_folder}.partial/` and renames it to `{model_folder}` only after all files are written. A model folder is complete whenever it exists, because the rename happens only after all files are written. When `build` or `rebuild` starts, it deletes any `{model_folder}.partial` folder first, under the model lock. If the complete model folder exists, it is kept and used and nothing is downloaded. If it does not exist, the model counts as "model not available" and is downloaded again. The finder never deletes or changes anything and never downloads a model. When the complete model folder exists, search uses it and ignores a leftover `.partial` sibling. When only a `.partial` folder exists, search reports "model not available".

On Windows, paths longer than 260 characters must work; use the `\\?\` extended-length prefix where needed.

## Application-owned local encoder

The application has one built-in encoder. It has no setting, option or environment variable to choose another model, prefix, dimension or batch size. The built-in identity is `model` `ibm-granite/granite-embedding-small-english-r2`, `dimensions` 384 and `preprocessing_version` 2. The model files are the `onnx-community/granite-embedding-small-english-r2-ONNX` export (FastEmbed 0.9.0 built-in sentence embedding; not quantized). There is no document prefix and no query prefix. The benchmark measured Granite with no prefix on either side; the model's maximum input is 8192 tokens (`max_position_embeddings` and tokenizer `model_max_length`; FastEmbed's own model entry says 8192). Which pooling the ONNX graph applies is not recorded in the local files and is unverified. Index only normalized frontmatter descriptions.

Pooling is part of the ONNX export, and the vectors it returns are not unit length (a measured vector had length 17.4). The application stores them as returned, under the cosine metric of the [storage contract](sqlite-storage-contract.md#metadata-dictionary-and-dense-profile), which ignores length. Any metric other than cosine, such as dot product, would require normalization first and is not supported by the current retrieval profile.

Acquire the built-in model on the first `build` or `rebuild` when the cache is missing; reuse its completed artifacts offline afterward. Report acquisition start/completion and report unavailable network or artifacts as the cause. Failures preserve the prior published index. Search never acquires a model. When the model files are missing at search time, search returns the "Local model not downloaded" error of the [finder protocol module](skill-finder-protocol.md).

Hold the selected destination's exclusive lock across acquisition and publication. Serialize shared acquisition with `{index_directory}/models/.lock` for all indexes in that directory. This lock follows the same rules as the destination lock in the [lifecycle module](skill-indexer-index.md): an operating-system file lock, never waited for. If a running build holds it, change nothing, log a `WARN`, exit nonzero, and print `Another skill-finder build is downloading the model (lock file {path}). Nothing was changed. Wait for it to finish, then run again.` Search never takes this lock.

## Acceptance conditions

Equivalent input yields element-wise identical vectors across repeated calls in one process. Interrupted model acquisition or an unusable encoder result stops publication and identifies the failing dependency. Prior published data remains available. The model file path is identical whether resolved by the indexer or the finder.
