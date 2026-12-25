# Banking Bridge Module

## Purpose

This module stores bank records locally in IndexedDB. It exports the store
and local types. The store makes no Holochain calls.

## Design principles for the proposed bridge

1. Keep Plaid transactions in temporary local storage for user review.
2. Convert only approved transactions into REA EconomicEvents for the network.
3. Link each event back to its bank record for reconciliation.

## Proposed data flow

```
Plaid API → PlaidConnection (local) → ImportBatch (local) → StagedTransaction (local)
                                                                      ↓
                                                            [User Review & Approval]
                                                                      ↓
                                            EconomicEvent (Holochain DHT) ← ONLY network signal
```

## What Lives Here (Local IndexedDB)

| Entity | Purpose | Holochain? |
|--------|---------|------------|
| PlaidConnection | OAuth credentials & account mapping | NO - local only |
| ImportBatch | Batch import tracking | NO - local only |
| StagedTransaction | Pre-approval staging | NO - local only |
| TransactionRule | Personal categorization rules | NO - local only |

## What Does NOT Live Here

| Entity | Purpose | Where |
|--------|---------|-------|
| EconomicEvent | Committed value flows | Holochain DHT |
| EconomicResource | Resource inventories | Holochain DHT |
| Agent | Identity | Holochain DHT |

## The Bridge

The design calls for an `EconomicEventBridge` service to handle approval. This module does not implement that service. Once a user approves a staged transaction, the proposed service would do the following.

1. Transform the staged transaction into an EconomicEvent
2. Call a Holochain zome to create the event
3. Link the event back to the staged transaction (for reconciliation)
4. Mark the staged transaction as completed

## Security requirements

The store expects an encrypted token. The caller must meet these requirements before storing it.

- Plaid access tokens are encrypted with Web Crypto API (AES-GCM)
- Encryption key derived from user passphrase via PBKDF2
- Tokens never leave the device unencrypted
- Tokens are NOT stored on Holochain DHT
