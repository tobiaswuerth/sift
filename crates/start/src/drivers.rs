use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prober {
    pub program: PathBuf,
    pub hosted: bool,
}

#[cfg(windows)]
#[must_use]
pub fn probers(system: Option<PathBuf>) -> Vec<Prober> {
    let own = system.filter(|folder| folder.is_absolute()).map(|folder| folder.join("System32").join("nvidia-smi.exe"));
    own.map(|program| Prober { program, hosted: false }).into_iter().collect()
}

#[cfg(not(windows))]
#[must_use]
pub fn probers(_system: Option<PathBuf>) -> Vec<Prober> {
    let hosted = Prober { program: PathBuf::from("/usr/lib/wsl/lib/nvidia-smi"), hosted: true };
    vec![hosted, Prober { program: PathBuf::from("/usr/bin/nvidia-smi"), hosted: false }]
}
