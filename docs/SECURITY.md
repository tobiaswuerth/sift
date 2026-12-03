# Security policy

## Reporting a vulnerability

Report vulnerabilities privately through GitHub:
[Report a vulnerability](https://github.com/tobiaswuerth/sift/security/advisories/new). Don't open a public issue.
Expect a first reply within a week. Security fixes go into the latest release.

## Scope

- **The home process.** `sift serve` listens only on `127.0.0.1`, and answers only requests addressed to `127.0.0.1` or
  `localhost`, so a web page can't reach it under a domain of its own (DNS rebinding).
  - Your `sift` commands send it a token: 256 random bits, kept with its port in your own folder
    (`%LOCALAPPDATA%\sift` on Windows, `$XDG_STATE_HOME/sift` or `~/.local/state/sift` elsewhere), readable by you
    alone, never in the home. The token grants the whole command line: whoever holds it may add any folder you can
    read, index it, read its text, move or remove collections. A home process killed hard leaves that file behind
    until the next `sift serve` replaces it; it names a port nothing answers on any more.
  - MCP (`/mcp`) and the UI (`/ui`) take no token, so that agents and browsers connect as they are: every program on
    this machine, of any user, can search and read the documents of the collections agents may see through MCP, and
    of all collections through the UI. MCP refuses requests a web page of another site sends (by their `Origin`); the
    UI's pages run no scripts, and no other site may show them or a file opened from them in a frame, or load them
    into a page of its own: the UI answers a page of another site only when you follow a link there, so no site can
    make it search in the background (by `Sec-Fetch-Site`, which browsers have sent since 2023). On a machine others
    use, run `sift serve` only while you need it.
  - Any program on this machine can open connections to it without the token. It keeps at most 384 open and closes
    those past them, so many idle connections keep others waiting until they are closed, but cannot end it.
- **The home.** It holds the text of every indexed file. On Windows a home outside your profile folder takes the
  rights of the folder it lies in, often readable by every local user: keep it in a folder only you may read. On
  other systems sift makes the home and its stores' folders yours alone when it makes them.
- **The UI.** Files opened from it carry `Content-Security-Policy: sandbox`, so a saved web page in a collection can't
  run scripts as the UI; PDFs go to the browser's viewer.
- **Agents.** What a document says reaches an agent as a tool's answer, to be read as data. When an agent connects,
  sift's instructions name your collections, their folders and their front-matter fields. A field is named only if its
  name is a single plain word of at most 40 characters, so a file in a collection can add such a word to the
  instructions, but not a sentence.
- **Your files.** sift never writes to them. Only one MCP tool changes anything, `reindex`, and it changes only sift's
  stores: it reads only files `sift index` would read, inside a collection agents may see, outside hidden and linked
  folders. The path in an id (`collection/path`) names a place inside its collection's folder: one with a drive, a
  root, or a `.` or `..` step, as the system reads paths, names no document; on Windows neither does a file name that
  Windows reads as another's (ending in a dot or a space, or holding a colon). For such a path, for one below a folder
  sift does not enter (a link, a hidden folder, one sift passes over or its `.siftignore` leaves out) and for a file
  its `.siftignore` leaves out, `reindex` looks at no file there and answers the same whether one lies there or not;
  only a Windows short name (8.3) of such a folder or file is told from a name of nothing, as sift looks it up to
  find the name it stands for, which it then leaves out without reading it. An absolute path, given in place of an id
  or as the target of a link, lies inside a collection's folder only if its folder does once resolved through links
  and short names; sift resolves it only on the drive of a collection. A linked file is read only if it points into
  its collection's folder, unless the collection was added with `--follow-links`: a link in a folder from elsewhere, a
  cloned repository, may lead to any file of the machine.
- **The worker** admits only requests with its token, over HTTPS pinned by its certificate
  ([details](worker.md#security)). It listens on every address of its machine unless `--host` says otherwise. Like
  the home process, it keeps at most 384 connections open, with or without the token. Deadlines close a connection
  without the token within about 20 seconds, but they do not stop a flood: from about 5 such connections a second,
  the worker answers some requests that it is busy, as the 64 it serves at once are taken, and from about 7, every
  one. Let only your own network reach the worker.
- **Models** come from Hugging Face on first use (embedding, reranker and, for scans, OCR), each at the commit this
  version of sift pins it to: later changes to a model's repository reach no one until a release of sift moves the pin.
  Another model must be named at a full commit too, or as a local folder. Scans are rendered with PDFium, which runs no
  scripts they hold.
- **Updates.** Off unless `SIFT_UPDATE_CHECK=on`. Then a command run in a terminal asks PyPI for sift's latest version
  at most once a day, on a thread of the command, waiting at most 5 seconds: a plain HTTPS GET of
  `https://pypi.org/pypi/sift-rag/json` with `User-Agent: sift/<version>`, sending nothing of you or your files.
  `HF_HUB_OFFLINE=1` stops it too. sift never updates itself: it says which command would.
