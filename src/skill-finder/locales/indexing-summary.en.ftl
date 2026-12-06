indexing-summary-block =
    Summary:
      Model: { $model }
      Vector length: { $dimension }
      Attempted skills: { $attempted }
      Reused skills: { $reused }
      Indexing time per skill (batch-amortized, ms): { $timing }{ "\u000A" }
indexing-summary-not-available = n/a
indexing-summary-timing = min={ $minimum }, max={ $maximum }, average={ $average }
indexing-summary-no-skills-embedded = n/a (no skills embedded)
