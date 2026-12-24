//! Row 21 at each of the three functions that update a `Content` entry, run whole on a host that
//! holds one content id with two versions and that refuses every other call.

use std::collections::HashMap;

use content_store_integrity::{LinkTypes, StringAnchor};
use hdk::hdi::hdi::HdiT;
use hdk::hdk::{set_hdk, ErrHdk, HdkT};
use lamad_types::UpdateContentInput;

use super::*;
use crate::correction::{AmendContentInput, AmendContentPatch};
use crate::DeclareContentHeadInput;

const ID: &str = "a-page";
/// What this host answers when a function has come as far as its update.
const REACHED: &str = "the update was reached";

/// One content id: `root` was created first, and `head` replaced it.
struct Host {
    records: HashMap<ActionHash, Record>,
    versions: [ActionHash; 2],
    anchor: AnyLinkableHash,
    author: AgentPubKey,
}

fn page(kind: &str, title: &str) -> Content {
    Content {
        content_type: kind.to_string(),
        title: title.to_string(),
        ..crate::wire_to_integrity_content(&serde_json::from_value(serde_json::json!({
            "id": ID, "content_type": kind, "title": title, "description": "", "summary": null,
            "content": "text", "content_format": "markdown", "tags": [], "source_path": null,
            "related_node_ids": [], "author_id": null, "reach": "commons", "trust_score": 1.0,
            "estimated_minutes": null, "thumbnail_url": null, "metadata_json": "{}",
            "created_at": "", "updated_at": "", "schema_version": 2, "validation_status": "Valid"
        })).expect("a page"))
    }
}

/// The host now holds a root of one kind and a head of another. Returns the two versions.
fn holding(root: &str, head: &str) -> [ActionHash; 2] {
    let author = stranger(1);
    let first = issued(&page(root, "first"), &author, 1_000);
    let mut second = issued(&page(head, "second"), &author, 2_000);
    let mut action = second.action().clone();
    let ActionData::Create(created) = action.data else {
        unreachable!("it was issued as a create");
    };
    let first_entry = first.action().entry_hash().expect("an entry").clone();
    action.data = ActionData::Update(UpdateData {
        original_action_address: first.action_address().clone(),
        original_entry_address: first_entry,
        entry_type: created.entry_type,
        entry_hash: created.entry_hash,
    });
    second.signed_action = signed(action);
    let versions = [&first, &second].map(|record| record.action_address().clone());
    let anchor = EntryTypes::StringAnchor(StringAnchor::new("content_id", ID));
    set_hdk(Host {
        versions: versions.clone(),
        records: versions.iter().cloned().zip([first, second]).collect(),
        anchor: hash_entry(&anchor).expect("an anchor").into(),
        author,
    });
    versions
}

fn signed(action: Action) -> SignedActionHashed {
    let hash = ActionHash::with_data_sync(&action);
    SignedActionHashed::with_presigned(
        ActionHashed::with_pre_hashed(action, hash),
        Signature([0; 64]),
    )
}

impl Host {
    /// A link from the content's anchor to each version, and no other link.
    fn links(&self, from: &AnyLinkableHash) -> Vec<Action> {
        let mut links = Vec::new();
        for (seconds, version) in [1_000, 2_000].into_iter().zip(&self.versions) {
            links.push(Action {
                header: ActionHeader {
                    author: self.author.clone(),
                    timestamp: Timestamp::from_micros(seconds * 1_000_000),
                    action_seq: 8,
                    prev_action: Some(some_action(7)),
                },
                data: ActionData::CreateLink(CreateLinkData {
                    base_address: self.anchor.clone(),
                    target_address: version.clone().into(),
                    zome_index: ZomeIndex(0),
                    link_type: LinkType(0),
                    tag: LinkTag(Vec::new()),
                }),
            });
        }
        links.retain(|_| *from == self.anchor);
        links
    }
}

/// Calls that no door makes before its update.
macro_rules! not_answered {
    ($($name:ident($input:ty) -> $output:ty;)*) => {
        $(fn $name(&self, input: $input) -> ExternResult<$output> { ErrHdk.$name(input) })*
    };
}

impl HdiT for Host {
    fn zome_info(&self, (): ()) -> ExternResult<ZomeInfo> {
        let links = (0..).map(LinkType).zip(LinkTypes::iter());
        Ok(ZomeInfo::new(
            "content_store".into(),
            ZomeIndex(1),
            SerializedBytes::default(),
            EntryDefs(Vec::new()),
            Vec::new(),
            ScopedZomeTypesSet {
                links: ScopedZomeTypes(vec![(ZomeIndex(0), links.map(|(at, _)| at).collect())]),
                ..Default::default()
            },
        ))
    }

    not_answered! {
        verify_signature(VerifySignature) -> bool;
        must_get_entry(MustGetEntryInput) -> EntryHashed;
        must_get_action(MustGetActionInput) -> SignedActionHashed;
        must_get_valid_record(MustGetValidRecordInput) -> Record;
        must_get_agent_activity(MustGetAgentActivityInput) -> Vec<AgentActivity>;
        dna_info(()) -> DnaInfo;
        trace(TraceMsg) -> ();
        x_salsa20_poly1305_decrypt(XSalsa20Poly1305Decrypt) -> Option<XSalsa20Poly1305Data>;
        x_25519_x_salsa20_poly1305_decrypt(X25519XSalsa20Poly1305Decrypt) -> Option<XSalsa20Poly1305Data>;
        ed_25519_x_salsa20_poly1305_decrypt(Ed25519XSalsa20Poly1305Decrypt) -> XSalsa20Poly1305Data;
    }
}

impl HdkT for Host {
    fn get(&self, asked: Vec<GetInput>) -> ExternResult<Vec<Option<Record>>> {
        let held = |input: GetInput| {
            let action = ActionHash::try_from(input.any_dht_hash).ok()?;
            self.records.get(&action).cloned()
        };
        Ok(asked.into_iter().map(held).collect())
    }

    fn get_links(&self, asked: Vec<GetLinksInput>) -> ExternResult<Vec<Vec<Link>>> {
        let link = |action: Action| {
            let ActionData::CreateLink(made) = &action.data else {
                unreachable!("they are all links");
            };
            Link {
                author: self.author.clone(),
                base: made.base_address.clone(),
                target: made.target_address.clone(),
                timestamp: action.timestamp(),
                zome_index: made.zome_index,
                link_type: made.link_type,
                tag: made.tag.clone(),
                create_link_hash: ActionHash::with_data_sync(&action),
            }
        };
        let from = |input: GetLinksInput| {
            let links = self.links(&input.base_address);
            links.into_iter().map(link).collect()
        };
        Ok(asked.into_iter().map(from).collect())
    }

    fn get_links_details(&self, asked: Vec<GetLinksInput>) -> ExternResult<Vec<LinkDetails>> {
        let from = |input: GetLinksInput| {
            let links = self.links(&input.base_address).into_iter();
            LinkDetails::from(
                links
                    .map(|link| (signed(link), Vec::new()))
                    .collect::<Vec<_>>(),
            )
        };
        Ok(asked.into_iter().map(from).collect())
    }

    fn agent_info(&self, (): ()) -> ExternResult<AgentInfo> {
        let head = (some_action(8), 8, Timestamp::from_micros(0));
        Ok(AgentInfo::new(self.author.clone(), head))
    }

    fn sys_time(&self, (): ()) -> ExternResult<Timestamp> {
        Ok(Timestamp::from_micros(3_000_000_000))
    }

    fn update(&self, _: UpdateInput) -> ExternResult<ActionHash> {
        Err(wasm_error!(WasmErrorInner::Guest(REACHED.to_string())))
    }

    not_answered! {
        get_agent_activity(GetAgentActivityInput) -> AgentActivityStatus;
        query(ChainQueryFilter) -> Vec<Record>;
        sign(Sign) -> Signature;
        sign_ephemeral(SignEphemeral) -> EphemeralSignatures;
        create(CreateInput) -> ActionHash;
        delete(DeleteInput) -> ActionHash;
        get_details(Vec<GetInput>) -> Vec<Option<Details>>;
        call_info(()) -> CallInfo;
        create_link(CreateLinkInput) -> ActionHash;
        delete_link(DeleteLinkInput) -> ActionHash;
        count_links(LinkQuery) -> usize;
        call(Vec<Call>) -> Vec<ZomeCallResponse>;
        emit_signal(AppSignal) -> ();
        send_remote_signal(RemoteSignal) -> ();
        random_bytes(u32) -> Bytes;
        schedule(String) -> ();
        x_salsa20_poly1305_shared_secret_create_random(Option<XSalsa20Poly1305KeyRef>) -> XSalsa20Poly1305KeyRef;
        x_salsa20_poly1305_shared_secret_export(XSalsa20Poly1305SharedSecretExport) -> XSalsa20Poly1305EncryptedData;
        x_salsa20_poly1305_shared_secret_ingest(XSalsa20Poly1305SharedSecretIngest) -> XSalsa20Poly1305KeyRef;
        x_salsa20_poly1305_encrypt(XSalsa20Poly1305Encrypt) -> XSalsa20Poly1305EncryptedData;
        create_x25519_keypair(()) -> X25519PubKey;
        x_25519_x_salsa20_poly1305_encrypt(X25519XSalsa20Poly1305Encrypt) -> XSalsa20Poly1305EncryptedData;
        ed_25519_x_salsa20_poly1305_encrypt(Ed25519XSalsa20Poly1305Encrypt) -> XSalsa20Poly1305EncryptedData;
        create_clone_cell(CreateCloneCellInput) -> ClonedCell;
        disable_clone_cell(DisableCloneCellInput) -> ();
        enable_clone_cell(EnableCloneCellInput) -> ClonedCell;
        delete_clone_cell(DeleteCloneCellInput) -> ();
        close_chain(CloseChainInput) -> ActionHash;
        open_chain(OpenChainInput) -> ActionHash;
        get_init_properties(()) -> Option<InitProperties>;
        get_validation_receipts(GetValidationReceiptsInput) -> Vec<ValidationReceiptSet>;
    }
}

/// A door's answer: that its update was reached, or its refusal's code.
fn answer<T>(door: ExternResult<T>) -> &'static str {
    let said = door.map(|_| ()).expect_err("this host writes nothing");
    let said = said.to_string();
    let known = [REACHED, "wrong-door"].into_iter();
    let known = known.filter(|text| said.contains(text)).next();
    known.unwrap_or_else(|| panic!("neither: {said}"))
}

#[test]
fn row_21_update_content_asks_for_the_entry_and_the_kind_it_would_take() {
    let update = |head: &str, content_type: Option<&str>| {
        holding("concept", head);
        answer(crate::update_content(UpdateContentInput {
            id: ID.to_string(),
            reach: Some("public".to_string()),
            content_type: content_type.map(str::to_string),
            ..Default::default()
        }))
    };
    assert_eq!(update("concept", None), REACHED);
    assert_eq!(update(KIND, None), "wrong-door");
    assert_eq!(update(KIND, Some("concept")), "wrong-door");
    assert_eq!(update("concept", Some(KIND)), "wrong-door");
}

#[test]
fn row_21_amend_content_asks_for_the_entry_it_amends() {
    let amend = |kind: &str| {
        let [_, head] = holding(kind, kind);
        answer(crate::correction::amend_content(AmendContentInput {
            predecessor_action_hash: head,
            content: AmendContentPatch {
                reach: Some("public".to_string()),
                ..Default::default()
            },
        }))
    };
    assert_eq!(amend("concept"), REACHED);
    assert_eq!(amend(KIND), "wrong-door");
}

#[test]
fn row_21_declare_content_head_asks_for_the_head_and_the_version_it_returns_to() {
    let declare = |target: &str, head: &str| {
        let [root, _] = holding(target, head);
        answer(crate::declare_content_head(DeclareContentHeadInput {
            id: ID.to_string(),
            head_action_hash: Some(root.into()),
            delegation: None,
        }))
    };
    assert_eq!(declare("concept", "concept"), REACHED);
    assert_eq!(declare(KIND, "concept"), "wrong-door");
    assert_eq!(declare("concept", KIND), "wrong-door");
}
