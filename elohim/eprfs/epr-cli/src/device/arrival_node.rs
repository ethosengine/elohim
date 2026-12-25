//! The `node version` line of `epr device status`: the Node on `PATH` beside the version this
//! checkout declares in `.nvmrc`.
//!
//! Some gates carry the exact Node version in their key, so two devices on different versions
//! never share a result of theirs, and the miss looks like any other. The line only says so: it
//! never refuses, and it installs nothing.
use super::{Check, State};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const NODE_CHECK: &str = "node version";
/// The one declaration of the Node version, at the checkout's root.
const NODE_PIN: &str = ".nvmrc";
/// How long `node --version` may take before the line reads unknown.
const NODE_ANSWER: Duration = Duration::from_secs(2);

/// What `.nvmrc` says.
enum Declared {
    Nothing,
    Version(String),
    Unreadable(String),
}

/// What the first `node` on `PATH` says.
enum Running {
    Absent,
    Version { version: String, at: PathBuf },
    Unreadable(String),
}

/// The line for the checkout at `root`. `does_not_build` is the device's declared role.
pub(super) fn line(
    root: &Path,
    env: &dyn Fn(&str) -> Option<String>,
    does_not_build: bool,
) -> Check {
    line_with(root, env, does_not_build, &|node| {
        ask(node, root, NODE_ANSWER)
    })
}

/// [`line`] with the question to `node` supplied; it is asked only when a version is declared.
fn line_with(
    root: &Path,
    env: &dyn Fn(&str) -> Option<String>,
    does_not_build: bool,
    ask: &dyn Fn(&Path) -> Result<String, String>,
) -> Check {
    let declared = match declared(root) {
        Declared::Nothing => {
            return Check::new(
                NODE_CHECK,
                State::Ok,
                "this checkout declares no Node version",
                None,
            )
        }
        Declared::Unreadable(why) => {
            return Check::new(
                NODE_CHECK,
                State::Unknown,
                why,
                Some(format!("restore {NODE_PIN} from the integration branch")),
            )
        }
        Declared::Version(version) => version,
    };
    // The pre-push hook selects nvm's default version, so installing the declared one is not
    // enough while the default names another.
    let cure = Some(format!(
        "nvm install {declared} && nvm alias default {declared}; where there is no nvm, install \
         Node {declared} and put it first on PATH"
    ));
    match running(env, ask) {
        Running::Version { version, at } if version == declared => Check::new(
            NODE_CHECK,
            State::Ok,
            format!("{version} at {}, as {NODE_PIN} declares", at.display()),
            None,
        ),
        // Said on a device that does not build too: it still computes a gate's key to take
        // another device's result, and its Node is in that key.
        Running::Version { version, at } => Check::new(
            NODE_CHECK,
            State::Degraded,
            format!(
                "{version} at {}, but {NODE_PIN} declares {declared}; results of gates whose key \
                 names Node cannot be shared with devices on the declared version",
                at.display()
            ),
            cure,
        ),
        Running::Absent if does_not_build => Check::new(
            NODE_CHECK,
            State::Ok,
            format!("{declared} is not required; this device declares does not build"),
            None,
        ),
        Running::Absent => Check::new(
            NODE_CHECK,
            State::Degraded,
            format!("no node on PATH; {NODE_PIN} declares {declared} and no gate runs without it"),
            cure,
        ),
        Running::Unreadable(why) => Check::new(
            NODE_CHECK,
            State::Unknown,
            format!("{NODE_PIN} declares {declared}; {why}"),
            cure,
        ),
    }
}

fn declared(root: &Path) -> Declared {
    match fs::read_to_string(root.join(NODE_PIN)) {
        Ok(text) => exact_version(&text).map_or_else(
            || Declared::Unreadable(format!("{NODE_PIN} names no exact version")),
            Declared::Version,
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Declared::Nothing,
        Err(error) => Declared::Unreadable(format!("{NODE_PIN}: {error}")),
    }
}

fn running(
    env: &dyn Fn(&str) -> Option<String>,
    ask: &dyn Fn(&Path) -> Result<String, String>,
) -> Running {
    let path = env("PATH").unwrap_or_default();
    let Some(at) = std::env::split_paths(&path)
        .map(|dir| dir.join("node"))
        .find(|node| node.is_file() && crate::doctor::is_executable(node))
    else {
        return Running::Absent;
    };
    match ask(&at) {
        Ok(answer) => match exact_version(&answer) {
            Some(version) => Running::Version { version, at },
            None => Running::Unreadable(format!("{} named no version", at.display())),
        },
        Err(why) => Running::Unreadable(format!("{}: {why}", at.display())),
    }
}

/// `node --version`, bounded by `wait`.
fn ask(node: &Path, root: &Path, wait: Duration) -> Result<String, String> {
    use crate::host_link::{bounded_output, Bounded};
    let mut command = Command::new(node);
    command
        .arg("--version")
        .current_dir(root)
        .stdin(Stdio::null());
    match bounded_output(&mut command, Instant::now() + wait).map_err(|error| error.to_string())? {
        Bounded::Done(output) if output.status.success() => {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        }
        Bounded::Done(output) => Err(format!("--version ended with {}", output.status)),
        Bounded::Expired => Err("--version did not answer in time".into()),
        Bounded::TooLarge => Err("--version answered too much".into()),
    }
}

/// `24.24.0` from `v24.24.0` or `24.24.0`; a range or an alias is no exact version.
fn exact_version(text: &str) -> Option<String> {
    let text = text.trim();
    let version = text.strip_prefix('v').unwrap_or(text);
    let parts: Vec<&str> = version.split('.').collect();
    let exact = parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    exact.then(|| version.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fork_test::write_executable;

    /// A checkout declaring `pin` (or nothing), and the `PATH` directory of a `node` nobody runs.
    fn checkout(pin: Option<&str>) -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().unwrap();
        if let Some(pin) = pin {
            fs::write(dir.path().join(NODE_PIN), pin).unwrap();
        }
        let bin = dir.path().join("bin");
        fs::create_dir(&bin).unwrap();
        write_executable(&bin.join("node"), "#!/bin/sh\nexit 1\n");
        let path = bin.display().to_string();
        (dir, path)
    }
    fn read(pin: &str, does_not_build: bool, answer: Result<&str, &str>) -> Check {
        let (dir, path) = checkout(Some(pin));
        let env = |name: &str| (name == "PATH").then(|| path.clone());
        line_with(dir.path(), &env, does_not_build, &|_| {
            answer.map(str::to_owned).map_err(str::to_owned)
        })
    }

    #[test]
    fn the_declared_version_is_ok_and_another_degrades_with_its_cure() {
        assert_eq!(read("1.2.3\n", false, Ok("v1.2.3\n")).state, State::Ok);
        assert_eq!(read("v1.2.3", false, Ok("v1.2.3\n")).state, State::Ok);
        for does_not_build in [false, true] {
            let other = read("1.2.3\n", does_not_build, Ok("v1.2.30\n"));
            assert_eq!(other.state, State::Degraded, "{other}");
            assert!(other.detail.contains("1.2.30 at "), "{other}");
            assert!(other.detail.contains("cannot be shared"), "{other}");
            let cure = other.cure.unwrap();
            assert!(cure.contains("nvm install 1.2.3 "), "{cure}");
            assert!(cure.contains("where there is no nvm"), "{cure}");
        }
    }

    #[test]
    fn what_cannot_be_read_is_unknown_and_never_ok() {
        for pin in ["", "lts/*\n", "24\n", "1.2.3.4\n", "1..3\n"] {
            let check = read(pin, false, Ok("v1.2.3\n"));
            assert_eq!(check.state, State::Unknown, "{pin:?}: {check}");
        }
        for answer in [Ok(""), Ok("Welcome"), Err("timed out")] {
            for does_not_build in [false, true] {
                let check = read("1.2.3", does_not_build, answer);
                assert_eq!(check.state, State::Unknown, "{answer:?}: {check}");
            }
        }
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(NODE_PIN)).unwrap();
        let check = line_with(dir.path(), &|_| None, false, &|_| {
            panic!("nothing to compare")
        });
        assert_eq!(check.state, State::Unknown, "{check}");
    }

    #[test]
    fn no_declaration_asks_nothing_and_no_node_degrades_only_where_gates_run() {
        let (dir, path) = checkout(None);
        let env = |name: &str| (name == "PATH").then(|| path.clone());
        let undeclared = line_with(dir.path(), &env, false, &|_| panic!("nothing to compare"));
        assert_eq!(undeclared.state, State::Ok);
        assert_eq!(undeclared.detail, "this checkout declares no Node version");

        fs::write(dir.path().join(NODE_PIN), "1.2.3\n").unwrap();
        let absent = |does_not_build| {
            line_with(dir.path(), &|_| None, does_not_build, &|_| {
                panic!("no node to ask")
            })
        };
        assert_eq!(absent(false).state, State::Degraded);
        assert!(absent(false).cure.unwrap().contains("Node 1.2.3"));
        assert_eq!(absent(true).state, State::Ok);
        assert!(absent(true).detail.contains("does not build"));
    }

    #[test]
    fn node_is_asked_for_its_version_within_a_bound() {
        let dir = tempfile::tempdir().unwrap();
        let stub = |name: &str, body: &str| {
            let path = dir.path().join(name);
            write_executable(&path, &format!("#!/bin/sh\n{body}\n"));
            path
        };
        let wait = Duration::from_secs(10);
        let answers = stub("answers", "[ \"$1\" = --version ] && echo v1.2.3");
        assert_eq!(ask(&answers, dir.path(), wait).unwrap().trim(), "v1.2.3");
        let fails = stub("fails", "echo v1.2.3; exit 3");
        assert!(ask(&fails, dir.path(), wait).is_err());
        let hangs = stub("hangs", "exec sleep 60");
        let started = Instant::now();
        assert!(ask(&hangs, dir.path(), Duration::from_millis(50)).is_err());
        assert!(started.elapsed() < Duration::from_secs(30));
    }
}
