use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};

const REACH: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Companion {
    name: &'static str,
    named: &'static str,
    package: &'static str,
}

pub const MODEL_WORKER: Companion = Companion { name: "sift-model", named: "SIFT_TEST_MODEL", package: "sift-infer" };
pub const CONVERT_WORKER: Companion =
    Companion { name: "sift-convert", named: "SIFT_TEST_CONVERT", package: "sift-convert" };

#[derive(Clone, Debug)]
pub struct Unbuilt {
    reason: String,
}

impl fmt::Display for Unbuilt {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        shown.write_str(&self.reason)
    }
}

impl Error for Unbuilt {}

impl Companion {
    pub fn found(&self) -> Result<PathBuf, Unbuilt> {
        let named = std::env::var_os(self.named).map(PathBuf::from);
        let tests = std::env::current_exe().unwrap_or_default();
        self.located(named.as_deref(), &tests)
    }

    pub fn located(&self, named: Option<&Path>, tests: &Path) -> Result<PathBuf, Unbuilt> {
        let Self { name, named: variable, package } = self;
        let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        let beside = tests.ancestors().skip(1).take(REACH).map(|folder| folder.join(&file));
        let lying = named.map(Path::to_path_buf).into_iter().chain(beside).find(|path| path.is_file());
        lying.ok_or_else(|| Unbuilt {
            reason: format!(
                "{name} is not built: run `cargo build --locked -p {package} --bin {name}`, or name the program by \
                 {variable}"
            ),
        })
    }
}
