# Design Assets

Implementation artifacts for the Elohim Protocol design system.

## What this is

This directory holds the **build product** of `app/graphos/elohim-protocol-design-spec.md` — the spec round-tripped through [claude.ai/design](https://claude.ai/design) and exported as a handoff bundle.

```
app/graphos/
├── elohim-protocol-design-spec.md    ← canonical spec (source of truth)
├── vocabulary.md                     ← canonical vocabulary swap rules
└── design-assets/
    ├── README.md                     ← you are here
    ├── raw/                          ← optional local export, ignored by version control
    ├── vision/                       ← visual references
    └── curated/                      ← hand-corrected overrides
```

## raw/ — the round-trip output

A fresh checkout can lack this directory. The original export contained the following files.

- `raw/README.md` — bundle's "coding agents read this first"
- `raw/project/README.md` — design system canonical README
- `raw/project/SKILL.md` — agent skill manifest
- `raw/project/colors_and_type.css` — design tokens (the most important file)
- `raw/project/assets/` — logo PNGs
- `raw/project/preview/` — 23 component preview HTML cards
- `raw/project/ui_kits/lamad/` — Lamad reference UI kit (JSX)
- `raw/project/elohim-state-icons/` — state icons (see Known issues)
- `raw/project/uploads/` — reference images attached during the design session
- `raw/chats/` — 4 chat transcripts showing intent and iteration

**Treat raw/ as regenerable.** If we re-export from claude.ai/design, the new bundle replaces this directory. Any hand-corrections belong in `curated/`.

### Regenerating

1. From the repository root, locate `app/graphos/design-assets/`. Check that `curated/` and `vision/` are safe. Save any local work in `raw/` separately. Version control ignores that directory.
2. Download the latest `*-handoff.tar.gz` from claude.ai/design. Extract it outside the checkout. Check that `elohim-protocol-design-system/project/colors_and_type.css` exists in the export.
3. Copy the exported tree into a **new, empty staging directory** outside the checkout. Replace both placeholders in this example before running it.

   ```sh
   rsync -a --exclude='fonts/' <extracted>/elohim-protocol-design-system/ <staging>/
   ```

4. Compare the staged files with the previous export if you have one. Check the tokens against the spec. Once satisfied, move the old `raw/` aside if present and put the staged tree at `app/graphos/design-assets/raw/`. Keep the backup until you have checked the new previews.

### Fonts are de-duplicated

The original bundle repeated the same fonts in `project/fonts/` and `project/elohim-state-icons/fonts/`. The copy command excludes both to avoid duplication and drift. Preview HTML uses relative font paths. For local previews, confirm the canonical font source with the designer, then link or copy the approved files into the expected locations. This checkout has no `app/graphos/fonts/` directory.

## curated/ — hand-corrected overrides

When the round-trip fails to honor design intent (sketches the tool can't transcribe, complex visual constructions), the corrected version lives here. Curated artifacts override raw/ when both exist.

**Currently parked here:** `state-icons` is a known round-trip failure — see chat3 and `curated/README.md`.

## Consumption contract

Production code in `app/elohim-elements/` derives from this directory:

| Production package | Pulls from |
|---|---|
| `elohim-core/tokens.scss` | `raw/project/colors_and_type.css` (CSS custom properties) |
| `elohim-core` primitives (button, badge, card, form-field) | `raw/project/preview/components-*.html` as visual reference, spec as authority |
| `elohim-lamad/state-icons` | `curated/elohim-state-icons/` (when authored) |
| Pillar elements | `raw/project/ui_kits/lamad/` for applied patterns; spec sections for vocabulary |

Tokens flow one direction: spec → raw → curated (override) → production. Never edit `raw/` by hand; either fix the spec and re-round-trip, or fork into `curated/`.

## Known issues

- **State icons did not round-trip cleanly.** The 5-axis progressive icon system (Local / Hub / DHT / Doorway projection / Elohim vouch) requires sketch-derived visual construction the design tool struggled to honor across two corrective passes. See `raw/chats/chat3.md`. Hand-author into `curated/` from the original sketches when ready.
- **No "Dear Alice"-style scene illustrations.** The brand calls for hand-painted scene art; commission, don't synthesize.
- **Sound spec (§11)** is documented in the spec but not prototyped in the bundle.

## Vocabulary discipline

`app/graphos/vocabulary.md` and the README §1 vocabulary swap (household not user, neighbors not network, etc.) want to graduate from documentation into a content-lint rule. Track separately.
