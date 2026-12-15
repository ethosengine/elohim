//! Local REA offers. Only the current public projection leaves the originating store.
use super::*;
use crate::flow::{self, ledger_view::LocalFlowStore};
use elohim_epr_rea::{AgentRef, FlowEvent, FlowStore, Intent, Magnitude, ReaVerb, ResourceSpec};

const OFFER: &str = "work-offer@1";
const WITHDRAW: &str = "work-withdraw@1";

pub(super) fn valid(subject: &str) -> bool {
    subject.split_once(':').is_some_and(|(kind, id)| {
        !id.is_empty()
            && subject.len() <= 256
            && safe(subject)
            && match kind {
                "station" => id
                    .split_once('/')
                    .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty()),
                "task" => id.parse::<Cid>().is_ok(),
                "lane" => !id.contains('/'),
                "backlog" => id
                    .split_once('#')
                    .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty()),
                "artifact" => relative(id),
                _ => false,
            }
    })
}

fn slot<'a>(tags: &'a [String], prefix: &str) -> Option<&'a str> {
    tags.iter().find_map(|t| t.strip_prefix(prefix))
}

pub(super) fn open(records: &[(Cid, FlowRecord)]) -> BTreeMap<Cid, Offer> {
    let mut offers = BTreeMap::new();
    let mut owners = BTreeMap::new();
    for (id, r) in records {
        match r {
            FlowRecord::Intent(i)
                if i.resource_spec
                    .classified_as
                    .first()
                    .is_some_and(|s| s == OFFER) =>
            {
                let tags = &i.resource_spec.classified_as;
                let (Some(subject), Some(session)) = (tags.get(1), slot(tags, "session:")) else {
                    continue;
                };
                if !valid(subject) || !safe(session) {
                    continue;
                }
                owners.insert(*id, (&i.raised_by, i.in_scope_of));
                offers.insert(
                    *id,
                    Offer {
                        cid: id.to_string(),
                        subject: subject.clone(),
                        session: session.into(),
                        path: slot(tags, "path:").map(str::to_owned),
                    },
                );
            }
            FlowRecord::Event(e) if e.classified_as.first().is_some_and(|s| s == WITHDRAW) => {
                if owners.get(&e.resource) == Some(&(&e.provider, e.in_scope_of))
                    && offers.get(&e.resource).is_some_and(|o| {
                        Some(o.session.as_str()) == slot(&e.classified_as, "session:")
                    })
                {
                    offers.remove(&e.resource);
                }
            }
            FlowRecord::Commitment(c) => {
                for id in &c.satisfies {
                    if owners.get(id) == Some(&(&c.provider, c.in_scope_of))
                        && offers.get(id).is_some_and(|o| {
                            Some(o.session.as_str())
                                == slot(&c.resource_spec.classified_as, "session:")
                        })
                    {
                        offers.remove(id);
                    }
                }
            }
            _ => {}
        }
    }
    offers
}

pub(crate) fn answers(
    records: &[(Cid, FlowRecord)],
    address: &str,
    session: &str,
    provider: &AgentRef,
) -> Vec<Cid> {
    let subject = format!("station:{address}");
    let offers = open(records);
    records
        .iter()
        .filter_map(|(id, r)| match r {
            FlowRecord::Intent(i)
                if &i.raised_by == provider
                    && offers
                        .get(id)
                        .is_some_and(|o| o.subject == subject && o.session == session) =>
            {
                Some(*id)
            }
            _ => None,
        })
        .collect()
}

pub(super) fn change(
    root: &Path,
    session: &str,
    on: Option<&str>,
    withdraw: Option<&str>,
    path: Option<&str>,
) -> FlowResult<Cid> {
    let guard = crate::session_envelope::live_guard(Some(session), root).map_err(invalid)?;
    let root = &guard.root;
    let (label, _scope) = crate::session_envelope::covenant_scope(session).map_err(invalid)?;
    if !safe(&label) || path.is_some_and(|p| !relative(p)) {
        return Err(invalid("invalid session or relative work path"));
    }
    let (author, _) =
        flow::head_commit_provenance(root).ok_or_else(|| invalid("missing HEAD provenance"))?;
    let attribution = flow::note::resolve_attribution(root, None, Some(session), &author);
    let provider = AgentRef(attribution.provider(&author));
    let mut tx = LocalFlowStore::open(root)?.transaction()?;
    let records = tx.records()?;
    let active = open(&records);
    let now = chrono::Utc::now().to_rfc3339();
    let mut scope = flow::repository_scope(root)?;
    if let Some(raw) = withdraw {
        let id = raw
            .parse::<Cid>()
            .map_err(|_| invalid("expected offer CID"))?;
        if !active.get(&id).is_some_and(|o| o.session == label)
            || !records.iter().any(|(cid, r)| {
                *cid == id && matches!(r,FlowRecord::Intent(i) if i.raised_by==provider)
            })
        {
            return Err(invalid("only the author can withdraw an open offer"));
        }
        if let Some((_, FlowRecord::Intent(i))) = records.iter().find(|(cid, _)| *cid == id) {
            scope = i.in_scope_of;
        }
        let mut tags = vec![WITHDRAW.into(), format!("session:{label}")];
        attribution.append_slots(&mut tags);
        return Ok(tx.append(FlowRecord::Event(FlowEvent {
            action: ReaVerb::Cite,
            provider,
            receiver: flow::repository_agent(root)?,
            resource: id,
            quantity: Magnitude::Count {
                value: 1.,
                unit: "offer".into(),
            },
            process: None,
            in_scope_of: scope,
            fulfills: vec![],
            satisfies: vec![],
            occurred_at: now,
            classified_as: tags,
        }))?);
    }
    let subject = on.filter(|s| valid(s)).ok_or_else(|| {
        invalid(
            "expected station:habit/name, task:CID, lane:name, backlog:ledger#row or artifact:path",
        )
    })?;
    if let Some((id, _)) = active
        .iter()
        .find(|(_, o)| o.session == label && o.subject == subject && o.path.as_deref() == path)
    {
        return Ok(*id);
    }
    let mut tags = vec![OFFER.into(), subject.into(), format!("session:{label}")];
    if let Some(addr) = subject.strip_prefix("station:") {
        let declared = flow::stations::declared(root);
        flow::stations::require_complete(&declared)?;
        let s = declared
            .stations
            .iter()
            .find(|s| s.address == addr)
            .ok_or_else(|| invalid("undeclared station"))?;
        scope = s.intent()?.1.in_scope_of;
        tags.push(format!("answers:{}", s.intent));
    }
    if let Some(p) = path {
        tags.push(format!("path:{p}"));
    }
    // A second offer after withdrawal is a new plan, never a resurrection of the old CID.
    if let Some((cid,_))=records.iter().rev().find(|(_,r)|matches!(r,FlowRecord::Intent(i) if i.resource_spec.classified_as.starts_with(&tags))){
        tags.push(format!("previous:{cid}"));
    }
    attribution.append_slots(&mut tags);
    Ok(tx.append(FlowRecord::Intent(Intent {
        action: ReaVerb::Work,
        raised_by: provider,
        in_scope_of: scope,
        resource_spec: ResourceSpec {
            classified_as: tags,
            quantity: None,
        },
    }))?)
}
