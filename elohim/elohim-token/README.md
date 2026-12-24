# elohim-token

Default economic rail for the Elohim Protocol.

The proposal would mint value from witnessed care, work and exchange. **Proof of witnessed contribution** requires all three legs of the protocol. Lamad supplies the knowledge context, shefa records the economic event and qahal establishes consent. Physical events also need human attestation. How much to mint for a given contribution remains open.

The token's structural mechanism is the **ResponsibilityDemandParam** — as you accumulate, more is demanded of you. Power coupled with responsibility. The proposal takes its starting point from [Norton and Ariely’s 2011 study](https://www.hbs.edu/ris/Publication%20Files/Norton_Michael_Building%20a%20better%20America%20One%20wealth%20quintile%20at%20a%20time_4c575dff-fe1d-4002-b61a-1227d08b71be.pdf#page=2). Asked to choose without knowing where they would land, about 92% of respondents preferred the more equal of two unlabeled distributions modeled on Sweden and the United States. That preference leaves the exact curve open. Elohim agents would observe the distribution and recommend adjustments. The community would decide through qahal governance.

## Status

Research and specification phase.

## Directory Structure

```
elohim-token/
  research/         # Theory, references, design thinking
```

## Key References

- `research/theory-of-value.md` — Core thesis, responsibility demand primitive, empirical basis
- `genesis/docs/content/elohim-protocol/protocol-specification.md` — EPR spec (Shefa Economic Protocol companion spec TBD)
- `elohim/sdk/domains/shefa/manifest.json` — Shefa domain vocabulary
- `app/elohim-app/src/app/elohim/models/protocol-core.model.ts` — Existing token type system
- `app/elohim-app/src/app/elohim/models/rea-bridge.model.ts` — REA primitives
