# Documents

How office files, PDF, mail and scans become text an agent can read and cite. Decided by the owner on 2026-12-18: sift
reads them itself, because it serves synchronized team folders as well as curated collections. Built so far: the
convert worker with readers of sift's own for Word, PowerPoint, Excel, OpenDocument files, rich text, notebooks, web
pages, zip, tar and gzip archives, mail and the text of PDF files; pages, slides and sheet rows in addresses; the mark
for what a model read; the pages of a PDF that need a model and pictures in a folder, an archive, a mail or an office
file are found, drawn and read by the reading model that `sift setup` brings, which also describes pictures. Where a
person set `none`, a scan enters with the text it has, and its pages are owed. Marks as in [README.md](README.md).

## 1. What is read, and into what

| Source | Becomes | Cited by |
|---|---|---|
| PDF with a text layer | Its own text, kept as it is, in reading order | Page |
| Scanned pages, pictures of text | Text read by a model | Page |
| Pictures (`.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.tif`, `.tiff`, `.bmp`) | A page without text until a model has read it; each page of a TIFF is one | Page |
| Word, PowerPoint, OpenDocument text and presentations (`.odt`, `.odp`, also flat as `.fodt`, `.fodp`), rich text (`.rtf`) | Headings, paragraphs, lists, tables, notes; each picture the text shows is a document of its own | Page where known, slide; a picture by its path inside the file, after the file's address |
| Excel, OpenDocument spreadsheets (`.ods`, `.fods`) | A table per sheet, cut by rows with its header | Sheet and rows |
| Mail (`.eml`, `.msg`) | Sender, recipients (a blind copy, which only the sender's own copy tells, as `bcc`), day and subject as fields, the body as text, each attachment a document of its own; an Outlook appointment also gives start, end and place, a task its due day, state and whether it is done, a contact its name, job, company, phones and addresses | The message; an attachment by its name after the message's address |
| Archives (`.zip`, `.tar`, `.gz`, `.tgz`) | The list of what the archive holds; each file inside that sift reads is a document of its own, archives inside archives to a depth of three; a `.tar.gz` counts as one archive, and a `.gz` of one file gives that file | The file's path inside the archive, after the archive's address |
| Web pages, also saved with their pictures (`.mhtml`) | Headings, paragraphs, lists, tables and code; scripts, styles and hidden parts left out | Lines |
| Notebooks (`.ipynb`) | Each cell in order: Markdown as written, but for the marks of its headings, code and what it printed as code, a table it showed as a table; of what one cell showed the first 256 KiB, then a line that says the output goes on | Lines |
| Notes, data and source code | Their text, line for line | Lines |
| Tables | Markdown; HTML where cells are merged | |
| Formulas | LaTeX | |
| Pictures and charts | A description in words; a chart also as the table of its data | |

Every block keeps where it stood (page, slide, sheet), so a hit names it and `read` can return a page. Decided by
the owner on 2026-12-20: pictures, plots and tables are read by the model also on pages that hold text.

Not read for the time being: the Word, Excel and PowerPoint files of before 2007, Outlook's data files, archives of
the 7z and rar kinds, and pictures of the HEIC family.

## 2. Rules

| Rule | Why | Standing |
|---|---|---|
| Text a file already holds is kept exactly; a model reads only what is missing | Exact text is free and cannot be misread; neural OCR cost 17 times the energy of classical OCR per page and won only on layout-rich documents [2609.31341], and a parser with models of 8 million parameters reads 28 pages a second on a CPU [2611.38018] | Required |
| What a model read or described is marked as such in the store and in every hit, and never shares a passage with the file's own words | The agent and its user can tell a document's own words from a model's reading of them; errors in names and numbers hurt retrieval more than error rates show [W7127086800], and OCR noise carries through to answers [2412.02592] | Required |
| What the office program shows is what is indexed; hidden sheets, tracked deletions and comments are left out or marked. Where Excel shows a date in the machine's own short form, it is written year-month-day; a number format that cannot be followed shows the plain value | The same valid file gave one view in Office and another to extractors in 21 ways, and assistants returned the hidden fact in 48-76% of trials [2608.25880] | Required |
| Conversion runs in a process of its own: bytes in, blocks out, a deadline, a memory cap, no network | Files from shared folders are untrusted input | Required |
| A content is converted once per converter version; a failure is a catalog row with its reason, the converter's version and the limit it reached, if one stopped it. The next sync reads such a file again once the file or the version has changed, or the limit it reached is higher; if no converter could be started, or the converter could not open the file or found no PDF library, every sync tries again and the file's documents stay; a file inside another that met this keeps its document alone, and the rest of the other is read | No retry at every sync; a new converter derives again only what it changes; raising a limit is enough for the files that failed at it | Required |
| Figures enter as text, not as picture vectors | One index and one answer format; on scientific papers text retrieval matched page-image retrieval (78% recall@5 each) and answered better (.82 against .71), though both together found most [2602.17687]. Against it: picture vectors beat summaries by 13 points in a small study of financial charts [2511.16654], and derendered charts and picture models each won on some sets [ACL 2024.naacl-long.307] | Proposed; picture vectors stay Optional |

## 3. The reading model

The owner's ocr-layers reads scans with LightOnOCR-3 (a vision-language model of a billion parameters, Apache-2.0)
and an engine of its own: tables as Markdown, formulas as LaTeX, pictures described, charts with their data, 35
pages a minute on the reference GPU in PyTorch, the GPU freed after 30 idle seconds. sift takes over what it
proved and builds it anew in the model worker on TensorRT.

| Part | Rule | Standing |
|---|---|---|
| Model | Four packages in one folder, chosen by the screen of [evidence.md](evidence.md), section 17: a layout network finds the regions of a page; the two small networks of Pleias-OCR read its text line by line; PaddleOCR-VL-1.8 reads tables, charts and formulas; LightOnOCR-3-1B describes pictures. `sift-model pack` writes each from the published weights, and every load proves it against a reference the package carries | Built; `sift setup` fetches the four packages by name from Hugging Face and sets them together as `ocr-1` ([interface.md](interface.md) 7, #283) |
| Speed | Text lines need no decoder. Regions that do are decoded side by side on seats, and a seat is filled anew the moment its region ends. Pages go to the worker ahead of need and are prepared beside the GPU. Through the engine on the reference GPU, on a quiet machine: 19.9 plain pages a second, 4.3 of small print, 3.8 of maths and 1.5 of seventy different pages, against a bar of 10; with one page at a time it was 14.5, 3.2, 3.1 and 1.3 ([evidence.md](evidence.md), section 36) | Built; the bar is met for plain pages, the two other kinds are measured step by step next |
| Place | The agent starts the workers of the reading model as it does those of the other models: layout and lines in one, reading and describing each in its own, on TensorRT engines that `sift setup` builds on the user's GPU, through NVIDIA's RTX provider where none are built, on the processor, or at an agent on another machine over TLS ([engine.md](engine.md)): a page goes there whole, as 12 MiB of pixels at most (4,194,304 of three bytes), and its text comes back | Built; on engines the four models fill a GPU of 24 GB, through the provider they take 13 GB of it ([evidence.md](evidence.md) 38), and the planner places what fits |
| Reading the pages | Part of the sync that finds the document, beside the words of the other files; until every page is read the document is held outside every segment. How, stands below in "How a sync reads pages" | Built (#733) |
| One picture, one reading | Pages and figures that show the same picture share one reading, in all documents of a sync and across syncs; a page of one colour is known to be empty and asks for none. The layout and each region are stored as they come, so a reading that is cut off goes on at the first region it lacks | Built |
| A newer drawing | Each page record names the version of the drawing (`DRAWING_VERSION`: the versions of the readers of PDF and of pictures together) and the part of the page it was drawn from. When a sync reads a file anew since its reader has a new version, the document is held again and its pages of an older drawing are drawn anew, inside other files too; a held document whose drawing alone is older is drawn anew without being converted; the model is asked only where the picture is not known to it, so what was refused or drawn wrongly is mended and the rest costs a drawing. Until it is whole the older text is found. Where a page can be drawn no more, its words stay, and those of a figure where the new reader finds the figure at the same place; a text never stands at another figure. What another model had read stays, and only what that model refused is asked of the one that serves now | Built |
| Figures on pages with text | They are drawn and read like pages, after the whole pages of their file; what was read stands at its place among the paragraphs, its headings as plain text | Built |
| Place in the document | What was read is put at its page when the document enters, from the converted document that is held with it, marked as read by a model: headings, tables and formulas as such. The text the file holds stays as it is and in its order; a block that says the same stands once. On a page of which a fifth of the letters is no writing, or whose text lies hidden under a picture, a whole reading takes the place of all but the outline's headings, if it holds a letter or a digit at all; where the reading failed that text stays. A page or a figure whose reading holds neither a letter nor a digit, such as one that is only a picture (`![]()`, a place for its description), counts as read and gives no block: no passage comes of it, and the text of the file stays | Built |
| Headers and footers of a page that was read | Where a line model reads the lines, the engine puts them first and last on their page; they are kept and are never headings. One that says the same as on the page before is left out, so that a header that runs through a document stands once; the words are compared, whatever their spacing and capitals, so one with a date or a number that changes stays. Compared is what the model read on the page before; where that page was not read, the header stays. This holds only for what a model read: a page that holds text keeps every word of the file, and its own paragraphs and what was read stand together as the row above says. Printed page numbers are left out. In the page's text the sign U+0002 ends the headers and U+0003 begins the footers; both are gone from the document, and a text without them is all body, as is the text of a page read without a line model | Built, tested with made-up models (#222) |
| When | A file is converted once and its passages are encoded once, when it enters whole. Until then an older version of it is found as before, and a new file is not found at all; the report counts what is held. A sync without a reading model holds nothing: such a document enters with the text it has, that of the pages which are read already among it; the others are owed, counted, and keep the hash of their picture where it is known, so what was read of them stays. The first sync with a model reads the file again and asks only for what has no reading. A held file that did not change is taken up by the next sync without being converted, and only what is not read yet is drawn; a file inside another is taken out of it again | Built |
| A reading that went round in circles | Of a tail that repeats to the end, at least four times over and beyond 4,096 letters or 100 lines, one copy is kept, whole lines of it, and a text that is still going round when it is looked at a second time is ended there instead of at its bound; twenty equal rows of a table stay [2609.23592] | Built |
| Bound | Of what a model read of one file, 32 MiB of text stand in the document; the pages beyond are counted in the report, with the advice to split the file | Built |

### How a sync reads pages

**Held first.** From the end of its conversion on no other document waits for one with pages to read, and no thread of
the pool waits for a page. Such a document is held on the disk ([store.md](store.md), `held/<id>`) before a page of it
is drawn, and everything after that works from what is held, so a document held a second ago and one held by an earlier
sync are the same case. Held documents are written together, as segments are: they gather in memory up to 8 MiB
(`MOST_BATCH`) and are written as one file then, or at the latest for the next manifest; a larger one is written by
itself. Before a document gathers, and before files of held documents fold into one, the disk is asked for the room they
take at their peak. A held document that waits costs the sync a few small entries in memory, never a page or its text.

**Drawn and read.** The threads that read and draw start with the first document that waits, so a folder without pages
to read starts none; that document wakes the sync at once, also while the words of other files are still worked on. The
reading takes up the document with the fewest pages left, and further ones until 256 pages are left to read beside those
of the longest; so the long ones gather at the end. The pages of one document in hand are bounded by the converter
alone, at 20,000 pages (`MOST_PAGES`) and 2,000 figures (`MOST_FIGURES_A_FILE`) a file. Convert workers draw the pages,
eight to a request, and the hold lists the picture of each page as it is drawn. The pictures go to the layout model
ahead of need while that has room, at most 64 at a time ([engine.md](engine.md), "Pictures ahead"); the decoders read
the crops of many pages side by side on their seats. At most 64 MiB of pictures wait for the model: the first drawing
goes on beyond that and drops the picture, which is drawn again when its turn comes. No picture touches the disk.

**Not twice to the letter.** The text of a page that a model read can differ slightly between two runs. The decoders
read the crops of several pages in one step, which crops meet there follows the moment, and its company can turn a word
of a crop. Any two of eight syncs of 70 different pages differ on 0 to 3 of them. What differs is how a formula is
written, the wording in which a picture is described, and numbers read off a chart. The quality is the same: of the 422
checks of the benchmark that the pages come from, each sync passes 58.9 or 59.1 % ([evidence.md](evidence.md), section
35). The regions of a page and its text lines come out the same whatever is read beside them. sift owes the exact text
of what a file already holds, and none for a page that a model read.

**Kept.** What was read is stored under its picture, never before a document that awaits it lists or shows the picture.
So what is read while the rest of a document is still drawn for the first time is stored as it comes. Once every page is
read or refused, the document enters whole, in one manifest; its pages are counted as entered then, once. While more is
being read, the documents read within a span of two seconds enter together, as one segment under one manifest, and one
read while nothing else is in flight enters at once: a segment for each scan would only make the sync merge its own
work. If what was
read of a picture turns out damaged as the document is put together, the document is named, and the sync has those pages
read once more itself.

**Dead readings.** While a held document does not list all its pictures yet, no fold drops what was read of a picture
that nobody shows, since that document may show it. A document stays so for as long as its pages cannot be drawn, and so
long the page files keep such readings, though nothing is wrong with them. It ends with the sync that draws the
document, or with the one that finds its file changed or gone, or that runs without a reading model, which lets it
enter.

**Told.** `sift sync` answers once the words are searchable and says what is held; the reading goes on in the engine, and
a sync that is asked for meanwhile calls it back, finds what is new and goes on with what is left
([engine.md](engine.md), [interface.md](interface.md)).

What goes wrong with a page costs that page alone, and the page says why:

| What happens | What follows |
|---|---|
| A page cannot be drawn, or the model refuses its picture | It is refused with the reason: a page that cannot be drawn for its own document alone, a picture the model refused for every document that shows it. What a model refused is asked of another model by the first sync that has one |
| The file is refused as a whole (a password) | All its pages are refused with that reason, and it enters with the text it has |
| The convert worker ends or is silent at a page | A new one draws that page once more; at the second time it is asked to draw a small page of sift's own, and if that fails too the reading stops and no page is blamed; else the page is refused and the ones behind it are drawn. After eight such pages of one file the rest of its pages are refused |
| The reading model ends or is silent | What it had answered of a page stays, and the rest is asked of a new one. A page that was there three times, the third time alone, is refused only if the model is shown to write still: it wrote the text of another page since this one began to fail, or it writes the text of a page it had read. If it does not, or ends on a blank page too, the reading stops with that reason and no page is blamed. While it has written no page at all, the pages that ended it wait, and after eight of them the reading stops. When the reading stops, the documents with pages to read stay held, and the next sync goes on with them |
| The agent on another machine that reads is away, or lost with pages at it | The pages wait for it however long it takes, nothing is counted against them, and the sync's note and the state of the reading name that agent ([engine.md](engine.md)). A page that was lost with it is asked again with what it had answered kept; at three losses in a row it is refused, once another page shows that the model reads. Where none does, the reading stops, no page is blamed and the documents stay held |
| The file changed or is gone while it is drawn, or could not be read or opened just now | Another file with the same bytes is taken, also one that is met later in the sync; without one the document stays held, the file is named as left with the reason, and the next sync reads it as it is then. What the model was already asked of its pages is still heard and kept; nothing further is asked of a page that no document waits for. For a held document every file with its bytes is tried; for pages that are owed by a document that entered, up to four |
| The reading is called back, or the process is killed | A recall stores what was read and does not wait for the pages at the model; the documents with pages left stay held and are counted with those pages. A kill loses what was read since the last manifest, which comes with the pace of the sync; no picture whose reading is stored is asked again. That holds also while the pages of a document are still drawn for the first time, and while the model is loading or away: which pages were drawn is stored with the pace of the sync, the next sync draws on from there, and it asks again only for the pages that were at the model. A picture that still waits to be read is drawn again for it |
| The disk has no room for a document to be held | What the document needs is compared with what is free beside the space that merges under way and other holds were promised. It is left unread and named with both numbers, an older version of it stays, the other files enter, and the next sync tries it again |

## 4. Order

1. Office files, mail and PDF text layers: no model, each a parser in the convert worker.
2. Pages and addresses: every block keeps its page, hits name it.
3. The model screen, then scans, tables, formulas, figures on TensorRT.

A file that holds others (an archive, a message with attachments) is answered by the worker as a list of
documents: the file itself first, then each one inside with its name, its fields and its text, or the reason it
could not be read; one that cannot be read does not fail the others, and reading its address gives its reason. The sync gives each the address
`collection/path#name`, as it does for the records of a JSON Lines file, converts a changed file once and removes
the documents that left it. A document inside is known by its fields, its text and the hash of its own bytes: two
pictures without text in one archive are two contents, the same picture under two names is one.

That holds also where a file inside ends the convert worker or outlasts it. The worker tells each file inside as soon
as it has read it, with its place in the file that holds it, and says which one it begins and when it is back. Each has
the seconds one file may take (`seconds_a_file`); what a tar passes over counts as work, told every 16 MiB, also while
a page is looked for that is to be drawn. If the worker stops inside, a new one goes on behind the file it was at: that
file alone is left out, by its place and not by its name, and told with its reason, and nothing is read twice. At most
8 files are left out of one file this way.

A file that holds others is read in turns of ten times those seconds. When a turn is over the worker begins no
further file: what was read is indexed, the files that wait for the worker are read, and the archive goes on behind
its place in the same sync, for as many turns as it needs. So the load of the machine decides how long an archive
takes, never what the store holds of it. The sync report names each file that took more than one turn, with their
number, as `long_files`. A turn in which nothing was read leaves out the file the worker stood at.

An archive ends early where it is damaged in the middle, where a ninth file stops the worker, where it holds more than
4,096 documents or 128 MiB of their text (pictures that wait for a model are no such document and have a limit of their
own, 65,536), and where its own directory or its unpacking outlasts the seconds of one file. What was read of it stays,
the file is told with the reason, and what an earlier sync read of the rest leaves the collection. If the worker could
only not be reached, that stays too, and the next sync reads the file again. How much an archive unpacks to bounds
nothing by itself: each file inside may be 64 MiB. A file is refused whole only where nothing of it was read. So is a
zip of more than 65,536 entries, before anything in it is read, since its directory is held whole. A tar may hold any
number: its list ends after 65,536 names or 64 MiB of them and says how many it leaves out, while the files behind are
read. The file's own row is written last: if the sync is killed between two turns, what is published of the turns
before is found, and the next sync reads the archive anew. When the limit that stopped a file inside is raised, the
next sync reads the whole file again.

A family of files that is switched off is named to the worker, which passes its files over without opening them.

Every sync tells what could not be read, not only the first one, until the file changes or goes. A failure that lies
in the file (a format, a line or a document inside that cannot be read, a name held twice) is a row of the catalog, so
telling it again reads nothing: the file's own row, or for what a file holds one row at the address `path#`, which
names the first refusal and counts them, beside a row with its own reason for each document inside. A refusal because another document has the address can heal while the file
stays the same, so the next sync reads the file again. What sift finds is what a file held when it was last read: a
file that was read and refused, alone or inside another, loses its earlier text; one that could not be opened or read
to its end keeps it, and its failure says so.

A reader refuses with the reason what it cannot read whole, rather than returning a part of it: a file protected by a
password (PDF, OpenDocument), with the advice to save it without one; a web page, a saved page or a rich text in a
character set sift does not read, with the set named; a PDF none of whose pages can be loaded; a sheet whose merged
ranges overlap or are more than 262,144; a file whose text is larger than the worker returns (one table 1 MiB, one file
64 MiB), which is refused while it is read, before the text is held.

A mail file, `.eml` or `.msg`, is read past what it cannot show: a text, a subject, a name or an address in a set that
is not read is left out and a note names the set, while the other fields, texts and attachments are read. A message
that carries its text in several forms shows the first one that can be read and holds words; a text of a kind sift has
no reader for is shown as it is where it is the only one. A message that Outlook holds signed, in one sealed
attachment, is read from inside it. An attachment without a name is called by its place (`part-2.png`). A packed rich
text body whose size or checksum does not hold is passed over with a note when the message also carries its web page. A
PDF some of whose pages cannot be loaded is read without them: a note names the pages and the cause, the field
`pages_unread` counts them and `unread_cause` holds the cause of the first, so that `status` can name the document with
both. Such a page is not counted as one without text. A TIFF tells the pages it cannot read in the same way.

A picture that stands between the texts of a mail, or that is all a mail holds, is an attachment, listed and read as
one. A picture that a mail shows inside its text is a document of its own from 200 pixels on each side, as its header
says; a smaller one, mostly a logo, a line or a dot that counts readers, stays a name in the mail's list of
attachments and costs the reading model no page. Shown is what the mail's web page names by its content id and the
mail does not call an attachment; a picture it calls one, by its disposition or, in Outlook, by saying that it is not
hidden from the list, is a document whatever its size and whatever the page names. Outlook's marks for a picture that
is hidden from the list or drawn in the body say that it is shown. A content id is compared with its host in any case.

Text is read in the set the file states. The sets of the web standard are read (UTF-8 and UTF-16, the ISO 8859,
Windows, KOI8 and Mac sets it lists, and those of Chinese, Japanese and Korean), and the DOS pages 437 and 850. Not
read are the pages 720, 852, 857, 1361 and other old single-byte pages, ISO-2022-KR, ISO-2022-CN, HZ and EUC-TW, and a
Japanese text that shifts half-width letters in (ISO-2022-JP, pages 50220 to 50222); English text in one of them is. A
web page that is valid UTF-8 is read as such whatever it states, else in the set it states. A text that states no set,
in a web page, a mail, an Outlook file, a log (`.log`) or the names of a tar, and one that states UTF-8 are judged by
their letters: UTF-8 unless they hold more broken sequences than sound letters of it, else Western; a byte-order mark
decides for UTF-16. Bytes a code page leaves undefined are shown as the replacement character. The page 21866 (KOI8-U)
follows the web standard and Windows, with the letters ў and Ў at AE and BE; the pages 28591 and 28599 show at 80 to 9F
the letters of the Windows page that goes with them, as browsers do.

A page of a PDF is cut into paragraphs where its lines show them: at a gap wider than the usual distance of the page's
lines and than the distances beside it, and at an indented line after a finished sentence; never after a line that
ends in a hyphen. Three or more single lines in a row that are all set equally far apart come as one paragraph. The
words and their order stay as the file has them. A page of more than 64 KiB of text is kept in one piece.

A readout names the pages of its PDF that a model should read, each with its cause; the text the file holds is kept
beside it. A page is *wordless* when it draws something, be it in an annotation, and holds no letter, *unseen* when more
than half of its letters are invisible (the text a scanner's program laid under its picture), *garbled* when at
least a fifth of its letters are no writing: without a letter in the font's table, private characters, replacement
characters or controls, and *pictured* when pictures cover at least three quarters of it and it shows at most 200
letters: a scan with a stamp, a slide that is a photograph with a title. Only letters inside the visible part of the page count. A page is first judged by a sample, 16
runs of eight letters spread evenly over it, and every letter is asked only where one of the sample is in doubt or more
than half of the letters lie outside the visible part: asked of every letter, the same questions made reading a plain
page about a fifth slower, and the sample judged all 393 pages below alike. It can miss a page only where the letters
in doubt neither stand in one run nor repeat within eight letters.
How much of a page its pictures cover says too little alone: of 393 pages of eight public files, pictures lay over at
least 80% of all 70 scanned pages and of 8 slides with ordinary text, while invisible letters named the 70 alone. So it
counts only beside the number of letters: of the 48 slides, 9 are three quarters a picture, and the 6 of them with 54
to 198 letters are read, the 3 with 249 to 661 are not; of the other files none. The share is counted in 32 by 32 cells
by their centres, so that strips and tiles count together and a picture under another counts once; pictures are asked
for their place alone. No file at hand is a stamped scan without text beneath: the rule is tested on pages made for it.

A page whose own text is kept names its figures instead: the parts of it that show a picture, a chart or a drawing. The
convert worker finds them without a model, by what the page draws. Pictures, shadings, lines, boxes and curves that lie
within two parts of 128 of each other are one group; a group is a figure if it holds a picture or a shading, a path of
more than 32 segments (the curve of a plot), or three shapes. A shape is a path of 6 to 32 segments, or a filled box
that is not pale and holds no letter: the bar of a chart, where the cell of a table holds text. Lines and boxes alone
are a table or a frame and are left to the text. Figures within five parts of each other are one, such as the panels of
a plot. A figure takes at least a hundredth of the page and 3% of each side, is drawn with a margin of two parts, at
200 dots an inch and never larger than the model asks, and stands in the text before the nearest line below it, which
mostly is its caption, or else after the nearest line above. A picture that stood with the same bytes at the same place
of an earlier page (a banner, a logo) is no figure again, and one description of the same drawn picture stands once in a
document. A page that
draws more than 16,384 objects is one figure as a whole. Of a page the first eight are named, of a file 2,000; `pictures_left_out` counts the rest, for `status` too.

Counted on twelve public files of 995 pages (papers, manuals, slides, a form, an RFC, a scan):

| | Pages | Figures named | Missed | No figure |
|---|---|---|---|---|
| Two research papers | 28 | 13 | 1 (two small panels) | 0 |
| Two technical papers | 52 | 18 | 0 | 0 |
| Two manuals | 539 | 14 | 0 | 1 (an empty picture) |
| Slides made on a computer | 48 | 41 | not counted | 0 |
| An RFC, a form, two texts in Japanese | 247 | 1 | 0 | 1 (three boxes of code) |

Finding them costs 0.1 to 0.35 ms a page. From which size on a figure is worth reading, and what a chart needs of its
own, waits for the model.

The worker draws such pages when it is asked: the call names the file, the file inside it where it holds others, the
pages in rising order and the length of the longest side in pixels. One answer comes back for each page, in that order:
its rows from the top, three bytes (red, green, blue) for a pixel and nothing between the rows, or the reason why it
cannot be drawn. A file that cannot be opened is answered once. A file inside others is taken out again for each call,
under the same limits: 0.2 s for a scan at the end of a packed archive of 500 MiB. A call should therefore name all
the pages wanted of one file. A page is drawn as large as two bounds allow, the longest side asked for and 4,194,304
pixels (2,048 by 2,048), so an A4 page comes out at about 208 dots an inch whatever longer side a model names; a
picture is never enlarged. One whose shorter side would be less than one pixel is refused before anything is drawn. What a hostile page may cost was measured on files made for it
(PDFium 8179, longest side 1,540 pixels):

| Page | Memory | Time | What bounds it |
|---|---|---|---|
| One picture of 140 megapixels, asked for its size in JPEG 2000 | 2,050 MB | 10 s | Never asked: drawn, the same picture takes 79 MB and 0.1 s |
| 2,000 different pictures, each over the whole page | 5,764 MB; 126 MB with the library's small picture cache | 10 s | The small cache, and the area painted |
| 100,000 lines across the whole page | 36 MB | 13 s | The area painted |

The area painted is the sum of what every shape, picture and text on the page covers inside its clip, each counted as at
most the whole page; a page that paints more than 1,024 times its own area is refused, which is about a second of
drawing. A line counts by its length and its width, and as at least an eleventh of the page's longer side wide, since
a hairline costs that much: a line from corner to corner takes 0.13 ms and a fill of the whole page 0.89 ms. A filled
shape counts by its edges, each a forty-eighth of that side wide, where they come to more than its area. What an
annotation shows counts at the size of its place on the page. The library does not tell how often a pattern is
repeated, what a soft mask or a font made of drawings paints, nor the frame of an annotation whose drawing reaches
beyond it, and a page may name thousands of large pictures at one point: such a page ends at the deadline and the
memory cap of the worker.

A picture is a document of one page without text, a TIFF of as many as it holds, but for the small copies and masks
beside them. What the file holds decides its format, not its name. The sync reads the header alone; `status` counts the
page as one without text. Drawn, a picture stands upright as the camera recorded it, lies on white where it is
transparent, is the first frame where it moves, and is made smaller to the longest side asked for, each pixel the mean
of the area behind it; it is never made larger. A picture is refused from its header, before a pixel is unpacked, when a
side is longer than 1,048,576 pixels, when it holds more than 536,870,912 pixels, or when its decoder would hold more
than 384 MiB:

| Format | Read | Held while it is unpacked | Most pixels by that |
|---|---|---|---|
| PNG | Every kind | A row; 4 bytes a pixel where it is stored in passes | 536 million; 100 million |
| JPEG | In one scan or progressive, 8 bits; gray, colour and for print | 3 bytes a pixel, gray 1; in several scans 2 more for each colour | 134 million; 44 million |
| GIF | The first frame | 1 byte a pixel | 402 million |
| WebP | Lossy and lossless, the first frame | 5 bytes a pixel; transparent, lossless or moving 12 | 80 million; 33 million |
| TIFF | Plain, LZW, Deflate, PackBits, Group 4 fax and JPEG; 1 to 16 bits; gray, colour and for print | As stored; packed as JPEG one strip or tile more | 134 million in colour of 8 bits |
| BMP | 1 to 32 bits, with runs, with masks | A row | 536 million |

What is not read is refused by its name, with the advice to save the picture as PNG: a TIFF with a palette, of the
Group 3 fax, with a JPEG stored in the old way, with its colours apart or in fractions, or with bits that run from
right to left; a JPEG of 12 bits, without loss, in layers or packed by arithmetic. Pictures of the HEIC family are not
read. A page of a TIFF that cannot be read is named beside those that can, also where it is the first. A TIFF is
refused before its pages are read when it has more than 20,000 of them, copies and masks counted, or describes them
with more than 67,108,864 numbers. What a header does not say is bounded before it is unpacked too: the tiles of a TIFF
count with what reaches beyond the picture, its strips or tiles may hold no more packed data than 384 MiB together, the
tables they share counted once for each, and one of them no JPEG larger than itself; a WebP frame lies within its
canvas, a JPEG has one frame, and the colour profile of a PNG is not unpacked. A JPEG in several scans goes over its
pixels once for each scan and colour, and a few bytes make a scan: it is refused when that comes to more than
2,147,483,648 pixels, the strips of a TIFF counted together, which is about seven seconds of work. A usual progressive
picture of 44 million pixels comes to a third of it.
The five decoders (png, zune-jpeg, gif, image-webp, tiff) are each used by one module, are given these bounds before
they start, and may use the wide instructions a processor says it has; bitmaps are read by a reader of sift's own. On pictures made for it, close to each of these bounds, the worker held at most 461 MiB of
its 512. A decoder that breaks on a file ends the reading of that file or page alone: the files beside it in an archive
and the pages beside it in a TIFF are read.

A text of OpenDocument gives the headers of its pages first and their footers last, each wording once, without the
page number; a header that is switched off is left out, and so are the headers of sheets and slides. When they cannot
be read, the text is read and a note says so; another note says that hidden words may be shown when the styles of a
file cannot be read. A flat OpenDocument file, one XML text instead of an archive, is read like the packed one, and the
pictures it holds are passed over whatever their size; it is refused only where its XML itself is broken, since nothing
after that place can be found. A rich text never gives the bytes of a picture.

A picture that a Word, PowerPoint or OpenDocument file shows is a document of its own, at the address
`letter.docx#word/media/image1.png`: a page without text until a model has read it, like any other picture, and drawn
from inside the file. Shown is what the text, a note, a slide or a sheet names, whether as a picture, as the fill of a
shape or as the background of a slide; the package is never searched for more, so its preview and what was deleted but
left behind give nothing. Passed over are a picture that is hidden, or stands in a hidden or deleted part, in a header, a
footer or the notes of a slide; one that is linked and not held; one smaller than 200 pixels on a side; and the formats
that are drawings and no pictures (EMF, WMF, SVG), where an OpenDocument file that holds a second form of it gives that
one. A picture shown twice is one document. A picture the file names but does not hold, or that cannot be read, is
refused alone with its reason, and the text stays. At most 4,095 pictures of one file are read. A flat OpenDocument
file, a rich text and an Excel workbook give none.

What a picture says about itself, its description or else its title, is read alike from Word, OpenDocument and rich
text: as a paragraph of its own after the one that holds the picture, in a table at the end of its cell, and for a text
box before the text in it. On a slide it is a paragraph of that slide. A picture in a header, a footer, the notes of a
slide or a cell of a sheet says nothing, and neither do the areas of an image map.

An output of a notebook is read in the form that says most: a web form when it holds a table, or when the plain form
only names an object (`<IPython.core.display.HTML object>`); then Markdown, then a formula as it is written (LaTeX);
else the plain form, as code. A heading in an output is text, since it is no heading of the notebook. The attachments of
a cell are named in a line that says they are not read. A value of another type than the format gives it is passed over
where the notebook shows an output or an attachment; the source of a cell must be a text or its lines. The colours and
other control codes of a terminal are no text in an output or a log; a line that an output wrote over, like a progress
bar, shows what stood there last.

A web page is read as a browser reads it, also where its tags are not closed: a hidden part ends with the block around
it, or where the next entry, cell or block begins as a browser has it, a cell spans as many columns and rows as it says
up to 16,384, a number that is none counts as one, and the root and the body of a page are never taken for hidden, since
many pages hide them until a script has run. A table that only arranges a page is read cell by cell, as headings, lists,
paragraphs and tables: one of a single column or row, and one whose cells hold a heading, a list, several paragraphs or
a table of their own. A table with header cells before the first such cell is one whatever its cells hold, and so is one
whose first 65 rows, or first 64 KiB, show nothing of the kind; what stands in a cell of it is told in one line. Tables
inside each other are read so to a depth of 32. A dialog that is not open, and what stands for a frame, a film, a sound,
a drawing or a list of suggestions, is left out. The words of a picture stand apart from the words beside it.

What a Word or OpenDocument file hides by a named style is left out like what a run hides itself, and the nearest word
counts. A section of a Word file begins a page as its own mark says. A sign set from the fonts Symbol and Wingdings, in
a Word file, a rich text, a web page or a mail, is the letter it shows; one that has none, or stands in another font of
signs, is the replacement character. The small reading above East Asian words (ruby) is left out. A table, a text box or
the notes of a Word file may hold 524,288 parts at once (rows, cells, paragraphs, pictures and page breaks). A field
that only serves the condition of another field is no text. A part that a program put into a Word file whole (a web
page, a saved page, a rich text) is a document of its own, like a picture, if its name says what it is. Not read are
drawings made by SmartArt and the headers and footers of a Word file.

The number a program puts before a heading or an entry of a list stands before its words: "7.3 Termination", "a) in
summer". In a Word file it is counted as Word counts it: lists of one scheme count on, a level begins anew behind each
higher one unless it says otherwise, an empty paragraph counts and shows nothing, one that was deleted, moved away or
hidden does not count, and a level that was passed over shows its first number. Two paragraphs that a deleted mark joins
are one, as Word shows them, with the number and the style of the mark that stays. OpenDocument is counted alike, its
headings by the outline of the file; a number the file tells itself is taken as it is told. A rich text gives the number
its writer put beside the paragraph, a slide counts within each text, and a web page within each ordered list, by the
letters or numerals its `type` or `style` names; an entry of a list that counts down without a first number has none. A
bullet gives nothing. Letters, Roman numerals and figures are written as such, every other form in figures. When the
numbers of a Word file cannot be read, a note says so and the text is read without them. A line of a slide has the
bullet or number that is said nearest to it: by itself, its box, the box of the layout with the same number, or the
master; a text box of its own takes none from them. When a layout cannot be read, a note says so and its slides are read
without its bullets. Not read are a separator other than a point that only OpenDocument's newer form of a level names,
and counters that a style sheet of a web page keeps.

A raised figure does not join the number before it: "3x10⁻⁹", "5,000¹". It is written as the raised sign where Unicode
has one, in web pages, mail, Word, PowerPoint, Excel, OpenDocument and rich text. A single 2, 3 or 4 after one to three
letters stays a plain figure, "120 m2", since that is how a unit is typed in a search. Other raised letters and all
lowered ones are written as they are, and so is what is raised only by a style sheet of a web page, by the look of a
whole paragraph, list or cell, or by a shift upwards.

A label merged over many rows of a sheet stands again at the head of every block its rows are cut into, in short past
128 bytes and at most eight of them, so that each passage names what it belongs to. The formats of a spreadsheet that
look different in each language show a date as year-month-day and a time as hours and minutes. A format that names its
language writes months and days in it, as Windows spells them: German, French, Italian, Spanish, Portuguese, Dutch,
Swedish, Danish, Norwegian, Hungarian, Turkish and Romanian; in every other language, and where a format names none,
they are English.

What a PDF form was filled with, its texts and chosen entries, and a note typed on the page stand after the text of
their page, from the top down, each as a paragraph; hidden fields, those only for the printer, passwords and comments
are left out. A box to tick or a button to choose stands in its line, ☒ or ☐, beside the nearer of the two words around
it, or in place of the sign that is printed under it; left out are one that has no line beside it, one that does not say
its state, and those past the 1,024th of a page, on a page that is turned or on one of more than 64 KiB of text. What
was typed into a list that also takes other words is not read. A file one page of which holds more than 4 MiB of filled
text is refused. The boxes and lists of an older Word form are read alike, the box as its sign and the list as the entry
chosen.

The start and end of an Outlook appointment or meeting are told on the clock of the zone the appointment itself holds,
summer time included, so that a filter by day finds it on the day its people see; without a zone that can be followed
they are told in UTC. A line that tells a time in UTC says so, the date of a mail too; the field holds the time alone.
The fields are `start`, `end` and `place`; those of a contact are `name`, `job`, `company`, `email`, `phone` (every
number but those of a fax and of telex) and `address`. An Outlook task gives its subject and, as `due`, `state` and
`done`, the day it is due, whether it is not started, in progress, complete, waiting on someone else or deferred, and
`yes` or `no` for whether it is done. Details that cannot be read are left out with a note, and the message is read.

An entry of an archive whose name leaves the archive's folder (`../x.txt`, `/x.txt`) is refused alone; the names of a
zip that differ only in case are two files, and of two with one name the later stands, as an unpacker leaves it; in an
office file both refuse it, since a program may show either. What follows a packed file and is none itself (zeros, a
signature) is passed over. A mail whose text cannot be read keeps its attachments and says so in the place of the text;
without attachments it is refused. A paragraph or a code block longer than 512 KiB is cut at the ends of its lines, or
between two words of a longer line. A notebook whose numbers are none (NaN, Infinity) is read with those left empty. A
text under a number format that shows no text is left out, as Excel leaves it. A cell may be as long as Excel lets it
be, however it is written (256 KiB), and one that says no number where it should is shown as it is written.

A field holds at most 1 KiB. A longer subject, place or address, or a longer title or author of a PDF, stands in the
text and in no field. A field holds no control characters.

A file that holds others is read anew when the reader of anything it may hold changes, also where the sync that began
with the new reader did not reach it: its row names the versions it was read under. A value under a merged cell is left
out, in Excel and OpenDocument alike, as the spreadsheet program does not show it. In a table of Word a cell that goes
on from none above it, since the first row of the merge was deleted, begins the merge itself. The name of a sheet
stands with every piece of its tables: past 200 bytes it is cut, with a mark (Excel allows 31 characters).

Decided by the owner on 2026-12-19: mail is read as `.eml` and `.msg`, not `.pst`; on 2026-12-22: pictures are read
by default, and an archive becomes one document for each file inside. The PDF library
in C++ is used as a pinned binary that the convert worker alone loads at run time, since the readers in pure Rust
are weaker; the convert worker runs under a memory cap set by the crate that starts processes.
