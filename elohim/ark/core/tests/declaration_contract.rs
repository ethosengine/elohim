use ark_core::{declaration::*, RuntimeManifest};

fn base() -> RuntimeManifest {
    RuntimeManifest::from_json(include_str!(
        "../../../../genesis/orchestrator/manifests/runtime/workspace-device.manifest.json"
    ))
    .unwrap()
}
#[test]
fn declaration_grammar_and_supersession_preserve_neighbours() {
    let parsed = parse_followed_channels(
        " bin:epr ;bin:brit=apply,bin:epr=observe\nbin:epr=apply,=apply,bin:x=oops",
    );
    assert_eq!(parsed.follows.len(), 2);
    assert_eq!(parsed.refused.len(), 3);
    let first = base();
    let next = supersede(
        &first,
        ManifestAct::Follow {
            channel: "bin:epr".into(),
            mode: Some(FollowMode::Canary),
            pin: None,
        },
    )
    .unwrap();
    assert_eq!(next.supersedes, Some(first.cid().unwrap()));
    assert_eq!(next.follows[1], first.follows[1]);
    assert!(render_runtime_config(&next).contains("bin:epr=canary,bin:brit=apply"));
    let stopped = supersede(
        &supersede(
            &next,
            ManifestAct::Run {
                tool: "epr".into(),
                stop: false,
                launch: RunLaunch::default(),
            },
        )
        .unwrap(),
        ManifestAct::Run {
            tool: "epr".into(),
            stop: true,
            launch: RunLaunch::default(),
        },
    )
    .unwrap();
    assert!(stopped.processes.is_empty());
    assert!(next.tools["epr"].bins.contains(&"bin-launch".to_owned()));
}
#[test]
fn authored_channels_and_pins_refuse_ambiguous_input() {
    for channel in [
        "",
        "ch",
        "bin:../epr",
        "bin:epr=apply",
        "runtime:a:b",
        "runtime:a:b:c:d",
        "bin:a\n",
    ] {
        assert!(
            supersede(
                &base(),
                ManifestAct::Follow {
                    channel: channel.into(),
                    mode: Some(FollowMode::Apply),
                    pin: None
                }
            )
            .is_err(),
            "{channel}"
        );
    }
    assert!(supersede(
        &base(),
        ManifestAct::Follow {
            channel: "bin:epr".into(),
            mode: Some(FollowMode::Apply),
            pin: Some("not-a-cid".into())
        }
    )
    .is_err());
}
#[test]
fn all_committed_manifest_cids_survive_added_fields() {
    let fixtures: serde_json::Value =
        serde_json::from_str(include_str!("manifest-cids.json")).unwrap();
    for fixture in fixtures.as_array().unwrap() {
        let manifest = RuntimeManifest::from_json(&fixture["manifest"].to_string()).unwrap();
        assert_eq!(
            manifest.cid().unwrap(),
            fixture["cid"],
            "{}",
            fixture["path"]
        );
        let wire = serde_json::to_value(manifest).unwrap();
        assert!(wire.get("follows").is_none());
        assert!(wire.get("tools").is_none());
    }
}
#[test]
fn release_pin_requires_the_content_identity_even_when_the_head_exists() {
    let mut manifest = base();
    let pin = manifest.cid().unwrap();
    manifest.follows.push(Follow {
        channel: "runtime:app-bundle:alpha:dev".into(),
        mode: FollowMode::Apply,
        pin: Some(pin.clone()),
        root_author: None,
    });
    assert!(require_release_pin(&manifest, "runtime:app-bundle:alpha:dev", None).is_err());
    assert!(
        require_release_pin(&manifest, "runtime:app-bundle:alpha:dev", Some("different")).is_err()
    );
    assert!(require_release_pin(&manifest, "runtime:app-bundle:alpha:dev", Some(&pin)).is_ok());
}

/// The chain stores manifests, not acts, so an act gains fields without a wire change. What
/// must hold is that an act carrying no launch detail declares exactly the child it always
/// did. The expected child is written out by hand here, independent of `RunLaunch::child`.
#[test]
fn a_run_act_without_launch_detail_keeps_its_historical_manifest_cid() {
    // Freeze the pre-helper input from b05a282be142: today's device tool inventory
    // can evolve without changing the historical RunLaunch wire contract.
    let base = RuntimeManifest::from_json(include_str!("workspace-device-run-launch.json"))
        .expect("historical device manifest decodes");
    let mut historical: serde_json::Value =
        serde_json::to_value(&base).expect("base manifest encodes");
    historical["supersedes"] = serde_json::Value::String(base.cid().unwrap());
    historical["processes"] = serde_json::json!([{
        "name": "epr",
        "artifact": {"channel": {"channel_id": "bin:epr"}},
        "argv": ["{artifact}"]
    }]);
    let historical = RuntimeManifest::from_json(&historical.to_string()).unwrap();
    let next = supersede(
        &base,
        ManifestAct::Run {
            tool: "epr".into(),
            stop: false,
            launch: RunLaunch::default(),
        },
    )
    .unwrap();
    assert_eq!(next, historical);
    assert_eq!(next.cid().unwrap(), historical.cid().unwrap());
    assert_eq!(
        next.cid().unwrap(),
        "bafyreib6r42fyl4pbsbfkedlwow4mq6vmypniasd5lstjx6ldqmi27z5bm",
        "the hand-written historical child's CID, pinned when RunLaunch landed; a change here moves every chain that ran a tool"
    );
}

#[test]
fn run_launch_appends_args_and_declares_the_readiness_ladder_and_restart() {
    use ark_core::manifest::{Probe, Restart};
    let next = supersede(
        &base(),
        ManifestAct::Run {
            tool: "epr".into(),
            stop: false,
            launch: RunLaunch {
                args: vec!["lsp".into(), "serve".into(), "--device".into()],
                ready_line: Some("lsp ready".into()),
                restart: Some(Restart::Transient),
                ..RunLaunch::default()
            },
        },
    )
    .unwrap();
    let child = &next.processes[0];
    assert_eq!(child.argv, ["{artifact}", "lsp", "serve", "--device"]);
    assert_eq!(
        child.readiness,
        [
            Probe::StdoutLine {
                contains: "lsp ready".into(),
                patience_ms: READY_LINE_PATIENCE_MS
            },
            Probe::ExecutableIdentity {
                patience_ms: IDENTITY_PATIENCE_MS
            }
        ]
    );
    assert_eq!(child.policy.restart, Restart::Transient);
    // A second run act replaces the child rather than adding a sibling.
    let again = supersede(
        &next,
        ManifestAct::Run {
            tool: "epr".into(),
            stop: false,
            launch: RunLaunch::default(),
        },
    )
    .unwrap();
    assert_eq!(again.processes.len(), 1);
    assert_eq!(again.processes[0].argv, ["{artifact}"]);
    assert_ne!(again.cid().unwrap(), next.cid().unwrap());
}

#[test]
fn run_launch_refuses_what_it_cannot_honour() {
    let act = |stop, launch| {
        supersede(
            &base(),
            ManifestAct::Run {
                tool: "epr".into(),
                stop,
                launch,
            },
        )
    };
    assert!(act(
        true,
        RunLaunch {
            args: vec!["serve".into()],
            ..RunLaunch::default()
        }
    )
    .is_err());
    assert!(act(
        false,
        RunLaunch {
            ready_line: Some(String::new()),
            ..RunLaunch::default()
        }
    )
    .is_err());
    assert!(act(
        false,
        RunLaunch {
            args: vec!["a\0b".into()],
            ..RunLaunch::default()
        }
    )
    .is_err());
    assert_eq!(
        parse_restart("Transient"),
        Ok(ark_core::manifest::Restart::Transient)
    );
    assert!(parse_restart("sometimes").is_err());
}

fn run(head: &RuntimeManifest, stop: bool, launch: RunLaunch) -> Result<RuntimeManifest, String> {
    supersede(
        head,
        ManifestAct::Run {
            tool: "epr".into(),
            stop,
            launch,
        },
    )
    .map_err(|e| e.to_string())
}
fn named(name: &str) -> RunLaunch {
    RunLaunch {
        name: Some(name.into()),
        ..RunLaunch::default()
    }
}
fn names(manifest: &RuntimeManifest) -> Vec<&str> {
    manifest.processes.iter().map(|p| p.name.as_str()).collect()
}

#[test]
fn run_launch_names_the_process_and_declares_its_environment() {
    let env = std::collections::BTreeMap::from([
        ("EPR_PEER_RELAYS".to_owned(), "x".to_owned()),
        ("XDG_CONFIG_HOME".to_owned(), "y".to_owned()),
    ]);
    let next = run(
        &base(),
        false,
        RunLaunch {
            args: vec!["peer".into(), "serve".into()],
            env: env.clone(),
            ..named("peer")
        },
    )
    .unwrap();
    let child = &next.processes[0];
    assert_eq!(child.name, "peer");
    assert_eq!(
        child.artifact,
        ark_core::manifest::ArtifactRef::Channel {
            channel_id: "bin:epr".into()
        }
    );
    assert_eq!(child.argv, ["{artifact}", "peer", "serve"]);
    assert_eq!(child.env, env);
}

#[test]
fn an_unnamed_run_act_with_no_environment_keeps_the_historical_manifest_cid() {
    // The same pin as `a_run_act_without_launch_detail_keeps_its_historical_manifest_cid`,
    // reached with both new fields spelled out: an absent name and an empty environment
    // add nothing to the child, and naming the tool itself is the same declaration.
    const HISTORICAL: &str = "bafyreib6r42fyl4pbsbfkedlwow4mq6vmypniasd5lstjx6ldqmi27z5bm";
    let base = RuntimeManifest::from_json(include_str!("workspace-device-run-launch.json"))
        .expect("historical device manifest decodes");
    let explicit = RunLaunch {
        args: Vec::new(),
        ready_line: None,
        restart: None,
        name: None,
        env: std::collections::BTreeMap::new(),
    };
    let next = run(&base, false, explicit).unwrap();
    assert_eq!(next.cid().unwrap(), HISTORICAL);
    assert_eq!(
        run(&base, false, named("epr")).unwrap().cid().unwrap(),
        HISTORICAL
    );
}

#[test]
fn named_processes_of_one_tool_coexist_and_are_replaced_and_stopped_by_name() {
    let epr_env = std::collections::BTreeMap::from([("EPR_MODE".to_owned(), "lsp".to_owned())]);
    let both = run(
        &run(&base(), false, named("peer")).unwrap(),
        false,
        RunLaunch {
            env: epr_env.clone(),
            ..RunLaunch::default()
        },
    )
    .unwrap();
    assert_eq!(names(&both), ["peer", "epr"]);
    // Re-declaring `peer` replaces only `peer`.
    let redeclared = run(
        &both,
        false,
        RunLaunch {
            args: vec!["peer".into(), "serve".into()],
            ..named("peer")
        },
    )
    .unwrap();
    assert_eq!(names(&redeclared), ["epr", "peer"]);
    let epr = redeclared
        .processes
        .iter()
        .find(|p| p.name == "epr")
        .unwrap();
    assert_eq!(epr.argv, ["{artifact}"]);
    assert_eq!(
        epr.env, epr_env,
        "re-declaring peer leaves epr's environment untouched"
    );
    let peer = redeclared
        .processes
        .iter()
        .find(|p| p.name == "peer")
        .unwrap();
    assert_eq!(peer.argv, ["{artifact}", "peer", "serve"]);
    // A stop by name removes only that process; the default stop removes only `epr`.
    let stopped = run(&redeclared, true, named("peer")).unwrap();
    assert_eq!(names(&stopped), ["epr"]);
    let stopped = run(&redeclared, true, RunLaunch::default()).unwrap();
    assert_eq!(names(&stopped), ["peer"]);
    // A stop still refuses launch detail other than the name.
    let env = std::collections::BTreeMap::from([("A".to_owned(), "1".to_owned())]);
    assert!(run(
        &redeclared,
        true,
        RunLaunch {
            env,
            ..named("peer")
        }
    )
    .is_err());
}

#[test]
fn run_launch_refuses_secret_or_malformed_environment_and_names() {
    let with_env = |key: &str, value: &str| RunLaunch {
        env: std::collections::BTreeMap::from([(key.to_owned(), value.to_owned())]),
        ..named("peer")
    };
    for key in [
        "EPR_PEER_TOKEN",
        "db_password",
        "Signing_Private_Key",
        "API_KEY",
    ] {
        let refused = run(&base(), false, with_env(key, "literal")).unwrap_err();
        assert!(
            refused.contains("secrets are referenced by name only"),
            "{key}: {refused}"
        );
    }
    for (key, value) in [("", "x"), ("A=B", "x"), ("A\0", "x"), ("A", "x\0y")] {
        assert!(
            run(&base(), false, with_env(key, value)).is_err(),
            "{key:?}={value:?}"
        );
    }
    for name in ["", "a/b", "my peer", "peer\t", ".."] {
        assert!(run(&base(), false, named(name)).is_err(), "run {name:?}");
        assert!(run(&base(), true, named(name)).is_err(), "stop {name:?}");
    }
    for key in ["GITHUB_APIKEY", "ssh_privatekey", "DB_PASSWD"] {
        let refused = run(&base(), false, with_env(key, "literal")).unwrap_err();
        assert!(
            refused.contains("secrets are referenced by name only"),
            "{key}: {refused}"
        );
    }
    for key in [
        "LD_PRELOAD",
        "ld_library_path",
        "DYLD_INSERT_LIBRARIES",
        "gconv_path",
    ] {
        let refused = run(&base(), false, with_env(key, "/x")).unwrap_err();
        assert!(refused.contains("loader keys"), "{key}: {refused}");
    }
    for (key, value) in [("PATH", "/usr/bin"), ("HOME", "/home/x")] {
        assert!(run(&base(), false, with_env(key, value)).is_ok(), "{key}");
    }
    assert!(secret_env_key("my_secret_dir"));
    assert!(!secret_env_key("XDG_CONFIG_HOME"));
    assert!(!loader_env_key("OLD_PATH"));
}

#[test]
fn environment_values_are_template_checked_at_declaration() {
    let with_value = |value: &str| RunLaunch {
        env: std::collections::BTreeMap::from([("X".to_owned(), value.to_owned())]),
        ..named("peer")
    };
    for value in [
        "{data_root}/peer",
        "{name}-{log_level}",
        "{artifact}",
        "127.0.0.1:{port.peer}",
        "{env.EPR_CHECKOUT}",
        "plain=b=c",
        "",
    ] {
        let declared = run(&base(), false, with_value(value)).unwrap();
        assert_eq!(declared.processes[0].env["X"], value);
    }
    for value in ["{foo}", "a{b", "{port.}", "{env.}", "{}", "x{data_root"] {
        let refused = run(&base(), false, with_value(value)).unwrap_err();
        assert!(
            refused.contains("environment entry 'X'"),
            "{value}: {refused}"
        );
        assert!(
            !refused.contains(value),
            "the value is never echoed: {refused}"
        );
    }
}

#[test]
fn arguments_are_template_checked_at_declaration_by_position() {
    let with_args = |args: &[&str]| RunLaunch {
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        ..named("peer")
    };
    let accepted = [
        "serve",
        "--root={data_root}/peer",
        "{name}",
        "127.0.0.1:{port.peer}",
        "{env.EPR_CHECKOUT}",
        "",
    ];
    let declared = run(&base(), false, with_args(&accepted)).unwrap();
    assert_eq!(declared.processes[0].argv[1..], accepted);
    for (args, position) in [
        (&["{foo}"][..], 1),
        (&["serve", "a{b"], 2),
        (&["serve", "--root", "{port.}"], 3),
        (&["{env.}"], 1),
        (&["ok", "{}"], 2),
        (&["x{data_root"], 1),
    ] {
        let refused = run(&base(), false, with_args(args)).unwrap_err();
        assert!(
            refused.contains(&format!("argument {position} ")),
            "{args:?}: {refused}"
        );
        let bad = args[position - 1];
        assert!(
            !refused.contains(bad),
            "the argument is never echoed: {refused}"
        );
    }
}

#[test]
fn a_process_name_never_captures_another_tools_process() {
    let other = |stop: bool| {
        move |head: &RuntimeManifest| {
            supersede(
                head,
                ManifestAct::Run {
                    tool: "brit".into(),
                    stop,
                    launch: named("epr"),
                },
            )
            .map_err(|e| e.to_string())
        }
    };
    let with_epr = run(&base(), false, RunLaunch::default()).unwrap();
    for stop in [false, true] {
        let refused = other(stop)(&with_epr).unwrap_err();
        assert!(
            refused.contains("process epr runs bin:epr, not bin:brit"),
            "stop={stop}: {refused}"
        );
    }
    // The other way round: `epr` acts cannot take a name held by brit.
    let with_brit = other(false)(&base()).unwrap();
    assert!(run(&with_brit, false, named("epr")).is_err());
    assert!(run(&with_brit, true, named("epr")).is_err());
    assert!(run(&with_brit, true, RunLaunch::default()).is_err());
}

const ROOT: &str = "uhCAkAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const OTHER: &str = "uhCAkBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";
const CHANNEL: &str = "runtime:app-bundle:alpha:dev";

fn with_root_author(author: Option<&str>) -> RuntimeManifest {
    let mut manifest = base();
    manifest.follows.push(Follow {
        channel: CHANNEL.into(),
        mode: FollowMode::Canary,
        pin: None,
        root_author: author.map(str::to_owned),
    });
    manifest
}

#[test]
fn an_entry_without_a_root_author_keeps_its_historical_bytes() {
    let manifest = with_root_author(None);
    let wire = serde_json::to_value(&manifest).unwrap();
    let entry = wire["follows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["channel"] == CHANNEL)
        .unwrap();
    assert!(entry.get("root_author").is_none());
    assert_eq!(
        RuntimeManifest::from_json(&serde_json::to_string(&manifest).unwrap())
            .unwrap()
            .cid()
            .unwrap(),
        manifest.cid().unwrap()
    );
}

#[test]
fn a_follow_act_keeps_the_declared_root_author() {
    let next = supersede(
        &with_root_author(Some(ROOT)),
        ManifestAct::Follow {
            channel: CHANNEL.into(),
            mode: Some(FollowMode::Apply),
            pin: None,
        },
    )
    .unwrap();
    let entry = next.follows.iter().find(|f| f.channel == CHANNEL).unwrap();
    assert_eq!(entry.mode, FollowMode::Apply);
    assert_eq!(entry.root_author.as_deref(), Some(ROOT));
}

#[test]
fn a_follow_set_replacement_keeps_the_declared_root_author() {
    let head = with_root_author(Some(ROOT));
    let offered = vec![
        Follow {
            channel: CHANNEL.into(),
            mode: FollowMode::Apply,
            pin: None,
            root_author: Some(OTHER.into()),
        },
        Follow {
            channel: "runtime:coordinators:elohim:workspace".into(),
            mode: FollowMode::Observe,
            pin: None,
            root_author: Some(OTHER.into()),
        },
    ];
    let next = supersede(&head, ManifestAct::ReplaceFollows(offered)).unwrap();
    let kept = next.follows.iter().find(|f| f.channel == CHANNEL).unwrap();
    assert_eq!(kept.root_author.as_deref(), Some(ROOT));
    let added = next
        .follows
        .iter()
        .find(|f| f.channel == "runtime:coordinators:elohim:workspace")
        .unwrap();
    assert_eq!(added.root_author, None);
}

#[test]
fn the_root_author_check_names_each_answer() {
    let pinned = with_root_author(Some(ROOT));
    assert_eq!(
        check_root_author(&pinned, CHANNEL, Some(ROOT)),
        RootAuthorCheck::Matches
    );
    assert_eq!(
        check_root_author(&pinned, CHANNEL, Some(ROOT)).reason(),
        None
    );
    assert_eq!(
        check_root_author(&pinned, CHANNEL, Some(OTHER)).reason(),
        Some("root_author_mismatch")
    );
    assert_eq!(
        check_root_author(&pinned, CHANNEL, None).reason(),
        Some("root_author_unreported")
    );
    let unpinned = with_root_author(None);
    assert_eq!(
        check_root_author(&unpinned, CHANNEL, Some(ROOT)).reason(),
        Some("root_author_unpinned")
    );
    assert_eq!(
        check_root_author(&pinned, "runtime:app-bundle:alpha:other", Some(ROOT)),
        RootAuthorCheck::Unpinned
    );
}

#[test]
fn a_malformed_root_author_is_refused() {
    assert!(validate(&with_root_author(Some(ROOT))).is_ok());
    for bad in [
        "",
        "uhCAk",
        "uhC0kAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "uhCAk/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    ] {
        assert!(validate(&with_root_author(Some(bad))).is_err(), "{bad}");
    }
}

#[test]
fn a_manifest_rewritten_by_a_writer_without_root_author_reads_as_unpinned() {
    // An older binary knows no root_author: it reads a pinned manifest, drops the
    // field and writes the rest back. The result must read as unpinned (the check
    // then refuses under enforce), never as pinned to something else.
    let pinned = with_root_author(Some(ROOT));
    let mut older: serde_json::Value = serde_json::to_value(&pinned).unwrap();
    for follow in older["follows"].as_array_mut().unwrap() {
        follow.as_object_mut().unwrap().remove("root_author");
    }
    let rewritten = RuntimeManifest::from_json(&older.to_string()).unwrap();
    assert_eq!(
        check_root_author(&rewritten, CHANNEL, Some(ROOT)),
        RootAuthorCheck::Unpinned
    );
    assert_ne!(rewritten.cid().unwrap(), pinned.cid().unwrap());
    assert_eq!(
        rewritten.cid().unwrap(),
        with_root_author(None).cid().unwrap()
    );
}
