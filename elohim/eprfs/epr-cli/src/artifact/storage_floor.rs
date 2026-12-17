//! Opt-in storage recipe. Local paths are bindings of the recipe, never method inputs.
use super::*;
use crate::host_link::{driver_defaults, probe, scoped_link_input, tool_version, DRIVER_INPUTS};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs, process::Command};

const BIN: &str = "elohim-storage";
const DIR: &str = "elohim/elohim-storage";
const PATH: &str = "/opt/rust/cargo/bin:/usr/local/bin:/usr/bin:/bin";
const RUST: &str = r#"--cfg getrandom_backend="custom""#;
const WRAPPER: &str = include_str!("storage-cc.sh");
const POLICY: &str = include_str!("storage-floor.json");

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Policy {
    target: String,
    toolchain: String,
    sysroot: String,
    tools: BTreeMap<String, String>,
    v2_binutils: BTreeMap<String, String>,
    compiler_profiles: Vec<BTreeMap<String, String>>,
    flags: Vec<String>,
    floor_loads: BTreeSet<PathBuf>,
}
pub(super) struct Floor {
    binutils: Option<tempfile::TempDir>,
    root: PathBuf,
    pub(super) gcc: PathBuf,
    rust: PathBuf,
    policy: Policy,
}
fn gap(reason: impl std::fmt::Display) -> ArtifactError {
    ArtifactError::Gap(format!("storage floor: {reason}"))
}
fn local(name: &str) -> ArtifactResult<PathBuf> {
    let p = PathBuf::from(std::env::var(name).map_err(|_| gap(format!("missing {name}")))?)
        .canonicalize()?;
    if !p.to_str().is_some_and(|v| {
        v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
    }) {
        return Err(gap(name));
    }
    Ok(p)
}
pub(super) fn config(value: &toml::Value) -> ArtifactResult<()> {
    if let Some(key) = value.as_table().and_then(|t| {
        t.keys()
            .find(|k| !matches!(k.as_str(), "registries" | "profile"))
    }) {
        return Err(gap(format!("unsupported Cargo configuration: {key}")));
    }
    Ok(())
}
pub(super) fn selected(d: &MethodDescriptor) -> bool {
    d.step.as_deref() == Some("mesh-build:elohim-storage")
        && d.non_path_inputs
            .get("target.isa")
            .is_some_and(|isa| isa == "x86-64-v2")
        && d.non_path_inputs.contains_key("target.sysroot")
}
/// Match a complete declared profile. Never mix executable or probe pins across profiles.
pub(super) fn check_profile(lines: &str) -> ArtifactResult<()> {
    let policy: Policy = serde_json::from_str(POLICY)?;
    match_profile(lines, &policy.compiler_profiles)
}
pub(super) fn match_profile(
    lines: &str,
    profiles: &[BTreeMap<String, String>],
) -> ArtifactResult<()> {
    let mut actual = BTreeMap::new();
    for line in lines.lines() {
        let Some(rest) = line.strip_prefix("tool:") else {
            continue;
        };
        let mut fields = rest.split('\t');
        let name = fields.next().unwrap_or_default();
        let path = match name {
            "gcc" | "link-driver" | "link-driver:target" => "/gcc",
            "cc1" => "/cc1",
            "collect2" => "/collect2",
            _ => continue,
        };
        if fields.next() != Some(path)
            || actual
                .insert(
                    name.to_owned(),
                    fields.next().unwrap_or_default().to_owned(),
                )
                .is_some()
            || fields.next().is_some()
        {
            return Err(gap("malformed compiler profile"));
        }
    }
    if actual.len() != 5 || !profiles.contains(&actual) {
        return Err(gap("unverified compiler profile"));
    }
    Ok(())
}
// Only copied, verified files enter the GCC search prefix and loader path.
// Never expose the package directory (which may also contain cc1, specs or plugins).
fn stage_binutils(
    source: &Path,
    cache: &Path,
    pins: &BTreeMap<String, String>,
) -> ArtifactResult<tempfile::TempDir> {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::Builder::new()
        .prefix("binutils-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(cache)?;
    for (name, digest) in pins {
        let bytes = fs::read(source.join(name))?;
        if format!("{:x}", Sha256::digest(&bytes)) != *digest {
            return Err(gap(format!("substituted {name}")));
        }
        let path = dir.path().join(name);
        fs::write(&path, bytes)?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o500))?;
    }
    Ok(dir)
}

impl Floor {
    pub(super) fn load(d: &MethodDescriptor) -> ArtifactResult<Self> {
        let policy: Policy = serde_json::from_str(POLICY)?;
        let expected = BTreeMap::from([
            ("target.sysroot", policy.sysroot.as_str()),
            ("target.isa", "x86-64-v2"),
            ("target.cflags", "-march=x86-64-v2"),
            ("CFLAGS_x86_64_unknown_linux_gnu", "-march=x86-64-v2"),
            ("CXXFLAGS_x86_64_unknown_linux_gnu", "-march=x86-64-v2"),
            ("CC_ENABLE_DEBUG_OUTPUT", "1"),
            ("RUSTFLAGS", RUST),
            ("LIBCLANG_PATH", "/usr/lib64"),
            ("PATH", PATH),
            ("crate", DIR),
        ]);
        if !selected(d)
            || d.non_path_inputs
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .ne(expected)
            || d.flags
                != [
                    "--bin=elohim-storage",
                    "--features=p2p p2p-iroh",
                    "--profile=dev",
                    &format!("--target={}", policy.target),
                ]
            || d.tools.get("toolchain") != Some(&policy.toolchain)
            || std::env::var("PATH").as_deref() != Ok(PATH)
        {
            return Err(gap("unexpected method or environment"));
        }
        check_build_env(d)?;
        let rust = host::compiler_root(d)?;
        if d.tools.get("rustc") != Some(&tool_line("rustc", &["-vV"], Path::new("."))?) {
            return Err(gap("rustc changed"));
        }
        if tool_line("cargo", &["-V"], Path::new("."))?.lines().next()
            != d.tools.get("cargo").map(String::as_str)
        {
            return Err(gap("cargo changed"));
        }

        let archive = sysroot::limits::read_archive(&local("EPR_STORAGE_ARCHIVE")?)?;
        if BlobCid::compute_bytes(&archive).to_string() != policy.sysroot {
            return Err(gap("archive CID mismatch"));
        }
        let root = sysroot::materialize(&archive, &local("EPR_STORAGE_CACHE")?)?;
        let gcc = local("EPR_STORAGE_GCC")?;
        let binutils = if std::env::var_os("EPR_STORAGE_BINUTILS").is_some() {
            Some(stage_binutils(
                &local("EPR_STORAGE_BINUTILS")?,
                &local("EPR_STORAGE_CACHE")?,
                &policy.v2_binutils,
            )?)
        } else {
            None
        };
        Ok(Self {
            binutils,
            root,
            gcc,
            policy,
            rust,
        })
    }
    fn flags(&self, root: &str) -> Vec<String> {
        let mut flags: Vec<_> = self
            .policy
            .flags
            .iter()
            .map(|f| f.replace("$SYSROOT", root))
            .collect();
        if let Some(dir) = &self.binutils {
            let prefix = if root == "$SYSROOT" {
                "$BINUTILS"
            } else {
                dir.path().to_str().expect("validated cache path")
            };
            flags.push(format!("-B{prefix}/"));
        }
        flags
    }
    fn rust(&self, root: &str) -> String {
        format!(
            "{RUST} -Ctarget-cpu=x86-64-v2 -Clink-arg=-fuse-ld=bfd {}",
            self.flags(root)
                .iter()
                .map(|s| format!("-Clink-arg={s}"))
                .collect::<Vec<_>>()
                .join(" ")
        )
    }
    fn query(&self, query: &str) -> ArtifactResult<PathBuf> {
        let flags = self.flags(&self.root.to_string_lossy());
        let mut args: Vec<_> = flags.iter().map(String::as_str).collect();
        args.push(query);
        let output = probe(&self.gcc, &args, PATH)?;
        if !output.status.success() {
            return Err(gap(query));
        }
        let value = std::str::from_utf8(&output.stdout).map_err(gap)?.trim();
        if value.is_empty() {
            return Err(gap(query));
        }
        Ok(PathBuf::from(value))
    }
    fn check_tool(&self, name: &str, path: &Path) -> ArtifactResult<BlobCid> {
        let bytes = fs::read(path)?;
        if matches!(name, "gcc" | "cc1" | "collect2") {
            let cid = BlobCid::compute_bytes(&bytes);
            if !self
                .policy
                .compiler_profiles
                .iter()
                .any(|p| p.get(name) == Some(&cid.to_string()))
            {
                return Err(gap(format!("substituted {name}")));
            }
            return Ok(cid);
        }
        let pins = if let Some(dir) = &self.binutils {
            if path != dir.path().join(name) {
                return Err(gap(format!("unexpected binutils path for {name}")));
            }
            &self.policy.v2_binutils
        } else {
            &self.policy.tools
        };
        if pins.get(name) != Some(&format!("{:x}", Sha256::digest(&bytes))) {
            return Err(gap(format!("substituted {name}")));
        }
        Ok(BlobCid::compute_bytes(&bytes))
    }
    pub(super) fn lines(&self) -> ArtifactResult<String> {
        let mut lines = format!("tool:gcc\t/gcc\t{}\n", self.check_tool("gcc", &self.gcc)?);
        for name in ["cargo", "rustc"] {
            let cid = BlobCid::compute_bytes(&fs::read(self.rust.join("bin").join(name))?);
            lines.push_str(&format!("tool:storage-{name}\t/rust/bin/{name}\t{cid}\n"));
        }
        for name in ["cc1", "collect2", "as", "ld", "ld.bfd"] {
            let p = self.query(&format!("-print-prog-name={name}"))?;
            let exe = resolve_tool(&p.to_string_lossy(), PATH).ok_or_else(|| gap(name))?;
            let cid = self.check_tool(
                if self.binutils.is_some() {
                    name
                } else {
                    name.trim_end_matches(".bfd")
                },
                &exe,
            )?;
            lines.push_str(&format!("tool:{name}\t/{name}\t{cid}\n"));
        }
        let mut defaults = String::new();
        tool_version(&mut defaults, "link-driver", &self.gcc, PATH, None)?;
        driver_defaults(&mut defaults, "link-driver", &self.gcc, PATH, None)?;
        lines.push_str(&defaults.replace(self.gcc.to_string_lossy().as_ref(), "/gcc"));
        check_profile(&lines)?;
        for name in DRIVER_INPUTS.into_iter().chain([
            "libc.so",
            "libm.so",
            "libgcc_s.so",
            "libdl.a",
            "libpthread.a",
            "librt.a",
            "libutil.a",
        ]) {
            let file = self.query(&format!("-print-file-name={name}"))?;
            scoped_link_input(&mut lines, name, &file, 0, None, Some(&self.root))?;
        }
        for (name, value) in [
            ("recipe", POLICY.to_owned()),
            ("wrapper", WRAPPER.to_owned()),
            ("cflags", self.flags("$SYSROOT").join(" ")),
            ("rustflags", self.rust("$SYSROOT")),
        ] {
            lines.push_str(&format!(
                "tool:storage-{name}\t/recipe/{name}\t{}\n",
                BlobCid::compute_bytes(value.as_bytes())
            ));
        }
        Ok(lines)
    }
}

impl Floor {
    pub(super) fn check_compile(&self, words: &mut Vec<String>) -> Result<(), String> {
        let flags = self.flags(&self.root.to_string_lossy());
        let actual: Vec<_> = words
            .iter()
            .filter(|w| {
                w.starts_with("-B")
                    || w.starts_with("--sysroot")
                    || w.starts_with("-isysroot")
                    || w.starts_with("-march")
            })
            .cloned()
            .collect();
        // cc may prepend its generic x86-64 default on host units and flag probes.
        // The declared -march must still be last. No other duplicate is accepted.
        let effective = actual
            .strip_prefix(&["-march=x86-64".to_owned()])
            .unwrap_or(&actual);
        if words.first().map(Path::new) != Some(&self.gcc) || effective != flags {
            return Err(format!(
                "storage floor: unexpected compiler or flags {actual:?}"
            ));
        }
        // Only these exact verified prefixes may pass the generic opaque-option check.
        words.retain(|w| !w.starts_with("-B") && w != "-march=x86-64");
        Ok(())
    }
    fn map(
        &self,
        mut map: impl std::io::BufRead,
        target: &Path,
        scratch: &Path,
        rustlib: &Path,
    ) -> ArtifactResult<()> {
        let mut seen = BTreeSet::new();
        // A debug link map exceeds a GiB. Reuse the buffer across symbol lines.
        let mut line = String::new();
        loop {
            line.clear();
            if map.read_line(&mut line)? == 0 {
                break;
            }
            let Some(item) = line.strip_prefix("LOAD ") else {
                continue;
            };
            let path = Path::new(item.trim());
            if !path.is_absolute()
                || path
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
            {
                return Err(gap(item));
            }
            let ext = path.extension().and_then(|e| e.to_str());
            // The linker's temporary objects may have gone away by the time rustc returns.
            if ext == Some("o")
                && !path.exists()
                && (path.starts_with(target) || path.starts_with(scratch))
            {
                continue;
            }
            let real = path.canonicalize()?;
            if let Ok(rel) = real.strip_prefix(&self.root) {
                seen.insert(rel.to_owned());
            } else if !(real.starts_with(target) && matches!(ext, Some("o" | "rlib"))
                || real.starts_with(rustlib) && ext == Some("rlib")
                || real.starts_with(scratch) && ext == Some("o"))
            {
                return Err(gap(item));
            }
        }
        if seen != self.policy.floor_loads {
            return Err(gap(format!(
                "unexpected link inputs: {:?}",
                seen.symmetric_difference(&self.policy.floor_loads)
                    .collect::<Vec<_>>()
            )));
        }
        Ok(())
    }
}

pub(super) struct Build {
    pub options: Options,
    pub target: PathBuf,
    pub floor: Floor,
    output: BlobCid,
}
impl Build {
    pub(super) fn openssl_probe(&self, dir: &Path) -> Vec<String> {
        let mut args = vec![self.target.join("gcc").display().to_string()];
        args.extend(
            [
                "-O0",
                "-ffunction-sections",
                "-fdata-sections",
                "-fPIC",
                "-m64",
                "-I",
            ]
            .map(String::from),
        );
        args.push(
            dir.join("openssl-build/install/include")
                .display()
                .to_string(),
        );
        args.extend(self.floor.flags(&self.floor.root.to_string_lossy()));
        args.extend(["-E", "build/expando.c"].map(String::from));
        args
    }

    pub(super) fn verify(&self, bytes: &[u8]) -> ArtifactResult<()> {
        if BlobCid::compute_bytes(bytes) != self.output {
            return Err(gap("output changed after link"));
        }
        Ok(())
    }
}

pub(super) fn build(options: &Options, d: &MethodDescriptor) -> ArtifactResult<Option<Build>> {
    if options.requires.is_some()
        || options.release.is_some()
        || options.bytes.is_some()
        || options.build_messages.is_some()
        || options.project.as_deref() != Some(BIN)
    {
        return Err(gap("put builds storage itself; external evidence refused"));
    }
    let repo = options.repo.canonicalize()?;
    let expected = describe::descriptor(&Options {
        repo: repo.clone(),
        project: Some(BIN.into()),
        bin: Some(BIN.into()),
        features: Some("p2p p2p-iroh".into()),
        rustflags: Some(RUST.into()),
        crate_dir: Some(DIR.into()),
        sources: Some("elohim/holochain/build-manifest.json#cargo-build-storage".into()),
        target: d
            .non_path_inputs
            .iter()
            .filter(|(k, _)| k.starts_with("target."))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        ..Default::default()
    })?;
    if expected.cid().map_err(gap)? != d.cid().map_err(gap)? {
        return Err(gap("descriptor differs from storage discovery"));
    }
    let key = clean_key(&repo, d)?;
    if options.input.as_deref() != Some(&key.input.to_string())
        || options.commit.as_ref().is_some_and(|c| c != &key.head)
    {
        return Err(gap("source or inputs moved"));
    }
    if reuse(options, &key)? {
        return Ok(None);
    }
    let floor = Floor::load(d)?;
    use std::os::unix::fs::PermissionsExt;
    let slot = local("CARGO_TARGET_DIR")?;
    let pool = tempfile::Builder::new()
        .prefix("storage-")
        .tempdir_in(&slot)?;
    let target = pool.keep();
    let log = target.join("commands");
    fs::create_dir_all(&log)?;
    let wrapper = target.join("gcc");
    let script = WRAPPER
        .replace("@GCC@", &floor.gcc.to_string_lossy())
        .replace("@LOG@", &log.to_string_lossy());
    fs::write(&wrapper, &script)?;
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700))?;

    let scratch = target.join("evidence");
    fs::create_dir(&scratch)?;
    let map = scratch.as_path().join("link.map");
    let messages = scratch.as_path().join("cargo.json");
    let mut cmd = Command::new(floor.rust.join("bin/cargo"));
    eprintln!("storage floor: isolated build in {}", target.display());
    cmd.env_clear();
    if let Some(dir) = &floor.binutils {
        cmd.env("LD_LIBRARY_PATH", dir.path());
    }
    for key in ["HOME", "RUSTUP_HOME", "CARGO_HOME"] {
        cmd.env(key, std::env::var_os(key).ok_or_else(|| gap(key))?);
    }
    let root = floor.root.to_string_lossy();
    let flags = floor.flags(&root).join(" ");
    let start = std::time::Instant::now();
    let status = cmd
        .current_dir(repo.join(DIR))
        .env("PATH", PATH)
        .env("LIBCLANG_PATH", "/usr/lib64")
        .env("RUSTUP_TOOLCHAIN", &floor.policy.toolchain)
        .env("RUSTC", floor.rust.join("bin/rustc"))
        .env("CARGO_BUILD_JOBS", "1")
        .env("CARGO_TARGET_DIR", &target)
        .env("TMPDIR", scratch.as_path())
        .env("CC_ENABLE_DEBUG_OUTPUT", "1")
        .env("CC_x86_64_unknown_linux_gnu", &wrapper)
        .env("CFLAGS_x86_64_unknown_linux_gnu", &flags)
        .env("CXXFLAGS_x86_64_unknown_linux_gnu", &flags)
        .env("CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER", &floor.gcc)
        .env("RUSTFLAGS", floor.rust(&root))
        .args(["rustc", "--locked", "--offline", "--message-format=json"])
        .args(&d.flags)
        .arg("--")
        .arg(format!("-Clink-arg=-Wl,-Map,{}", map.display()))
        .stdout(fs::File::create(&messages)?)
        .status()?;
    if !status.success() {
        return Err(gap(format!(
            "cargo failed {status}: {}",
            messages.display()
        )));
    }
    if fs::read_to_string(&wrapper)? != script {
        return Err(gap("compiler wrapper changed"));
    }
    let exe = target.join(&floor.policy.target).join("debug").join(BIN);
    let output = BlobCid::compute_bytes(&fs::read(&exe)?);
    let rustlib = host::compiler_root(d)?
        .join("lib/rustlib")
        .join(&floor.policy.target)
        .join("lib")
        .canonicalize()?;
    floor.map(
        std::io::BufReader::new(fs::File::open(&map)?),
        &target,
        scratch.as_path(),
        &rustlib,
    )?;
    eprintln!(
        "storage floor: {} verified LOAD inputs, output {output}, evidence {}",
        floor.policy.floor_loads.len(),
        scratch.as_path().display()
    );

    let mut options = options.clone();
    options.repo = repo;
    options.duration_ms = start.elapsed().as_millis() as u64;
    options.commit = Some(key.head);
    options.bytes = Some(exe);
    options.build_messages = Some(messages);
    Ok(Some(Build {
        options,
        target,
        floor,
        output,
    }))
}

// A local hit needs all three witnesses: the device's custody record, the
// matching signed Brit note and the locally verified output and requirements.
fn reuse(options: &Options, key: &ClosureKey) -> ArtifactResult<bool> {
    let found = peer::custody_artifacts(&options.repo, options.handle.as_deref())?;
    let mut rows = found
        .rows
        .iter()
        .filter(|r| r.device == found.device && r.key == key.key_cid.to_string());
    let Some(row) = rows.next() else {
        return Ok(false);
    };
    if rows.any(|other| {
        other.output != row.output
            || other.requires != row.requires
            || other.manifest != row.manifest
    }) {
        return Err(gap("divergent local custody"));
    }
    if inputs::recorded_key(row)? != key.key || row.isa_c.as_deref() != Some("x86-64-v2") {
        return Err(gap("inconsistent local record"));
    }
    let output = custody::parse_cid(&row.output)?;
    let requires = custody::parse_cid(
        row.requires
            .as_deref()
            .ok_or_else(|| gap("no recorded Requires"))?,
    )?;
    let docs = custody::local_documents(options, &BTreeSet::from([requires.clone()]))?;
    let Some(statement) = &docs[&requires] else {
        return Ok(false);
    };

    crate::bin::sibling::admitted_requirements(&ark_supervisor::host::observe_host(), statement)
        .map_err(gap)?;
    let signer: serde_json::Value =
        serde_json::from_str(&brit(&options.repo, &["signer", "--json"])?)?;
    let agent = signer["agentId"]
        .as_str()
        .ok_or_else(|| gap("missing signer"))?;
    if row.agent_id.as_deref() != Some(agent)
        || !attestation::matches(&options.repo, key, &output, agent, &row.commit)?
    {
        return Err(gap("unverified build attestation"));
    }
    let manifest_cid = custody::parse_cid(&row.manifest)?;
    let payload_dir = peer::payload_store_dir(&peer::Options {
        root: options.repo.clone(),
        payload_store: options.payload_store.clone(),
        ..Default::default()
    })?;
    let context = LocalBlobContext {
        custodian: AgentRef(found.device),
        in_scope_of: preflight::repository_scope(options)?,
        occurred_at: chrono::Utc::now().to_rfc3339(),
        crossing: None,
    };
    // The stream verifies chunks before the caller checks the derivation witness.
    // Publish its Use only after both have succeeded.
    use elohim_epr_rea::FlowStore;
    let mut flow = elohim_epr_rea::MemoryFlowStore::new();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let draw = runtime.block_on(async {
        let store =
            crate::payload::open_payload_store(&payload_dir, crate::payload::Access::Shared)
                .await
                .map_err(gap)?
                .store;
        let mut discard = |_: &eprfs_peer::TierBlobChunk, _: Bytes| Ok(());
        eprfs_peer::stream_local_blob(
            store.as_ref(),
            &mut flow,
            &manifest_cid,
            &context,
            &mut discard,
        )
        .await
        .map_err(gap)
    })?;
    let eprfs_peer::TierBlobStreamDraw::Completed { manifest } = draw else {
        return Err(gap("local payload incomplete"));
    };
    if manifest.byte_len != row.bytes
        || manifest.record.output != output
        || manifest.record.key != key.key
        || manifest.record.computed_by != agent
        || manifest.record.witness
            != (Witness::Attestation {
                epr: EprRef::new(format!(
                    "brit-build-ref:mesh-build:elohim-storage@{}",
                    row.commit
                )),
            })
    {
        return Err(gap("local manifest mismatch"));
    }
    let event = flow
        .records()
        .map_err(gap)?
        .into_iter()
        .next()
        .ok_or_else(|| gap("missing Use"))?
        .1;
    let used = LocalFlowStore::open(&found.served_root)
        .map_err(gap)?
        .append(event)
        .map_err(gap)?;
    println!(
        "{}",
        serde_json::json!({"local":true,"use":used.to_string(),"record":row.record,"key":row.key,"output":row.output,"manifest":row.manifest,"requires":row.requires,"commit":row.commit,"bytes":row.bytes})
    );
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(base: &Path) -> Floor {
        Floor {
            binutils: None,
            root: base.join("root"),
            gcc: base.join("gcc"),
            rust: base.join("rust"),
            policy: serde_json::from_str(POLICY).unwrap(),
        }
    }

    #[test]
    fn staged_binutils_are_pinned_isolated_and_location_independent() {
        let source = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let mut floor = fixture(cache.path());
        let tool = source.path().join("as");
        fs::write(&tool, b"verified").unwrap();
        fs::write(source.path().join("specs"), b"untrusted").unwrap();
        let pins = BTreeMap::from([(
            "as".to_string(),
            format!("{:x}", Sha256::digest(b"verified")),
        )]);
        let dir = stage_binutils(source.path(), cache.path(), &pins).unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            dir.path().metadata().unwrap().permissions().mode() & 0o077,
            0
        );
        assert!(!dir.path().join("specs").exists());
        fs::write(&tool, b"changed").unwrap();
        assert_eq!(fs::read(dir.path().join("as")).unwrap(), b"verified");
        assert!(stage_binutils(source.path(), cache.path(), &pins).is_err());
        let host = floor.flags("$SYSROOT");
        floor.binutils = Some(dir);
        assert_ne!(host, floor.flags("$SYSROOT"));
        assert!(floor.rust("$SYSROOT").ends_with("-B$BINUTILS/"));
        assert!(floor.check_tool("as", &tool).is_err());
    }

    #[test]
    fn refuses_compiler_and_search_path_substitution() {
        let dir = tempfile::tempdir().unwrap();
        let floor = fixture(dir.path());
        let mut args = vec![floor.gcc.display().to_string(), "-march=x86-64".into()];
        args.extend(floor.flags(floor.root.to_str().unwrap()));
        floor.check_compile(&mut args.clone()).unwrap();
        for extra in ["-B/host", "--sysroot=/", "-march=native", "-isysroot"] {
            let mut changed = args.clone();
            changed.push(extra.into());
            assert!(floor.check_compile(&mut changed).is_err());
        }
        args[0] = "/usr/bin/cc".into();
        assert!(floor.check_compile(&mut args).is_err());
        fs::write(&floor.gcc, "substitute").unwrap();
        assert!(floor.check_tool("gcc", &floor.gcc).is_err());
    }
    #[test]
    fn absolute_script_operands_are_relative_to_the_verified_tree() {
        let dir = tempfile::tempdir().unwrap();
        let floor = fixture(dir.path());
        fs::create_dir_all(floor.root.join("lib64")).unwrap();
        let script = floor.root.join("libc.so");
        fs::write(&script, "GROUP ( /lib64/libc.so.6 )").unwrap();
        let operand = floor.root.join("lib64/libc.so.6");
        let read = || {
            let mut lines = String::new();
            scoped_link_input(&mut lines, "libc.so", &script, 0, None, Some(&floor.root))?;
            Ok::<_, ArtifactError>(lines)
        };
        assert!(read().is_err());
        fs::write(&operand, "floor").unwrap();
        let lines = read().unwrap();
        assert!(lines.contains("libc.so>/lib64/libc.so.6\t/lib64/libc.so.6\t"));
        assert!(!lines.contains(dir.path().to_str().unwrap()));
        fs::write(&operand, "tampered").unwrap();
        assert_ne!(read().unwrap(), lines);
        fs::remove_file(&operand).unwrap();
        std::os::unix::fs::symlink("/etc/hosts", operand).unwrap();
        assert!(read().is_err());
    }
    #[test]
    fn link_map_needs_the_exact_floor_and_no_host_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let floor = fixture(dir.path());
        assert_eq!(floor.policy.floor_loads.len(), 19);
        let mut map = String::new();
        for p in &floor.policy.floor_loads {
            let file = floor.root.join(p);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, "floor").unwrap();
            map.push_str(&format!("LOAD {}\n", file.display()));
        }
        let check = |map: &str| {
            floor.map(
                map.as_bytes(),
                &dir.path().join("target"),
                &dir.path().join("scratch"),
                &floor.rust,
            )
        };
        check(&map).unwrap();
        assert!(check(map.split_once('\n').unwrap().1).is_err());
        for extra in [
            "LOAD /etc/hosts",
            "LOAD relative.o",
            "LOAD /usr/lib64/libc.so",
            "LOAD /tmp/../etc/hosts",
        ] {
            assert!(check(&format!("{map}{extra}")).is_err());
        }
    }
    #[test]
    fn make_receipts_bind_the_output_bytes_tool_and_flags() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().to_owned();
        let floor = fixture(&target);
        let logs = target.join("commands");
        let dir = target.join("openssl");
        fs::create_dir(&logs).unwrap();
        fs::create_dir(&dir).unwrap();
        let object = dir.join("libcrypto.o");
        let objects = ["libcrypto.o".to_string()];
        fs::write(&object, b"compiled").unwrap();
        let build = Build {
            options: Options::default(),
            target,
            floor,
            output: BlobCid::compute_bytes(b"elf"),
        };
        let verify = || storage_make::verify(&build, &dir, &objects, false);
        assert!(verify().is_err());
        let mut fields = vec![
            format!("{:x}", Sha256::digest(b"compiled")),
            dir.display().to_string(),
            build.floor.gcc.display().to_string(),
        ];
        fields.extend(build.floor.flags(build.floor.root.to_str().unwrap()));
        fields
            .extend(["-c", "-o", "libcrypto.o", "crypto.c", "-Wa,--noexecstack"].map(String::from));
        let receipt = logs.join("compile.test");
        fs::write(&receipt, fields.join("\0")).unwrap();
        assert_eq!(verify().unwrap(), 1);
        fs::write(&object, b"tampered").unwrap();
        assert!(verify().is_err());
        fs::write(&object, b"compiled").unwrap();
        fields.push("-Wa,-march=native".into());
        fs::write(&receipt, fields.join("\0")).unwrap();
        assert!(verify().is_err());
        assert!(build.verify(b"other").is_err());
    }

    #[test]
    fn config_cannot_redirect_cargo_or_override_the_build_environment() {
        for source in [
            "[build]\nrustc-wrapper='other'",
            "[env]\nCC='other'",
            "include=['other.toml']",
            "[target.x]\nlinker='other'",
        ] {
            assert!(config(&source.parse().unwrap()).is_err());
        }
        config(&"[profile.dev]\ndebug=0".parse().unwrap()).unwrap();
    }
}
