//! Each answer is compared with a store built from the whole log, and each test also asserts which
//! way ran: code that always built in full would pass a comparison of results. `LeaseStore` compares
//! every field, so an equal store gives an equal view, coverage and `counted`.

use std::os::unix::fs::{symlink, PermissionsExt};
use std::sync::atomic::{AtomicBool, Ordering};

use elohim_epr_rea::model::ProcessSpec;
use elohim_epr_rea::{atom_cid, AgentRef, FlowEvent, FlowRecord, Magnitude, ReaVerb};
use tempfile::TempDir;

use super::*;

const SIBLING: &str = "did:key:zSibling";
/// No test log reaches this.
const NEVER: u64 = u64::MAX;

struct Bench {
    root: TempDir,
    cache: TempDir,
    flows: SidecarFlowStore,
    place: Place,
}

impl Bench {
    fn new() -> Bench {
        let root = tempfile::tempdir().expect("root");
        let cache = tempfile::tempdir().expect("cache");
        let flows = SidecarFlowStore::open(root.path()).expect("store");
        fs::write(root.path().join("epr"), "one program").expect("program");
        let place = place_of(&root, &cache, &flows, "epr");
        Bench {
            root,
            cache,
            flows,
            place,
        }
    }

    fn with(log: &[u8]) -> Bench {
        let bench = Bench::new();
        bench.set(log);
        bench
    }

    fn set(&self, log: &[u8]) {
        fs::write(self.flows.log_path(), log).expect("log");
    }

    fn append(&self, bytes: &[u8]) {
        append_to(self.flows.log_path(), bytes);
    }

    fn try_read(&self, limit: u64) -> Result<Answer, PeerError> {
        read(&self.flows, Ok(&self.place), limit)
    }

    fn read(&self) -> Answer {
        self.try_read(NEVER).expect("read")
    }

    /// Any added byte is enough to write the kept file again.
    fn read_and_keep(&self) -> Answer {
        self.try_read(0).expect("read")
    }

    fn whole(&self) -> LeaseStore {
        whole(&self.flows)
    }

    fn kept(&self) -> PathBuf {
        self.place.file(KEPT)
    }

    /// Change the kept body and give it a right digest again.
    fn alter(&self, change: impl FnOnce(&mut Body)) {
        let bytes = fs::read(self.kept()).expect("kept");
        let mut body = serde_ipld_dagcbor::from_slice(&bytes[HEADER_BYTES..]).expect("body");
        change(&mut body);
        let body = serde_ipld_dagcbor::to_vec(&body).expect("encode");
        let mut bytes = FORMAT.to_vec();
        bytes.extend_from_slice(blake3::hash(&body).as_bytes());
        bytes.extend_from_slice(&body);
        fs::write(self.kept(), bytes).expect("kept");
    }
}

fn place_of(root: &TempDir, cache: &TempDir, flows: &SidecarFlowStore, program: &str) -> Place {
    let program = File::open(root.path().join(program)).expect("program");
    Place::of(cache.path(), flows.log_path(), &program).expect("place")
}

fn append_to(log: &Path, bytes: &[u8]) {
    OpenOptions::new()
        .append(true)
        .open(log)
        .and_then(|mut log| log.write_all(bytes))
        .expect("append");
}

/// The store as `lease_events` built it before anything was kept.
fn whole(flows: &SidecarFlowStore) -> LeaseStore {
    let mut log = CapturedFlowLog::open(flows.log_path()).expect("capture");
    let records = log.decode_rest(|_| ()).expect("records");
    LeaseStore::from_records_with_offsets(log.length(), records)
}

fn line(record: &FlowRecord) -> Vec<u8> {
    let cid = record.cid().expect("cid").to_string();
    let mut line =
        serde_json::to_vec(&serde_json::json!({"cid": cid, "record": record})).expect("line");
    line.push(b'\n');
    line
}

fn event(kind: &str, number: usize, via: Option<&str>) -> FlowRecord {
    let mut classified_as = vec![
        "run:observation".to_string(),
        ".".to_string(),
        format!("reason:{kind}"),
        format!("measure:{}", super::super::BERTH_EVENTS_MEASURE),
        format!("env:at={}.250", 1_792_769_289 + number),
        format!("env:claimed_at={}.250", 1_792_769_289 + number),
        format!("env:dseq={number}"),
        format!("env:kind={kind}"),
        "env:resource=dev-integration".to_string(),
        format!("env:session=s{}", number % 3),
        "env:ttl_s=1800".to_string(),
        "env:lane_revision=r2".to_string(),
        "env:forced_from=s1,s2".to_string(),
        "env:forced_claimed_at={\"s1\":\"1792769289.250\"}".to_string(),
        format!("env:seen={{\"{SIBLING}\":{number}}}"),
        "env:reads=nacks/1".to_string(),
    ];
    classified_as.extend(via.map(|device| format!("{}{device}", crate::allow::VIA_SLOT)));
    FlowRecord::Event(FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef("human:matthew".to_string()),
        receiver: AgentRef("repo:ethosengine/elohim".to_string()),
        resource: atom_cid(&"berth".to_string()).expect("cid"),
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "run-note".to_string(),
        },
        process: None,
        in_scope_of: atom_cid(&"repo-scope".to_string()).expect("cid"),
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: "2026-10-23T15:28:09Z".to_string(),
        classified_as,
    })
}

/// `count` lines of every lease kind, own and folded, an event that is no lease, and a record that is
/// no event.
fn lines(from: usize, count: usize) -> Vec<Vec<u8>> {
    const KINDS: [&str; 7] = [
        "moor", "claim", "renew", "override", "release", "unmoor", "note",
    ];
    (from..from + count)
        .map(|number| {
            if number % 11 == 10 {
                return line(&FlowRecord::Spec(ProcessSpec {
                    id: format!("spec-{number}"),
                    version: 1,
                    stages: Vec::new(),
                    edges: Vec::new(),
                }));
            }
            let via = (number % 2 == 1).then_some(SIBLING);
            line(&event(KINDS[number % KINDS.len()], number, via))
        })
        .collect()
}

fn log(from: usize, count: usize) -> Vec<u8> {
    lines(from, count).concat()
}

fn reason(way: &Way) -> &str {
    match way {
        Way::Built(Unused::Unusable(why)) => why,
        other => panic!("not an unusable kept file: {other:?}"),
    }
}

fn error(result: Result<Answer, PeerError>) -> String {
    result.expect_err("an error").to_string()
}

#[test]
fn the_first_call_builds_and_the_next_decodes_nothing() {
    let bench = Bench::with(&log(0, 40));
    let first = bench.read();
    assert_eq!(first.way, Way::Built(Unused::Missing));
    assert_eq!(first.saved, Saved::Written);
    assert_eq!(first.store, bench.whole());
    assert!(!first.store.own.is_empty() && !first.store.folded.is_empty());
    assert!(first.store.own.iter().any(|e| e.lane_revision.is_some()));

    let second = bench.read();
    assert_eq!(second.way, Way::Kept { decoded: 0 });
    assert_eq!(second.saved, Saved::NotDue);
    assert_eq!(second.store, bench.whole());
}

#[test]
fn an_empty_log_is_kept_too() {
    let bench = Bench::new();
    assert_eq!(bench.read().saved, Saved::Written);
    bench.append(&log(0, 3));
    let answer = bench.read();
    assert_eq!(answer.way, Way::Kept { decoded: 3 });
    assert_eq!(answer.store, bench.whole());
}

#[test]
fn a_log_cut_at_every_record_gives_the_same_store() {
    let lines = lines(0, 60);
    let bench = Bench::with(&lines.concat());
    let whole = bench.whole();
    for cut in 0..=lines.len() {
        let _ = fs::remove_file(bench.kept());
        bench.set(&lines[..cut].concat());
        assert_eq!(bench.read().saved, Saved::Written);
        bench.append(&lines[cut..].concat());
        let answer = bench.read();
        let decoded = lines.len() - cut;
        assert_eq!(answer.way, Way::Kept { decoded }, "cut {cut}");
        assert_eq!(answer.store, whole, "cut {cut}");
    }
}

#[test]
fn a_store_extended_in_many_steps_equals_one_built_at_once() {
    let bench = Bench::new();
    bench.read();
    for step in 0..12 {
        bench.append(&log(step * 5, 5));
        let answer = bench.read_and_keep();
        assert_eq!(answer.way, Way::Kept { decoded: 5 });
        assert_eq!(answer.saved, Saved::Written);
        assert_eq!(answer.store, bench.whole());
    }
}

#[test]
fn blank_lines_and_carriage_returns_keep_their_offsets() {
    let mut odd = Vec::new();
    for mut line in lines(0, 12) {
        line.pop();
        odd.extend_from_slice(&line);
        odd.extend_from_slice(b"\r\n\n");
    }
    let bench = Bench::with(&odd);
    bench.read();
    let mut more = odd.clone();
    more.extend_from_slice(&odd);
    bench.set(&more);
    let answer = bench.read();
    assert_eq!(answer.way, Way::Kept { decoded: 12 });
    assert_eq!(answer.store, bench.whole());
}

#[test]
fn a_changed_log_is_built_again() {
    let old = log(0, 30);
    let other = log(100, 60);
    let mut same_length = lines(0, 30);
    same_length.swap(3, 5);
    let same_length = same_length.concat();
    assert_eq!(same_length.len(), old.len());
    let changes = [
        ("shorter", log(0, 20)),
        ("other records, longer", other),
        ("same length, other order", same_length),
        ("empty", Vec::new()),
    ];
    for (name, changed) in changes {
        let bench = Bench::with(&old);
        bench.read();
        bench.set(&changed);
        let answer = bench.read();
        let why = reason(&answer.way);
        assert_eq!(why, "the log is not the one it was built from", "{name}");
        assert_eq!(answer.store, bench.whole(), "{name}");
        assert_eq!(answer.saved, Saved::Written, "{name}");
        assert_eq!(bench.read().way, Way::Kept { decoded: 0 }, "{name}");
    }
}

#[test]
fn the_same_log_cut_back_or_copied_is_still_the_one() {
    let start = log(0, 20);
    let bench = Bench::with(&start);
    bench.read();
    bench.append(&log(20, 10));
    bench.set(&start);
    assert_eq!(bench.read().way, Way::Kept { decoded: 0 });
    let copy = bench.root.path().join("copy");
    fs::write(&copy, &start).expect("copy");
    fs::rename(&copy, bench.flows.log_path()).expect("replace");
    assert_eq!(bench.read().way, Way::Kept { decoded: 0 });
}

#[test]
fn a_damaged_line_gives_the_error_of_a_whole_read() {
    let good = log(0, 10);
    let mut wrong_cid = lines(12, 1).concat();
    let digit = wrong_cid
        .windows(8)
        .position(|part| part == b"env:dseq")
        .expect("field");
    wrong_cid[digit + 9] = b'9';
    // A newer writer's CID covers its new field, so it is not the CID of the fields known here.
    let newer = String::from_utf8(wrong_cid.clone())
        .expect("text")
        .replacen("\"record\":{", "\"record\":{\"later\":1,", 1)
        .into_bytes();
    let mut unterminated = log(12, 1);
    unterminated.pop();
    let mut not_text = log(12, 1);
    not_text[20] = 0xff;
    let mut cut_text = log(12, 1);
    cut_text.push(0xe2);

    for added in [wrong_cid, newer, unterminated, not_text, cut_text] {
        let bench = Bench::with(&good);
        bench.read();
        let kept = fs::read(bench.kept()).expect("kept");
        bench.append(&added);
        let found = error(bench.try_read(0));
        let expected = bench.flows.records_with_offsets().expect_err("damaged");
        assert_eq!(found, PeerError::FlowStore(expected).to_string());
        assert_eq!(fs::read(bench.kept()).expect("kept"), kept);

        // The same line inside the prefix: the kept file is not used, and the error is the same.
        let mut inside = good.clone();
        inside[20] ^= 1;
        bench.set(&inside);
        let expected = bench.flows.records_with_offsets().expect_err("damaged");
        let expected = PeerError::FlowStore(expected).to_string();
        assert_eq!(error(bench.try_read(0)), expected);
    }
}

#[test]
fn a_damaged_kept_file_is_replaced() {
    let bench = Bench::with(&log(0, 12));
    bench.read();
    let good = fs::read(bench.kept()).expect("kept");
    let mut bad = vec![Vec::new(), b"not a kept file".to_vec()];
    bad.extend((0..good.len()).step_by(97).map(|cut| good[..cut].to_vec()));
    bad.extend((0..good.len()).step_by(61).map(|at| {
        let mut changed = good.clone();
        changed[at] ^= 0x41;
        changed
    }));
    for bytes in bad {
        fs::write(bench.kept(), bytes).expect("damage");
        let answer = bench.read();
        reason(&answer.way);
        assert_eq!(answer.store, bench.whole());
        assert_eq!(answer.saved, Saved::Written);
        assert_eq!(bench.read().way, Way::Kept { decoded: 0 });
    }
}

#[test]
fn a_huge_count_with_a_right_digest_reserves_no_memory() {
    let bench = Bench::with(&log(0, 4));
    bench.read();
    // A CBOR list, a CBOR map and a CBOR byte string that claim 2^62 elements.
    for head in [0x9b_u8, 0xbb, 0x5b] {
        let mut body = vec![head];
        body.extend_from_slice(&(1_u64 << 62).to_be_bytes());
        let mut bytes = FORMAT.to_vec();
        bytes.extend_from_slice(blake3::hash(&body).as_bytes());
        bytes.extend_from_slice(&body);
        fs::write(bench.kept(), bytes).expect("kept");
        assert!(reason(&bench.read().way).starts_with("it does not decode"));
    }
}

#[test]
fn a_file_of_another_reader_or_with_unequal_lists_is_not_used() {
    let bench = Bench::with(&log(0, 12));
    bench.read();
    bench.alter(|body| body.reader.changed.1 ^= 1);
    let answer = bench.read();
    assert_eq!(
        reason(&answer.way),
        "another program or another log wrote it"
    );

    let changes: [fn(&mut Body); 4] = [
        |body| {
            body.event_offsets.pop();
        },
        |body| {
            body.events.pop();
        },
        |body| {
            body.chain.pop();
        },
        |body| {
            body.prefix_digest.pop();
        },
    ];
    for change in changes {
        bench.alter(change);
        let answer = bench.read();
        assert_eq!(reason(&answer.way), "its lists do not fit together");
        assert_eq!(answer.store, bench.whole());
    }
}

#[test]
fn another_program_at_the_same_path_is_another_reader() {
    let bench = Bench::with(&log(0, 8));
    bench.read();
    let path = bench.root.path().join("epr");
    let modified = fs::metadata(&path)
        .and_then(|m| m.modified())
        .expect("time");
    let next = bench.root.path().join("next");
    fs::write(&next, "two program").expect("next");
    let file = OpenOptions::new().write(true).open(&next).expect("next");
    file.set_modified(modified).expect("time");
    // Held open, as a running program is, so that its inode is not used again.
    let running = File::open(&path).expect("running");
    fs::rename(&next, &path).expect("replace");

    let place = place_of(&bench.root, &bench.cache, &bench.flows, "epr");
    assert_eq!(place.reader.length, bench.place.reader.length);
    assert_eq!(place.reader.modified, bench.place.reader.modified);
    let answer = read(&bench.flows, Ok(&place), NEVER).expect("read");
    assert_eq!(answer.way, Way::Built(Unused::Missing));

    // The program that still runs keeps its own file, though its path now names another.
    let log = bench.flows.log_path();
    let still = Place::of(bench.cache.path(), log, &running).expect("place");
    let answer = read(&bench.flows, Ok(&still), NEVER).expect("read");
    // Unlinking changed its change time, so this is a new reader too: slower once, never wrong.
    assert_eq!(answer.way, Way::Built(Unused::Missing));
    assert_eq!(answer.store, bench.whole());
}

#[test]
fn a_file_others_could_have_written_is_not_used() {
    let bench = Bench::with(&log(0, 8));
    bench.read();
    let mode = |path: &Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("mode");
    };
    mode(&bench.kept(), 0o620);
    assert_eq!(reason(&bench.read().way), "other accounts may write it");

    mode(&bench.place.directory, 0o770);
    let answer = bench.read();
    assert!(reason(&answer.way).contains("its directory"));
    assert!(matches!(answer.saved, Saved::Failed(_)));
    assert_eq!(answer.store, bench.whole());
    mode(&bench.place.directory, 0o700);

    let elsewhere = bench.root.path().join("elsewhere");
    fs::rename(bench.kept(), &elsewhere).expect("move");
    symlink(&elsewhere, bench.kept()).expect("link");
    let answer = bench.read();
    reason(&answer.way);
    assert_eq!(answer.saved, Saved::Written);
    assert_eq!(bench.read().way, Way::Kept { decoded: 0 });

    let metadata = fs::metadata(bench.kept()).expect("metadata");
    assert_eq!(ours(&metadata, true, metadata.uid()), Ok(()));
    let other = metadata.uid().wrapping_add(1);
    assert_eq!(ours(&metadata, true, other), Err("another account owns it"));
}

#[test]
fn a_new_directory_and_file_are_private() {
    let bench = Bench::with(&log(0, 2));
    bench.read();
    let mode = |path: &Path| fs::metadata(path).expect("metadata").mode() & 0o777;
    assert_eq!(mode(&bench.place.directory), 0o700);
    assert_eq!(mode(&bench.kept()), 0o600);
    assert_eq!(mode(&bench.place.file(LOCK)), 0o600);
}

#[test]
fn readers_beside_an_appender_each_answer_for_their_own_prefix() {
    let bench = Bench::with(&log(0, 20));
    bench.read();
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    let answer = bench.read_and_keep();
                    let end = answer.store.log_end.expect("end");
                    let bytes = fs::read(bench.flows.log_path()).expect("log");
                    let end = usize::try_from(end).expect("end");
                    let alone = Bench::with(&bytes[..end]);
                    assert_eq!(answer.store, alone.whole());
                }
            });
        }
        for number in 0..40 {
            append_to(bench.flows.log_path(), &log(20 + number, 1));
            std::thread::sleep(Duration::from_millis(2));
        }
        done.store(true, Ordering::Relaxed);
    });
    assert_eq!(bench.read().store, bench.whole());
}

#[test]
fn a_file_built_from_a_shorter_or_a_longer_prefix_is_right_either_way() {
    let bench = Bench::with(&log(0, 10));
    bench.read();
    let shorter = fs::read(bench.kept()).expect("kept");
    bench.append(&log(10, 10));
    bench.read_and_keep();
    let longer = fs::read(bench.kept()).expect("kept");
    for (bytes, decoded) in [(shorter, 10), (longer, 0)] {
        fs::write(bench.kept(), bytes).expect("kept");
        let answer = bench.read();
        assert_eq!(answer.way, Way::Kept { decoded });
        assert_eq!(answer.store, bench.whole());
    }
}

#[test]
fn a_call_that_read_a_wrong_file_cannot_put_it_back_after_a_rebuild() {
    let bench = Bench::with(&log(0, 14));
    bench.read();
    bench.alter(|body| {
        body.own.pop();
    });
    let wrong = bench.place.read().expect("a right digest");
    let digest = wrong.prefix_digest;
    let (_, found, saved) = rebuild(&bench.flows, Ok(&bench.place)).expect("rebuild");
    assert_eq!((found, saved), (LeaseRebuild::Differ, Saved::Written));
    let right = fs::read(bench.kept()).expect("kept");

    let late = bench
        .place
        .write(&wrong.store, wrong.prefix_len, &digest, Some(&wrong.seal));
    assert_eq!(late, Saved::LeftToAnother);
    assert_eq!(fs::read(bench.kept()).expect("kept"), right);
}

#[test]
fn a_held_lock_delays_neither_a_reader_nor_an_appender() {
    let bench = Bench::with(&log(0, 10));
    bench.read();
    let before = fs::read(bench.kept()).expect("kept");
    let held = lock(&bench.place.file(LOCK), Duration::ZERO).expect("lock");
    assert!(held.is_some());
    CapturedFlowLog::open(bench.flows.log_path()).expect("the log's own lock is another one");
    bench.append(&log(10, 2));
    let answer = bench.read_and_keep();
    assert_eq!(answer.way, Way::Kept { decoded: 2 });
    assert_eq!(answer.saved, Saved::LeftToAnother);
    assert_eq!(fs::read(bench.kept()).expect("kept"), before);
}

#[test]
fn a_place_that_cannot_be_written_costs_only_time() {
    let bench = Bench::with(&log(0, 10));
    let blocked = bench.root.path().join("a file, not a directory");
    fs::write(&blocked, "").expect("file");
    let program = File::open(bench.root.path().join("epr")).expect("program");
    let place = Place::of(&blocked, bench.flows.log_path(), &program).expect("place");
    let answer = read(&bench.flows, Ok(&place), NEVER).expect("read");
    assert!(matches!(answer.saved, Saved::Failed(_)));
    assert_eq!(answer.store, bench.whole());

    let answer = read(&bench.flows, Err("no cache directory"), NEVER).expect("read");
    assert_eq!(reason(&answer.way), "no cache directory");
    assert_eq!(answer.saved, Saved::NotDue);
    assert_eq!(answer.store, bench.whole());
}

#[test]
fn the_file_is_written_again_only_past_the_limit() {
    let bench = Bench::with(&log(0, 10));
    bench.read();
    let added = log(10, 3);
    bench.append(&added);
    let size = u64::try_from(added.len()).expect("size");
    let saved = |limit| bench.try_read(limit).expect("read").saved;
    assert_eq!(saved(size), Saved::NotDue);
    assert_eq!(saved(size - 1), Saved::Written);
    assert_eq!(saved(0), Saved::NotDue);
}

#[test]
fn old_files_and_leftovers_go_but_not_one_in_use_or_of_another_log() {
    let bench = Bench::with(&log(0, 4));
    let other = Bench::with(&log(0, 4));
    let program = File::open(bench.root.path().join("epr")).expect("program");
    let other_place =
        Place::of(bench.cache.path(), other.flows.log_path(), &program).expect("place");
    read(&other.flows, Ok(&other_place), NEVER).expect("read");

    let old = SystemTime::now() - 2 * LEFTOVER_AFTER;
    let places: Vec<Place> = (0..5)
        .map(|number| {
            let name = format!("epr-{number}");
            fs::write(bench.root.path().join(&name), &name).expect("program");
            place_of(&bench.root, &bench.cache, &bench.flows, &name)
        })
        .collect();
    fs::create_dir_all(&bench.place.directory).expect("directory");
    fs::set_permissions(&bench.place.directory, fs::Permissions::from_mode(0o700)).expect("mode");
    let leftover = bench.place.directory.join("gone.1-x.tmp");
    let fresh = bench.place.directory.join("busy.1-x.tmp");
    File::create(&leftover)
        .and_then(|file| file.set_modified(old))
        .expect("leftover");
    File::create(&fresh).expect("fresh");

    let mut held = None;
    for (number, place) in places.iter().enumerate() {
        if number == 4 {
            held = lock(&places[0].file(LOCK), Duration::ZERO).expect("lock");
        }
        read(&bench.flows, Ok(place), NEVER).expect("read");
        let time = old + Duration::from_secs(u64::try_from(number).expect("small"));
        let file = OpenOptions::new().write(true).open(place.file(KEPT));
        file.and_then(|file| file.set_modified(time)).expect("time");
    }
    assert!(!leftover.exists() && fresh.exists());
    assert!(places[0].file(KEPT).exists(), "its writer was at work");
    drop(held);

    bench.append(&log(4, 1));
    read(&bench.flows, Ok(&places[4]), 0).expect("read");
    let there: Vec<bool> = places
        .iter()
        .map(|place| place.file(KEPT).exists())
        .collect();
    assert_eq!(there, [false, true, true, true, true]);
    assert!(places.iter().all(|place| place.file(LOCK).exists()));
    assert!(other_place.file(KEPT).exists());
}

#[test]
fn the_files_of_a_log_that_is_gone_go_too() {
    let bench = Bench::with(&log(0, 4));
    let program = File::open(bench.root.path().join("epr")).expect("program");
    let mut directories = Vec::new();
    for lost in [true, false] {
        let other = Bench::with(&log(0, 4));
        let place = Place::of(bench.cache.path(), other.flows.log_path(), &program);
        let place = place.expect("place");
        read(&other.flows, Ok(&place), NEVER).expect("read");
        directories.push((place.directory, if lost { None } else { Some(other) }));
    }
    let unnamed = directories[0].0.with_file_name("unnamed");
    fs::create_dir(&unnamed).expect("directory");
    bench.read();
    for (directory, log) in &directories {
        assert_eq!(directory.exists(), log.is_some());
    }
    assert!(unnamed.exists() && bench.kept().exists());
}

#[test]
fn a_rebuild_says_what_it_found() {
    let bench = Bench::with(&log(0, 14));
    let check = || {
        let (store, found, saved) = rebuild(&bench.flows, Ok(&bench.place)).expect("rebuild");
        assert_eq!(store, bench.whole());
        assert_eq!(saved, Saved::Written);
        found
    };
    assert_eq!(check(), LeaseRebuild::NoKeptFile);
    assert_eq!(check(), LeaseRebuild::Agree);
    bench.append(&log(14, 2));
    assert_eq!(check(), LeaseRebuild::Agree);
    fs::write(bench.kept(), "damaged").expect("damage");
    assert!(matches!(check(), LeaseRebuild::NotUsable(_)));

    // The third condition of the design: an ordinary call believes a wrong store with a right digest.
    bench.alter(|body| {
        body.own.pop();
    });
    let answer = bench.read();
    assert_eq!(answer.way, Way::Kept { decoded: 0 });
    assert_ne!(answer.store, bench.whole());
    assert_eq!(check(), LeaseRebuild::Differ);
    assert_eq!(bench.read().store, bench.whole());
}

#[test]
fn a_build_does_not_believe_the_older_checkpoint() {
    let good = log(0, 6);
    let text = String::from_utf8(good).expect("text");
    let changed = text.replacen("env:dseq=2", "env:dseq=7", 1);
    assert_ne!(changed, text);
    let bench = Bench::with(changed.as_bytes());
    let found = error(bench.try_read(NEVER));
    assert!(found.contains("does not match"), "{found}");
    assert!(rebuild(&bench.flows, Ok(&bench.place)).is_err());
    assert!(!bench.kept().exists());
}
