# Lamad Components

UI components for learning experience.

## Components

| Component | Route | Purpose |
|-----------|-------|---------|
| `lamad-home/` | `/lamad` | Path-centric home with tabs |
| `lamad-layout/` | Shell | Session human UI, upgrade prompts |
| `path-overview/` | `/lamad/path/:id` | Path landing with step list |
| `path-navigator/` | `/lamad/path/:id/step/:idx` | Step-by-step learning player |
| `legacy-resource-redirect/` | `/lamad/resource/:id` | Old address; leads to `/epr/:id` |
| `content-editor-page/` | `/lamad/resource/:id/edit` | Content editor (signed in) |
| `graph-explorer/` | `/lamad/explore` | D3.js knowledge graph |
| `learner-dashboard/` | `/lamad/me` | What you started, learned, and what is due again |
| `my-stream/` | `/lamad/me/stream` | What you looked at, kept on your own node |
| `search/` | `/lamad/search` | Content search interface |

## Design Guidelines

- Use "human" not "user" in all UI text
- Use "journey" not "consumption"
- Fog of War: completed/current/next step only

### Access Level Indicators

| Level | Visual |
|-------|--------|
| Open | No indicator |
| Gated | Lock icon + "Join to access" |
| Protected | Lock icon + path requirement |

### Test Attributes

```html
data-testid="path-nav-prev"
data-testid="path-nav-next"
data-testid="path-nav-mark-complete"
```

## CSS Budget

A component's styles warn above 10 kB and fail above 35 kB (`app/lamad/angular.json`).
