# Retrieval

How a search finds its spans. Marks as in [README.md](README.md).

## 1. A search

| Step | What happens | Budget at 10^8 passages [P] |
|---|---|---|
| Enter | Parse into a typed request; pin one manifest per collection | 1 ms |
| Constrain | Quoted text, negations and `where` become one filter per segment | 3 ms |
| Words | The words leg over all segments, which hands over its best 200 passages | 15 ms with meaning |
| Encode | All phrasings as one batch, through the agent to a model worker, after the words, ahead of any bulk call | 10 ms |
| Meaning | The meaning leg over all segments, which hands over its best 200 passages; the best by words are scored too | as above |
| Fuse | Weighted sum of each leg's z-scores (5) | 3 ms |
| Rank | A ranking model reads the query with each of the best 20 passages of a phrasing (6) | 45 ms |
| Assemble | Collapse copies, merge spans, fill the size, read only those text frames | 5 ms |
| Slack | What bulk work in flight can cost | 25 ms |

Today the whole takes 13-26 ms at the median and 31-44 ms at the 95th percentile on sets of up to 25,000 passages
[M 7]; nothing is measured at scale [M 12]. A search has no time limit: every step runs to its end, and a search
waits for a model that is still loading. `partial` says what an answer lacks and why.

## 2. Passages

| Rule | Standing, state | Evidence |
|---|---|---|
| A passage is a run of blocks of about 200 words, 400 at most; a heading stays with the block after it, and a run of headings stays with it, within the 400 | Measured, built | 100 to 400 words rank alike (.802-.806), and smaller passages put more usable text into an answer [M 4]; no single size suits all sets [2505.21700] |
| Passages partition the text: no overlap, no repeated titles | Measured, built | Neither helped [M 4] |
| Cuts follow the document's structure, never a count from its start; a passage holds at most 4 KiB, and a longer line is cut before the last sentence in reach, else before the last word | Cited, built | Structure-based cuts beat model-guided ones for search across a corpus [2602.16974]; a pre-registered study advises cutting at headings [2603.23533] |
| The model reads the heading path with the passage, of each heading at most 200 bytes, cut behind a word (a first word that is longer is cut at 204 bytes and is not searched as part of the path); the whole line stays in the text | Cited, built | A free heading path matched a generated context line under a strong retriever [2603.23533] |

## 3. Words

| Rule | Standing, state | Evidence |
|---|---|---|
| The index holds what the text says: Unicode words, case-folded, without the marks that writers of a script leave out, a word that a line's end hyphenated whole and by its parts, a raised or lowered digit by itself and, where it follows letters, joined with them and the letters after it (`m²` as `m`, `2` and `m2`, `H₂O` also as `h2o`, but `10⁵` never as 105), so that the plain spelling finds it and a footnote's mark hides no word, a name whole, by its parts and without the underscores around it, every apostrophe as the plain one, words cut at every space, the narrow one of French included; quoted text, names and identifiers match exactly | Cited, built | Lexical search is the strongest scalable default, and agents write keyword queries [2607.26497, 2602.05975] |
| A mark goes where a script's writers commonly leave it out: the accents of Latin, Greek and Cyrillic, the points of Hebrew, the vowel marks of Arabic. It stays where it makes another letter: the vowel signs of the Indic scripts, the tone marks of Thai, the voicing marks of Japanese, and й, ў and ї in Cyrillic | Cited, built | Removing every mark makes one word of unlike ones and costs accuracy [2410.24140]. SQLite's full-text search removes the accents of its first block alone; Lucene's table of diacritic foldings removes accents, points and vowel marks and keeps vowel signs, yet takes the voicing and tone marks too, which sift keeps |
| A posting holds an 8-bit impact that depends on the passage alone; a word's rarity is counted at query time over the passages searched | Cited, built | Impacts free of collection statistics allow an index written in one pass [W164060832] |
| Lists carry a maximum per range of 128 rows; the 64 ranges of the best bounds are scored first, then the others in the order of their rows, 32 at a time, passing over every range that can no longer enter the result. The words are added rarest first, and what the words still to come can add in a range at most says which of its rows can still enter the result: where none can, the range is left; where few can, a common word is looked up for those rows alone. All of this equals scoring every passage | Cited, built; equality tested | Block-max pruning [W1980344365] over ranges of rows [2405.01117]; the gate compares it with the exhaustive reference [M 7] and with a plain sum over every row. A word borrows one block of its list from the cache at a time and decodes the ranges where they lie, in place of a read and a copy for each, which a question of many words needs ([storage.md](storage.md) 2) |
| The segments of a question are ranked under one bar: the score that as many rows as the answer takes have reached, in whatever segments they were found. A segment begins at the bar it meets and raises it with every row it finds, also while others are ranked beside it, so a range whose best row must stay below the bar is not read; how much is read depends on the timing, the answer does not. A row that only ties the bar still comes back, and among equal scores the earlier segment and the earlier row go first. The scores of two segments compare because a word's rarity is counted once over all segments searched. Where a segment breaks off, the others are ranked again under a new bar, since rows that are lost may have shut out rows of theirs. A damaged block of a list that lies below the bar is not met, and the answer is whole without it; one that is read leaves its segment out, and the answer says so. Every phrasing has a bar of its own. Quoted text has none: its rows count once their text is checked, and the search for them ends when enough of them do | Built, measured; equality tested | Lucene shares the last score that one of its collectors keeps the same way (its MaxScoreAccumulator), and its vector search the best scores of all together, as here (BlockingFloatHeap). The bar is one that rows found have reached, never an estimate, which can lie too high [W3093721172]; thresholds stored with each list [W2799147087] would cost bytes. On 12.6 million passages in ten segments, 1,000 questions ranked segment after segment score 15% fewer entries, and 10% fewer where a segment shares only the last score it keeps itself. Both forms asked in turn, the words step takes 2.8 ms at the median in place of 3.9 on the pool and 7.8 in place of 10.7 on one core, a fifth less at the mean. Beginning with the largest segment, or with the one of the best bound, changes the ranking by 1%, so the segments are taken in the order they stand in |
| A document's fields are terms; `where` is a filter over them | Built; costly | Dictionary 48% of the index on field-rich records, and a range enumerates terms [M 8]; [storage.md](storage.md) 2 |
| Quoted text is found by the places of its words: among the rows that hold every word of a phrase, a row stays only if each word starts where the one before ends, in any spelling that the check of the text accepts. The rarest word leads: each list is read once, and only in the ranges of 128 rows where the rarer words leave a row open. The places of a segment's best 128 rows are read first, then those of as many rows as should fill the answer at the rate seen so far. Where the best 4,096 rows do not promise to fill it, the places of every row that holds the words are read, and the ranking and the search by meaning go on among the rows that stay. A passage's terms are every form of every spelling the check accepts, so the index lacks none of them. The rows that stay are checked on their text once for all segments, best first, until there are enough, and a segment hands on more rows only where the text of one of its own failed | Built, measured | 181 phrases of two neighbouring words on 12.6 million passages: 1.9 ms at the median and 23 ms at the 95th percentile, where checking texts alone took 12.1 ms and 1.8 s, with the same answers; Lucene with positions, which reads no text, takes 0.3 and 13.5 ms. The places add 8 to 10% to a store ([evidence.md](evidence.md), section 24) |
| Inflections and compounds found at query time, at lower weight | Optional (O5), not built | Query-time expansion recalled more than stemming the index [W79758414]; the meaning leg already covers word forms |
| Rows ordered by shared words when a segment is written | Optional, not built | Tighter bounds and smaller lists for slower builds [1602.08820, W3152671171]; first measure the postings a search scores |

## 4. Vectors

| Rule | Standing, state | Evidence |
|---|---|---|
| voyage-4-nano, 1,024 of its 2,048 dimensions; 512 where storage decides: `dimensions` in a collection's section of `sift.toml` sets what it keeps | Measured, built (#213); a collection keeps what it was added with, a change means adding it anew | [M 2, 3] |
| A row stores one sign bit and one 8-bit code per dimension; candidates are found by the sign bits and ranked by the codes | Measured on small sets, built | Equal to exact vectors [M 3]; 8-bit costs at most 1.5 points, one bit alone is significantly worse [2611.06859] |
| A segment below 8,192 rows, or one still receiving vectors, is scanned whole: every sign bit, 1,600 candidates per file ranked by codes | Built; falls short where a store holds only such segments | 17 GB of sign bits for the reference knowledge base stored that way [M 9] |
| Rows grouped into clusters per segment; a search reads the nearest clusters of all segments within one budget: a number of entries a phrasing that follows the rows searched (20,000 up to 90 thousand rows, 100,000 at 926 thousand, 600,000 at 12.4 million, on straight lines between them and beyond), more where a filter lets few pass, and the 3,200 best estimates ranked by codes. Rows of scanned segments and the word search's 50 best join the same list. A passage without a vector, a row of zeros in its vector file, is never a candidate: no search reads the clusters that hold such rows, a scan passes over them, and among the word search's best the next one takes its place. The budget counts it as a row that passes the filter: such rows are few, since a sync stops when many are. Which clusters are nearest is decided in two steps where the rows searched are more than four times the entries: every centre is ranked by a sketch of two bits a dimension, made when a file's centres are first held and kept in memory beside them, and the best by sketch over all segments, until they hold four times the entries, are compared with the question in full; where there are fewer rows every centre is. The work is cut into even lots across the pool: 4,096 clusters ranked, 128 estimated or 64 rows ranked by codes in one | Built (#206, #207); measured for accuracy outside the engine, not yet through it, and not for time | [storage.md](storage.md) 2, [evidence.md](evidence.md) 16 |
| The engine tokenizes; a model worker receives the token ids through the agent and returns vectors | Built | Nothing a passage spells becomes a control token |

## 5. Fusion

Each leg's scores become z-scores within the leg and are summed with weights words 1, meaning 2; the word leg
counts a zero for every passage of its 200 that holds none of the words [M 5].
A leg whose scores are all the same within rounding counts for nothing, and a z-score is kept to nine places, so
that the last bits of a sum never decide an order: 200 word hits of one score once stood a whole standard
deviation above or level with the rest, by how many other documents the collection held.

- A weighted sum of scores beats rank fusion in and out of domain and needs few examples to tune [2210.11934]; here
  1:2 was best or near best for all 14 models [M 5].
- Even the best fusion ranks below its better leg on 13-48% of queries, while winning on average on every corpus
  [2610.30612]. sift accepts that for one query string without modes.
- Weights and z-scores were fitted on sets of up to 25,000 passages [M 1]; they are checked again on the reference
  knowledge base.

## 6. Ranking

Required (R12 in [scope.md](scope.md)). The stage is built and the model runs through the engine (#199); its gain
through the engine is measured in #200. Decided by the owner on 2026-12-18 from the screen [M 13]:
Horizon multilingual-reranker-base (308 million parameters, Apache-2.0, 46 languages) reads the best 20 passages
of each phrasing, at most 100 pairs a search. A pair's score must not depend on what else is asked of the model at
that moment, or two runs of one search order close answers differently: the pairs of a search go to the model
shortest first, 20 a call, whatever a device's measured call size is, and the model worker runs the pairs of a call
in groups by their own length rounded up to 128 tokens, each group padded to exactly that (#775;
[evidence.md](evidence.md), section 26).

- Blended with the fused score, it raised fused nDCG@10 by .025 at 20 passages in 42 ms and by .027 at 50 in
  113 ms, and it was the only model of eleven that improved every one of the 12 sets [M 13]. The depth is how
  many passages the model reads, not how many an answer shows: passages beyond it follow in the fused order.
  Fifty would cost 2.7 times the time for a gain inside the noise, at the tail of an answer, where harnesses
  cut [2610.36114].

- A ranking model reads query and passage together, which neither leg does. Cited gains: 5 points of nDCG@10
  over a strong embedding model on BEIR and 8 on MIRACL for a model of 0.4 billion parameters [2606.19037]; for
  agents, more than added reasoning buys [2601.14224].
- Its score is blended with the fused score and never replaces it: a ranking model alone lost on scientific and
  financial text here [M 13] and before [M 10], and rankers degrade as they score more documents [2411.11767].
- Depth and model are fixed: within 25 ms a shallow model beat a large one by 51% [2403.20222], and a depth chosen
  per query did no better than a fixed one [2611.38368].
- A search waits for the ranking model; where the model fails, it answers with the fused order and says so in
  `partial`.

## 7. Several collections, several engines

- The collections of one engine that a search names are searched as one corpus: one filter, one ranking.
- Collections of other engines are asked in parallel and their answers merged by turns, because scores of
  separate engines cannot be compared [W2023624732]. Each answer keeps its own signals.
