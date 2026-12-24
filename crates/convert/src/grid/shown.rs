#[derive(Clone, Debug)]
pub(crate) struct Datum {
    pub(crate) column: u32,
    pub(crate) text: String,
}

#[derive(Clone, Debug)]
pub(crate) struct Shown {
    pub(crate) row: u32,
    pub(crate) values: Vec<Datum>,
}
