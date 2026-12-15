//! The one reader of the limit chain: what limit this device answers to.
//!
//! `epr device` capacity and the ark supervisor's fingerprint read through [`sense`], and the ark
//! CLI's admission shadow (`ark task run` under `GATE_ADMIT=shadow`) through [`sense_with`] and
//! [`sense_use_with`]; the pure fold and every type live in `ark_core::limits`. This module only collects file text:
//! `/proc/meminfo`, `/proc/cpuinfo`, the scheduler's parallelism, DMI vendor names,
//! `/proc/self/cgroup`, `/proc/self/mountinfo` (the cgroup2 mount's root), and then every cgroup-v2 level from this process's own leaf up to the
//! visible root (`memory.max`, `memory.high`, `cpu.max`, `cpuset.cpus.effective`, `pids.max`,
//! `cgroup.controllers`, and whether the level and its `cgroup.subtree_control` are writable).
//!
//! [`sense_use_with`] reads what is in use at the level that governs each resource, for admission
//! (`ark_core::admission`): at the governing boundary the memory working set (`memory.current`
//! less the `inactive_file` of `memory.stat`) and `pids.current`, or `MemTotal - MemAvailable`
//! when the machine governs memory. The two memory figures are different measures (both leave
//! some reclaimable cache out, by different rules) and are not comparable. Processes are never governed by the
//! machine (there is no machine-wide `pids.max`), so their use is read only at a boundary.
//! Anything unreadable is unknown, never zero.
//!
//! The chain is device-private and ephemeral: rebuilt on every call, never written to disk, and
//! never sent to a peer (a cgroup path carries a uid and session names).

use std::{
    ffi::OsString,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use ark_core::{
    admission::{cgroup_memory_in_use, machine_memory_in_use, parse_current, Usage},
    limits::{
        fold, parse_membership, parse_mount_root, CgroupObservation, FileText, Level,
        LevelObservation, LimitChain, MachineObservation, Markers,
    },
    shed::committed_memory,
};

/// Where and how to sense. The filesystem root is injectable so tests run on fixture trees.
pub struct Probe<'a> {
    /// The filesystem root `/proc`, `/sys` and the container markers are read under.
    pub root: &'a Path,
    /// Environment lookup (the cluster and container markers).
    pub env: &'a dyn Fn(&str) -> Option<OsString>,
    /// The scheduler's available parallelism, used only when `/proc/cpuinfo` is unreadable.
    pub parallelism: Option<u32>,
}

/// Sense this process's limit chain on the running host.
pub fn sense() -> LimitChain {
    let parallelism = std::thread::available_parallelism()
        .ok()
        .and_then(|count| u32::try_from(count.get()).ok());
    sense_with(&Probe {
        root: Path::new("/"),
        env: &|name| std::env::var_os(name),
        parallelism,
    })
}

/// Sense the limit chain under `probe`.
pub fn sense_with(probe: &Probe<'_>) -> LimitChain {
    let root = probe.root;
    let machine = MachineObservation {
        meminfo: read(&root.join("proc/meminfo")),
        cpuinfo: read(&root.join("proc/cpuinfo")),
        parallelism: probe.parallelism,
        dmi_vendor: read(&root.join("sys/class/dmi/id/sys_vendor")),
        dmi_product: read(&root.join("sys/class/dmi/id/product_name")),
    };
    let markers = Markers {
        cluster: (probe.env)("KUBERNETES_SERVICE_HOST").is_some()
            || root.join("var/run/secrets/kubernetes.io").exists()
            || root.join("run/secrets/kubernetes.io").exists(),
        container: (probe.env)("container").is_some()
            || root.join(".dockerenv").exists()
            || root.join("run/.containerenv").exists(),
    };
    fold(&machine, &observe_cgroup(root), markers)
}

/// What is in use at the level that governs each resource in `chain`, read under `probe`.
///
/// The level is the governing one, so use and limit are always measured at the same place.
/// `chain` must have been sensed under the same probe root: a boundary's source is already a
/// path under it.
pub fn sense_use_with(probe: &Probe<'_>, chain: &LimitChain) -> Usage {
    let text = |path: PathBuf| match read(&path) {
        FileText::Text(text) => Some(text),
        FileText::Missing | FileText::Unreadable => None,
    };
    let current = |level: Level, file: &str| match level {
        Level::Boundary(index) => chain
            .boundaries
            .get(index)
            .and_then(|boundary| text(boundary.source.join(file)))
            .and_then(|text| parse_current(&text)),
        Level::Machine => None,
    };
    let memory_bytes = chain.governing.memory.and_then(|memory| match memory.at {
        Level::Machine => {
            text(probe.root.join("proc/meminfo")).and_then(|text| machine_memory_in_use(&text))
        }
        // The working set at the governing level: both files from the same directory.
        Level::Boundary(index) => chain.boundaries.get(index).and_then(|boundary| {
            let current = text(boundary.source.join("memory.current"))?;
            let stat = text(boundary.source.join("memory.stat"))?;
            cgroup_memory_in_use(&current, &stat)
        }),
    });
    // No machine-wide pid count: pids are only ever governed at a boundary.
    let pids = chain
        .governing
        .pids
        .and_then(|pids| current(pids.at, "pids.current"))
        .and_then(|count| u32::try_from(count).ok());
    Usage { memory_bytes, pids }
}

/// What is in use on the running host, for a chain [`sense`] returned.
pub fn sense_use(chain: &LimitChain) -> Usage {
    sense_use_with(
        &Probe {
            root: Path::new("/"),
            env: &|name| std::env::var_os(name),
            parallelism: None,
        },
        chain,
    )
}

/// The committed memory (`anon + kernel + shmem + unevictable`, the measure a runtime manifest
/// declares as `Measure::Committed`) at the level that governs memory in `chain`, read under
/// `probe`: beside the working set [`sense_use_with`] reads, at the same level, so pressure is
/// always measured against the limit that holds it.
///
/// At a boundary the level's own `memory.stat`: the limit and the use are two files of one
/// directory. On a machine-governed host the root cgroup's `memory.stat` at the cgroup2 mount
/// (`/sys/fs/cgroup`), which counts every process on the machine only when that mount is the
/// host's whole tree. A guest kernel can see its own whole tree. A subtree cannot
/// account for the machine, even if its stat is readable.
pub fn sense_committed_with(probe: &Probe<'_>, chain: &LimitChain) -> Option<u64> {
    let memory = chain.governing.memory?;
    let stat = match memory.at {
        Level::Machine if ark_core::shed::machine_usage_hidden(&memory) => return None,
        Level::Machine => probe.root.join("sys/fs/cgroup/memory.stat"),
        Level::Boundary(index) => chain.boundaries.get(index)?.source.join("memory.stat"),
    };
    match read(&stat) {
        FileText::Text(text) => committed_memory(&text),
        FileText::Missing | FileText::Unreadable => None,
    }
}

/// The committed memory on the running host, for a chain [`sense`] returned.
pub fn sense_committed(chain: &LimitChain) -> Option<u64> {
    sense_committed_with(
        &Probe {
            root: Path::new("/"),
            env: &|name| std::env::var_os(name),
            parallelism: None,
        },
        chain,
    )
}

fn observe_cgroup(root: &Path) -> CgroupObservation {
    let text = match read(&root.join("proc/self/cgroup")) {
        FileText::Text(text) => text,
        FileText::Missing => {
            return CgroupObservation::Unknown {
                reason: "/proc/self/cgroup is missing".into(),
            }
        }
        FileText::Unreadable => {
            return CgroupObservation::Unknown {
                reason: "/proc/self/cgroup is unreadable".into(),
            }
        }
    };
    let membership = parse_membership(&text);
    let Some(leaf) = membership.unified.clone() else {
        return if membership.v1_controllers.is_empty() {
            CgroupObservation::Unknown {
                reason: "/proc/self/cgroup names no hierarchy".into(),
            }
        } else {
            CgroupObservation::V1Only
        };
    };
    // A pure unified mount sits at /sys/fs/cgroup; the systemd hybrid layout mounts it at
    // /sys/fs/cgroup/unified beside the v1 hierarchies.
    let Some((mount_point, base)) = ["sys/fs/cgroup", "sys/fs/cgroup/unified"]
        .iter()
        .map(|dir| (format!("/{dir}"), root.join(dir)))
        .find(|(_, dir)| dir.join("cgroup.controllers").is_file())
    else {
        return CgroupObservation::Unknown {
            reason: "no cgroup-v2 mount at /sys/fs/cgroup".into(),
        };
    };
    let components: Vec<&str> = leaf.split('/').filter(|part| !part.is_empty()).collect();
    if components.contains(&"..") {
        return CgroupObservation::Unknown {
            reason: "this process's cgroup lies outside the visible namespace".into(),
        };
    }
    let mut levels = Vec::with_capacity(components.len() + 1);
    for depth in (0..=components.len()).rev() {
        let relative = components[..depth].join("/");
        let dir = if relative.is_empty() {
            base.clone()
        } else {
            base.join(&relative)
        };
        if !dir.is_dir() {
            return CgroupObservation::Unknown {
                reason: format!("cgroup level /{relative} is not visible"),
            };
        }
        levels.push(observe_level(format!("/{relative}"), dir));
    }
    // The mount's root tells a namespaced or bind-mounted subtree from the whole tree.
    let mount = parse_mount_root(&read(&root.join("proc/self/mountinfo")), &mount_point);
    CgroupObservation::Unified {
        membership,
        levels,
        mount,
    }
}

fn observe_level(cgroup_path: String, dir: PathBuf) -> LevelObservation {
    let file = |name: &str| read(&dir.join(name));
    LevelObservation {
        controllers: file("cgroup.controllers"),
        memory_max: file("memory.max"),
        memory_high: file("memory.high"),
        cpu_max: file("cpu.max"),
        cpuset_cpus_effective: file("cpuset.cpus.effective"),
        pids_max: file("pids.max"),
        writable: Some(may_write(&dir) && may_write(&dir.join("cgroup.subtree_control"))),
        cgroup_path,
        dir,
    }
}

/// Asks the kernel whether this process may write `path`; writes nothing.
fn may_write(path: &Path) -> bool {
    rustix::fs::access(path, rustix::fs::Access::WRITE_OK).is_ok()
}

fn read(path: &Path) -> FileText {
    match fs::read_to_string(path) {
        Ok(text) => FileText::Text(text),
        Err(error) if error.kind() == ErrorKind::NotFound => FileText::Missing,
        Err(_) => FileText::Unreadable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ark_core::limits::{BoundaryKind, CgroupState, Enforcer, Knob, Reading};
    use std::os::unix::fs::PermissionsExt;

    const GIB: u64 = 1024 * 1024 * 1024;

    struct Tree(tempfile::TempDir);

    impl Tree {
        fn new(mem_kib: u64, cores: usize, flags: &str, membership: &str) -> Self {
            let tree = Self(tempfile::tempdir().unwrap());
            let cpuinfo: String = (0..cores)
                .map(|index| format!("processor\t: {index}\nflags\t\t: {flags}\n\n"))
                .collect();
            tree.write("proc/cpuinfo", &cpuinfo);
            tree.write("proc/meminfo", &format!("MemTotal:       {mem_kib} kB\n"));
            tree.write("proc/self/cgroup", membership);
            tree
        }

        fn write(&self, relative: &str, text: &str) {
            let path = self.0.path().join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        /// One cgroup level with the given files (name, contents).
        fn level(&self, cgroup: &str, files: &[(&str, &str)]) {
            let dir = format!("sys/fs/cgroup{cgroup}");
            for (name, text) in files {
                self.write(&format!("{dir}/{name}"), text);
            }
            self.write(&format!("{dir}/cgroup.subtree_control"), "");
        }

        fn sense(&self, env: &dyn Fn(&str) -> Option<OsString>) -> LimitChain {
            sense_with(&Probe {
                root: self.0.path(),
                env,
                parallelism: Some(1),
            })
        }
    }

    fn no_env(_: &str) -> Option<OsString> {
        None
    }

    const UNLIMITED: &[(&str, &str)] = &[
        ("cgroup.controllers", "cpu memory pids\n"),
        ("memory.max", "max\n"),
        ("memory.high", "max\n"),
        ("cpu.max", "max 100000\n"),
        ("pids.max", "max\n"),
    ];

    #[test]
    fn bare_metal_user_scope_in_the_hybrid_layout_reads_the_process_own_leaf() {
        let leaf = "/user.slice/user-1000.slice/user@1000.service/app.slice/vte.scope";
        let tree = Tree::new(
            32 * 1024 * 1024,
            8,
            "fpu sse",
            &format!("1:net_cls:/\n0::{leaf}\n"),
        );
        tree.level(
            "",
            &[
                ("cgroup.controllers", "cpuset cpu io memory pids\n"),
                ("cpuset.cpus.effective", "0-7\n"),
            ],
        );
        tree.level("/user.slice", UNLIMITED);
        tree.level(
            "/user.slice/user-1000.slice",
            &[("pids.max", "82367\n"), UNLIMITED[0], UNLIMITED[1]],
        );
        tree.level("/user.slice/user-1000.slice/user@1000.service", UNLIMITED);
        tree.level(
            "/user.slice/user-1000.slice/user@1000.service/app.slice",
            UNLIMITED,
        );
        tree.level(
            leaf,
            &[
                ("cgroup.controllers", "memory pids\n"),
                ("memory.max", "max\n"),
                ("memory.high", "max\n"),
                ("pids.max", "37439\n"),
            ],
        );
        let chain = tree.sense(&no_env);
        assert!(matches!(chain.cgroup, CgroupState::Unified { .. }));
        assert_eq!(chain.boundaries.len(), 5);
        assert_eq!(chain.boundaries[0].kind, BoundaryKind::ServiceManagerScope);
        assert!(chain.boundaries[0].source.ends_with("vte.scope"));
        assert_eq!(chain.boundaries[0].cpu_quota_millis, Reading::NoLimit);
        assert!(chain.leaf_writable(), "the fixture leaf is ours to write");
        assert_eq!(chain.governing.memory.unwrap().value, 32 * GIB);
        assert_eq!(chain.governing.memory.unwrap().at, Level::Machine);
        assert_eq!(chain.governing.cpu_millis.unwrap().value, 8000);
        let pids = chain.governing.pids.unwrap();
        assert_eq!(
            (pids.value, pids.enforcer),
            (37439, Enforcer::ServiceManager)
        );
    }

    #[test]
    fn a_cluster_workload_leaf_governs_memory_and_the_host_stays_hard() {
        let workload = "/kubepods.slice/kubepods-burstable.slice/kubepods-burstable-podab.slice";
        let leaf = format!("{workload}/cri-containerd-0f3e.scope");
        let tree = Tree::new(128 * 1024 * 1024, 32, "fpu", &format!("0::{leaf}\n"));
        tree.level("", &[("cgroup.controllers", "cpuset cpu memory pids\n")]);
        tree.level("/kubepods.slice", UNLIMITED);
        tree.level("/kubepods.slice/kubepods-burstable.slice", UNLIMITED);
        let limit = format!("{}\n", 30 * GIB);
        let limited = [
            UNLIMITED[0],
            ("memory.max", limit.as_str()),
            UNLIMITED[2],
            UNLIMITED[3],
            UNLIMITED[4],
        ];
        tree.level(workload, &limited);
        tree.level(&leaf, &limited);
        let chain = tree.sense(&no_env);
        let memory = chain.governing.memory.unwrap();
        assert_eq!(memory.value, 30 * GIB);
        assert_eq!(memory.enforcer, Enforcer::ClusterAgent);
        assert_eq!(chain.hard.memory_bytes, Some(128 * GIB));
    }

    #[test]
    fn a_namespaced_container_root_is_read_as_the_leaf() {
        let tree = Tree::new(64 * 1024 * 1024, 16, "fpu", "0::/\n");
        let limit = format!("{}\n", 30 * GIB);
        tree.level(
            "",
            &[
                UNLIMITED[0],
                ("memory.max", limit.as_str()),
                UNLIMITED[2],
                UNLIMITED[3],
                UNLIMITED[4],
            ],
        );
        let chain = tree
            .sense(&|name| (name == "KUBERNETES_SERVICE_HOST").then(|| OsString::from("10.0.0.1")));
        assert_eq!(chain.boundaries.len(), 1);
        assert_eq!(chain.boundaries[0].kind, BoundaryKind::Container);
        let memory = chain.governing.memory.unwrap();
        assert_eq!(
            (memory.value, memory.enforcer),
            (30 * GIB, Enforcer::ClusterAgent)
        );
        assert!(memory.incomplete);
    }

    #[test]
    fn a_narrow_cpuset_and_a_virtual_machine_flag() {
        let tree = Tree::new(8 * 1024 * 1024, 8, "fpu hypervisor", "0::/pin.slice\n");
        tree.level("", &[("cgroup.controllers", "cpuset cpu memory pids\n")]);
        tree.level(
            "/pin.slice",
            &[
                ("cgroup.controllers", "cpuset\n"),
                ("cpuset.cpus.effective", "2-3\n"),
            ],
        );
        let chain = tree.sense(&no_env);
        assert_eq!(chain.hard.virtual_machine, Some(true));
        assert_eq!(
            chain.boundaries.last().unwrap().kind,
            BoundaryKind::VirtualMachine
        );
        let cpu = chain.governing.cpu_millis.unwrap();
        assert_eq!((cpu.value, cpu.knob), (2000, Knob::CpusetCpus));
    }

    #[test]
    fn cgroup_v1_only_is_said_not_parsed() {
        let tree = Tree::new(
            8 * 1024 * 1024,
            4,
            "fpu",
            "4:memory:/user.slice\n3:cpu,cpuacct:/user.slice\n",
        );
        let chain = tree.sense(&no_env);
        assert_eq!(chain.cgroup, CgroupState::V1Only);
        assert!(chain.boundaries.is_empty());
        assert!(chain.governing.memory.unwrap().incomplete);
    }

    #[test]
    fn a_hybrid_unified_mount_is_found_under_unified() {
        let tree = Tree::new(8 * 1024 * 1024, 4, "fpu", "4:memory:/x\n0::/x.scope\n");
        tree.level("/unified", &[("cgroup.controllers", "\n")]);
        tree.level("/unified/x.scope", &[("cgroup.controllers", "\n")]);
        let chain = tree.sense(&no_env);
        assert_eq!(chain.boundaries.len(), 1);
        assert_eq!(chain.boundaries[0].memory_max, Reading::NoLimit);
        assert!(
            chain.governing.memory.unwrap().incomplete,
            "memory is held by v1"
        );
    }

    #[test]
    fn malformed_and_unreadable_files_are_unknown_not_zero_and_never_panic() {
        let tree = Tree::new(8 * 1024 * 1024, 4, "fpu", "0::/a.scope\n");
        tree.level("", &[("cgroup.controllers", "cpu memory pids\n")]);
        tree.level(
            "/a.scope",
            &[
                ("cgroup.controllers", "cpu memory pids\n"),
                ("memory.max", "lots\n"),
                ("memory.high", "max\n"),
                ("cpu.max", "1 2 3\n"),
                ("pids.max", "max\n"),
            ],
        );
        let high = tree.0.path().join("sys/fs/cgroup/a.scope/memory.high");
        fs::set_permissions(&high, fs::Permissions::from_mode(0o000)).unwrap();
        let chain = tree.sense(&no_env);
        let leaf = &chain.boundaries[0];
        assert_eq!(leaf.memory_max, Reading::Unknown);
        assert_eq!(leaf.cpu_quota_millis, Reading::Unknown);
        // Root bypasses the mode bits; either way the reading is never a number.
        assert!(leaf.memory_high.limit().is_none());
        let memory = chain.governing.memory.unwrap();
        assert_eq!((memory.value, memory.at), (8 * GIB, Level::Machine));
        assert!(memory.incomplete);

        let missing = tempfile::tempdir().unwrap();
        let chain = sense_with(&Probe {
            root: missing.path(),
            env: &no_env,
            parallelism: None,
        });
        assert!(matches!(chain.cgroup, CgroupState::Unknown { .. }));
        assert_eq!(chain.governing.memory, None);
        assert_eq!(chain.governing.cpu_millis, None);
    }

    /// A subtree under container markers whose visible root carries no limit files, with the
    /// process at `/init.scope` below it, read with `mountinfo` as given (or unreadable).
    fn namespaced(mountinfo: Option<&str>) -> LimitChain {
        let tree = Tree::new(64 * 1024 * 1024, 16, "fpu", "0::/init.scope\n");
        tree.level("", &[("cgroup.controllers", "cpu memory pids\n")]);
        tree.level("/init.scope", UNLIMITED);
        tree.write(".dockerenv", "");
        match mountinfo {
            Some(text) => tree.write("proc/self/mountinfo", text),
            None => {
                tree.write("proc/self/mountinfo", "");
                let path = tree.0.path().join("proc/self/mountinfo");
                fs::remove_file(&path).unwrap();
                fs::create_dir(&path).unwrap();
            }
        }
        tree.sense(&no_env)
    }

    #[test]
    fn the_cgroup2_mount_root_decides_whether_ancestors_are_hidden() {
        let whole = namespaced(Some(
            "35 24 0:30 / /sys/fs/cgroup rw,nosuid shared:9 - cgroup2 cgroup2 rw\n",
        ));
        assert!(matches!(
            whole.cgroup,
            CgroupState::Unified {
                ancestors_hidden: false,
                ..
            }
        ));
        assert!(!whole.governing.memory.unwrap().incomplete);

        let subtree = namespaced(Some(
            "1500 1490 0:30 /system.slice/docker-ab12.scope /sys/fs/cgroup ro,nosuid - cgroup2 \
             cgroup rw\n",
        ));
        let memory = subtree.governing.memory.unwrap();
        assert!(memory.incomplete && memory.unseen.hidden_ancestors);

        // Unreadable (a directory where the file should be): the marker rule decides, and a
        // container's process below its root hides nothing by that rule.
        let unreadable = namespaced(None);
        assert!(!unreadable.governing.memory.unwrap().incomplete);
    }

    fn text(tree: &Tree, relative: &str, contents: &str) {
        tree.write(relative, contents);
    }

    fn use_of(tree: &Tree, chain: &LimitChain) -> Usage {
        sense_use_with(
            &Probe {
                root: tree.0.path(),
                env: &no_env,
                parallelism: Some(1),
            },
            chain,
        )
    }

    #[test]
    fn use_is_read_where_a_cluster_workload_governs() {
        let workload = "/kubepods.slice/kubepods-burstable.slice/kubepods-burstable-podab.slice";
        let leaf = format!("{workload}/cri-containerd-0f3e.scope");
        let tree = Tree::new(128 * 1024 * 1024, 32, "fpu", &format!("0::{leaf}\n"));
        tree.level("", &[("cgroup.controllers", "cpuset cpu memory pids\n")]);
        tree.level("/kubepods.slice", UNLIMITED);
        tree.level("/kubepods.slice/kubepods-burstable.slice", UNLIMITED);
        let workload_limit = format!("{}\n", 30 * GIB);
        tree.level(
            workload,
            &[
                UNLIMITED[0],
                ("memory.max", workload_limit.as_str()),
                ("pids.max", "4096\n"),
            ],
        );
        tree.level(&leaf, UNLIMITED);
        text(
            &tree,
            &format!("sys/fs/cgroup{workload}/memory.current"),
            "1073741824\n",
        );
        text(
            &tree,
            &format!("sys/fs/cgroup{workload}/memory.stat"),
            "anon 1073741824\ninactive_file 0\n",
        );
        text(
            &tree,
            &format!("sys/fs/cgroup{workload}/pids.current"),
            "17\n",
        );
        text(&tree, &format!("sys/fs/cgroup{leaf}/memory.current"), "5\n");
        text(&tree, &format!("sys/fs/cgroup{leaf}/pids.current"), "3\n");
        text(
            &tree,
            "proc/meminfo",
            "MemTotal: 134217728 kB\nMemAvailable: 1 kB\n",
        );
        let chain = tree.sense(&no_env);
        assert_eq!(chain.governing.memory.unwrap().at, Level::Boundary(1));
        assert_eq!(chain.governing.pids.unwrap().at, Level::Boundary(1));
        assert_eq!(
            use_of(&tree, &chain),
            Usage {
                memory_bytes: Some(GIB),
                pids: Some(17),
            },
            "the governing workload level, never the leaf and never the host"
        );
    }

    #[test]
    fn use_is_read_at_the_scope_for_pids_and_from_the_machine_for_memory() {
        let leaf = "/user.slice/user-1000.slice/user@1000.service/app.slice/vte.scope";
        let tree = Tree::new(32 * 1024 * 1024, 8, "fpu", &format!("0::{leaf}\n"));
        tree.level("", &[("cgroup.controllers", "cpu memory pids\n")]);
        tree.level("/user.slice", UNLIMITED);
        tree.level("/user.slice/user-1000.slice", UNLIMITED);
        tree.level("/user.slice/user-1000.slice/user@1000.service", UNLIMITED);
        tree.level(
            "/user.slice/user-1000.slice/user@1000.service/app.slice",
            UNLIMITED,
        );
        tree.level(
            leaf,
            &[
                ("cgroup.controllers", "memory pids\n"),
                ("memory.max", "max\n"),
                ("pids.max", "37439\n"),
            ],
        );
        text(&tree, &format!("sys/fs/cgroup{leaf}/pids.current"), "212\n");
        text(
            &tree,
            &format!("sys/fs/cgroup{leaf}/memory.current"),
            "999\n",
        );
        text(
            &tree,
            "proc/meminfo",
            "MemTotal:       33554432 kB\nMemFree: 1 kB\nMemAvailable:   16777216 kB\n",
        );
        let chain = tree.sense(&no_env);
        assert_eq!(chain.governing.memory.unwrap().at, Level::Machine);
        assert_eq!(
            chain.governing.pids.unwrap().enforcer,
            Enforcer::ServiceManager
        );
        assert_eq!(
            use_of(&tree, &chain),
            Usage {
                memory_bytes: Some(16 * GIB),
                pids: Some(212),
            }
        );
    }

    #[test]
    fn a_machine_governed_host_reads_meminfo_and_has_no_machine_pid_count() {
        let tree = Tree::new(8 * 1024 * 1024, 4, "fpu", "");
        fs::remove_file(tree.0.path().join("proc/self/cgroup")).unwrap();
        text(
            &tree,
            "proc/meminfo",
            "MemTotal: 8388608 kB\nMemAvailable: 6291456 kB\n",
        );
        let chain = tree.sense(&no_env);
        assert!(chain.boundaries.is_empty());
        assert_eq!(chain.governing.memory.unwrap().at, Level::Machine);
        assert_eq!(chain.governing.pids, None);
        assert_eq!(
            use_of(&tree, &chain),
            Usage {
                memory_bytes: Some(2 * GIB),
                pids: None,
            }
        );
    }

    #[test]
    fn unreadable_use_is_unknown_never_zero() {
        let workload = "/kubepods.slice/kubepods-burstable.slice/kubepods-burstable-podab.slice";
        let leaf = format!("{workload}/cri-containerd-0f3e.scope");
        let tree = Tree::new(128 * 1024 * 1024, 32, "fpu", &format!("0::{leaf}\n"));
        tree.level("", &[("cgroup.controllers", "cpuset cpu memory pids\n")]);
        tree.level("/kubepods.slice", UNLIMITED);
        tree.level("/kubepods.slice/kubepods-burstable.slice", UNLIMITED);
        tree.level(workload, UNLIMITED);
        tree.level(
            &leaf,
            &[
                UNLIMITED[0],
                ("memory.max", "1073741824\n"),
                ("pids.max", "64\n"),
            ],
        );
        // A directory where the file should be cannot be read; garbage cannot be parsed.
        fs::create_dir_all(
            tree.0
                .path()
                .join(format!("sys/fs/cgroup{leaf}/memory.current")),
        )
        .unwrap();
        text(
            &tree,
            &format!("sys/fs/cgroup{leaf}/pids.current"),
            "many\n",
        );
        let chain = tree.sense(&no_env);
        assert_eq!(chain.governing.memory.unwrap().at, Level::Boundary(0));
        assert_eq!(use_of(&tree, &chain), Usage::default());

        // A machine-governed host whose meminfo has no MemAvailable is unknown too.
        let host = Tree::new(8 * 1024 * 1024, 4, "fpu", "");
        fs::remove_file(host.0.path().join("proc/self/cgroup")).unwrap();
        let chain = host.sense(&no_env);
        assert_eq!(use_of(&host, &chain), Usage::default());
    }

    /// A container whose own leaf governs memory at 8 GiB, with `memory.current` and, when given,
    /// `memory.stat` at that leaf.
    fn governed_leaf(current: &str, stat: Option<&str>) -> (Tree, LimitChain) {
        let leaf = "/system.slice/docker-ab12.scope";
        let tree = Tree::new(32 * 1024 * 1024, 8, "fpu", &format!("0::{leaf}\n"));
        tree.level("", &[("cgroup.controllers", "cpu memory pids\n")]);
        tree.level("/system.slice", UNLIMITED);
        let limit = format!("{}\n", 8 * GIB);
        tree.level(
            leaf,
            &[
                UNLIMITED[0],
                ("memory.max", limit.as_str()),
                ("pids.max", "4096\n"),
            ],
        );
        text(
            &tree,
            &format!("sys/fs/cgroup{leaf}/memory.current"),
            current,
        );
        if let Some(stat) = stat {
            text(&tree, &format!("sys/fs/cgroup{leaf}/memory.stat"), stat);
        }
        let chain = tree.sense(&no_env);
        assert_eq!(chain.governing.memory.unwrap().value, 8 * GIB);
        assert!(matches!(
            chain.governing.memory.unwrap().at,
            Level::Boundary(_)
        ));
        (tree, chain)
    }

    #[test]
    fn use_under_a_cgroup_limit_is_the_working_set_not_the_page_cache() {
        // 7 GiB charged, 6 GiB of it inactive file cache the kernel reclaims before refusing.
        let stat = format!(
            "anon 1048576\nfile {}\nactive_file 0\ninactive_file {}\nunevictable 0\n",
            6 * GIB,
            6 * GIB
        );
        let (tree, chain) = governed_leaf(&format!("{}\n", 7 * GIB), Some(&stat));
        let device = use_of(&tree, &chain);
        assert_eq!(
            device.memory_bytes,
            Some(GIB),
            "memory.current - inactive_file"
        );
        // `memory.current` alone left 1 GiB free and refused 4 GiB; the working set admits it.
        let offer = ark_core::share::offer(&chain.governing, None);
        let request = ark_core::admission::Request {
            memory_bytes: Some(4 * GIB),
            ..ark_core::admission::Request::default()
        };
        let in_use = ark_core::admission::InUse {
            device,
            carried: Usage::default(),
        };
        assert!(matches!(
            ark_core::admission::admit(
                &chain.governing,
                &offer,
                &in_use,
                ark_core::admission::Origin::StewardsOwn,
                &request
            ),
            ark_core::admission::Answer::Admitted(_)
        ));
    }

    #[test]
    fn an_unreadable_or_incomplete_memory_stat_leaves_use_unknown() {
        for stat in [None, Some("anon 5\nfile 7\n"), Some("inactive_file lots\n")] {
            let (tree, chain) = governed_leaf("1073741824\n", stat);
            assert_eq!(
                use_of(&tree, &chain).memory_bytes,
                None,
                "{stat:?}: never memory.current alone"
            );
        }
    }

    #[test]
    fn inactive_file_above_current_is_unknown_use_never_zero_or_a_wrap() {
        // The two files are read one after the other; a torn reading is unknown, never zero.
        let (tree, chain) = governed_leaf("100\n", Some("inactive_file 4096\n"));
        assert_eq!(use_of(&tree, &chain).memory_bytes, None);
    }

    const STAT: &str = "anon 1000\nfile 99999\nkernel 200\nshmem 30\ninactive_file 5000\n\
                        unevictable 4\n";

    fn committed_of(tree: &Tree, chain: &LimitChain) -> Option<u64> {
        sense_committed_with(
            &Probe {
                root: tree.0.path(),
                env: &no_env,
                parallelism: Some(1),
            },
            chain,
        )
    }

    #[test]
    fn committed_is_read_beside_the_working_set_at_the_governing_level() {
        let (tree, chain) = governed_leaf("1073741824\n", Some(STAT));
        assert_eq!(committed_of(&tree, &chain), Some(1234));
        // The working set at the same level is a different measure from the same stat.
        assert_eq!(use_of(&tree, &chain).memory_bytes, Some(1073741824 - 5000));
    }

    #[test]
    fn committed_on_a_machine_governed_host_is_the_root_stat_never_meminfo() {
        // BC1: a complete chain (the whole tree mounted, every level read) governed by the
        // machine; the root stat is the machine's.
        let (host, chain) = machine_governed("/user.slice/session-2.scope", WHOLE, false, STAT);
        assert_eq!(committed_of(&host, &chain), Some(1234));
        fs::remove_file(host.0.path().join("sys/fs/cgroup/memory.stat")).unwrap();
        assert_eq!(committed_of(&host, &chain), None, "no root stat: unknown");
        // With no cgroup membership at all the chain is incomplete: unknown, root stat or not.
        let bare = Tree::new(8 * 1024 * 1024, 4, "fpu", "");
        fs::remove_file(bare.0.path().join("proc/self/cgroup")).unwrap();
        text(&bare, "sys/fs/cgroup/memory.stat", STAT);
        let chain = bare.sense(&no_env);
        assert_eq!(chain.governing.memory.unwrap().at, Level::Machine);
        assert_eq!(committed_of(&bare, &chain), None);
    }

    #[test]
    fn committed_is_unknown_when_unreadable_incomplete_or_ungoverned() {
        for stat in [None, Some("anon 5\nshmem 1\nunevictable 0\n")] {
            let (tree, chain) = governed_leaf("1073741824\n", stat);
            assert_eq!(committed_of(&tree, &chain), None, "{stat:?}");
        }
        let (tree, mut chain) = governed_leaf("1073741824\n", Some(STAT));
        chain.governing.memory = None;
        assert_eq!(committed_of(&tree, &chain), None, "no governing level");
    }

    /// A governing-level stat that exists but cannot be read (here: a directory, EISDIR, so the
    /// failure is not "not found" and holds for any uid) is unknown committed memory, never zero:
    /// ark reads it as unknown pressure and sheds nothing (ruling BB1).
    #[test]
    fn committed_is_unknown_when_the_stat_exists_but_cannot_be_read() {
        let (tree, chain) = governed_leaf("1073741824\n", None);
        let stat = tree
            .0
            .path()
            .join("sys/fs/cgroup/system.slice/docker-ab12.scope/memory.stat");
        fs::create_dir(&stat).unwrap();
        let error = fs::read_to_string(&stat).unwrap_err();
        assert_ne!(
            error.kind(),
            ErrorKind::NotFound,
            "the read must fail otherwise"
        );
        assert_eq!(committed_of(&tree, &chain), None);
    }

    /// The levels of a host tree from the root down to `leaf`, each with no limit (so the
    /// machine governs memory), the root carrying `root_stat` as its `memory.stat`, read with
    /// `mountinfo`'s cgroup2 line and the given markers.
    fn machine_governed(
        leaf: &str,
        mountinfo: &str,
        docker: bool,
        root_stat: &str,
    ) -> (Tree, LimitChain) {
        let tree = Tree::new(64 * 1024 * 1024, 16, "fpu", &format!("0::{leaf}\n"));
        tree.level("", &[("cgroup.controllers", "cpu memory pids\n")]);
        let mut path = String::new();
        for part in leaf.split('/').filter(|part| !part.is_empty()) {
            path.push('/');
            path.push_str(part);
            tree.level(&path, UNLIMITED);
        }
        text(&tree, "sys/fs/cgroup/memory.stat", root_stat);
        text(&tree, "proc/self/mountinfo", mountinfo);
        if docker {
            tree.write(".dockerenv", "");
        }
        let chain = tree.sense(&no_env);
        assert_eq!(chain.governing.memory.unwrap().at, Level::Machine);
        (tree, chain)
    }

    const WHOLE: &str = "35 24 0:30 / /sys/fs/cgroup rw,nosuid shared:9 - cgroup2 cgroup2 rw\n";
    const SUBTREE: &str =
        "1500 1490 0:30 /system.slice/docker-ab12.scope /sys/fs/cgroup ro,nosuid - \
                           cgroup2 cgroup rw\n";

    /// BC1: in a cgroup namespace whose root sits below the host's (a subtree mount), the visible
    /// root's `memory.stat` is the namespace's own, not the machine's, and a hidden ancestor may
    /// hold a tighter limit: committed memory is unknown there and so is pressure. The same tree
    /// mounted whole is the machine's, and its reading is known.
    #[test]
    fn a_namespaced_root_with_a_hidden_ancestor_is_unknown_pressure() {
        let (tree, chain) = machine_governed("/init.scope", SUBTREE, true, STAT);
        assert!(chain.governing.memory.unwrap().incomplete);
        let committed = committed_of(&tree, &chain);
        assert_eq!(
            committed, None,
            "the namespace root's stat is not the machine's"
        );
        assert_eq!(
            ark_core::shed::pressure(chain.governing.memory.as_ref(), committed),
            ark_core::shed::Pressure::Unknown(ark_core::shed::PressureUnknown::HiddenLimit)
        );
        // A container placed at the namespace root, with no mountinfo line to say so: the
        // marker rule hides the ancestors, so the same holds.
        let (tree, chain) = machine_governed("/", "", true, STAT);
        assert!(chain.governing.memory.unwrap().incomplete);
        assert_eq!(committed_of(&tree, &chain), None);

        let (tree, chain) = machine_governed("/user.slice/session-2.scope", WHOLE, false, STAT);
        let memory = chain.governing.memory.unwrap();
        assert!(!memory.incomplete, "{:?}", memory.unseen);
        let committed = committed_of(&tree, &chain);
        assert_eq!(committed, Some(1234));
        assert!(matches!(
            ark_core::shed::pressure(Some(&memory), committed),
            ark_core::shed::Pressure::Known {
                committed_bytes: 1234,
                ..
            }
        ));
    }

    /// BC1: a complete chain governed at a scope level is a known reading at that level.
    #[test]
    fn a_complete_chain_governed_at_a_scope_is_a_known_reading_there() {
        let leaf = "/user.slice/run-s16.scope";
        let tree = Tree::new(64 * 1024 * 1024, 16, "fpu", &format!("0::{leaf}\n"));
        tree.level("", &[("cgroup.controllers", "cpu memory pids\n")]);
        tree.level("/user.slice", UNLIMITED);
        let limit = format!("{}\n", 512 * 1024 * 1024);
        tree.level(
            leaf,
            &[
                UNLIMITED[0],
                ("memory.max", limit.as_str()),
                UNLIMITED[2],
                UNLIMITED[3],
                UNLIMITED[4],
            ],
        );
        text(&tree, &format!("sys/fs/cgroup{leaf}/memory.stat"), STAT);
        text(
            &tree,
            "sys/fs/cgroup/memory.stat",
            "anon 999999\nkernel 1\nshmem 1\nunevictable 1\n",
        );
        text(&tree, "proc/self/mountinfo", WHOLE);
        let chain = tree.sense(&no_env);
        let memory = chain.governing.memory.unwrap();
        assert!(matches!(memory.at, Level::Boundary(_)));
        assert!(!memory.incomplete, "{:?}", memory.unseen);
        let committed = committed_of(&tree, &chain);
        assert_eq!(
            committed,
            Some(1234),
            "the scope's own stat, not the root's"
        );
        assert_eq!(
            ark_core::shed::pressure(Some(&memory), committed),
            ark_core::shed::Pressure::Known {
                committed_bytes: 1234,
                limit_bytes: 512 * 1024 * 1024,
                holder: ark_core::shed::LimitHolder::from(memory.enforcer),
                incomplete: false,
            }
        );
    }

    #[test]
    fn the_running_host_answers_without_panicking() {
        let chain = sense();
        // What the fold guarantees on any host: an unknown machine number never yields an answer
        // presented as complete.
        if chain.hard.memory_bytes.is_none() {
            assert!(chain
                .governing
                .memory
                .is_none_or(|memory| memory.unseen.machine));
        }
        if chain.hard.cores.is_none() {
            assert!(chain
                .governing
                .cpu_millis
                .is_none_or(|cpu| cpu.unseen.machine));
        }
    }

    #[test]
    fn pressure_pairs_usage_with_the_visible_limit_on_five_hosts() {
        let mut known = Vec::new();
        for (label, guest, namespace, finite) in [
            ("scope", false, false, true),
            ("finite namespace", false, true, true),
            ("unlimited namespace", false, true, false),
            ("guest", true, false, false),
            ("guest scope", true, false, true),
        ] {
            let leaf = if namespace || !finite {
                ""
            } else {
                "/run-test.scope"
            };
            let flags = if guest { "fpu hypervisor" } else { "fpu" };
            let tree = Tree::new(
                65536,
                2,
                flags,
                &format!("0::/{name}\n", name = leaf.trim_start_matches('/')),
            );
            tree.level("", &[UNLIMITED[0]]);
            tree.write("proc/self/mountinfo", WHOLE);
            if finite || namespace {
                tree.level(leaf, UNLIMITED);
            }
            if finite {
                tree.level(leaf, &[("memory.max", "1048576\n")]);
            }
            tree.level(leaf, &[("memory.stat", STAT)]);
            let chain = tree.sense(&no_env);
            let reading = ark_core::shed::pressure(
                chain.governing.memory.as_ref(),
                committed_of(&tree, &chain),
            );
            eprintln!("{label}: {reading:?}");
            if let ark_core::shed::Pressure::Known { incomplete, .. } = reading {
                assert_eq!(incomplete, guest || namespace, "{label}");
            }
            known.push(matches!(reading, ark_core::shed::Pressure::Known {committed_bytes:1234,limit_bytes,..} if limit_bytes == if finite {1048576} else {67108864}));
        }
        assert_eq!(known, [true, true, false, true, true]);
    }
}
