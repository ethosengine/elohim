//! Autotools and OpenSSL use cc for discovery and Make for compilation.
//! Check every retained member by name and digest against a successful compiler call.
use super::{isa_c_archive, isa_c_evidence, storage_floor::Build};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs, path::Path};

pub(super) fn verify(
    build: &Build,
    dir: &Path,
    objects: &[String],
    sodium: bool,
) -> Result<usize, String> {
    // The locked sodium Makefile builds CPUID-dispatched implementations with
    // per-file switches. Match both the source and complete switch sequence.
    let dispatch: std::collections::BTreeMap<String, Vec<String>> =
        serde_json::from_str(include_str!("storage-sodium.json")).map_err(|e| e.to_string())?;
    let mut compiled = BTreeSet::new();
    let logs = fs::read_dir(build.target.join("commands")).map_err(|e| e.to_string())?;
    for log in logs {
        let file = log.map_err(|e| e.to_string())?.path();
        let receipt = fs::read_to_string(file).map_err(|e| e.to_string())?;
        let mut fields = receipt.split_terminator('\0');
        let digest = fields.next().ok_or("missing digest")?;
        let cwd = Path::new(fields.next().ok_or("missing directory")?);
        if !cwd.starts_with(dir) {
            continue;
        }
        let mut args: Vec<_> = fields.map(str::to_owned).collect();
        let Some(output) = args
            .windows(2)
            .find(|w| w[0] == "-o")
            .and_then(|w| Path::new(&w[1]).file_name())
            .and_then(|s| s.to_str())
            .map(str::to_owned)
        else {
            return Err("missing output".into());
        };
        // OpenSSL marks the stack non-executable. No other assembler option is allowed.
        if !sodium {
            args.retain(|a| a != "-Wa,--noexecstack");
        }
        if sodium && cwd == dir.join("source/libsodium-stable/src/libsodium") {
            let specialized =
                |s: &String| s.starts_with("-m") && s != "-m64" && !s.starts_with("-march");
            let features = args
                .iter()
                .filter(|s| specialized(s))
                .cloned()
                .collect::<Vec<_>>()
                .join(" ");
            if let Some(sources) = dispatch.get(&features) {
                if args
                    .windows(2)
                    .any(|w| w[0] == "-c" && sources.contains(&w[1]))
                {
                    args.retain(|s| !specialized(s));
                }
            }
        }
        if !args.iter().any(|s| s == "-c")
            || build.floor.check_compile(&mut args).is_err()
            || isa_c_evidence::opaque(&args).is_some()
            || !isa_c_evidence::compile_findings("make", &args, "-march=x86-64-v2").is_empty()
        {
            continue;
        }
        compiled.insert((output, digest.to_owned()));
    }
    let mut checked = 0;
    let mut check = |name: String, data: &[u8]| {
        let hash = format!("{:x}", Sha256::digest(data));
        if !compiled.contains(&(name.clone(), hash)) {
            return Err(format!("no matching floor compile of {name}"));
        }
        checked += 1;
        Ok(())
    };
    for object in objects {
        let path = dir.join(object);
        let bytes = fs::read(&path).map_err(|e| e.to_string())?;
        if object.ends_with(".a") {
            for member in isa_c_archive::members(&bytes)? {
                check(member.name, &member.data)?;
            }
        } else {
            check(
                path.file_name()
                    .and_then(|s| s.to_str())
                    .ok_or("invalid object name")?
                    .to_owned(),
                &bytes,
            )?;
        }
    }
    if checked == 0 {
        return Err("no make objects".into());
    }
    Ok(checked)
}
