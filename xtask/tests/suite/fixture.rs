use std::io;
use std::path::Path;

use crate::put;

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
        "[package]\nname = \"{}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n{needs}\n[dev-dependencies]\n{borrows}\n[lints]\nworkspace = true\n",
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

pub(crate) fn workspace(root: &Path, members: &[Member]) -> io::Result<()> {
    let paths: Vec<String> = members.iter().map(|member| format!("\"crates/{}\"", member.name)).collect();
    let shared: Vec<String> =
        members.iter().map(|member| format!("{0} = {{ path = \"crates/{0}\" }}\n", member.name)).collect();
    let root_manifest = format!(
        "[workspace]\nresolver = \"2\"\nmembers = [{}]\n\n[workspace.dependencies]\n{}\n[workspace.lints.rust]\nunsafe_code = \"deny\"\n",
        paths.join(", "),
        shared.concat()
    );
    put(root, "Cargo.toml", &root_manifest)?;
    put(root, "Cargo.lock", &lock(members))?;
    put(root, "xtask/src/lib.rs", "")?;
    for member in members {
        put(root, &format!("crates/{}/Cargo.toml", member.name), &manifest(member))?;
        put(root, &format!("crates/{}/src/lib.rs", member.name), "")?;
    }
    Ok(())
}
