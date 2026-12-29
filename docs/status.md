# Status

**Not ready for a release.** The engine works and meets its speed bars; scans, installing it on other machines,
and the proof and review pass are open.

The branch v4 on 2026-12-29: 30 issues open, 244 closed; 103,976 lines in twenty crates, 7,873 tests. Decisions:
[AGENTS.md](../AGENTS.md). Numbers: [evidence.md](evidence.md).

✅ done · 🟡 partly · ❌ open

## What a release still needs

| | Area | Works | Missing |
|---|---|---|---|
| ✅ | Store, sync, search | Segments under manifests; a sync on one pool; search by words, meaning and ranking | What it costs to check a quoted text in every passage of a large segment is not measured |
| ✅ | The doors | Command line, HTTP with TLS 1.3 and scoped tokens, MCP over stdio with cancel and progress, checked with the official client for Python; a search that nobody waits for any more is taken back and stops; a search does not wait out a load that runs long: it answers by words and says so | A caller that only hangs up is not noticed before its answer is written |
| 🟡 | Models and their agent | One agent a user and machine places every model, on a card where it fits; a worker that no longer moves is ended and its place tried again later; a sync waits for an agent that does not answer; a passage that ends the worker is left out alone, the sync goes on and every later sync asks for it again by itself; a package's files are read again once their check is a day old | A real hang was never produced; on eight and more cards a wave of work loads copies that run nothing [#760](../../../issues/760) |
| 🟡 | Documents | Word, Excel, PowerPoint, PDF text, mail, archives; pages read by a model inside the sync, a document entering once when its pages are read | Scans at the measured rate, pictures and tables on pages [#222](../../../issues/222) [#224](../../../issues/224) [#282](../../../issues/282) [#283](../../../issues/283); the older binary Office formats, HEIC, 7z and rar are not read |
| ❌ | Installing it | Setup on the developer's machine; model packages fetched by name | A release to install [#501](../../../issues/501); setup that offers the routes fitting a machine [#562](../../../issues/562) [#277](../../../issues/277); Linux checked by hand, last on 2026-12-29; macOS never checked [#498](../../../issues/498); no CI; the run between two instances recorded [#280](../../../issues/280) |
| 🟡 | Scale | 12.4 million passages searched, ten million abstracts built | Four sizes measured and extrapolated [#584](../../../issues/584); the last fold of a first sync [#452](../../../issues/452); a question's encoding [#490](../../../issues/490); build memory with the model worker counted [#347](../../../issues/347); the reference knowledge base of 135 million passages, last of all |
| ❌ | Proof and review | The commit bar on every crate; ten crates and the gate tool mutated once | Mutation and attack for what changed since and for the rest [#195](../../../issues/195) [#197](../../../issues/197) [#180](../../../issues/180); whole crates read first [#599](../../../issues/599); structure and tests questioned once [#731](../../../issues/731) [#743](../../../issues/743); the audit of the GPU runtime's boundary [#477](../../../issues/477) |
| ❌ | Documentation | The concept and the pages on store, engine and interface | Overhauled for a release [#730](../../../issues/730) |

## Bars

| | Bar | Target | Measured |
|---|---|---|---|
| ✅ | Tokens a second in a sync | 344,000 | 377,695 |
| ✅ | The model beside a sync | 96% of the worker alone | 96.0% |
| ✅ | GPU memory after the last call | free within five minutes | free |
| ✅ | Ranking, fused nDCG@10 on 12 sets | rises as screened | .7433 to .7679 |
| ✅ | Live segments, first sync of ten million abstracts | under 64 | 48 |
| ✅ | Engine memory in that sync | 4 GB besides the cache | 3.4 GiB at the peak |
| ✅ | Door and status on 12.4 million passages | | 205 ms and 159 ms |
| 🟡 | A search on 12.4 million passages | under 400 ms at p95; the vectors within 15 ms | median 93 ms, p95 137 ms; the vector step 28 ms |
| 🟡 | Vectors by cluster, recall@200 | .953 | .952 on 3 million vectors; 12.4 million owed |
| 🟡 | The last fold of a first sync | a small share of the sync | 11 times as fast on one file; the whole sync not timed |
| 🟡 | Pages a second of the reading model | 10 on a GPU, end to end | plain text 20.2, small print 4.6, maths with a chart 3.6 |
| ❌ | Proof | every function mutated and attacked | ten crates and the gate tool, once |

## Open issues

Each issue says what it needs and when it is done. 🖥 needs the GPU · 👤 waits for the owner.

**1 Tests and gate** · [#180](../../../issues/180) proof owed at the bar · [#403](../../../issues/403) a coverage run that stalled says so

**2 Runtime** · [#195](../../../issues/195) proof of model, infer and encode · [#197](../../../issues/197) the whole gate passes · [#277](../../../issues/277) what the project prepares for the last step on a user's machine 🖥👤 · [#280](../../../issues/280) a remote worker runs every model 🖥 · [#477](../../../issues/477) the boundary to the GPU runtime · [#498](../../../issues/498) the fast route on a Mac · [#501](../../../issues/501) the release avenues 👤 · [#562](../../../issues/562) setup offers the GPU routes that fit · [#732](../../../issues/732) what the rework of the model side left owed · [#741](../../../issues/741) a batch given up is left out and the sync goes on · [#748](../../../issues/748) losses and absences kept in one way · [#749](../../../issues/749) a search does not wait out a load that runs long · [#760](../../../issues/760) a wave of work on eight and more cards

**4 A build that finishes** · [#347](../../../issues/347) peak build memory

**5 A search that scales** · [#452](../../../issues/452) the tail of folding vector files · [#490](../../../issues/490) encoding a question takes a flat 34 ms · [#584](../../../issues/584) scaling measured at four sizes

**6 Documents** · [#222](../../../issues/222) pages read many side by side 🖥 · [#224](../../../issues/224) scans end to end on the GPU 🖥 · [#282](../../../issues/282) pictures, charts and tables on pages 🖥 · [#283](../../../issues/283) the engine runs the reading model 🖥👤

**8 Hardening** · [#538](../../../issues/538) tests that run for most of their limit · [#599](../../../issues/599) whole crates read before their mutation run · [#730](../../../issues/730) the documentation for a release · [#731](../../../issues/731) everything questioned once · [#742](../../../issues/742) the seal and the app's lock file · [#743](../../../issues/743) the tests read for what they prove · [#744](../../../issues/744) the gate's tests take less time

No open issue: 3 Ranking.
