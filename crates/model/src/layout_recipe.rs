use serde_json::{Map, Value};

use crate::formula::{bounded, fault, field, file, object, quoted, refuse_repeats, require_recipe_kind};
use crate::json;
use crate::unfit::Unfit;

pub const LAYOUT_KIND: &str = "layout";
const LAYOUT_KEYS: [&str; 5] = ["kind", "side", "queries", "labels", "files"];
const LAYOUT_FILE_KEYS: [&str; 3] = ["reference", "gpu", "cpu"];
const GRAPH_KEYS: [&str; 2] = ["graph", "weights"];
const MOST_PAGE_SIDE: u64 = 4096;
const MOST_CANDIDATES: u64 = 4096;
const MOST_PAGE_KINDS: usize = 256;
const MOST_KIND_NAME: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutParts {
    pub graph: String,
    pub weights: String,
}

impl LayoutParts {
    fn text(&self) -> String {
        format!("{{\"graph\":{},\"weights\":{}}}", quoted(&self.graph), quoted(&self.weights))
    }

    fn read(map: &Map<String, Value>, key: &str) -> Result<Self, Unfit> {
        let inner = object(field(map, key)?, &format!("`{key}`"), &GRAPH_KEYS)?;
        Ok(Self { graph: file(inner, "graph")?, weights: file(inner, "weights")? })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutNames {
    pub reference: String,
    pub gpu: LayoutParts,
    pub cpu: LayoutParts,
}

impl LayoutNames {
    fn read(map: &Map<String, Value>) -> Result<Self, Unfit> {
        let names = object(field(map, "files")?, "`files`", &LAYOUT_FILE_KEYS)?;
        Ok(Self {
            reference: file(names, "reference")?,
            gpu: LayoutParts::read(names, "gpu")?,
            cpu: LayoutParts::read(names, "cpu")?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutRecipe {
    pub side: u32,
    pub queries: u32,
    pub labels: Vec<String>,
    pub files: LayoutNames,
}

fn labels(map: &Map<String, Value>) -> Result<Vec<String>, Unfit> {
    let listed = field(map, "labels")?.as_array().ok_or_else(|| fault("has `labels` that are not a list"))?;
    if listed.is_empty() || listed.len() > MOST_PAGE_KINDS {
        return Err(fault(format!("lists {} `labels`, where 1 to {MOST_PAGE_KINDS} are allowed", listed.len())));
    }
    let label = |value: &Value| {
        let fitting = value.as_str().filter(|label| !label.is_empty() && label.len() <= MOST_KIND_NAME);
        fitting.map(str::to_owned)
    };
    let read: Option<Vec<String>> = listed.iter().map(label).collect();
    read.ok_or_else(|| fault(format!("has a label that is no text of 1 to {MOST_KIND_NAME} bytes")))
}

impl LayoutRecipe {
    pub fn read(bytes: &[u8]) -> Result<Self, Unfit> {
        let parsed = json::parsed(bytes, fault)?;
        let map = object(&parsed, "the recipe", &LAYOUT_KEYS)?;
        require_recipe_kind(map, LAYOUT_KIND, "a layout model's")?;
        let recipe = Self {
            side: bounded(map, "side", MOST_PAGE_SIDE)?,
            queries: bounded(map, "queries", MOST_CANDIDATES)?,
            labels: labels(map)?,
            files: LayoutNames::read(map)?,
        };
        refuse_repeats(&recipe.listed())?;
        Ok(recipe)
    }

    #[must_use]
    pub fn listed(&self) -> Vec<&str> {
        let files = &self.files;
        vec![&files.reference, &files.gpu.graph, &files.gpu.weights, &files.cpu.graph, &files.cpu.weights]
            .into_iter()
            .map(String::as_str)
            .collect()
    }

    #[must_use]
    pub fn text(&self) -> String {
        let files = &self.files;
        let names = format!(
            "{{\"reference\":{},\"gpu\":{},\"cpu\":{}}}",
            quoted(&files.reference),
            files.gpu.text(),
            files.cpu.text()
        );
        let labels: Vec<String> = self.labels.iter().map(|label| quoted(label)).collect();
        format!(
            "{{\"kind\":{},\"side\":{},\"queries\":{},\"labels\":[{}],\"files\":{names}}}",
            quoted(LAYOUT_KIND),
            self.side,
            self.queries,
            labels.join(",")
        )
    }
}
