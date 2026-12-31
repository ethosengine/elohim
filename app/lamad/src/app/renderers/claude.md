# Lamad Renderers

Content rendering system using unified plugin architecture.

## Which component draws a format

`RendererInitializerService` reads the format to component map generated from the lamad
manifest and registers each component with `RendererRegistryService`. Quizzes of every kind
(`sophia-quiz-json`, `sophia`, `perseus-quiz-json`) are drawn by `SophiaRendererComponent`
in `content-io/plugins/sophia/`.

`content-io/` holds the plugins that also import, export or edit a format. See
`content-io.module.ts` for their registration and aliases.

## What a page tells a renderer

- `titleShown`: the page already shows the record's title as its h1. The renderer drops a
  heading that repeats it and starts its own headings at h2.
- `embedded`: the text is one step of a lesson, whose page sets the reading measure.

## Architecture

```
EprFocalComponent (/epr/:id) and LessonViewComponent (a path step)
    → RendererRegistryService.getRenderer(node)
    → ViewContainerRef.createComponent(renderer)
```

## CSS with innerHTML

Use `:host ::ng-deep` for dynamically injected content:

```css
:host ::ng-deep .markdown-content p {
  color: var(--el-text-strong);
}
```

Take every colour from an `--el-*` token; it holds both themes, so no `prefers-color-scheme` block is needed.
