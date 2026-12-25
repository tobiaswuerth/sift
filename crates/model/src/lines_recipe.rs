use crate::formula::{bounded, fault, field, file, object, quoted, recipe_of, refuse_repeats};
use crate::json;
use crate::unfit::Unfit;

pub const LINES_KIND: &str = "lines";
const LINES_KEYS: [&str; 4] = ["kind", "strip", "classes", "files"];
const LINES_FILE_KEYS: [&str; 4] = ["letters", "reference", "detector", "recogniser"];
const MOST_STRIP: u64 = 256;
const MOST_CLASSES: u64 = 1 << 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinesRecipe {
    pub strip: u32,
    pub classes: u32,
    pub files: LinesNames,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinesNames {
    pub letters: String,
    pub reference: String,
    pub detector: String,
    pub recogniser: String,
}

impl LinesRecipe {
    pub fn read(bytes: &[u8]) -> Result<Self, Unfit> {
        let parsed = json::parsed(bytes, fault)?;
        let map = recipe_of(&parsed, &LINES_KEYS, LINES_KIND, "a line model's")?;
        let (strip, classes) = (bounded(map, "strip", MOST_STRIP)?, bounded(map, "classes", MOST_CLASSES)?);
        let names = object(field(map, "files")?, "`files`", &LINES_FILE_KEYS)?;
        let [letters, reference, detector, recogniser] = LINES_FILE_KEYS.map(|key| file(names, key));
        let recipe = Self {
            strip,
            classes,
            files: LinesNames {
                letters: letters?,
                reference: reference?,
                detector: detector?,
                recogniser: recogniser?,
            },
        };
        refuse_repeats(&recipe.listed())?;
        Ok(recipe)
    }

    #[must_use]
    pub fn listed(&self) -> [&str; 4] {
        let files = &self.files;
        [&files.letters, &files.reference, &files.detector, &files.recogniser]
    }

    #[must_use]
    pub fn text(&self) -> String {
        let named = LINES_FILE_KEYS.iter().zip(self.listed());
        let files: Vec<String> = named.map(|(key, name)| format!("\"{key}\":{}", quoted(name))).collect();
        format!(
            "{{\"kind\":{},\"strip\":{},\"classes\":{},\"files\":{{{}}}}}",
            quoted(LINES_KIND),
            self.strip,
            self.classes,
            files.join(",")
        )
    }
}
