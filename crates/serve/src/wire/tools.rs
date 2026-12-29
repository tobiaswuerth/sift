use serde_json::{Value, json};
use sift_engine::call::{DEFAULT_SIZE, MOST_PATIENCE, MOST_POINTERS};
use sift_search::answer::{MOST_PHRASINGS, MOST_SIZE};

use crate::wire::requests::SYNC_PATIENCE;

const SEARCH_SAID: &str = "Find spans answering a query by exact words and meaning together. Query: words/question; more/rarer rank higher; \"quoted\" in order; prefix*; -word excludes; \"a\" OR \"b\" either; else OR/AND unneeded. Paragraph: first 64 words for words, all for meaning. List: phrasings share; several name a hit in for. Best first, one/document before second; excess size in omitted. compact: pointers+headings only. fields: hit document fields. absent: unheld words+nearest; partial: gaps. Model-read: \"mark\":true, read starts those lines with ~, where marked/not marked; cut: \"cut\":true. newer: newer version waits. Answer: {\"hits\":[{\"at\":\"notes/a.md:1-7\",\"under\":\"VPN\",\"text\":\"...\"}],\"omitted\":{\"size\":[\"notes/b.md:1-2\"],\"more\":3}}";
const READ_SAID: &str = "Read documents by pointer: exactly lines asked, up to 20/call. collection/path:first-last as hits give, or whole collection/path; places #p12 page, #s3 slide, #sheet/Name sheet. outline: headings+line ranges+places; find: lines holding a text, numbered. Past size stops at a line, rest in rest. fields: named document fields. Answer: {\"documents\":[{\"at\":\"notes/a.md:1-7\",\"text\":\"...\"}]}";
const COLLECTIONS_SAID: &str = "List collections: source, documents, passages, encoded for meaning, fields with kind+commonest values for where. Answer: {\"collections\":[{\"name\":\"notes\",\"source\":\"D:/notes\",\"documents\":812,\"passages\":5210,\"encoded\":5210,\"fields\":[{\"name\":\"year\",\"kind\":\"number\",\"common\":[\"2024\"],\"values\":12}]}]}";
const SYNC_SAID: &str = "Bring collections in line with sources after changes: new/changed found by words at once, by meaning once encoded. Waits for words by default (wait: words/meaning/pages/nothing); reports changes in documents. Answer: {\"synced\":[{\"name\":\"notes\",\"state\":\"encoding\",\"added\":2,\"changed\":1,\"removed\":0}]}";
pub(crate) const INSTRUCTIONS: &str = "Search and read the owner's indexed documents. search locates spans by exact words and \
meaning together and cites collection/path:first-last; read returns exactly those lines. Search before answering \
from memory; give several phrasings; cite pointers.";

pub(crate) fn tools() -> Value {
    let collections = json!({ "type": "array", "items": { "type": "string" }, "description": "default: all" });
    let fields = json!({ "type": "array", "items": { "type": "string" }, "description": "fields as collections" });
    let searched = json!({
        "query": one_or_more("words/question; list=phrasings", MOST_PHRASINGS),
        "where": { "type": "string", "description": "fields, e.g. year >= 2024, tags = ml; = != < <= > >= and/or/not (), *; marked" },
        "collections": collections,
        "size": size(),
        "compact": { "type": "boolean", "description": "pointer+headings only" },
        "fields": fields,
    });
    let read = json!({
        "pointers": one_or_more("collection/path:first-last", MOST_POINTERS),
        "outline": { "type": "boolean", "description": "headings+line ranges+places" },
        "find": { "type": "string", "description": "lines holding text, case/accents ignored" },
        "size": size(),
        "fields": fields,
    });
    let usual = format!("longest seconds (default {})", SYNC_PATIENCE.as_secs());
    let patience = json!({ "type": "integer", "minimum": 0, "maximum": MOST_PATIENCE.as_secs(), "description": usual });
    let synced = json!({ "collections": collections, "wait": { "enum": ["words", "meaning", "pages", "nothing"] }, "patience_s": patience });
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

fn one_or_more(described: &str, most: usize) -> Value {
    let several = json!({ "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": most });
    json!({ "anyOf": [{ "type": "string" }, several], "description": described })
}

fn size() -> Value {
    json!({ "type": "integer", "minimum": 0, "maximum": MOST_SIZE, "description": format!("max bytes (default {DEFAULT_SIZE})") })
}
