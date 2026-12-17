# Limits

Every bound sift sets in its code: the most it reads, holds or sends, the fewest it needs, and how long it waits.
Generated from the code by `python -m tools limits --write`; a test checks that it matches the code.

| Module | Name | Value |
|---|---|---|
| `sift.api.browsing` | `FOLDER_LENGTH` | `Length(0, 32_767)` |
| `sift.api.collections` | `MOST_NAMED` | `1_000` |
| `sift.api.described` | `MOST_LISTED` | `1_000` |
| `sift.api.described` | `PATH_LENGTH` | `Length(1, 32_767)` |
| `sift.api.described` | `NAME_LENGTH` | `Length(1, 200)` |
| `sift.api.described` | `FIELD_LENGTH` | `Length(1, 1_000)` |
| `sift.api.described` | `TEXT_LENGTH` | `Length(1, 10_000)` |
| `sift.api.described` | `BUDGET_SECONDS` | `Within(0.001, 86_400.0)` |
| `sift.api.documents` | `MOST_LINE` | `2**31 - 1` |
| `sift.api.documents` | `MOST_DOCUMENTS` | `1_000` |
| `sift.api.filters` | `MOST_INTEGER` | `2**63` |
| `sift.api.filters` | `MOST_VALUES` | `100_000` |
| `sift.api.ids` | `MOST_COLLECTIONS` | `(1 << (63 - ROW_BITS)) - 1` |
| `sift.api.indexing` | `MOST_FILES` | `10_000` |
| `sift.api.jobs` | `MOST_JOB` | `(1 << 63) - 1` |
| `sift.api.outside_json` | `MOST_ANSWER_DEPTH` | `1_024` |
| `sift.api.requests` | `MOST_SHOWN` | `100` |
| `sift.api.search` | `MOST_HITS` | `10_000` |
| `sift.api.search` | `MOST_LINKS` | `100` |
| `sift.api.serving` | `MOST_PORT` | `65535` |
| `sift.api.serving` | `MOST_IDLE_SECONDS` | `604_800` |
| `sift.api.serving` | `HOST_LENGTH` | `Length(1, 253)` |
| `sift.api.sharing` | `ADDRESS_LENGTH` | `Length(1, 2_000)` |
| `sift.app.bench` | `MOST_FILE_BYTES` | `64 << 20` |
| `sift.app.bench` | `MOST_NESTING` | `8` |
| `sift.app.documents` | `MOST_ALIKE_NAMED` | `5` |
| `sift.app.embedding` | `FEWEST_COMPILED` | `20_000` |
| `sift.app.filing` | `Limits.most_record_characters` | `MOST_RECORD_CHARACTERS` |
| `sift.app.filing` | `Limits.most_file_bytes` | `MOST_FILE_BYTES` |
| `sift.app.filing` | `Limits.most_description_bytes` | `MOST_DESCRIPTION_BYTES` |
| `sift.app.filing` | `Limits.most_files_a_write` | `1000` |
| `sift.app.filing` | `Limits.most_bytes_a_write` | `64 << 20` |
| `sift.app.filing` | `Limits.most_records_a_write` | `20_000` |
| `sift.app.filing` | `Limits.most_characters_a_write` | `64 << 20` |
| `sift.app.importing` | `KEY_BYTES` | `8` |
| `sift.app.kept_decoded` | `KEPT_BYTES` | `512 << 20` |
| `sift.app.kept_decoded` | `ENTRY_BYTES` | `512` |
| `sift.app.problems` | `MOST_NAMED` | `3` |
| `sift.app.questions` | `MOST_QUESTIONS` | `256` |
| `sift.app.ruling` | `MOST_NAMED_LENGTH` | `100` |
| `sift.app.scans` | `Scanning.most_pages` | `MOST_PAGES` |
| `sift.app.scans` | `Scanning.most_slow_pages` | `MOST_SLOW_PAGES` |
| `sift.app.vector_candidates` | `MOST_WIDER` | `WIDER**2` |
| `sift.domain.codec.codes` | `WORD_BYTES` | `8` |
| `sift.domain.codec.codes` | `MOST_JOINED_BYTES` | `64 << 20` |
| `sift.domain.codec.codes` | `MOST_BITS` | `int(np.iinfo(np.uint16).max)` |
| `sift.domain.codec.shape` | `MOST_RANGE_SHIFT` | `8` |
| `sift.domain.codec.shape` | `MOST_BLOCK` | `1 << 12` |
| `sift.domain.codec.shape` | `MOST_LENGTHS_SHIFT` | `20` |
| `sift.domain.plan.indexing` | `MOST_TIME` | `2**63 - 1` |
| `sift.domain.plan.indexing` | `MOST_FILE_BYTES` | `1 << 30` |
| `sift.domain.plan.segments` | `FEWEST_JOINED` | `2` |
| `sift.domain.query.fields` | `MOST_EXACT_DIGITS` | `300` |
| `sift.domain.query.grammar` | `MOST_DEPTH` | `100` |
| `sift.domain.query.grammar` | `MOST_WORDS` | `1000` |
| `sift.domain.query.grammar` | `MOST_QUERY_CHARS` | `100_000` |
| `sift.domain.query.grammar` | `MOST_ECHOED` | `60` |
| `sift.domain.query.grammar` | `MOST_SPELLED_LENGTH` | `300` |
| `sift.domain.query.grammar` | `FEWEST_RELAXED` | `2` |
| `sift.domain.rank.bm25` | `LEAST_IDF` | `1e-6` |
| `sift.domain.rank.hybrid` | `FEWEST_TO_CUT` | `3` |
| `sift.domain.rank.measures` | `MOST_GRADE` | `10` |
| `sift.domain.rank.works` | `MOST_DOI` | `1_000` |
| `sift.domain.text.chunks` | `MOST_CHARACTERS` | `3000` |
| `sift.domain.text.chunks` | `MOST_OVERLAP` | `300` |
| `sift.domain.text.decoding` | `MARK_BYTES` | `4` |
| `sift.domain.text.decoding` | `ESCAPED_BYTES` | `range(0xDC80, 0xDD00)` |
| `sift.domain.text.front_matter` | `MOST_FLOW_NESTING` | `32` |
| `sift.domain.text.heads` | `MOST_HEAD_BYTES` | `256 << 10` |
| `sift.domain.text.heads` | `MOST_COMMENT_NESTING` | `100` |
| `sift.domain.text.json_values` | `MOST_DEPTH` | `999` |
| `sift.domain.text.markdown` | `MOST_TITLE` | `1_000` |
| `sift.domain.text.markdown` | `MOST_LINE` | `1 << 20` |
| `sift.domain.text.notes` | `MOST_HEAD` | `1 << 20` |
| `sift.domain.text.notes` | `DIGEST_BYTES` | `16` |
| `sift.domain.text.records` | `MOST_RECORD_CHARACTERS` | `64 << 20` |
| `sift.domain.text.scans` | `MOST_PAGES` | `500` |
| `sift.domain.text.scans` | `MOST_SLOW_PAGES` | `50` |
| `sift.domain.text.tokens` | `MOST_FIELD_CHARACTERS` | `1 << 20` |
| `sift.domain.text.web_pages` | `PRESCAN_BYTES` | `1_024` |
| `sift.inference.accelerator` | `LEAST_BUDGET` | `2 * GIB` |
| `sift.inference.batches` | `MOST_BATCHES_AHEAD` | `2` |
| `sift.inference.batches` | `WAITED_SECONDS` | `600.0` |
| `sift.inference.hub` | `STAMP_BYTES` | `8` |
| `sift.inference.lent_ocr` | `IDLE_SECONDS` | `300.0` |
| `sift.inference.local` | `MOST_TOKENS` | `1024` |
| `sift.inference.local` | `MOST_CHARS_PER_TOKEN` | `8` |
| `sift.inference.local` | `IDLE_SECONDS` | `300.0` |
| `sift.inference.ocr_plan` | `MOST_SLOTS` | `8` |
| `sift.inference.remote` | `MOST_TEXTS` | `256` |
| `sift.inference.remote` | `MOST_WORKER_BODY` | `32 << 20` |
| `sift.inference.remote` | `HALF_BYTES` | `2` |
| `sift.inference.remote` | `MOST_WORKER_ANSWER_BYTES` | `2 * MOST_TEXTS * MOST_BITS * HALF_BYTES` |
| `sift.inference.remote` | `SHOWN_BYTES` | `200` |
| `sift.inference.remote` | `WorkerLine.most_answer` | `MOST_WORKER_ANSWER_BYTES` |
| `sift.inference.worker_ocr` | `OCR_ANSWER_SECONDS` | `1800.0` |
| `sift.inference.worker_ocr` | `RemoteOcr.most_body` | `MOST_WORKER_BODY` |
| `sift.ingest.converter` | `MOST_COMPRESSION` | `10_000` |
| `sift.ingest.feed` | `MOST_LOOKED_AHEAD` | `1_000` |
| `sift.ingest.files` | `PIECE_BYTES` | `64 << 10` |
| `sift.ingest.ignore` | `MOST_IGNORE_BYTES` | `1 << 20` |
| `sift.ingest.links` | `MOST_HOPS` | `40` |
| `sift.ingest.mail` | `MOST_NESTED` | `50` |
| `sift.ingest.pages` | `SIDE_BYTES` | `4` |
| `sift.ingest.pages` | `CHUNK_BYTES` | `12` |
| `sift.ingest.pages` | `MOST_CHUNKS` | `1 << 10` |
| `sift.ingest.readers` | `MOST_TEXT_CHARACTERS` | `100_000_000` |
| `sift.ingest.records` | `MARK_BYTES` | `4` |
| `sift.ingest.sandbox` | `MOST_WORKERS` | `30` |
| `sift.ingest.sandbox` | `HEARD_SECONDS` | `1.0` |
| `sift.ingest.sandbox` | `Patience.base_seconds` | `600.0` |
| `sift.ingest.sandbox` | `Patience.again_base_seconds` | `120.0` |
| `sift.ingest.sandbox` | `Patience.start_seconds` | `120.0` |
| `sift.ingest.sandbox` | `Patience.stop_seconds` | `10.0` |
| `sift.ingest.sandbox` | `Room.most_answer_bytes` | `2 << 30` |
| `sift.ingest.sandbox` | `Room.most_reading_bytes` | `64 << 20` |
| `sift.interfaces.cli.commands.watching` | `TOP_EVERY_SECONDS` | `0.5` |
| `sift.interfaces.cli.logs` | `MOST_OLD_LOGS` | `3` |
| `sift.interfaces.cli.logs` | `MOST_LOGS_KEPT` | `20` |
| `sift.interfaces.cli.logs` | `LogLimits.most_bytes` | `16 << 20` |
| `sift.interfaces.cli.updates` | `TIMEOUT_SECONDS` | `3.0` |
| `sift.interfaces.cli.updates` | `DEADLINE_SECONDS` | `5.0` |
| `sift.interfaces.cli.updates` | `MOST_BYTES` | `32 << 20` |
| `sift.interfaces.cli.written` | `MOST_BRACKETS` | `64` |
| `sift.interfaces.console.live` | `REDRAW_SECONDS` | `0.1` |
| `sift.interfaces.console.live` | `HEARTBEAT_SECONDS` | `60.0` |
| `sift.interfaces.console.live` | `TICK_SECONDS` | `0.5` |
| `sift.interfaces.console.live` | `STOP_SECONDS` | `5.0` |
| `sift.interfaces.mcp.answers` | `MOST_TEXT` | `100_000` |
| `sift.interfaces.mcp.holdings` | `MOST_FIELDS_LISTED` | `200` |
| `sift.interfaces.mcp.holdings` | `MOST_UNREADABLE_LISTED` | `100` |
| `sift.interfaces.mcp.searches` | `MOST_QUERIES` | `20` |
| `sift.interfaces.server.agents` | `JOB_WAIT_SECONDS` | `20.0` |
| `sift.interfaces.server.app` | `ALIVE_SECONDS` | `30.0` |
| `sift.interfaces.server.app` | `Serving.body_seconds` | `BODY_SECONDS` |
| `sift.interfaces.server.board` | `FAILED_SHOWN_SECONDS` | `5.0` |
| `sift.interfaces.server.board` | `MINUTE_SECONDS` | `60.0` |
| `sift.interfaces.server.board` | `SHOW_EVERY_SECONDS` | `0.25` |
| `sift.interfaces.server.bodies` | `MOST_BODY` | `1 << 20` |
| `sift.interfaces.server.bodies` | `MOST_DEPTH` | `64` |
| `sift.interfaces.server.bodies` | `BODY_SECONDS` | `30.0` |
| `sift.interfaces.server.client` | `QUIET_SECONDS` | `120.0` |
| `sift.interfaces.server.endpoint` | `ENDPOINT_SECONDS` | `2.0` |
| `sift.interfaces.server.endpoint` | `LOOK_EVERY_SECONDS` | `0.05` |
| `sift.interfaces.server.endpoint` | `IDLE_SECONDS` | `900` |
| `sift.interfaces.server.gate` | `ALONE_PATIENCE_SECONDS` | `300.0` |
| `sift.interfaces.server.gate` | `LOOK_SECONDS` | `0.2` |
| `sift.interfaces.server.handshakes` | `HANDSHAKE_SECONDS` | `5` |
| `sift.interfaces.server.handshakes` | `SHUTDOWN_SECONDS` | `5` |
| `sift.interfaces.server.idle` | `IDLE_CHECK_SECONDS` | `30.0` |
| `sift.interfaces.server.idle` | `STOP_SECONDS` | `5.0` |
| `sift.interfaces.server.keys` | `TOKEN_BYTES` | `32` |
| `sift.interfaces.server.listening` | `MOST_SOCKETS` | `384` |
| `sift.interfaces.server.listening` | `MOST_REFUSED_AT_ONCE` | `64` |
| `sift.interfaces.server.open_files` | `MOST_OPEN_FILES` | `10_240` |
| `sift.interfaces.server.pings` | `PING_EVERY_SECONDS` | `10.0` |
| `sift.interfaces.server.progress` | `PROGRESS_EVERY_SECONDS` | `0.1` |
| `sift.interfaces.server.proxy` | `STARTING_SECONDS` | `60.0` |
| `sift.interfaces.server.proxy` | `QUIET_SECONDS` | `600.0` |
| `sift.interfaces.server.results` | `MOST_RESULTS` | `32` |
| `sift.interfaces.server.results` | `MOST_KEPT_HITS` | `1000` |
| `sift.interfaces.server.results` | `KeptResults.most_hits` | `MOST_KEPT_HITS` |
| `sift.interfaces.server.serving` | `GRACE_SECONDS` | `10` |
| `sift.interfaces.server.serving` | `KEEP_ALIVE_SECONDS` | `5` |
| `sift.interfaces.server.serving` | `MOST_CONNECTIONS` | `256` |
| `sift.interfaces.server.serving` | `Serve.grace_seconds` | `GRACE_SECONDS` |
| `sift.interfaces.server.serving` | `Serve.keep_alive_seconds` | `KEEP_ALIVE_SECONDS` |
| `sift.interfaces.server.serving` | `Serve.body_seconds` | `BODY_SECONDS` |
| `sift.interfaces.server.serving` | `Serve.most_connections` | `MOST_CONNECTIONS` |
| `sift.interfaces.web.reader` | `MOST_READER_LINES` | `2_000` |
| `sift.interfaces.web.reader` | `MOST_READER_CHARACTERS` | `1 << 20` |
| `sift.interfaces.web.view` | `MOST_SHOWN` | `500` |
| `sift.interfaces.web.view` | `MOST_FILTERS` | `32` |
| `sift.interfaces.web.view` | `MOST_PATH_CHARACTERS` | `4_096` |
| `sift.interfaces.web.view` | `MOST_FOLDERS_DEEP` | `256` |
| `sift.interfaces.worker.app` | `BODY_SECONDS` | `300.0` |
| `sift.interfaces.worker.app` | `REFUSED_BODY_SECONDS` | `5.0` |
| `sift.interfaces.worker.app` | `MOST_NESTING` | `4` |
| `sift.interfaces.worker.board` | `HOUR_SECONDS` | `HOUR_MINUTES * MINUTE_SECONDS` |
| `sift.interfaces.worker.serving` | `GRACE_SECONDS` | `10` |
| `sift.interfaces.worker.serving` | `KEEP_ALIVE_SECONDS` | `5` |
| `sift.interfaces.worker.serving` | `MOST_CONNECTIONS` | `64` |
| `sift.interfaces.worker.serving` | `Lend.grace_seconds` | `GRACE_SECONDS` |
| `sift.interfaces.worker.serving` | `Lend.keep_alive_seconds` | `KEEP_ALIVE_SECONDS` |
| `sift.interfaces.worker.serving` | `Lend.handshake_seconds` | `HANDSHAKE_SECONDS` |
| `sift.interfaces.worker.serving` | `Lend.shutdown_seconds` | `SHUTDOWN_SECONDS` |
| `sift.interfaces.worker.serving` | `Lend.refused_body_seconds` | `REFUSED_BODY_SECONDS` |
| `sift.remote.homes` | `ASKED_SECONDS` | `30.0` |
| `sift.remote.homes` | `GIVEN_BUDGET_SECONDS` | `25.0` |
| `sift.remote.homes` | `BUDGET_SLACK_SECONDS` | `5.0` |
| `sift.remote.lines` | `MOST_LINE_BYTES` | `1 << 30` |
| `sift.remote.pings` | `PING_SECONDS` | `5.0` |
| `sift.remote.pinned` | `CONNECT_SECONDS` | `10.0` |
| `sift.remote.pinned` | `ANSWER_SECONDS` | `600.0` |
| `sift.remote.pinned` | `LOOK_SECONDS` | `1.0` |
| `sift.remote.pulses` | `FEWEST_MISSED_PINGS` | `2` |
| `sift.retrieval.keyword.search` | `Tuning.most_batch` | `4096` |
| `sift.retrieval.keyword.search` | `Tuning.most_read` | `10_000_000` |
| `sift.retrieval.keyword.search` | `Tuning.most_expansions` | `100_000` |
| `sift.retrieval.vector.nearest` | `MOST_RESCORED` | `1000` |
| `sift.storage.collection_names` | `MOST_NAME` | `100` |
| `sift.storage.database` | `BUSY_TIMEOUT_SECONDS` | `30` |
| `sift.storage.database` | `WAL_LIMIT_BYTES` | `64 << 20` |
| `sift.storage.database` | `LEAST_SQLITE` | `(3, 38, 0)` |
| `sift.storage.database` | `MOST_VARIABLES` | `32_766` |
| `sift.storage.documents` | `MOST_DESCRIPTION_BYTES` | `512 << 20` |
| `sift.storage.kept_vectors` | `KEY_BYTES` | `16` |
| `sift.storage.keyword_lists` | `MOST_POINT` | `0x10FFFF` |
| `sift.storage.keyword_reads` | `MOST_PARTS_AHEAD` | `2` |
| `sift.storage.keywords` | `MOST_ROW` | `(1 << 63) - 1` |
| `sift.storage.readers` | `MOST_READERS_A_STORE` | `4` |
| `sift.storage.readers` | `FEWEST_ROWS_AHEAD` | `16` |
| `sift.storage.readers` | `MOST_READERS_AHEAD` | `32` |
| `sift.storage.readers` | `WAITED_SECONDS` | `600.0` |
| `sift.storage.vectors` | `MOST_WAITING_LISTED` | `4_096` |
| `sift.storage.writer` | `MOMENT_SECONDS` | `0.5` |
| `sift.storage.writer` | `ASK_AGAIN_SECONDS` | `0.05` |
| `native::hamming` | `WORD_BYTES` | `8` |
| `native::hamming` | `DISTANCE_BYTES` | `2` |
| `native::lists` | `MOST_POSITION` | `1 << 32` |
| `native::lists` | `MOST_BLOCK` | `1 << 12` |
| `native::lists` | `MOST_TIMES` | `1024` |
| `native::lists` | `BLOCK_BYTES` | `HEAD + GAP * (MOST_BLOCK - 1) + COUNT * MOST_BLOCK` |
| `native::numbers` | `MOST_BYTES` | `9` |
| `native::packs` | `PACK_BYTES` | `4000` |
| `native::packs` | `MOST_NUMBER_BYTES` | `9` |
| `native::postings` | `MOST_RANGE_SHIFT` | `8` |
| `native::postings` | `MOST_LENGTHS_SHIFT` | `20` |
