# Interface

One typed request model with three encodings, the doors: command line, HTTP and MCP. Marks as in
[README.md](README.md).

## 1. The calls

| Call | Does | Inputs | State |
|---|---|---|---|
| `search` | Locates the spans that answer a query, by words and meaning together | `query`: one phrasing or up to 20; `where`; `collections`; `size` | Built |
| `read` | Returns exactly the lines asked for, a document's outline, or the lines that hold a text | `pointers`: up to 20; `outline`; `find`; `size` | Built |
| `collections` | Orients: each collection's source, size, fields with their kinds and common values (of more than 50, the 50 that most passages have, the most widely held first, and as `more_fields` how many more there are), as `note` whether values of removed documents may still be counted, and how far meaning is encoded | | Built |
| `sync` | Brings collections in line with their sources and reports what changed, counted in documents | `collections`; `wait` for words, meaning, pages or nothing, at most 24 hours | Built |

The common values of a field are summed from the 64 most frequent values each segment keeps (a value over 256 bytes
is counted and never kept). The count of values is exact while every segment keeps all of its values; otherwise it
is the most that any one segment counted, up to 10,000. The values of removed documents are taken off while a
segment holds at most 1,024 removed passages; past that they may still be counted until the segment is merged, so
that no value that lives is ever hidden, and `note` says so. `collections` reads no living document for it.

An agent sees these four and nothing else: sift 3 offered five tools with 40 inputs, sift 4 offers four with 14.
Shorter tool lists are chosen from more reliably (93.1% against 87.1% [2605.24660]), and the gain of a
locate-and-read interface lies in the interface itself [2608.06305]. Adding, removing, moving a collection to
another folder, the model, the doors, `status`, `serve` and `stop` are the operator's and exist on the command
line only.

Required, and built since 2026-12-18 (each reason describes the state before):

| Addition | Why |
|---|---|
| `search` with `compact`: hits by address, title and heading path, without text | A survey of 40 candidates fits one answer. Today a 4,000-character answer holds two or three spans and lists the rest as bare addresses that cannot be judged |
| `fields` on `search` and `read`: the named fields of each document | A date, an author, an address or a version to cite [W2143552639]; today no answer carries a field |
| The definitions say what the calls do with their input | `search` does not name its limits (2) and `collections` does not show that it answers the fields, so an agent learns neither |
| A phrasing longer than 2,000 characters is accepted | A pasted paragraph is a query: 39 of 400 legal questions were refused [M 7] |
| Empty parts of an answer are left out | `"partial": null` and empty lists cost tokens in every answer |

## 2. The query

One string, as agents already write searches [2602.05975]:

- Bare words rank passages by how many of them they hold and how rare those are; by meaning the phrasing is read
  whole.
- `"quoted words"` must occur in that order, `-word` must not occur, `prefix*` finds words that start so; a prefix
  holds two letters or digits at least, and a `*` anywhere else is refused, as is a prefix in a script that is read
  letter by letter (Chinese, Hiragana, Thai): its words are found without the `*`. A prefix stands for the 64 words that
  most passages hold, and all prefixes of a question together for at most 1,280 words; `partial` says when there
  were more.
- `where` is an expression over a document's fields and marks:
  `year >= 2024 and (tags = ml or tags = nlp) and not draft`. A field's name stands in quotes where it holds a space,
  a parenthesis, a quote mark, `<`, `>` or `!`, as in `"date created" > 2024`; a field whose name holds `=` is not
  kept, and the report of the sync names it. A comparison stays within one kind. A number written in digits compares
  exactly, at any length, and with an exponent as floating point, and meets only values that are numbers. A date
  compares part by part as numbers, and a shorter one stands for all that begin so: `day = 2024-05` meets every day
  of that month. A date is `2024-05` or `2024-05-20`, a time follows it after a `T`, or a whole day after a space,
  and may end in a zone: `2024-05-20T08:00`, `2024-05-20 08:00:00.5 +02:00`; a day with a time may be written without
  marks, as `20240520T080000`, and is the same instant. Eight digits alone are a number beside a number and a day beside
  a date: `day = 20240520` meets `2024-05-20` and `20240520T080000`, and `day = 2024-05-20` meets `20240520`. Any other form (`20.05.2024`,
  `May 2024`) is text. A time compares as it is written, its fraction of a second and its zone left aside:
  `day = 2024-05-20` meets `2024-05-20T00:30+02:00`, the day the document names, though that moment is still the 19th
  in UTC. Other words compare as text with text, and under `=` a `*` stands for any letters. A value in quotes,
  single, double or typographic (“ ”, „ “, ‘ ’, « »), is taken as written, `*` included, and compares as text with
  every value; inside, the quote mark is written twice. An apostrophe inside a word, as in `title = don't`, is no quote
  mark. Marks that cannot be seen count for nothing, in a filter as around the words of a question. A field that no searched collection holds is refused, naming the fields they do hold; of more
  than 20, the 20 nearest by name and how many there are. Where a searched collection lies on another engine, was
  never synced or is searched in part, `partial` names the collections that lack the field instead.
  `marked` keeps spans whose text a model read or described, and `not marked` excludes them.
- Several phrasings may restate one need or ask different things; they are encoded as one batch and answered
  together.
- Limits today: the first 64 words of a phrasing count as words, also where it is written without spaces, and the
  first 64 words in quotes are asked for as phrases, a text quoted twice counting once; `partial` says when there
  were more. A quoted text that begins behind the first 64 words is not applied, and `partial` says so. Of one piece
  with more parts than are left, as a long name in camel case or with dots, the whole piece as it was written is looked up first, then its parts
  up to the bound. Words left out with `-` are kept however many there are. `OR` and `AND` are read as nothing (a real
  OR is O3 in [scope.md](scope.md)); only single words can be left out, not quoted text. A number too large to
  compare, as `1e999`, is refused in a filter.
- Every error names the input at fault and what would be valid.

A document's address is `collection/path`, a record's `collection/path#key`, where the key is the record's id or,
without one, its line; `:first-last` adds lines. Within a record's key, `%`, `#` and `:` are written `%25`, `%23`
and `%3A`, so a hit's `at` is always a valid pointer and reads back the same record. A record is replaced by writing
its file again: the same id in two files is two documents.

## 3. The answer

```json
{"partial": "meaning covers 62% of the passages",
 "absent": {"delegatoin": "delegation"},
 "hits": [{"at": "handbook/it/vpn.md:41-67", "under": "VPN access > Windows", "for": [0],
           "copies": ["archive/2025/vpn.md"], "text": "..."}],
 "omitted": {"size": ["hr/travel.md:8-40"], "more": 3}}
```

| Rule | Detail | Standing, state |
|---|---|---|
| Signals first | `partial` says what the answer lacks and why: a deadline, passages not yet encoded, a collection whose store holds nothing yet (`sync` fills it), a collection or engine that did not answer, a model that did not answer, is full of other calls or refused the question (with its reason, but for a caller with a token), a collection searched in part until its next sync because a file of its store cannot be used. `absent` names query words and quoted texts no passage holds, with the nearest indexed word; it names nothing while a searched collection lacks a part or cannot be opened. Both precede the hits, because harnesses cut at the end [2610.36114] | Cited, built |
| Spans, not passages | Adjacent passages of a document merge into one span with its heading path; `at` is the address `read` takes | Built |
| A stated size | `size` in bytes caps what an answer holds, default 4,000: its addresses, headings, texts, copies and fields, and what `partial` and `absent` say. The keys, quotes, escapes and numbers of the JSON around them come on top. At that size, at 200 words a passage, 84% of questions get a relevant passage's text within it [M 4]. Spans enter best first, by turns among the phrasings, one per document before any second; what does not fit is listed as addresses, then counted. A span longer than the size left keeps as much as fits around the words that matched in its best passage, or from the beginning of that passage where only its meaning did, at a character boundary, and the hit carries `cut`: true (as `mark`: true does for text a model read). `match` is the byte of the text at which what matched begins: by it an engine that joins the answers of several cuts a hit around the same place, and a hit of an engine that does not say it is given whole or as an address | Measured, built |
| One answer for several phrasings | A span found for several appears once and names them in `for` | Built |
| Copies | Documents with equal contents are one hit that lists up to ten of the other paths; diverse sources help, copies do not [2608.13956] | Cited, built |
| No scores | The order is the ranking; a score compares nothing across calls | Built |
| Times on request | `timed` on the HTTP door and `--timed` on the command line add `took_ms`: the milliseconds of each step (`parse`, `words`, `encode`, `vectors`, `rank`, `assemble`), for a caller who may search everything and of this engine's own collections. No agent tool offers it | Built |
| Pages and readings | A hit from a paged source names its page, and `read` takes pages; a hit whose text a model read or described carries `"mark": true` (absent otherwise), `read` starts such lines with `~ `, and `where: marked` keeps only marked spans (use `not marked` to exclude them) ([documents.md](documents.md)) | Built |
| `read` | Exactly the lines asked for; `outline`: headings with their line ranges; `find`: the lines that hold a text. Past `size` it stops at a line and names the rest; the headings and places that begin on one line of an outline stay together. A line that is itself longer than `size` is cut at a character, and `note` says that it was cut and how many bytes the line holds, or in an outline the entries of that line; no address points inside a line. `size` holds the addresses, the texts, the notes and the fields of what is read; the first line of the first pointer is always shown, a cut one up to 64 bytes of its text also where the rest leaves no room, and fields asked for are given whole. The pointers of one call share its `size` and one deadline; a later pointer whose first line no longer fits is named among those left out. A document without a line of text says why: its pages wait for the reading model, or it is empty, also when it holds blank lines alone. A document that could not be read, alone or inside another file, gives its reason | Cited, built |

Optional, each decided by the agent test (O1 in [scope.md](scope.md)): a sentence, or a mark on hits that hold none
of the query's words, where an answer is weak; ending the list where scores fall; spans the caller names as seen
coming back as addresses; plain lines instead of JSON.

## 4. Tokens

| Part | Costs | Rule |
|---|---|---|
| Tool definitions | 958 tokens for all four with cl100k_base (981 with o200k_base) [M 8]; under 1,000 | Purpose first, then limits, then one example answer: compact descriptions keep reliability [2602.14878], and a stated return shape moved success by up to 39.5 points for tools offered as code stubs [2611.19123] |
| Server instructions | 251 characters | When to search, how to cite |
| An answer | At most `size`; 4,000 bytes are about 1,000 tokens of English | The caller sets the budget; nothing is cut silently |
| Notation | JSON with short keys | Token-saving notations lose 9-14 points of accuracy [2605.29676]; a schema is tested with real calls before it changes, since success moved from 0 to 97% by schema alone [2609.34971] |

## 5. One server

| Part | Rule | State |
|---|---|---|
| One engine per home | One process owns the home and its stores under a lock and opens a door on loopback; its address, its token and a mark lie in a file only the owner reads. Every `sift` command, every `sift mcp` and every HTTP client is a client of that engine | Built |
| A folder that is gone or empty | A sync whose folder is gone, or lists whole and holds no file but those a system leaves by itself (`desktop.ini`, `Thumbs.db`, `.DS_Store`, `autorun.inf`) where the collection holds documents, changes nothing among them and fails with the way out: bring the files back, or `sift remove` if they are meant to be gone. A folder that cannot be listed for another reason keeps its documents too, and the sync says that reason. A drive that is not connected can leave an empty folder, and the documents, with their vectors, would have to be read and encoded again. One file that is left, also one that sift does not read, shows that the folder is there: the documents of the files that are gone are removed | Built |
| A home that lost its configuration | Opening a home never erases a store: a home whose `sift.toml` is missing, empty or unreadable opens, and `status` names the file at fault and what to do; an engine that runs keeps its collections, its models and the syncs under way while the file is so, and refuses calls with the same sentence until it is whole again. A store folder no collection names is listed by `status` as held, named by no collection, with what to do: `sift add` it again under its name and source, or, where the settings are sound, delete the folder. A collection that leaves the settings while its sync runs keeps its store locked until that sync ends, and one added again meanwhile goes on with it | Built |
| A store that cannot serve | `status` lists a collection whose store cannot be opened with the reason and what to do while the others serve, and an answer of `search` or `read` only says that its store could not be opened and that `sift status` says why; a store whose folder is read-only and a `stop` during a sync each say in one sentence what happened and what to do; a caller that waits for that sync, for the start of the models or for any other answer when `sift stop` comes is told the same and starts no engine anew, while `sift serve` itself ends with success and says in a `note` which command finishes the sync; a sync report and `status` name up to 100 store files left out as unusable and derived again, with the count beyond, and skipped source files are named with their reasons up to the same bound | Built |
| Pages without text | `status` counts for each collection the documents that hold pages without text and those pages, and names up to 20 of the documents with their pages, since such a page is found by nothing it shows; the store keeps the counts, so that a call costs the same whatever the size of the collection, and only after a damaged file, until the next sync, does `status` say that the count is not whole | Built |
| Pages not read | `status` counts in the same way the documents with pages that could not be read, under `pages_unread`, and names up to 20 of them with the number of those pages and the cause of the first. The rest of such a document is found | Built |
| Pages the reading model has yet to read | `sync` answers when words and meaning are done and says under `pages` how many pages of how many documents wait and what happens with them: read as soon as no sync runs, being read (with the pages at work and their tokens so far), no reading model is set, not being read, or the sentence that says why the reading ended. `--wait pages` waits for them, and there the reason is the report's fault as well; where the reading model runs on a slower route than the one set, the report's `note` says so with the reason, as `status` does in `reader_note`. `status` shows the same for each collection, with the pages read, read in part and refused, the pictures a bound left out (`pictures_left_out`), and how many of the read ones came from which model. A figure on a page that holds text counts like a page. The last are counted from the pages' records in the quarter of a second that the naming of documents has, so of a very large collection only in part, which `counted_whole` says | Built (#283) |
| The reading model | `sift reader FOLDER` sets it, `sift reader --none` leaves it out. With `--worker TOKEN@HOST:PORT` it runs on another machine, where `sift-model --package FOLDER --layout FOLDER --listen HOST:PORT --token TOKEN --certificate FILE --key FILE` names its packages, that of the kind `lines` by `--lines FOLDER` and that of the kind `describing` by `--describer FOLDER`; `--certificate FILE` names what vouches for that worker. The same folder lies on both machines, as for the other models: a worker that runs another reading model, or other packages beside it, than the folder here holds is refused, its pages wait, and `status` and the sync say what runs there, what lies here and what to do; a package exchanged there is used once that worker is started anew. The folder holds the model's packages side by side, each under the hash of its contents, and sift tells them apart by their kind: one of the kind `reading`, which reads a region, and one of the kind `layout`, which finds the regions of a page. One of the kind `lines` may lie beside them: with it the text of a page is read line by line, and only tables, charts and formulas go to the reader. One of the kind `describing` may lie there too: it describes the pictures of a page, each at its place. `status` says which of the two the worker runs beside the reader, on another machine too, as in `ready on cpu, with a line model and a describing model`. A package of another kind and whatever else lies there are passed over. A package exchanged in the folder that is set is used once the model is loaded anew: after its idle span, or at once after `sift stop`. On TensorRT `sift reader` makes the folder ready for the GPU: for each of its packages that has no engine for the GPU of this machine it builds one, one after the other and in view, with TensorRT's own builder `trtexec`, which is named by `--builder FILE`, else taken from beside the route's libraries, else from the search path; no part of what setup fetches holds it. It then measures, in view, what each of the folder's models holds of the GPU's memory, the reading and the describing model with every seat full (`sift-model trial`), once for each set of engines, so that the other models leave them their room; a measurement that fails is told with its reason, the folder is set all the same, and the next `sift reader` tries again. The answer says how many engines were built, how many were there and how many were measured. A build that fails is told with its package and what the builder said, and the folder is not set. Engines that another version of TensorRT built count as there: the worker refuses them and says so, and they are deleted by hand. With `--worker` nothing is built here. The model runs on TensorRT or on the processor; where the route set is `rtx` it steps down to the processor and says so. On TensorRT every package of the folder runs on engines that `sift-model engine` builds for it, the line model's too. A folder that lacks a part, holds two of a kind or is one package itself is refused with what is amiss, and so is a part whose contents do not give its name; a model that encodes or ranks is sent to its own command, and a part of a reading model given to `sift model` or `sift ranker` is sent here | Built (#283, #280); by name is still to come |
| Started by the first call | The first call starts `sift serve` as a process of its own; it serves every later call and ends after five idle minutes, never during a sync, or by `sift stop`, which takes the door's file back before it is answered: calls that are open have five seconds to end, and a call that comes meanwhile waits for the home. An engine that was killed leaves its address in the file, and another program, also the engine of another home, may hold that address by then. So a caller first asks the address for the mark, before every call and without the token (`GET /v1/mark`, which the door of this machine answers to everyone, at once however busy the engine is, and the network door to nobody): only a door that shows the mark of the file within two seconds is this home's, and only it is sent the token. What it then answers counts, also a refusal. Where the mark is not shown and nobody holds the home, the caller starts a fresh engine, once: one that ends in the middle of the call that started it is reported at once and not started a second time, and a start that fails is told to every call of the process that waited for it, at once and with the reason where the engine could open no door. While an engine holds the home none is started: the caller asks again for up to twenty seconds, each call by itself, and is then told what it met: a door that did not answer (try again), a door without this sift's mark (it may be an older sift whose process has to be ended), or no door file (an engine that starts or ends, or another command, holds the home: try again); `sift stop` does the same. The model leaves the GPU after five idle minutes and the worker ends with the engine ([engine.md](engine.md) 4). Build servers work so: the client starts the server when none runs, and it stops when idle ([Bazel](https://bazel.build/run/client-server)) | Built; measured with a real model (#192, #331) |
| A call that sift prints | It names the home where a plain `sift` would go to another one: `next` holds the whole call, as `sift --home "FOLDER" sync notes`, with the folder in full and quoted for a shell, and it works as it is printed. After a folder is added it is `sync`, after a remote collection `collections`, since a token need not be allowed to sync. After an error, a report or a `status` that advises a plain call one line on the error output says how a call for this home begins. What a caller on a network is told holds no path of the serving machine: it reads what it asked wrongly in full, and of everything else only that its operator has to look | Built |
| A model by name | `sift setup` brings the packages the project provides (7); `sift model NAME` and `sift ranker NAME` set one that is here (with `--worker` its recipe and its tokenizer are enough), and where it is not they fetch nothing and say that setup brings it. The files are fetched over HTTPS from their pinned revision into the home's `packages` folder, each checked against its length and hash; a download that broke off goes on from the bytes it holds, also when the server answers with the whole file; a server that brings less than 2 KiB a second over 30 seconds is cut off; the package is put in place only when its contents give its name, and a second fetch of it at the same time is told that one runs. A folder is taken as before. `sift-model fetch NAME --to FOLDER` does the same on a worker's machine. Proxies named by the environment are not used | Built (#275): `voyage-4-nano` embeds (#276), `multilingual-reranker-base` ranks (#281) |
| A model that fails in the middle | A fault of the model's runtime during a sync costs that batch, not the sync: the model is ended, started anew and given the batch again, and the sync report counts the new starts as `restarts`. A batch that fails three times ends the round with what is encoded kept, and the next sync goes on from there. So does a round in which the model ended more than five times and more than once in twenty batches. A vector that was no number at first and sound at the second try is counted as `retaken`. The runtime's own sentence goes to the local caller alone; a caller on a network gets the count. Between the fault and the new start `status` shows the model as failed; how often it was started anew stands in the sync's report, which `status` shows as the last sync of its collection once it has ended | Built (#435, #470); what a remote worker does with its own failed session is owed with #280 |
| A passage without a vector | Where the model answers a passage with no number, or with nothing but zeros in the dimensions the collection keeps, the passage is run once more beside a plain sentence, and only if it fails again while that sentence has its vector is it left out of meaning: words still find it, the sync goes on, and the passage is not tried again until its text or the model changes. The sync report counts the ones it met as `numberless` and names their files as `numberless_files`; a file that takes over a passage judged before is named without counting toward the limit below. What the store holds of them is told at all times, whatever the last sync met: `collections` and `status` count them as `numberless`, and `status` names up to 20 of the files that hold one. A caller on a network gets the count. They are left out only when the encoding has ended well. An encoding that stops leaves none out: more than 100 such passages in one sync stop it, and so does a model that has no vector for the plain sentence either, both with the advice to mend the model or what it runs on, and the next sync tries them again. A sync that is cut short keeps what is encoded, but a segment with such a passage is encoded again from that passage on | Built (#475) |
| Cold start | Words answer at once: a sync indexes its words while the model loads and encodes in the same round once it is ready, its phase saying which of the two runs; a model that does not come leaves the words and the reason. Until passages are encoded, `partial` says that meaning was left out | Built |
| Unattended | Nothing runs between calls: the system's scheduler calls `sift sync`, and a sync that was killed is picked up by the next one | Built |
| MCP | `sift mcp` speaks MCP over standard input and output and forwards each call, up to 16 at once. A line that is not UTF-8 is a parse error and runs nothing. When the input ends, open calls have 60 seconds to be answered; the program then ends with an error that says how many were not | Built |
| HTTP | The same calls under `/v1/` with a bearer token; a second door on a network address on request, which speaks TLS once it has a certificate. Each door has bounds of its own, so that nobody on the network can shut out this machine: 256 connections, beyond which as many again are told to try again (503) and the next is closed at once, and 64 calls with a valid token, beyond which a caller gets 503 too, but for `stop`, which needs no place among them; a call whose caller hung up keeps its place until it has ended. A caller has five seconds to send the head of its call and five for the body of at most 1 MiB; what a refused call still sends is read and thrown away within the same five seconds, so that the refusal arrives. A caller that takes nothing of its answer for 20 seconds is cut off; the time begins anew with every byte it takes, so that a large answer reaches a slow line. Every answer of a door carries `Server: sift`, but for the refusals of a call that is no sound HTTP (400) or whose head is larger than 16 KiB (431), which the HTTP library gives by itself | Built |
| On a network | The second door speaks TLS 1.3 and nothing older, with the certificate and key that `door.certificate` and `door.key` name (`sift door HOST:PORT --certificate FILE --key FILE`). On an address other machines reach it opens with a certificate only: without one, with a file that cannot be read or with a key that does not belong to the certificate, the engine does not start and says what to do, and that `sift door --off` closes the door; the same holds where the address cannot be opened. On a loopback address it may stay plain, as the first door does. A caller that speaks plain HTTP to the TLS door is answered in plain HTTP with status 400 and the sentence that the door speaks TLS only; a caller without TLS 1.3 gets a fatal alert; a greeting has five seconds, after which the caller is dropped. A certificate replaced on disk is shown within five seconds without a restart; a replacement that does not fit is told by `sift serve` and leaves the door showing the one it read before. A sift that calls another sift's door (a remote collection) speaks TLS to every address beyond its own machine: the door's certificate must be vouched for by the certificate its collection names (`sift add NAME --remote HOST:PORT --token TOKEN --certificate FILE`: the authority's that issued it, or the door's own where it signed itself), which then stands in place of the machine's store of trusted certificates and not beside it, so that no public authority can stand in for a private door; where none is named, by the machine's store; no setting switches the check off. A door's own certificate must not be a certificate authority's (basic constraints CA:TRUE, which OpenSSL writes into a self-signed certificate unless told CA:FALSE): sift's callers refuse it and say what the door's operator must do. The machine's store is read by rustls-native-certs: where SSL_CERT_FILE or SSL_CERT_DIR is set in the engine's environment, the certificates it names are used instead of the system's store, as OpenSSL's tools do. A certificate that has expired, one for another name, one no trusted certificate vouches for, a door that speaks no TLS, one that closes during the greeting, one without TLS 1.3 and one that does not finish its greeting in five seconds are each told in one sentence that names the cause and who must do what, and the collection is left out of the answer. Tokens name the collections they may reach and their right to sync and can be withdrawn; a collection that is removed leaves every token's reach, so a later one of its name is not reached; while `tokens.json` cannot be read a network caller gets 503 without a word about the machine, and `status` tells the operator the cause under `tokens`. A named token's caller is told a collection's name, counts, fields and state, never its source; of a collection or a call that fails where it is served only that it did, in one fixed sentence; and of a sync its counts without the files it names. No answer names a file of a store: `partial` says that a collection is searched in part until its next sync, and `status` names the files. The operator's `status` and the local commands keep every reason: built. `status` tells of the certificate and key on disk, under `certificate`, the file, from when until when it is valid (of a chain the latest beginning and the earliest end) and whether it is sound, is not valid yet, ends within 7 days, has ended or does not fit, with what to do; the line is absent where the door has no certificate, and it says what a restart would find, not what the running door shows. The link to a model worker on another machine speaks TLS 1.3 and nothing else ([engine.md](engine.md)); a run between two machines is owed (#280) | Built |

## 6. Settings

One file in the home, `sift.toml`, holds every setting, for a person to read and edit. A key that is absent has its
default, so the file holds only what differs. It is read strictly: an unknown section or key, a value of the wrong kind
and a number outside its range are refused with a sentence that names the key and what is allowed; nothing is ignored.
The commands (`sift add`, `remove`, `move`, `model`, `ranker`, `reader`, `door`) change the same file and leave
everything else in it as written, comments included. `sift config` lists every setting with its value in force and
whether that is the default; it shows no token. A changed setting holds from the next call on, but the network door
opens, moves and closes with the engine: `sift door --off` says so while one runs. The idle span of an engine that a
command started is read when that engine starts. A collection is a section of its own, `collections` followed by its
name, with `folder`, or with `remote`, `token` and `collection`, and with `certificate` where the remote door's
certificate is not vouched for by the machine's store. A home that still holds the configuration of an earlier sift 4
as JSON is refused with what to do. `package = "none"` says that no model is wanted, which `sift setup` then respects;
where no model was ever chosen, it brings the provided one.

| Section | Key | Default | Meaning |
|---|---|---|---|
| `model` | `package` | none | The embedding model's package folder, or none; without it sift searches by words only |
| `model` | `worker` | none | Another machine's sift-model that runs the embedding model, as token@host:port |
| `model` | `worker_certificate` | none | The certificate that vouches for that worker, a PEM file, in place of this machine's store |
| `model` | `idle_minutes` | 5 | Minutes without a call after which a loaded model leaves memory |
| `ranker` | `package` | none | The ranking model's package folder, or none; without it no model ranks what was found |
| `ranker` | `worker` | none | Another machine's sift-model that runs the ranking model, as token@host:port |
| `ranker` | `worker_certificate` | none | The certificate that vouches for that worker, a PEM file, in place of this machine's store |
| `reader` | `package` | none | The folder that holds the reading model's packages side by side, or none; without it pages without text wait |
| `reader` | `worker` | none | Another machine's sift-model that runs the reading model, as token@host:port |
| `reader` | `worker_certificate` | none | The certificate that vouches for that worker, a PEM file, in place of this machine's store |
| `runtime` | `library` | none | The folder that holds ONNX Runtime, in place of the one `sift setup` brings |
| `runtime` | `device` | cpu | The route the models run on: tensorrt or rtx on an NVIDIA GPU, or cpu; `sift setup` sets it |
| `runtime` | `threads` | none | The most threads each model takes on the processor, also for the pictures it prepares there for a GPU; none gives it one for each core |
| `door` | `listen` | none | The network door's address, as host:port; without it only this machine calls |
| `door` | `certificate` | none | The certificate the network door shows, a PEM file with its chain; a door other machines reach needs one |
| `door` | `key` | none | The private key of the door's certificate, a PEM file |
| `engine` | `idle_minutes` | 5 | Minutes without a call after which an engine that a command started ends |
| `reading` | `pdf` | true | Whether PDF files are read |
| `reading` | `word` | true | Whether Word files, rich text and OpenDocument texts are read |
| `reading` | `powerpoint` | true | Whether PowerPoint files and OpenDocument presentations are read |
| `reading` | `excel` | true | Whether Excel files and OpenDocument spreadsheets are read |
| `reading` | `web` | true | Whether web pages saved as files are read |
| `reading` | `mail` | true | Whether mail files are read, each attachment a document of its own |
| `reading` | `archives` | true | Whether archives are read, each file inside a document of its own |
| `reading` | `seconds_a_file` | 30 | Seconds the convert worker may take to read one file |
| `reading` | `memory_mib` | 512 | Mebibytes of memory the convert worker may use |

A family of files that is switched off under `reading` is not read: its files give no documents, also inside an
archive or a message, and documents read earlier leave the collection at the next sync. Once `seconds_a_file` or
`memory_mib` is raised, the next sync reads again the files that failed at the lower limit, and those out of which a
file inside was left for it. `memory_mib` counts on Windows what the worker asks the system for, on Linux its whole
address space, so also the libraries and files it maps.

`device` names the one route that is wanted. Where it does not load at a start, the engine goes down to the next
slower route whose libraries lie in the home, at last to the processor. The setting stays as chosen, and `status`,
the report of the sync and the first answer of a search that needed the model say so in one sentence with the
reason: "set to rtx, runs on cpu: ...". The next start tries the route that was chosen again. A model worker by
itself never changes its route.

## 7. Setup

```sh
sift setup                            # a person is asked two things; Enter takes what is proposed
sift setup --defaults                 # nothing is asked: the usual folder, and what fits this machine
sift setup --data FOLDER --device gpu # the two answers as flags
sift setup --worker TOKEN@HOST:PORT --ranker-worker TOKEN@HOST:PORT --certificate FILE # another machine runs the models
sift setup --check                    # the plan, with nothing changed and nothing downloaded
```

```json
{"step":"home","folder":"/srv/sift4","state":"kept"}
{"step":"libraries","route":"cpu","bytes":7527448,"disk":22057854,"state":"brought","elapsed_ms":2100}
{"step":"libraries","route":"rtx","bytes":104685415,"disk":264033328,"state":"brought","elapsed_ms":7400}
{"step":"route","route":"rtx","state":"set"}
{"step":"download","package":"voyage-4-nano","publisher":"...","page":"https://...","bytes":2098000000,
 "state":"brought","elapsed_ms":54000}
{"step":"model","package":"voyage-4-nano","state":"set"}
{"step":"download","package":"multilingual-reranker-base","publisher":"...","page":"https://...","bytes":1880809198,
 "state":"failed","elapsed_ms":61000,"why":"the server answered 503 for `package.json`"}
{"step":"ranker","package":null,"state":"kept"}
{"step":"start","package":"voyage-4-nano","device":"rtx","state":"done","elapsed_ms":19000}
{"step":"ready","ready":false,"missing":["multilingual-reranker-base"],"next":"sift setup"}
```

Setup gets a machine ready and is the one command that downloads. It settles two things, what runs the models
and where sift keeps its data, then brings what is missing, starts the models once and says what to do next. It names no
folder to search and starts no sync: `sift add` and `sift sync` do.

`elapsed_ms` is on the line of what was brought or started. The downloads run side by side and share one beginning, so
the largest of theirs is the time for all of them; the models are loaded by one call, whose time each `start` tells.

| Part | What it does |
|---|---|
| Where the data lies | The second question: the settings, the models and the stores. Proposed is the folder in use, on a new machine the user's data folder; `--data FOLDER` gives another. A folder other than the usual one is remembered in the usual one, in the file `home.txt` ([store.md](store.md)), and every later call of sift uses it. `--home` and `SIFT4_HOME` win over that note and stay for their one call: a setup with one of them asks nothing about the folder and notes nothing, and `--data` beside them is refused. A note that names a folder which is not there, as on a drive that is not connected, stops every call with what to do; the usual folder never takes its place. What lies in the earlier folder stays there: where it holds collections, or settings that cannot be used, the step `home` says so as `why`, and a person hears it before the download; for collections with the call that goes back. To take everything along, `sift stop`, move the whole folder and name its new place with `--data`: the provided models that lie in it are found again |
| What runs the models | The first question, since it decides what has to be fetched: this machine's GPU, its processor, or workers on another machine. Setup asks the driver of an NVIDIA GPU (`nvidia-smi`) for its name, driver, memory and generation. A person chooses by number and sees for the GPU and the processor what is downloaded, what it takes on the disk and of the GPU's memory, and how much slower the processor is; that choice is the yes to the download. Without a GPU that fits none is offered, the reason is said, and the processor is proposed. `--device gpu` takes the fastest route that fits (TensorRT once ONNX Runtime's release runs it whole, NVIDIA's RTX provider until then) and is refused with the reason where none does; `--device cpu` asks no GPU anything. Either takes a model back from a worker, once it is here whole |
| A worker on another machine | One `sift-model` runs one model, so each model that is set has a worker of its own: a person types each as `TOKEN@HOST:PORT` and then the certificate that vouches for them, or takes this machine's store with Enter; the flags are `--worker` for the embedding model, `--ranker-worker` for the ranking model and `--certificate`. What is not of that form, one address for both models and a model left without a worker are refused with what to write. Setup then brings no ONNX Runtime, no library of a GPU and of each provided package only the recipe and the tokenizer (`package.json` and `tokenizer.json`), with which the engine counts tokens and cuts passages; no route is set and no line `route` is told. (A reading model that runs on this machine still gets its runtime and its route.) It writes `worker` and `worker_certificate` under `[model]` and `[ranker]`, and the step `model` or `ranker` says in `why` where the model runs and what the other machine has to run: `sift-model fetch NAME --to FOLDER`, then `sift-model --package FOLDER --listen HOST:PORT --token TOKEN --certificate FILE --key FILE`, with `--device`, `--libraries` and `--runtime` as its route needs. A worker that does not answer yet, since nobody listens at its address, is no fault: setup keeps the settings and ends well, and the step `start` tells it as `awaited` and says in `why` what has to be started there and what the call to it met; `status` says of such a model `no answer yet` with the reason, and sift tries the worker again with the calls that need it. What a worker's start cannot mend is `failed`: a wrong token, a certificate that does not fit, a name that leads to no address, or something else that answers there. The workers that are set are proposed the next time as `keep`, and `--defaults` keeps them |
| What is brought | For every machine that runs a model ONNX Runtime, unless `runtime.library` names one, and the two provided models; for a GPU the libraries of its route. Of a published package only the files that are needed come, by their byte ranges, each checked against the hash that sift holds. Everything comes side by side, every file over a connection of its own, the largest first, at most four from one host and eight in all. A terminal shows a bar for each package and one for all of them, with the speed and the time left; any other output gets a line for each tenth that arrived. The room on the disk for all of it is counted before the first change. A fetch that was cut goes on from its bytes; one that fails lets the others arrive and leaves the rest set up. The route is set once its libraries are whole. Folders of libraries that no route uses any more are erased unless an engine holds the home |
| The models | A model that the settings name stays, also a folder of one's own, and `package = "none"` stays none; where they name none, the provided one is set. A model that cannot be used any more is told as `failed` with what to do |
| A person | Is led in five parts at a terminal: the two answers, the download, the start of the models, and what is ready with the next commands. The lines above then go only where the output does, to a file or another program. NO_COLOR leaves the colours out |
| An agent | Is asked nothing. A home without a route is refused until `--device`, `--worker` or `--defaults` says what runs the models. `--defaults` proposes what a person would be proposed |
| A second run | Changes only what an answer changes, brings what is missing and tells the rest as `kept` |
| Packages that are here | Are trusted by the name of their folder, which is their contents' hash; `--verify` reads them whole, and one that was altered is brought anew; the altered one stays until the new one is whole. The model worker checks a package's reference when it loads it in any case |
| Proof | At the end the engine starts every model that is set and here whole, also in a second run, and setup waits for it up to 12 minutes, the ten a model worker has for loading and two to hear how it ended (the call `load`, which the door of this machine takes and a token does not): its step `start` says what it runs on (`device`), or `failed` with the reason the model worker gives, such as a library that cannot be loaded; a model that runs on a slower route than the one that is set carries the reason as `why`, and sift is not called ready. A GPU prepares the models at their first start; a terminal shows the seconds that passed beside what it usually takes on the reference GPU by NVIDIA's RTX provider. The words are found all the same. A model that did not start, or that runs on a slower route, is tried anew at once by the next `sift setup`, and a person is then advised `sift setup --verify`, since that call reads packages and libraries whole and brings an altered one anew, where a plain one judges a package by its name and a library by its length. A search tells a caller with a token only that the model did not run, never the reason, which may name files of the serving machine |
| The steps | One JSON line each on the output, in the order above. `state` is `kept`, `set`, `brought`, `failed` (with `why`), `done`, `awaited` for a model whose worker does not answer yet, or `wanted` under `--check`, which starts no model |
| The end | The last line says whether sift is ready, what is missing and, as `next`, the call that comes next, which works as it is printed (5): `sift setup` again where something could not be brought, `sift add` in a home without a collection, `sift sync` where a folder was never read or the model is new. `next` is null under `--check`, where a model does not start and where nothing is left to do. The exit code is 0 only if sift is ready: nothing is missing and every model that is set has started, or waits for its worker on another machine |

**What setup fetches.** Everything comes from its publisher or from the project's repositories on Hugging Face, at the
versions this sift pins. Choosing what runs the models is the yes to fetching what it needs; the table says under
which licence each package comes.

| Package | Version | For | Publisher | Licence |
|---|---|---|---|---|
| `voyage-4-nano` | converted from revision 587d8d6 | Search by meaning | MongoDB, converted by the project | [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0), with its notices in the repository ([evidence.md](evidence.md) 15) |
| `multilingual-reranker-base` | converted from revision c042e78 | Ranking what was found | Horizon Labs, converted by the project | [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0), with its notices in the repository ([evidence.md](evidence.md) 15) |
| `onnxruntime-gpu` | 1.32.0 | Every machine: of it the runtime's own library alone; TensorRT: its NVIDIA providers too | Microsoft | [MIT](https://github.com/microsoft/onnxruntime/blob/v1.32.0/LICENSE) |
| `onnxruntime-ep-nv-tensorrt-rtx-cu13` | 0.5.1 | The GPU by NVIDIA's RTX provider | NVIDIA | [NVIDIA TensorRT RTX](https://docs.nvidia.com/deeplearning/tensorrt-rtx/latest/reference/sla.html); it also brings NVIDIA's CUDA runtime, under the [CUDA licence](https://docs.nvidia.com/cuda/eula/index.html). The package holds the text of neither |
| `tensorrt-cu13-libs` | 10.16.1.11 | The GPU by TensorRT, not offered yet | NVIDIA | [NVIDIA TensorRT](https://docs.nvidia.com/deeplearning/tensorrt/latest/reference/sla.html); it lets the software collect technical information about the machine that does not identify a person. The text that binds is the one in the package |
| `nvidia-cublas` | 13.4.1.3 | TensorRT | NVIDIA | [CUDA licence](https://docs.nvidia.com/cuda/eula/index.html) |
| `nvidia-cudnn-cu13` | 9.26.0.51 | TensorRT | NVIDIA | [NVIDIA cuDNN](https://docs.nvidia.com/deeplearning/cudnn/latest/reference/eula.html) |
| `nvidia-cuda-runtime` | 13.5.76 | TensorRT on Linux | NVIDIA | [CUDA licence](https://docs.nvidia.com/cuda/eula/index.html) |

Where a package holds the text of its licence, that text lies in the folder `licences` beside the libraries.
