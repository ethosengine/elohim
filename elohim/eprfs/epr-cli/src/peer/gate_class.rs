//! Display-only. Only names from the shipped contract can cross this boundary.
use host_contract::{names::axis, AxisId, AxisValue, Provides, X86_64_V2, X86_64_V3};

fn proven(host: &Provides) -> Option<String> {
    let AxisValue::Names(names) = host.observed(&AxisId(axis::ISA_X86.into()))? else {
        return None;
    };
    let bundles = [X86_64_V2, X86_64_V3]
        .into_iter()
        .filter(|b| b.features.iter().all(|f| names.contains(*f)))
        .map(|b| b.name)
        .collect::<Vec<_>>();
    (!bundles.is_empty()).then(|| bundles.join(","))
}

pub(crate) fn local() -> Option<String> {
    proven(&ark_supervisor::host::observe_host())
}

pub(crate) fn append(slots: &mut Vec<String>) {
    if let Some(class) = local() {
        slots.push(format!("env:hostClass={class}"));
    }
}

pub(super) fn reported(value: &str) -> Option<String> {
    let allowed = [X86_64_V2.name, X86_64_V3.name];
    (value == allowed[0] || value == allowed.join(",")).then(|| value.to_owned())
}

#[test]
fn only_proven_names() {
    let mut host = Provides::default();
    assert_eq!(proven(&host), None);
    for bundle in [X86_64_V2, X86_64_V3] {
        let mut features = bundle.to_bundle().features;
        features.insert("private".into());
        host.observe(AxisId(axis::ISA_X86.into()), AxisValue::Names(features));
        let class = proven(&host).unwrap();
        assert!(class.ends_with(bundle.name));
        assert_eq!(reported(&class).as_deref(), Some(class.as_str()));
    }
    assert_eq!(reported("x86-64-v2,private"), None);
}
