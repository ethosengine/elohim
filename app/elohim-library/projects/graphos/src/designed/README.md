# Library B — the designed pattern library

This directory is **`graphos-designer`'s landing zone**. Stories here show component-architect's blank-slate primitives wearing the Elohim brand, supply realistic ts-rs view fixtures, and compose multi-element pattern stories that demonstrate the protocol in lived context.

See `app/elohim-library/CLAUDE.md` for the full library boundary and three-sources synthesis.

## Inviolable rule

Stories here **never modify the primitives themselves** (CSS, JSDoc, tag name, behavior). The brand is put on above the primitive, never inside it. If a primitive needs a new `@cssprop` override hook, file a follow-up for `component-architect`.

## Where the brand comes from

`projects/graphos/tokens/` is the one place a brand value is written. Both apps, the element contrast tests and this library read it.

| File | Holds |
|---|---|
| `palette.css` | `--el-*`: colours, faces, space, corners, shadow, motion. How to choose between them is written at the top. |
| `aliases.css` | Older names, each pointing at the palette |
| `binding.css`, `elements-state.css` | Each element's published `--elohim-*` surface, dressed in the palette |
| `type.css` | The four faces, and what plain HTML looks like |

They are loaded through one entry, `index.css`, by both apps, by the element contrast tests and by `.storybook/preview.ts`, which puts them on for every story titled `Designed/…` and takes them off for `Default/…`. A new token file is added to `index.css` and nowhere else. A story only picks a theme:

```ts
import { inBothThemes, inTheme } from '../../foundations/__docs__/theme-frame';

decorators: [inBothThemes]      // light and dark, side by side
decorators: [inTheme('dark')]   // one theme
```

Never paste a `--el-*` value or a hex colour into a story: it stops matching the app the day the palette moves. For a lighter wash of a token write `color-mix(in srgb, var(--el-clay) 10%, transparent)`. `designed-stories.spec.ts` refuses a written colour. In markup prefer the tokens named for a meaning (`--el-ground`, `--el-text`, `--el-action` with `--el-on-action`) over the named colours, because they answer to the theme. If an element looks unbranded, its binding is missing: add it to `binding.css`, not to the story.

## Three layers within Library B

### `designed/foundations/__docs__/`

The foundations. `tokens.designed.stories.ts` lists every colour, face, line height, space, corner and shadow by reading the loaded stylesheet, so it cannot fall out of step with it. `theme-frame.ts` holds the two decorators above.

Title prefix: `Designed/Foundations/...`

### `designed/<pillar>/__docs__/<element>.designed.stories.ts`

Per-primitive composition stories — same cell coverage as the matching default story, in the brand and in the brand voice.

Title prefix: `Designed/<Pillar>/<element>`

### `designed/patterns/__docs__/<pattern>.designed.stories.ts`

Multi-element compositions that tell the protocol's lived story — `Household-Welcome`, `Provision-Completed`, `Steward-Setting-View`, `Hub-Aggregation-Shift`. Each pattern story should be recognizable as Elohim, not as a generic dashboard with Elohim colors.

Title prefix: `Designed/Patterns/<pattern>`

## What every designed story file must contain

1. Import the relevant ts-rs view from `@elohim/storage-client` as the prop fixture type (same as the matching default story).
2. A theme from `theme-frame.ts` (or `<div data-theme="light">` where the frame needs its own size). No brand values.
3. Same lens × theme × content-state coverage as the default story, but in the brand voice.
4. Realistic protocol vocabulary in any visible copy — `household` not `user`, `provision` not `transaction`, `commons` not `platform`. `app/graphos/vocabulary.md` has the full list.
5. RTL canary, light/dark pair, motion stories named explicitly.

## Reference template

See `app/elohim-library/CLAUDE.md` for the canonical "same primitive as default vs designed" comparison.
