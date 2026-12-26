//! Exact authoring-act readback. This proves neither current delegation nor non-revocation.
use hdk::prelude::*;
use mishpat_integrity::UnitEntryTypes;

/// Read one exact record, its validation status with it.
///
/// `None` means not found yet, never "refused". The record must be reported
/// Valid. A delete aimed at it is ignored: this DNA never deletes a record it
/// reads here, so a delete says nothing about the record. This cell's own
/// store is asked first and the network only when it holds nothing, as `get`
/// does.
pub(crate) fn read_valid_record(action_hash: &ActionHash) -> ExternResult<Option<Record>> {
    let local = get_details(action_hash.clone(), GetOptions::local())?;
    let details = match local {
        Some(details) => Some(details),
        None => get_details(action_hash.clone(), GetOptions::network())?,
    };
    valid_record(details).map_err(|e| wasm_error!(WasmErrorInner::Guest(e.into())))
}

fn valid_record(details: Option<Details>) -> Result<Option<Record>, &'static str> {
    match details {
        None => Ok(None),
        Some(Details::Record(RecordDetails {
            record,
            validation_status: ValidationStatus::Valid,
            ..
        })) => Ok(Some(record)),
        Some(Details::Record(_)) => Err("record is not valid"),
        Some(Details::Entry(_)) => Err("expected one exact record"),
    }
}

/// The oldest valid Commitment record with this content. A delete aimed at one is
/// ignored, as in [`read_valid_record`]. "Oldest" is among the records this cell has:
/// another cell, or this one later, can name another record of the same content.
pub(crate) fn read_commitment_entry(entry_hash: &EntryHash) -> ExternResult<Option<Record>> {
    let expected: ScopedEntryDefIndex = UnitEntryTypes::Commitment.try_into()?;
    for options in [GetOptions::local(), GetOptions::network()] {
        let details = get_details(entry_hash.clone(), options)?;
        let record = oldest_commitment(details, expected.zome_index, expected.zome_type);
        if record.is_some() {
            return Ok(record);
        }
    }
    Ok(None)
}

fn oldest_commitment(
    details: Option<Details>,
    zome: ZomeIndex,
    index: EntryDefIndex,
) -> Option<Record> {
    let Some(Details::Entry(EntryDetails { entry, actions, .. })) = details else {
        return None;
    };
    actions
        .into_iter()
        .map(|create| Record::new(create, RecordEntry::Present(entry.clone())))
        .filter(|record| is_commitment_create(record, zome, index))
        .min_by_key(|record| {
            let written = record.action().timestamp();
            (written, record.action_address().clone())
        })
}

/// Resolve one exact action, preserving its signature and entry bytes.
#[hdk_extern]
pub fn get_commitment_record(action_hash: ActionHash) -> ExternResult<Option<Record>> {
    let Some(record) = read_valid_record(&action_hash)? else {
        return Ok(None);
    };
    let expected: ScopedEntryDefIndex = UnitEntryTypes::Commitment.try_into()?;
    if record.action_address() != &action_hash
        || !is_commitment_create(&record, expected.zome_index, expected.zome_type)
    {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "expected exact Commitment Create record".into()
        )));
    }
    let entry = record.entry().as_option().ok_or_else(|| {
        wasm_error!(WasmErrorInner::Guest(
            "Commitment record missing entry data".into()
        ))
    })?;
    if entry
        .as_app_entry()
        .ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(
                "Commitment record entry is not an app entry".into()
            ))
        })?
        .bytes()
        .len()
        > 256 * 1024
    {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "Commitment entry exceeds byte limit".into()
        )));
    }
    if hash_action(record.action().clone())? != action_hash
        || record.action().entry_hash() != Some(&hash_entry(entry.clone())?)
    {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "Commitment identity mismatch".into()
        )));
    }
    Ok(Some(record))
}

fn is_commitment_create(record: &Record, zome: ZomeIndex, index: EntryDefIndex) -> bool {
    matches!(&record.action().data, ActionData::Create(CreateData {
        entry_type: EntryType::App(def), ..
    }) if def.zome_index == zome && def.entry_index == index
        && def.visibility == EntryVisibility::Public)
        && matches!(record.entry().as_option(), Some(Entry::App(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(data: ActionData, entry: RecordEntry<Entry>) -> Record {
        let action = Action {
            header: ActionHeader {
                author: AgentPubKey::from_raw_32(vec![1; 32]),
                timestamp: Timestamp::from_micros(123),
                action_seq: 4,
                prev_action: Some(ActionHash::from_raw_32(vec![2; 32])),
            },
            data,
        };
        Record::new(
            SignedActionHashed::with_presigned(
                ActionHashed::with_pre_hashed(action, ActionHash::from_raw_32(vec![3; 32])),
                Signature([0; 64]),
            ),
            entry,
        )
    }

    #[test]
    fn exact_read_requires_commitment_create_type_and_present_entry() {
        for (zome, index, visibility, present, expected) in [
            (0, 8, EntryVisibility::Public, true, true),
            (1, 8, EntryVisibility::Public, true, false),
            (0, 7, EntryVisibility::Public, true, false),
            (0, 8, EntryVisibility::Private, true, false),
            (0, 8, EntryVisibility::Public, false, false),
        ] {
            let data = ActionData::Create(CreateData {
                entry_type: EntryType::App(AppEntryDef::new(
                    EntryDefIndex(index),
                    ZomeIndex(zome),
                    visibility,
                )),
                entry_hash: EntryHash::from_raw_32(vec![4; 32]),
            });
            let entry = if present {
                RecordEntry::Present(Entry::App(
                    AppEntryBytes::try_from(SerializedBytes::from(UnsafeBytes::from(vec![0xc0])))
                        .unwrap(),
                ))
            } else {
                RecordEntry::NotStored
            };
            assert_eq!(
                is_commitment_create(&fixture(data, entry), ZomeIndex(0), EntryDefIndex(8)),
                expected
            );
        }
        let delete = ActionData::Delete(DeleteData {
            deletes_address: ActionHash::from_raw_32(vec![3; 32]),
            deletes_entry_address: EntryHash::from_raw_32(vec![4; 32]),
        });
        assert!(!is_commitment_create(
            &fixture(delete, RecordEntry::NotStored),
            ZomeIndex(0),
            EntryDefIndex(8)
        ));
    }

    #[test]
    fn content_is_read_from_its_oldest_valid_create_and_a_delete_does_not_hide_it() {
        let bytes = AppEntryBytes::try_from(SerializedBytes::from(UnsafeBytes::from(vec![0xc0])));
        let entry = Entry::App(bytes.unwrap());
        let create = |index, at: i64| {
            let data = ActionData::Create(CreateData {
                entry_type: EntryType::App(AppEntryDef::new(
                    EntryDefIndex(index),
                    ZomeIndex(0),
                    EntryVisibility::Public,
                )),
                entry_hash: EntryHash::from_raw_32(vec![4; 32]),
            });
            let mut action = fixture(data, RecordEntry::NotStored).action().clone();
            action.header.timestamp = Timestamp::from_micros(at);
            let hash = ActionHash::from_raw_32(vec![at as u8; 32]);
            SignedActionHashed::with_presigned(
                ActionHashed::with_pre_hashed(action, hash),
                Signature([0; 64]),
            )
        };
        let read = |actions, rejected_actions, deletes| {
            let details = Details::Entry(EntryDetails {
                entry: entry.clone(),
                actions,
                rejected_actions,
                deletes,
                updates: vec![],
                entry_dht_status: EntryDhtStatus::Dead,
            });
            oldest_commitment(Some(details), ZomeIndex(0), EntryDefIndex(8))
                .map(|record| record.action().timestamp().as_micros())
        };
        let delete = fixture(
            ActionData::Delete(DeleteData {
                deletes_address: ActionHash::from_raw_32(vec![5; 32]),
                deletes_entry_address: EntryHash::from_raw_32(vec![4; 32]),
            }),
            RecordEntry::NotStored,
        );
        let deletes = vec![delete.signed_action().clone()];
        let creates = vec![create(8, 7), create(8, 5), create(7, 3)];
        assert_eq!(read(creates, vec![create(8, 1)], deletes), Some(5));
        assert_eq!(read(vec![], vec![create(8, 1)], vec![]), None);
        assert_eq!(
            oldest_commitment(None, ZomeIndex(0), EntryDefIndex(8)),
            None
        );
    }

    #[test]
    fn a_read_requires_valid_and_ignores_deletes() {
        let entry_type = EntryType::App(AppEntryDef::new(
            EntryDefIndex(8),
            ZomeIndex(0),
            EntryVisibility::Public,
        ));
        let record = fixture(
            ActionData::Create(CreateData {
                entry_type,
                entry_hash: EntryHash::from_raw_32(vec![4; 32]),
            }),
            RecordEntry::NotStored,
        );
        let delete = fixture(
            ActionData::Delete(DeleteData {
                deletes_address: ActionHash::from_raw_32(vec![3; 32]),
                deletes_entry_address: EntryHash::from_raw_32(vec![4; 32]),
            }),
            RecordEntry::NotStored,
        );
        let details = |validation_status, deletes| {
            Some(Details::Record(RecordDetails {
                record: record.clone(),
                validation_status,
                deletes,
                updates: vec![],
            }))
        };
        let read = valid_record(details(ValidationStatus::Valid, vec![]));
        assert_eq!(read, Ok(Some(record.clone())));
        // A record someone tried to delete is still the record.
        let deleted = vec![delete.signed_action().clone()];
        let read = valid_record(details(ValidationStatus::Valid, deleted));
        assert_eq!(read, Ok(Some(record.clone())));
        for status in [ValidationStatus::Rejected, ValidationStatus::Abandoned] {
            assert!(valid_record(details(status, vec![])).is_err());
        }
        // Not found yet is its own answer.
        assert_eq!(valid_record(None), Ok(None));
    }
}
