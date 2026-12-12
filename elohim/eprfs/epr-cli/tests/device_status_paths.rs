//! What the library's `device::status()` returns is path-free unless a caller asks for detail.
//!
//! `Check` is `Serialize`, so any caller that serializes the checks publishes whatever they carry.
//! The limit chain's cgroup paths carry a uid and session names: they are device-local detail,
//! attached only when `epr device status --limits` asks. This binary holds exactly one test, so
//! the process environment it sets is its own.

use std::fs;

/// A user-scope chain under `base`: the scope caps memory at 1 MiB under a two-core, 4 MiB
/// machine, so the sensed chain has boundaries whose source paths sit under `sys/fs/cgroup`.
fn write_host(base: &std::path::Path) {
    let leaf = "user.slice/user-1000.slice/work.scope";
    fs::create_dir_all(base.join("proc/self")).unwrap();
    fs::write(base.join("proc/self/cgroup"), format!("0::/{leaf}\n")).unwrap();
    fs::write(base.join("proc/cpuinfo"), "processor: 0\nprocessor: 1\n").unwrap();
    fs::write(base.join("proc/meminfo"), "MemTotal: 4096 kB\n").unwrap();
    let cgroup = base.join("sys/fs/cgroup");
    fs::create_dir_all(cgroup.join(leaf)).unwrap();
    fs::write(cgroup.join("cgroup.controllers"), "cpu memory pids\n").unwrap();
    for (level, memory) in [
        ("user.slice", "max"),
        ("user.slice/user-1000.slice", "max"),
        (leaf, "1048576"),
    ] {
        for (name, text) in [
            ("cgroup.controllers", "cpu memory pids"),
            ("memory.max", memory),
            ("memory.high", "max"),
            ("cpu.max", "max 100000"),
            ("pids.max", "max"),
        ] {
            fs::write(cgroup.join(level).join(name), format!("{text}\n")).unwrap();
        }
    }
}

#[test]
fn status_without_the_limits_request_carries_no_cgroup_path() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();
    write_host(base);
    fs::create_dir(base.join("repo")).unwrap();
    for (name, value) in [
        ("HOME", base.to_path_buf()),
        ("XDG_CONFIG_HOME", base.join("config")),
        ("XDG_CACHE_HOME", base.join("cache-home")),
        ("ELOHIM_DEVICE_KEY_FILE", base.join("device/seed")),
        ("ELOHIM_STATE_DIR", base.join("state")),
        ("CLAUDE_CONFIG_DIR", base.join("berth-config")),
        ("CARGO_TARGET_POOL_ROOT", base.join("cargo-pool")),
        ("EPR_STORE", base.join("store/epr")),
        ("BRIT_STORE", base.join("store/brit")),
        ("BIN_STORE", base.join("store")),
        ("EPR_HOST_ROOT", base.to_path_buf()),
        ("EPR_PROC_ROOT", base.join("proc")),
    ] {
        std::env::set_var(name, value);
    }
    std::env::set_var("EPR_UNDER_TEST", "1");
    std::env::set_var("GIT_CONFIG_GLOBAL", "/dev/null");
    std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    std::env::set_current_dir(base.join("repo")).unwrap();

    let checks = elohim_epr_cli::device::status();
    let json = serde_json::to_value(&checks).unwrap();
    let capacity = json
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["name"] == "device capacity")
        .expect("a capacity check");
    // Not vacuous: the fixture chain was sensed, with its boundaries.
    assert_eq!(
        capacity["capacity"]["limits"]["boundaryCount"], 3,
        "{capacity}"
    );
    let text = serde_json::to_string(&checks).unwrap();
    assert!(
        !text.contains("/sys/fs/cgroup"),
        "a cgroup path left the default form: {text}"
    );
}
