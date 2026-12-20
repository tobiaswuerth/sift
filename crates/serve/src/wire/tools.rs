use serde_json::{Value, json};

const SEARCH_SAID: &str = "Find the spans of the indexed documents that answer a query, by exact words and by meaning together. Write words or a question: passages holding more of the words, and rarer ones, rank higher; \"quoted words\" must occur in that order; prefix* finds words that start so; -word leaves out what holds it; OR and AND are not read. A pasted paragraph is a query too: its first 64 words count as words, all of it by meaning. Give several phrasings as a list: each gets its share, and a span found by several names them in `for`. Hits come best first, one per document before any second; what does not fit `size` is listed as pointers in `omitted`. With `compact`, hits come without text, by pointer and heading path: survey many, then `read` the best. `fields` adds the named fields of each hit's document. `absent` names query words no passage holds, with the nearest indexed word; `partial` says what the answer lacks. A hit whose text a model read or described carries \"mark\": true, `read` starts such lines with `~ `, and `where` takes `marked` (`not marked` excludes it). A hit whose text is cut to fit `size` carries \"cut\": true. Answer: {\"hits\":[{\"at\":\"notes/it/vpn.md:41-67\",\"under\":\"VPN access > Windows\",\"text\":\"...\"}],\"omitted\":{\"size\":[\"notes/it/mfa.md:5-22\"],\"more\":3}}";
const READ_SAID: &str = "Read documents by pointer: exactly the lines asked for, up to 20 pointers a call. A pointer is collection/path:first-last as hits give it, or collection/path for the whole document. A pointer may name a place instead: collection/path#p12 for a page, #s3 for a slide, #sheet/Name for a sheet. `outline` gives its headings with their line ranges and lists its places; `find` only the lines holding a text, numbered. Past `size` it stops at a line and names the rest as a pointer in `rest`. `fields` adds the document's named fields. Answer: {\"documents\":[{\"at\":\"notes/it/vpn.md:41-67\",\"text\":\"...\"}]}";
const COLLECTIONS_SAID: &str = "List the collections: source, documents, passages, how many passages are encoded for meaning, and every field with its kind and commonest values, to write `where` with. Answer: {\"collections\":[{\"name\":\"notes\",\"source\":\"D:/notes\",\"documents\":812,\"passages\":5210,\"encoded\":5210,\"fields\":[{\"name\":\"year\",\"kind\":\"number\",\"common\":[\"2024\"],\"values\":12}]}]}";
const SYNC_SAID: &str = "Bring collections in line with their sources after files changed: new and changed files are found by their words at once, by meaning once encoded. Waits for the words by default (`wait`: words, meaning or nothing) and reports what changed. Answer: {\"synced\":[{\"name\":\"notes\",\"state\":\"encoding\",\"added\":2,\"changed\":1,\"removed\":0}]}";
pub(crate) const INSTRUCTIONS: &str = "Search and read the owner's indexed documents. `search` locates spans by exact words and by \
meaning together and cites them as collection/path:first-last; `read` returns exactly those lines. Search before \
answering from memory; give several phrasings at once; cite pointers.";

pub(crate) fn tools() -> Value {
    let collections = json!({ "type": "array", "items": { "type": "string" }, "description": "only these collections (default: all)" });
    let fields = json!({ "type": "array", "items": { "type": "string" }, "description": "fields of each document to show, as `collections` names them" });
    let searched = json!({
        "query": one_or_more("words or a question; a list for several phrasings"),
        "where": { "type": "string", "description": "only documents whose fields (front matter, record keys) pass, e.g. year >= 2024 and tags = \"ml\"; =, !=, <, <=, >, >=, and, or, not, (), * in values, marked" },
        "collections": collections,
        "size": size(),
        "compact": { "type": "boolean", "description": "hits without text: pointer and heading path only" },
        "fields": fields,
    });
    let read = json!({
        "pointers": one_or_more("pointers from hits, as collection/path:first-last"),
        "outline": { "type": "boolean", "description": "the headings instead, each with the lines its section spans" },
        "find": { "type": "string", "description": "only the lines that hold this text, case and accents ignored" },
        "size": size(),
        "fields": fields,
    });
    let patience = json!({ "type": "integer", "minimum": 0, "maximum": 86_400, "description": "the longest wait in seconds (default 50)" });
    let synced = json!({ "collections": collections, "wait": { "enum": ["words", "meaning", "nothing"] }, "patience_s": patience });
    json!([
        Tool { name: "search", title: "Search documents", said: SEARCH_SAID, required: &["query"], reads: true }
            .described(&searched),
        Tool { name: "read", title: "Read lines", said: READ_SAID, required: &["pointers"], reads: true }
            .described(&read),
        Tool { name: "collections", title: "List collections", said: COLLECTIONS_SAID, required: &[], reads: true }
            .described(&json!({})),
        Tool { name: "sync", title: "Sync collections", said: SYNC_SAID, required: &[], reads: false }
            .described(&synced),
    ])
}

struct Tool {
    name: &'static str,
    title: &'static str,
    said: &'static str,
    required: &'static [&'static str],
    reads: bool,
}

impl Tool {
    fn described(&self, properties: &Value) -> Value {
        let mut schema = json!({ "type": "object", "properties": properties, "additionalProperties": false });
        if let Some(schema) = schema.as_object_mut().filter(|_| !self.required.is_empty()) {
            schema.insert("required".to_owned(), json!(self.required));
        }
        let hints = if self.reads {
            json!({ "readOnlyHint": true, "openWorldHint": false })
        } else {
            json!({ "readOnlyHint": false, "idempotentHint": true, "openWorldHint": false })
        };
        json!({
            "name": self.name,
            "title": self.title,
            "description": self.said,
            "inputSchema": schema,
            "annotations": hints,
        })
    }
}

fn one_or_more(described: &str) -> Value {
    let several = json!({ "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 20 });
    json!({ "anyOf": [{ "type": "string" }, several], "description": described })
}

fn size() -> Value {
    json!({ "type": "integer", "minimum": 0, "maximum": 1_000_000, "description": "the most characters the answer holds (default 4000)" })
}
