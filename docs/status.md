# Status

**Not ready for a release.** The engine works and meets its speed bars; scans, installing it on other machines,
and the proof and review pass are open.

The branch v4 on 2026-12-30: 31 issues open, 258 closed; 104,095 lines in twenty crates, 7,901 tests. Decisions:
[AGENTS.md](../AGENTS.md). Numbers: [evidence.md](evidence.md).

✅ done · 🟡 partly · ❌ open

## What a release still needs

| | Area | Works | Missing |
|---|---|---|---|
| 🟡 | Store, sync, search | Segments under manifests; a sync on one pool; search by words, meaning and ranking | Quoted text takes 1.8 s at p95 on 12.6 million passages, where an index that holds the places of words takes 14 ms [#778](../../../issues/778) [#779](../../../issues/779) [#780](../../../issues/780) |
| ✅ | The doors | Command line, HTTP with TLS 1.3 and scoped tokens, MCP over stdio with cancel and progress, checked with the official client for Python; a search that nobody waits for any more is taken back and stops; a search does not wait out a load that runs long: it answers by words and says so | A caller that only hangs up is not noticed before its answer is written |
| 🟡 | Models and their agent | One agent a user and machine places every model, on a card where it fits; a worker that no longer moves is ended and its place tried again later; a sync waits for an agent that does not answer; a passage that ends the worker is left out alone, the sync goes on and every later sync asks for it again by itself; a package's files are read again once their check is a day old | A real hang was never produced; on eight and more cards a wave of work loads copies that run nothing [#760](../../../issues/760) |
| 🟡 | Documents | Word, Excel, PowerPoint, PDF text, mail, archives; pages read by a model inside the sync, a document entering once when its pages are read | Scans at the measured rate, pictures and tables on pages [#222](../../../issues/222) [#224](../../../issues/224) [#282](../../../issues/282) [#283](../../../issues/283); the older binary Office formats, HEIC, 7z and rar are not read |
| ❌ | Installing it | Setup on the developer's machine; model packages fetched by name; an engine and its agent run as two instances behind TLS, the agent ended and started again during a sync | A release to install [#501](../../../issues/501); setup that offers the routes fitting a machine [#562](../../../issues/562) [#277](../../../issues/277); Linux checked by hand, last on 2026-12-29; macOS never checked [#498](../../../issues/498); no CI; an engine and an agent on two machines never run |
| 🟡 | Scale | Measured at four sizes up to 12.4 million passages: a first sync in under two hours that ends a second after its last passage, a search at 57 ms at the median, a sync with nothing changed in 3.5 s; what that says of 135 million passages is in [evidence.md](evidence.md), section 22 | Comparing every cluster centre grows with the store and is reckoned to make the search by meaning 200 to 280 ms at 135 million passages [#763](../../../issues/763); held to one core the word search still needs two to three times the time of Lucene [#764](../../../issues/764); the engine's memory [#765](../../../issues/765); the four sizes measured again [#781](../../../issues/781); the reference knowledge base itself, last of all |
| ❌ | Proof and review | The commit bar on every crate; ten crates and the gate tool mutated once | Mutation and attack for what changed since and for the rest [#195](../../../issues/195) [#197](../../../issues/197) [#180](../../../issues/180); whole crates read first [#599](../../../issues/599); structure and tests questioned once [#731](../../../issues/731) [#743](../../../issues/743); the audit of the GPU runtime's boundary [#477](../../../issues/477) |
| ❌ | Documentation | The concept and the pages on store, engine and interface | Overhauled for a release [#730](../../../issues/730) |

## Bars

| | Bar | Target | Measured |
|---|---|---|---|
| ✅ | Tokens a second in a sync | 344,000 | 377,695 |
| ✅ | The model beside a sync | 96% of the worker alone | 96.0% |
| ✅ | GPU memory after the last call | free within five minutes | free |
| ✅ | Ranking, fused nDCG@10 on 12 sets | rises as screened | .7433 to .7679 |
| ✅ | Live segments, first sync of ten million abstracts | under 64 | 57 |
| ✅ | Memory in that sync, engine and model worker together | 4 GB besides the cache | 3.62 GiB at the peak |
| ✅ | Door and status on 12.4 million passages | | 204 ms and 305 ms |
| ✅ | A search on 12.4 million passages | under 400 ms at p95 | median 57 ms, p95 97 ms before the word ranking left ranges early; its words step 3.3 / 29.7 ms then, 2.8 / 17.6 ms since ([evidence.md](evidence.md), section 23) |
| ✅ | Vectors by cluster, of the exact best 10 and 200 | .95 and .90, on questions like and unlike the store's content | .963 and .900 at 12.4 million passages unlike, .990 and .947 like; .957 and .906 at 926 thousand; .963 and .920 at 90 thousand |
| ✅ | The final answer against exact vectors, nDCG@10 | within .003 | .6707 against .6705 at 12.6 million passages, .7141 against .7151 at 1.09 million, .7321 against .7311 at 249 thousand |
| ✅ | The last fold of a first sync | a small share of the sync | one second of 6,953 |
| 🟡 | Pages a second of the reading model | 10 on a GPU, end to end | plain text 13.9, small print 3.3, maths with a chart 3.0 on 2026-12-30; 20.2, 4.6 and 3.6 before the models moved to the agent [#224](../../../issues/224) |
| ❌ | Proof | every function mutated and attacked | ten crates and the gate tool, once |

## Open issues

Each issue says what it needs and when it is done. 🖥 needs the GPU · 👤 waits for the owner.

**1 Tests and gate** · [#180](../../../issues/180) proof owed at the bar

**2 Runtime** · [#195](../../../issues/195) proof of model, infer and encode · [#197](../../../issues/197) the whole gate passes · [#277](../../../issues/277) what the project prepares for the last step on a user's machine 🖥👤 · [#477](../../../issues/477) the boundary to the GPU runtime · [#498](../../../issues/498) the fast route on a Mac · [#501](../../../issues/501) the release avenues 👤 · [#562](../../../issues/562) setup offers the GPU routes that fit · [#760](../../../issues/760) a wave of work on eight and more cards

**4 A build that finishes** · [#765](../../../issues/765) the engine's memory at the reference size

**5 A search that scales** · [#763](../../../issues/763) the search by meaning keeps its recall and its time as a store grows 🖥 · [#764](../../../issues/764) the words step of a long question at the reference size · [#775](../../../issues/775) a few answers ordered differently between runs with the reranker · [#778](../../../issues/778) a word keeps its places when the text is cut · [#779](../../../issues/779) the word file holds the places of each word · [#780](../../../issues/780) quoted text found by the places of its words · [#781](../../../issues/781) the four sizes measured again, and the docs 🖥

**6 Documents** · [#222](../../../issues/222) pages read many side by side 🖥 · [#224](../../../issues/224) scans end to end on the GPU 🖥 · [#282](../../../issues/282) pictures, charts and tables on pages 🖥 · [#283](../../../issues/283) the engine runs the reading model 🖥👤

**8 Hardening** · [#538](../../../issues/538) tests that run for most of their limit · [#599](../../../issues/599) whole crates read before their mutation run · [#730](../../../issues/730) the documentation for a release · [#731](../../../issues/731) everything questioned once · [#743](../../../issues/743) the tests read for what they prove · [#744](../../../issues/744) the gate's tests take less time

**Without a milestone** · [#770](../../../issues/770) every command, flag and setting earns its place 👤 · [#771](../../../issues/771) the packer's tables by a maths crate in pure Rust · [#772](../../../issues/772) a name for the process that holds the models 👤 · [#773](../../../issues/773) call widths measured on the device, pages ahead of need 🖥

No open issue: 3 Ranking.
