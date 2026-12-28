use super::Runtime;

#[must_use]
pub const fn threads(runtime: &Runtime) -> usize {
    runtime.threads
}
