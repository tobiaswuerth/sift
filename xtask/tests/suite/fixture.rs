use std::io;
use std::path::Path;

use xtask::surfaces::SURFACES;

use crate::{put, repository};

pub(crate) struct Member {
    pub(crate) name: &'static str,
    pub(crate) needs: &'static [&'static str],
    pub(crate) borrows: &'static [&'static str],
}

fn manifest(member: &Member) -> String {
    let line = |name: &&str| format!("{name} = {{ workspace = true }}\n");
    let needs: String = member.needs.iter().map(line).collect();
    let borrows: String = member.borrows.iter().map(line).collect();
    format!(
        "[package]\nname = \"{}\"\nversion.workspace = true\nedition.workspace = true\nrust-version.workspace = true\nlicense.workspace = true\npublish.workspace = true\n\n[dependencies]\n{needs}\n[dev-dependencies]\n{borrows}\n[lints]\nworkspace = true\n",
        member.name
    )
}

fn block(member: &Member) -> String {
    let mut all: Vec<&str> = member.needs.iter().chain(member.borrows).copied().collect();
    all.sort_unstable();
    let listed: Vec<String> = all.iter().map(|name| format!(" \"{name}\",\n")).collect();
    let dependencies =
        if listed.is_empty() { String::new() } else { format!("dependencies = [\n{}]\n", listed.concat()) };
    format!("[[package]]\nname = \"{}\"\nversion = \"0.1.0\"\n{dependencies}", member.name)
}

fn lock(members: &[Member]) -> String {
    let mut sorted: Vec<&Member> = members.iter().collect();
    sorted.sort_by_key(|member| member.name);
    let blocks: Vec<String> = sorted.into_iter().map(block).collect();
    format!("version = 4\n\n{}", blocks.join("\n"))
}

fn folder(member: &Member) -> String {
    member.name.strip_prefix("sift-").map_or_else(|| format!("vendor/{}", member.name), |name| format!("crates/{name}"))
}

fn gate_tests() -> String {
    let own = SURFACES.iter().filter(|surface| surface.package == "xtask");
    let tests = own.map(|surface| {
        let name = surface.test;
        format!(
            "#[test]\nfn {name}() {{ let mut drawn = Seeded::new(7); assert_eq!(drawn.bytes(1), drawn.bytes(1)); }}\n"
        )
    });
    tests.collect::<Vec<_>>().concat()
}

pub(crate) fn gate_tool(root: &Path) -> io::Result<()> {
    put(root, "xtask/src/lib.rs", "")?;
    put(root, "xtask/tests/suite/main.rs", &gate_tests())
}

pub(crate) fn settings(root: &Path) -> io::Result<()> {
    put(root, ".config/nextest.toml", "")?;
    let own = "[build]\nrustflags = [\"--cfg\", \"mail_parser_checked_str\"]\n[env]\nAWS_LC_SYS_USE_SYSTEM = { value = \
               \"0\", force = true }\nSIFT4_HOME = { value = \"target/guard-home\", force = true, relative = true }\n";
    put(root, ".cargo/config.toml", own)
}

pub(crate) fn workspace(root: &Path, members: &[Member]) -> io::Result<()> {
    let paths: Vec<String> = members.iter().map(|member| format!("\"{}\"", folder(member))).collect();
    let shared: Vec<String> =
        members.iter().map(|member| format!("{} = {{ path = \"{}\" }}\n", member.name, folder(member))).collect();
    let root_manifest = format!(
        "[workspace]\nresolver = \"2\"\nmembers = [{}]\n\n[workspace.package]\nversion = \"0.1.0\"\nedition = \"2021\"\nrust-version = \"1.80\"\nlicense = \"MIT\"\npublish = false\n\n[workspace.dependencies]\n{}\n[workspace.lints.rust]\nunsafe_code = \"deny\"\n",
        paths.join(", "),
        shared.concat()
    );
    repository(root)?;
    put(root, "Cargo.toml", &root_manifest)?;
    put(root, "Cargo.lock", &lock(members))?;
    gate_tool(root)?;
    settings(root)?;
    for member in members {
        put(root, &format!("{}/Cargo.toml", folder(member)), &manifest(member))?;
        put(root, &format!("{}/src/lib.rs", folder(member)), "")?;
    }
    Ok(())
}
