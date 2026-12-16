# Models on another machine

A machine without a GPU, such as a notebook, can embed, rerank and read scans on another machine's GPU. The worker
only computes; the machine using it keeps the stores and the files.

## Setting up

1. On the machine with the GPU, start the worker (port 8766, `--port N` for another):

   ```bash
   sift worker
   ```

   It prints a line such as `SIFT_WORKER=https://<key>@workstation:8766`. By default it answers on every address
   of its machine; `--host` names one, such as the address in your own network.

2. On the other machine, set that variable: with `export` in bash, or for new terminals with `setx` in PowerShell:

   ```powershell
   setx SIFT_WORKER https://<key>@workstation:8766
   ```

3. Let the worker through the firewall, from your own network only. On Windows, in PowerShell as administrator:

   ```powershell
   New-NetFirewallRule -DisplayName "sift worker" -Direction Inbound -Protocol TCP -LocalPort 8766 -Action Allow -RemoteAddress LocalSubnet
   ```

   If Windows asks whether to let Python through, allow it: cancelling adds a rule that blocks Python, and blocking
   rules win. On Linux with ufw: `sudo ufw allow from 192.168.1.0/24 to any port 8766 proto tcp`, with your network's
   range.

## What it does

- `sift embed` sends the passages to the worker, 256 at a time, and stores the vectors it returns. Searches embed their
  queries and rerank there too, and so does `sift serve`, so the machine using the worker never loads those models.
- `sift index` and `reindex` send the pages of a scan to the worker as pictures, up to 32 in one request, or one if
  the worker reads on its CPU; then it reads up to the first 50 pages of a scan, as it does with a worker of an older
  sift, which is sent one page a request. The worker reads them together with its OCR model, on its GPU if it has one,
  else on its CPU, beside its embedding and reranking, which pages being read do not hold up. A scan the worker cannot
  read now is read again by the next `sift index`, never on the machine using the worker. A page it refuses or fails
  on leaves that scan alone for then; a worker out of reach, refusing the key or with its GPU's memory taken is asked
  no more until then. A scan's text names the worker's OCR model.
- The machine using the worker reads at most 67,107,840 bytes of an answer and refuses a longer one. It reads the
  worker's JSON only if it nests no more than 1,024 deep, gives no key twice and holds only finite numbers.
- The worker sees the texts it embeds and reranks and the pages it reads, but no store and no files. It sizes its
  batches to its GPU and frees the GPU after 5 idle minutes, as `sift serve` does.
- It keeps at most 384 connections open and closes those past them as they come, so that idle connections, which need
  no key, cannot end it. A connection that has not finished its TLS handshake within 5 seconds is closed, and so is
  one without a whole request head within 5 seconds after it; a connection it closes is gone within 5 seconds more,
  even if the other machine does not answer the close. On Linux and macOS it raises its soft limit of open files as
  `sift serve` does.
- In a terminal that takes escape sequences, a live panel at its bottom shows its model and whether it rests, the work
  running (`◆`) and waiting (`○`) with the machine that sent it, what it did and failed in the last hour, and each
  machine it heard from in the last hour with when. `--plain` keeps to its log lines.
- Both machines need the same major version of sift; sift refuses another and says which runs where.
- The worker's `SIFT_EMBED_MODEL` decides the model, at its commit. `sift embed` and `reindex` refuse a worker whose
  model differs from the store's; a semantic search then passes the store over, saying so, and a hybrid search
  searches it by keywords alone.

## Security

The texts travel over HTTPS. On its first start the worker makes a certificate (EC P-256) and an access token of 256
random bits, kept in `SIFT_HOME/worker` (readable by you only); the key it prints holds the token and the
certificate's SHA-256 fingerprint. sift checks the worker's certificate against that fingerprint before sending
anything, so no other machine can pose as the worker, and the worker answers only requests carrying the token.
Connections need no token: any machine that reaches the worker's port may open some. Deadlines limit how long one
without the token holds a place: 5 seconds each for its TLS handshake, a request head, the body of a request it
refuses, and the close, so about 20 seconds, 15 of them among the 64 connections the worker serves at once. They do
not stop a flood. Past those 64 the worker answers that it is busy (503): from about 5 connections a second without
the token, some of your requests are answered so, and from about 7, every one. Let only your own network reach the
worker, as the firewall rule above does.

Keep the key private, like a password. The worker shows it on its terminal at start and nowhere else, not in its log,
and sift never puts it in an error message. To make a new key, delete the `worker` folder and restart the worker;
machines with the old key are then refused.

## Protocol

HTTPS with the worker's own certificate, pinned by its fingerprint, and `Authorization: Bearer <token>` on every
request; a request with a wrong or missing token, on any path, is refused (401) and its connection closed. The worker
embeds and reranks one request at a time, and reads the pages of one request at a time beside them. A request body
holds at most 32 MiB, and at most 256 texts; more is refused (413), and a body of another shape too (400).

| Request | Answer |
|---|---|
| `GET /` | JSON: the embedding `model` at its commit, the vectors' `width`, the `reranker`, sift's `version`, the `recipe` of how passages become embedding input, the `ocr` model, and `ocr_pages`, how many pages one `POST /ocr` may hold (32 on a GPU, 1 on the CPU) |
| `POST /embed` with `{"texts": [...], "query": false}` | The vectors as raw fp16, one row per text |
| `POST /rerank` with `{"query": "...", "texts": [...]}` | The raw scores, `{"scores": [...]}` |
| `GET /board` | JSON: what its panel shows: the `model`, whether it is `resting`, the `work` in flight (`kind`, `running`, `asked_by`), what was `done` and `failed` in the last hour, and the `clients` it heard from (`address`, seconds since `heard`) |
| `POST /ocr` with `{"pictures": ["<base64>", ...]}`: up to `ocr_pages` pages as sift pictures them, each an 8-bit RGB PNG at most 1,540 pixels a side, of header, data and end chunks alone | The pages' texts as Markdown, in order, `{"texts": [...]}`; more pages are refused (413), a request with another picture among them too (400), and pages the worker cannot read now, its GPU's memory taken, too (503). `{"picture": "<base64>"}`, one page as older sifts send it, is answered `{"text": "..."}` |
