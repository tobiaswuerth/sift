# Scope

What sift 4 is for, seen by the four kinds of people and programs it serves, and what follows: required, optional,
left out. Marks as in [README.md](README.md).

## 1. Who it serves

**The agent:** a model that calls in a loop, reads every character returned and plans its next call from it.

| Need | sift's answer | Standing, state | Evidence |
|---|---|---|---|
| Locate, then read: word search, a document's outline, bounded reads | `search`, `read` with lines, `outline`, `find` | Cited, built | With these operations an agent answered 58.8%, with a top-k tool in the same loop 27.5% [2608.06305]; three tools for retrieving, browsing and reading reached 83.1% on BrowseComp-Plus [2605.10848]; a three-tool interface beat fixed pipelines at equal or fewer tokens [2602.03442] |
| Queries as agents write them: keywords, quoted strings | Exact words always searched, fused with meaning | Measured, built | Fused .763, meaning .741, words .639 [M 2]. Agents' queries are keyword-oriented, and BM25 beat LLM-based retrievers by about 30% [2602.05975]; ranked word search leads above 10 million corpus tokens [2607.26497] |
| Few tokens | Four definitions of 958 tokens [M 8]; answers within a stated size, signals first, no scores | Required, partly | One agentic retrieval cost 764,000 input tokens and 107 s [2610.05750]; compact descriptions keep reliability [2602.14878]; a harness cut a third of all tool results at their end [2610.36114] |
| Survey many candidates, then read the best | A hit without its text still names title and heading path; fields on request | Required, built | The owner's research method with sift 3 (survey, read, dig); a bare address cannot be judged |
| Few turns | 20 phrasings or 20 reads a call, one merged answer in 13-26 ms [M 7] | Measured, built | |
| The best passages first | After fusion a ranking model reads query and passage; its score is blended with the fused one ([retrieval.md](retrieval.md)) | Required, model being chosen | Reranking helped deep-search agents more than added reasoning, at lower cost [2601.14224]; one raised accuracy from 73.9% to 84.7% while searches fell from 23 to 14 [2611.32917] |
| A stable, plain schema | JSON, short keys, an example answer in each definition | Cited, built | Success ranged from 0 to 97% by schema alone [2609.34971]; return-shape hints in code stubs moved it by up to 39.5 points [2611.19123]; token-saving notations cost 9-14 points [2605.29676] |
| Telling a weak answer from a strong one | `absent` words and `partial` are facts the answer states; a judgement that nothing relevant was found is not given | Partly; the rest Optional (O1) | A one-sentence refusal raised abstention from 23% to 97% for small models; the largest ignored it, and detectors stay far from an oracle [2610.05348, W7210273558] |

**The maintainer:** whoever feeds and updates the knowledge store.

| Need | sift's answer | Standing, state | Evidence |
|---|---|---|---|
| One verb: bring a collection in line with its source, stop and resume at will | `sync` derives what is missing and keeps no jobs; the system's scheduler calls it, since nothing runs between calls | Required, built | A kill costs reading the record files again, not deriving them [M 12] |
| A first build of 10^8 passages that finishes | Merges run during a sync; the catalog is read by pages | Required, built; unproven at size | Run by hand on 320,000 records only; before, segments were born with 32,768 rows and merged only after the sync ([storage.md](storage.md) 2) |
| Bulk speed bounded only by the model | TensorRT; the feed keeps the GPU busy | Required, partly | 1,140 passages/s possible, 270-735 today; without a model 33,000-58,000 [M 6, 7] |
| No change takes the store out of service or repeats valid work | A store derived under older rules serves until its successor is whole; a passage that did not change keeps its encoding, found again by its key | Required, built | A change of rules is derived beside the serving state and encodings are kept by key. Another model is not derived beside the serving one (the owner, 2026-12-22): it means adding the collection anew. Encoding takes 33 hours [M 9]. Across models nothing is saved: reuse only defers re-encoding [2611.20702] |
| Moving and copying | A collection's source can be pointed elsewhere; a store copied while no engine runs is a backup | Built (`sift move`) | A moved source keeps its store (#229) |
| A shared machine keeps its GPU | While no engine works, a model that nothing waits for leaves the GPU, a model of search after a span learned from the searches, five minutes at first; the next call loads it again | Required, built; not yet exercised with a model | Decided by the owner on 2026-12-18 |
| Knowing the state | `status`: fresh, backlog and its time, every failed or skipped file with its reason; a damaged file costs its segment, says so in `partial`, and is derived again | Required, partly | Failures and skipped files are named up to 100 with their reasons; repair is not built |

**The knowledge worker:** the person whose question the agent works on.

| Need | sift's answer | Standing, state | Evidence |
|---|---|---|---|
| Answers checkable at the source | Only the documents' own words, with path, lines and heading path | Required, built | |
| What to cite and what is in force: title, date, author, address, version | A document's fields, shown on request, filtered by `where`. sift shows what the source says and infers nothing: which version is in force is a field | Required; showing not built | Missing metadata and judging results were among the barriers in a study of ten knowledge workers [W2143552639] |
| Words that must occur: names, numbers, norms, quotes | Exact index, quoted text, negation | Cited, built | BM25 held second place in a legal case retrieval task [2105.05686] |
| German and English | A multilingual model; folded words | Measured, built; across languages not measured | German sets .823, law .822 [M 2] |
| Different sources, no copies | One span per document first; equal contents are one hit | Cited, built | Diverse documents raised answer accuracy by 17-47%, copies added nothing [2608.13956] |
| Every match, counted, newest first | `all` with an exact total, `order`, a real OR (O3) | Optional, not built | Professional search rests on Boolean strategies and recall [W3048639121]; Boolean and ranked search combined kept the recall and raised precision [W1846229917]. Until then an agent pages by a larger `size` and cannot state that a list is complete |
| Following from one document to its like | `like` (O2) | Optional, not built | Searchers trace along contextual and historical relations [W4200117230] |
| Office files, PDF, mail and scans, with their tables, formulas and figures | Read by sift itself; what a model read or described is marked as such ([documents.md](documents.md)) | Required; the convert worker is built, parsers and the reading model are not | Decided by the owner on 2026-12-18; OCR noise carries through to answers [2412.02592] |

**Teams:** several people and machines with knowledge of their own.

| Need | sift's answer | Standing, state | Evidence |
|---|---|---|---|
| Knowledge stays on its team's machine and is searched from others | Remote collections: an engine's collections join another home's searches, merged by turns; an engine that does not answer is named in `partial` | Required, built | Scores of separate collections cannot be compared [W2023624732] |
| A GPU for machines without one | Remote agent | Required, built: one agent serves several engines and uses every GPU of its machine | Speed over several GPUs or machines is not measured: O4 |
| A door that is safe on a network | TLS; a token that names the collections it reaches and can be withdrawn | Required before a second party connects; built for the HTTP door, for the agent and for whoever calls them | |
| Seeing only what one may, and proving it | Permissions per document as a filter before retrieval; a log of who asked what; erasure on demand (O6) | Optional, not built | Filtering after retrieval exposed unauthorized text in 86.1% of queries [ACL 2026.trustnlp-main.15]; only deterministic enforcement holds [2509.14608] |
| Growth | 10^5 to 10^9 passages a collection; beyond one machine, more engines | Required, partly | [storage.md](storage.md) |

## 2. Required

| | Requirement | Met when |
|---|---|---|
| R1 | Four calls an agent can hold in mind, answers within a stated size | Definitions under 1,000 tokens; no answer exceeds its size or leaves anything out silently |
| R2 | Words and meaning in every search | Word search equals exhaustive scoring; what a partial answer lacks is stated |
| R3 | 100 ms a call at 10^8 passages [P] | 95th percentile at the engine, also while a sync runs |
| R4 | A sync as fast as the model | Tokens/s within 5% of the model alone [P] |
| R5 | A store that scales and cannot be lost | Reads by range under a deadline; immutable files under a manifest; a kill at any instant leaves the last published state; a first build of 10^8 passages finishes |
| R6 | One engine per home, started by the first call | Later calls reuse it; it ends when idle |
| R7 | Remote agents and remote collections | As local ones in every call |
| R8 | Runs without a GPU, and shares one | A sync makes words searchable without a model; meaning from a remote agent or a small model; the GPU is free again once nothing waits for the models |
| R9 | No change takes a store out of service or repeats valid work | A new version of the rules is derived beside the state that serves; an unchanged passage is not encoded again |
| R10 | A door on a network is safe | TLS; tokens that name their collections and can be withdrawn |
| R11 | Reads the documents of professional work: office files, PDF, mail, scans | Their text, tables, formulas and figures are found and cited by page; a model's reading is marked |
| R12 | Ranks with a model | A ranking model after fusion on every search; the search waits for it |

What always holds, each with its test:

| | Invariant | Test |
|---|---|---|
| I1 | A reader sees one whole state per collection; a published file never changes | In the gate |
| I2 | A crash at any write of a publish leaves the last state whole | In the gate; for merges owed |
| I3 | A file changed at any byte is refused as damaged, never misread | In the gate |
| I4 | Word search equals scoring every passage unless `partial` says otherwise | In the gate |
| I5 | An answer never exceeds its size and names what it left out | In the gate |
| I6 | Every line of a text lies in exactly one passage | In the gate |
| I7 | Every wait has a deadline or ends where no sign of life comes; every queue and cache has a bound | By review only |

R1 and R3 to R8 spell out the owner's five musts; R11, R12 and the idle GPU of R8 were decided by the owner on
2026-12-18. Three were added because the four views above need them: R2 (trust in an answer), R9 (a knowledge base
whose encoding takes 33 hours) and R10 (remote collections beyond one's own machines). To confirm.

## 3. Optional, in the order of expected value

Each is built only after its test shows the gain.

| | Part | Test that admits it |
|---|---|---|
| O1 | The agent test: an agent answers questions over a public corpus through the calls, variants compared in pairs | It is the only proof of the first must. Decides: a sentence or a mark for weak answers, a list cut where scores fall, spans named as seen returned as addresses, plain lines against JSON |
| O2 | `like`: search by a document's stored codes, no model run | Used in the agent test more often than it misleads |
| O3 | `all` with an exact total, `order`, OR | On questions that ask for every match in a legal collection, an agent with `compact` and a larger `size` misses matches |
| O4 | Several GPUs or machines on one queue, one agent for several engines: built with the agent | Tokens/s add up within 10%: not measured |
| O5 | Inflections and compounds of German words at query time | Fused nDCG@10 on the German sets rises by .005 [W79758414] |
| O6 | Permissions per document, an access log, erasure on demand | A collection whose documents differ in who may read them |
| O7 | Further file types through a converter command of the owner's, run outside the engine | A collection with a format [documents.md](documents.md) does not read |
| O8 | `goal`: the caller's task, read by the ranking model beside the query | Ranking against the task and not the sub-query alone cut searches [2610.35840, 2611.32917]; decided in the agent test |

## 4. Left out

| Left out | Because |
|---|---|
| Graphical interface | Decided 2026-12-17; one would be a client of the HTTP door |
| Connectors to remote sources | A synchronized folder is the source; sift lists and reads folders |
| Picture vectors for pages and figures | Figures enter as text first ([documents.md](documents.md) 2) |
| Links, backlinks, mentions | Decided by the owner; a field that holds a reference is a filter |
| Search modes, query rewriting, answer writing | The caller is a model and does that; one fused query serves all, at the price that fusion ranks below its better leg on 13-48% of queries [2610.30612] |
| Generated index content: summaries, context lines, graphs | A model call per passage gained nothing over a free heading path under a strong retriever [2603.23533]; graph indexes hit construction walls and stay below BM25 [2607.26497] |
| Overlap, title lines, late chunking | None helped [M 4]; late chunking lowered recall elsewhere too [2603.23533] |
| Token-saving notations instead of JSON | Up to 27% fewer tokens for 9-14 points of accuracy [2605.29676] |
| Own GPU kernels | +31% at the price of `unsafe`; TensorRT gives 2.35 times without [M 6] |
| File watcher, change journal | Nothing runs between calls; freshness is the call `sync` |
| A vector index built or re-clustered over a whole collection | Clusters per segment need no global pass ([storage.md](storage.md)) |
| Memory mapping | A page fault carries no deadline and returns no error |
| From sift 3: importing its stores, switching collections off, live panels, the update check, the bench command | Unused, or replaced by `status` and the harness outside the repository |
