# Storage

The design of a store and what it needs to hold terabytes. [store.md](store.md) lists every file as built, its
owner and when it is deleted. Marks as in [README.md](README.md).

## 1. Principles

All built. The pattern is in production at Lucene and Tantivy (segments) and Lance (versions, deletion files,
attached columns), per their documentation.

| Principle | Detail |
|---|---|
| Derived data only | A store is a pure function of its sources, the rules and the model: deleting it loses time, never information. For the reference knowledge base that time is 33 hours of a GPU [M 9], so a store copied while no engine runs is a backup worth having |
| One state per reader | Immutable files under a manifest per state; a manifest counts only with its checksum; publishing is one link that fails if the name exists. A kill at any instant leaves the last published state |
| A file's row comes last | The row that says a file has been read is published together with everything that changed inside the file, the documents that left it included, or after it; the row of a file of records at the end of its sync. A sync that stops in between reads the file again |
| What makes a file fresh | Its size and change time are those of its row, and what its row names is what would read it now: the store holds its content as today's converter reads it, or, for a file that holds others, the row itself names the converter and its version, since what the file holds is told by no content of the store |
| A document enters once | A sync that has a reading model holds a document with pages to read outside every segment until each of them is read or refused ([store.md](store.md), `held/<id>`); then its rows in a segment, its page rows and its catalog row come in one manifest. A file of held documents beside the catalog keeps it converted from the moment it is, and lists the hash of each picture as its pages are drawn, with the pace of the sync; what is read is kept by picture, readers and step, so that a kill costs only the calls in flight and what came since the last manifest. The manifest whose catalog row settles a file, as entered, gone or failed, ends its hold, and a sync releases by name the holds of files it did not meet; a row that only repeats the older version, as a sync notes of a file that changes under it, leaves it |
| Later work attaches files | Vectors attach to a segment in parts; dead rows are a bitmap beside it. No file is rewritten because another derivation finished |
| One row order per segment | Words, vectors and filters address the same rows, so one filter serves every leg |
| One container | Sections in blocks of 64 KiB, or of 4 KiB where a reader asks for one entry at a time, each block with a checksum, and a footer that lists them: a file opens with three range reads and is written front to back, never held whole in memory |
| Explicit reads | Every read is a file range into an owned buffer with a deadline, and is refused once that has passed; a search and a walk over a whole file read with one that never passes. A word ranking borrows a cached block instead of copying from it, one for each word at a time, and the block outlives its place in the cache until it is given back. Blocks go through a cache of 512 MiB a collection, in shards of 8 MiB with a lock each; only those of a clustered vector file and the texts of a page file and of a file of held documents are read past it, and so is a section that its reader holds whole in memory (the centres of the clusters, a filter, a sparse index), 8 MiB at a time, so that it never lies in memory twice. A walk over a whole file (a merge, a fold, a sync's look at the catalog) goes through a cache of its own that reads 64 KiB ahead. The files of a store stay open between reads, at most 512 handles, and are closed before a file is moved or removed. Nothing is memory-mapped |
| Merges only bound | Eight segments of one size become one, during a sync and after it; a segment whose dead rows pass a fifth is written again. A merge changes no exact result |
| Removal | A removed document is unreadable at once; its bytes stay until its segment is written again |

## 2. What terabytes need

Required, in the order in which they block the reference knowledge base [M 9]. Each number marked [P] is a
proposal until its test has run.

**First, what a first build needs to finish at all.** All four are built, tested on small stores and
run by hand on 320,000 records; their numbers at size are owed ([status.md](status.md)). "Before" is the state
at commit c29e26e.

| Change | Before | Design, as built | Done when |
|---|---|---|---|
| Merges during a sync, and streaming | Segments were born with 32,768 rows and merged only after the whole sync: about 4,100 segments at 135 million passages. A merge built its files in memory, so a segment of a million rows was final | Merges are a stage of the sync and run again after it: two at once, and beyond 32 live segments one more for every eight, up to six or a quarter of the threads; a merge reads and writes in steps of 8,192 rows and term by term; a segment is final at 2^24 live rows [P]. While a sync encodes, the encoding takes segments up to sixteen segments' worth of rows at a time, and the rest merge while they wait (#436) | A merge's memory does not grow with the segment; a search never meets more than 64 segments [P] |
| The catalog read by pages | Feared from the first design; the code already read by pages | Catalog files are sorted in blocks with a filter per file; a snapshot keeps the block index only and takes over the files a publish did not change. What still grows with the documents: 16 bytes per path a sync has listed | Opening and publishing cost the same at 10^5 and 10^8 documents |
| Row tables and dictionaries read by range | Opening a segment loaded its whole row table (20 bytes a row) and dictionary (113-427 bytes a passage [M 8]) into memory: tens of GB at 10^8 passages | A sparse index in memory (the content of every 128th row, the first term of each block of about 4 KiB), the rest read by range, as search engines hold their term dictionaries | Memory per 10^8 passages under 4 GB [P] besides the cache |
| No change empties a store (R9) | A store derived under other rules is opened empty; a store of another model is refused | Each segment names the rules of its rows; while older ones remain, a sync derives every content into new segments and marks the older copy dead in the same manifest; a passage's key is stored beside its row, so that an equal passage takes its sign bits and code from the older segment. Not built and not planned (the owner, 2026-12-22): another model beside the serving one. A store of another model is refused, and the collection is added anew; a collection's dimensions are set when it is added (#213) | A change of rules on a sample encodes under 10% of the passages again; searches answer throughout |

**Then, what makes a search fast at that size.** Not built, but for the block size:

| Change | Today | Design | Done when |
|---|---|---|---|
| Vectors found without a full scan | Each vector file's sign bits are scanned whole, and 1,600 candidates per file are ranked by codes read one at a time, each read a block of 1 MiB. Cost grows with rows and with files: 17 GB of sign bits [M 9] | One candidate budget per search across all segments. A complete segment of 2^13 rows or more groups its rows by hierarchical k-means over its own vectors (fan-out 64, clusters of 64 rows at most, 35 on average). Built (#206): a merge or a join that completes such a segment writes it clustered in one stream, through a coarse tree trained on a sample and runs sorted on disk, in memory that does not grow with the segment; each row is filed by descending the tree. A row lies in its cluster as the sign bits of the first 512 dimensions of its difference from the centre, with two correction terms: 72 bytes a row in place of 128 bytes of sign bits. Codes lie in a section of their own, read for the 3,200 best estimates only. Clusters and codes are checked in blocks of 4 KiB, not of 64 KiB. The centres are 8-bit codes, 29 bytes a row, held in memory [P: on disk behind a coarse level they cost three points of recall@200]. Probing goes on until 600,000 entries were read, or 16,000 rows that pass the filter. The word search's 50 best are scored by their vectors too. Smaller segments are scanned whole, so fresh text is always found. Nothing spans segments. Built (#207): the clusters of all segments are read in one order by their centres; with a filter the entry budget grows by the share of rows that pass, a cluster none of whose rows pass has no sign bits read, and where at most 3,200 rows pass each is scored exactly by its code | Measured on 12.6 million vectors ([evidence.md](evidence.md) 16): recall@200 of .953 and fused nDCG@10 within .002 of the full scan at 47 MB read per phrasing, and .969 and within .002 at 29 MB with a filter that passes 1% of the rows, when each cluster is read exactly and the centres are in memory; 368 MB in today's blocks. Owed: 15 ms warm [P], and the time to cluster a segment |
| Words gathered without work per row | Per phrasing, the filter is built anew over every row, whole lists are read, and bounds are sorted for every range | The filter is built once per search; lists are decoded inside the blocks of the cache, and only the ranges that can still enter the result; ranges without any of the words are never touched | Postings read and scored per search grow with the result, not the collection |
| Text compressed across documents | LZ4 in frames of whole lines up to 32 KiB within one document (typically one frame per document): .58-.74 on the earlier mixed samples [M 8], .78-.80 on the two corpora of M5.05 [M 5] | Zstandard in frames of 64 KiB that span documents, level 3 by default (1-9 at most), pure-Rust mzstd: measured .36-.40 of the text, about 50 GB of the reference knowledge base; per-document trained dictionaries measured no smaller and slow to write. Decided by the owner 2026-12-20 [M 5]; built by #210 | A span is read in under 1 ms (37-58 us measured) |
| Fields in columns | Every field value is a term; a range enumerates the terms under the field's name. On field-rich records the dictionary is 48% of the word index [M 8] | A typed column per field that holds only the rows with the field, as Abadi proposes for wide and sparse data (CIDR 2007), with the smallest and largest value per 128 of them; no value is a term. Measured first in segments of 16 million rows, where ordinary words no longer weigh | Word index of 350 bytes a passage [P]; a range over ten million distinct dates within the constrain step |
| Block size by section | Built (#491): a section lies in blocks of 64 KiB, in blocks of 4 KiB that the cache keeps, or in blocks of 4 KiB read past it, as its entry in the footer says, and adjacent blocks that the cache lacks are read as one range of up to 8 MiB. Kept in small blocks are the rows, dictionary and list heads of the word files, the places of documents and of frames, the marks and the fields of the text files, and the entries and rows of the catalog: a question used 0.04 to 16% of the blocks of 64 KiB it read for them ([evidence.md](evidence.md) 7). The members, sign bits and codes of a clustered vector file and the texts of a page file and of a file of held documents are the ones read past the cache; a search asks for many of them at once, and what lies within 16 KiB of each other is one read, in which only the blocks asked for are checked | The word lists stay in blocks of 64 KiB: small ones halve the bytes again and double the reads. Blocks of 1 KiB for the members read 9% less, which a third size is not worth | A question by words reads 11.6 MiB in place of 36.4 ([evidence.md](evidence.md) 7); a phrasing by meaning reads 36 MiB where blocks of 64 KiB read 274, on 3 million vectors ([evidence.md](evidence.md) 16) |

What supports the vector design: clusters with one-bit codes and rescoring run in production
([DiskBBQ](https://www.elastic.co/search-labs/blog/diskbbq-elasticsearch-introduction): hierarchical k-means, made
for memory below the vectors' size and, by its vendor's numbers, built ten times faster than a graph). On a GPU
they reached three times a graph index's throughput at recall .95 and were built 14.7 times faster [2602.23999].
Graphs fragment under selective filters where partitions can adapt [2601.01291]. Re-clustering locally replaces
global rebuilds [2410.14452, 2411.00970]. What it costs: a row is clustered again at each merge above the bound,
about three times in its life; a clustered file is written in two passes. The test decided what it needs beyond
that ([evidence.md](evidence.md) 16): correction terms [2405.12497] without a rotation; smaller clusters rather
than rows filed in two clusters, as DiskBBQ does; and the bits of the first 512 dimensions, not 256, which the
model is trained to allow [2205.13147].

A damaged file costs its segment only, the answer says so in `partial`, and the next sync derives the segment again
([store.md](store.md)). A merge checks free space before it writes, since it writes before it deletes: it starts only
when the free bytes exceed the segment files it rewrites, the vector files among them counted twice, plus a tenth, and
otherwise waits with both numbers in the report's note, while smaller merges that fit go on. Merges that run at once
need the space of all of them: one that lacks only that waits until another has ended, and is not reported.

## 3. Sizes

| Per passage | Today [M 8] | Target [P] |
|---|---|---|
| Text | 454-1,153 bytes, .58-.74 of the text | .35 of the text |
| Word index | 307-889 bytes | 350 bytes |
| Vectors | 1,152 bytes at 1,024 dims, 576 at 512 | the same |
| In memory per 10^8 passages | Before: 2 GB of row tables and 11-43 GB of dictionaries, besides the cache. Now the centres of the clusters, their sketches, the blocks' checksums and sparse indexes: 4.5 GB, reckoned from a store of 12.6 million passages ([evidence.md](evidence.md) 28) | 4 GB besides the cache |
| The reference knowledge base | 360 GB | 270 GB |

The vectors are the largest part and the only one a setting changes: 512 dimensions halve them for .007 of fused
nDCG@10 [M 3]. Passages twice as long halve them too, but put less usable text into an answer [M 4]. Searching by
meaning at full speed wants the sign bits in memory: 17 GB for the reference knowledge base, half at 512
dimensions.

## 4. An own format

The format is sift's own because every leg shares one row order and one filter, impacts stay free of collection
statistics, later derivations attach files, and every read carries a deadline. It is small (two crates of about
1,300 and 2,000 lines) and its word search equalled the exhaustive reference in the tests of commit c29e26e.

It has not been compared with Tantivy or Lance on the same data. The tripwire: if, on the reference knowledge base,
word search misses its 15 ms or the word index stays above 500 bytes a passage after the changes above, Tantivy
replaces the word index.
