---
name: Prometheia
description: Content-first, local-first research workspace
colors:
  accent: '#2448df'
  accent-strong: '#1d38b4'
  tint: '#eaf0ff'
  selected: '#dde6ff'
  focus-ring: '#2448df'
  ink: '#141622'
  muted: '#555d70'
  surface: '#fff'
  canvas: '#f7f8fb'
  inset: '#f0f2f7'
  sidebar: '#f0f2f8'
  line: '#e6e9f1'
  control-line: '#b6c4df'
  warm-bg: '#fff3da'
  warm-ink: '#655234'
  danger-bg: '#fae7e4'
  danger-ink: '#983333'
  positive-bg: '#e1f4eb'
  positive-ink: '#195e4f'
  graph-line: '#7e8faf'
typography:
  page-heading:
    fontFamily: DM Sans, system-ui, sans-serif
    fontSize: 1.5rem
    fontWeight: 700
    lineHeight: 1.2
    letterSpacing: -0.03em
  map-heading:
    fontFamily: DM Sans, system-ui, sans-serif
    fontSize: 1.5rem
    letterSpacing: -0.035em
  continue-title:
    fontFamily: DM Serif Text, Georgia, serif
    fontSize: 1.18rem
    fontWeight: 400
    lineHeight: 1.22
    letterSpacing: -0.025em
  reference-title:
    fontFamily: DM Sans, system-ui, sans-serif
    fontSize: 0.9rem
    fontWeight: 610
    lineHeight: 1.4
  inspector-title:
    fontFamily: DM Sans, system-ui, sans-serif
    fontSize: 1.35rem
    lineHeight: 1.18
    letterSpacing: -0.025em
  body:
    fontFamily: DM Sans, system-ui, sans-serif
    fontSize: 0.87rem
    lineHeight: 1.48
  navigation:
    fontFamily: DM Sans, system-ui, sans-serif
    fontSize: 0.87rem
    fontWeight: 550
  button:
    fontFamily: DM Sans, system-ui, sans-serif
    fontSize: 0.85rem
    fontWeight: 630
  metadata:
    fontFamily: DM Sans, system-ui, sans-serif
    fontSize: 0.76rem
    fontFeature: tnum
  reader-tab:
    fontFamily: DM Sans, system-ui, sans-serif
    fontSize: 0.79rem
    fontWeight: 600
  technical:
    fontFamily: ui-monospace, monospace
    fontSize: 0.78rem
    lineHeight: 1.45
rounded:
  tag: 7px
  small: 8px
  row: 9px
  control: 10px
  graph: 12px
  continue: 12px
  dialog: 21px
  pill: 999px
spacing:
  px-4: 4px
  px-7: 7px
  px-8: 8px
  px-12: 12px
  px-16: 16px
  px-19: 19px
  px-22: 22px
  px-30: 30px
components:
  button-primary:
    backgroundColor: '{colors.accent}'
    textColor: '#ffffff'
    typography: '{typography.button}'
    rounded: '{rounded.control}'
    height: 39px
    padding: 0 13px
  button-primary-hover:
    backgroundColor: '{colors.accent-strong}'
  button-secondary:
    backgroundColor: '{colors.surface}'
    textColor: '{colors.ink}'
    typography: '{typography.button}'
    rounded: '{rounded.control}'
    height: 39px
    padding: 0 13px
  button-secondary-hover:
    backgroundColor: '{colors.inset}'
    textColor: '{colors.ink}'
  nav-link:
    textColor: '{colors.muted}'
    typography: '{typography.navigation}'
    rounded: '{rounded.small}'
    height: 37px
    padding: 7px 10px
  nav-link-active:
    backgroundColor: '{colors.tint}'
    textColor: '{colors.accent-strong}'
  search-field:
    backgroundColor: '{colors.surface}'
    textColor: '{colors.ink}'
    rounded: '{rounded.control}'
    height: 39px
    padding: 0 9px 0 11px
  reference-row:
    textColor: '{colors.ink}'
    typography: '{typography.reference-title}'
    height: 58px
    padding: 6px 10px
  reference-row-selected:
    backgroundColor: '{colors.tint}'
    rounded: '{rounded.row}'
  continue-reading:
    backgroundColor: '#f3f6ff'
    textColor: '{colors.ink}'
    typography: '{typography.continue-title}'
    rounded: '{rounded.continue}'
    padding: 14px 16px
  reader-tab:
    backgroundColor: '{colors.tint}'
    textColor: '{colors.accent-strong}'
    typography: '{typography.reader-tab}'
    rounded: '{rounded.row}'
    padding: 5px 4px 5px 8px
  annotation-entry:
    backgroundColor: '{colors.warm-bg}'
    textColor: '{colors.ink}'
    rounded: '{rounded.row}'
    padding: 9px
  settings-switch:
    backgroundColor: '{colors.surface}'
    textColor: '{colors.muted}'
    rounded: '{rounded.pill}'
    height: 24px
    width: 42px
    padding: 2px
  settings-switch-on:
    backgroundColor: '{colors.accent}'
    textColor: '#ffffff'
  research-map:
    backgroundColor: '{colors.canvas}'
    rounded: '{rounded.graph}'
  dialog:
    backgroundColor: '{colors.surface}'
    textColor: '{colors.ink}'
    rounded: '{rounded.dialog}'
    padding: 22px
---

# Design System: Prometheia

## Overview

**Creative North Star: "A quiet research workspace"**

Prometheia is a light, content-first research workspace. The reference title, document page, or import decision leads each surface. Pale blue-gray sets navigation apart from the white library, and cobalt identifies the current action and selected item.

The established visual direction takes inspiration from modern Revolut and Apple interfaces: restrained chrome, clear hierarchy, and generous room for the research itself. The angular Prometheus torch mark and deep purple app icon identify the product in launchers; the in-app sidebar starts directly with Library. Dark and sepia adapt the same roles and components.

**Key Characteristics**

- DM Sans throughout the workspace; DM Serif Text on the Continue reading title.
- Thin dividers, tonal surfaces, compact controls, and one prominent action per task.
- Document-first reading, quiet metadata, and direct access to sources and annotations.
- Theme-aware selection and research maps with bounded rendering, meaningful connections, and readable labels.

Use the angular Prometheus torch mark and radiant purple app icon in `src-tauri/icons/` and the connector icon. The interface uses the working theme's accent colors.

## Colors

The core light palette combines white, pale blue-gray and cobalt. Dark mode uses deep slate with brighter accents; sepia uses warm paper and amber-brown. The frontmatter captures the light defaults. Theme overrides live in `style.css`.

| Semantic CSS role | Light | Dark | Sepia |
|---|---|---|---|
| `--ink` | `#141622` | `#eef0f7` | `#33261b` |
| `--muted` | `#555d70` | `#a7afc4` | `#6b5744` |
| `--surface` | `#fff` | `#191c27` | `#fffaf0` |
| `--canvas` | `#f7f8fb` | `#141722` | `#f7efdf` |
| `--inset` | `#f0f2f7` | `#232736` | `#f1e5d1` |
| `--sidebar` | `#f0f2f8` | `#141722` | `#f4e9d6` |
| `--line` | `#e6e9f1` | `#303548` | `#e6d6bd` |
| `--accent` | `#2448df` | `#4262d7` | `#945015` |
| `--accent-strong` | `#1d38b4` | `#a6b8ff` | `#79400f` |
| `--tint` | `#eaf0ff` | `#252f50` | `#f5e6ca` |
| `--selected` | `#dde6ff` | `#2c395f` | `#f3deba` |
| `--focus-ring` | `#2448df` | `#94aaff` | `#945015` |
| `--warm-bg` | `#fff3da` | `#3a2e24` | `#f5e4c5` |
| `--warm-ink` | `#655234` | `#edcba2` | `#6d4c2b` |
| `--danger-bg` | `#fae7e4` | `#42262d` | `#fae7e4` |
| `--danger-ink` | `#983333` | `#ffb2b5` | `#983333` |
| `--positive-bg` | `#e1f4eb` | `#20392f` | `#e1f4eb` |
| `--positive-ink` | `#195e4f` | `#a1e2c6` | `#195e4f` |
| `--graph-line` | `#7e8faf` | `#7585ad` | `#947251` |

- `--accent` fills primary actions and graph nodes; `--accent-strong` emphasizes text and selected edges. `--tint`, `--selected`, and `--accent-line` indicate selection.
- `--surface` is the working surface, `--canvas` and `--sidebar` delineate adjacent regions, `--inset` is for controls, and `--line` divides content. `--ink` and `--muted` maintain text hierarchy.
- Use `--warm-bg`, `--warm-ink`, `--warm-hover`, and `--warm-fill` for annotations and starred states. PDF highlights retain their annotation colors. Use the paired positive and danger tokens for feedback with a text label.
- `--continue-start`, `--continue-rays`, `--continue-bg` and `--continue-muted` supply the theme-aware Continue reading sunburst.

## Typography

DM Sans (system-ui, sans-serif fallback) is the interface family, bundled in `extension/fonts/`. DM Serif Text (Georgia, serif fallback) appears on the Continue reading title, bundled in `assets/`. Configuration and capture links use system monospace.

| Role | Size | Weight / detail |
|---|---:|---|
| Page heading | 1.5rem | 700, 1.2 line height, -0.03em |
| Research map heading | 1.65rem | heading weight, -0.035em |
| Continue reading | 1.18rem | DM Serif Text 400, 1.22 line height, -0.025em |
| Inspector paper title | 1.54rem | heading weight, 1.08 line height, -0.038em |
| Reference title | 0.9rem | 670, 1.37 line height |
| Navigation | 0.87rem | 590 / 700 selected |
| Button | 0.85rem | 680; small variant 0.77rem |
| Muted body/help | 0.87rem | 1.48 line height |
| Metadata and tab labels | 0.76–0.79rem | regular / 600 tab, tabular numbers |

Keep titles and metadata distinct. The Library page heading is visually hidden unless focused so references start higher. Use the existing wrap, truncation and focus disclosure patterns.

## Layout

- Wide library: 230px navigation, fluid library column, 340px reference details by default. At 1150px, the defaults narrow to 194px and 285px. Both desktop panes resize using a narrow divider, pointer dragging or arrow keys, with remembered widths bounded by the window. Double-click either divider to reset. Workspace content max-width is 1220px with 22px 30px 24px padding.
- Primary navigation stays fixed. Folders and saved searches scroll independently with 11px folder indentation. Settings stays at the bottom. The sticky 64px library top bar contains unified reference and indexed PDF search, Import and Add. The search result section opens the full passage-search view with the query and folder scope retained; other research views begin with their own content. Library and inspector scroll independently; their scrollbars appear during scrolling. The details panel can be collapsed from the library toolbar or with Ctrl/Cmd+I. Wide-window visibility is remembered.
- At 940px the desktop navigation becomes a compact view and folder selector, and the inspector becomes a closable drawer. At 680px the layout uses one column. At 520px research map controls tighten.
- Reader: PDF central, sticky toolbar, horizontally scrolling tabs, grouped page and zoom controls, optional annotation panel. The page stage uses `--reading-stage`.
- Research map: 360px–790px viewport (64dvh preferred); full-width graph with an optional selection card and on-demand group or paper browser. Large maps use one bounded canvas and paginated lists.
- Reuse the established 4px, 7px, 8px, 12px, 16px, 22px and 30px spacing values.

## Elevation & Depth

Use tonal separation and 1px dividers for most surfaces. Elevation belongs to overlapping UI and the document preview.

| Surface | Shadow |
|---|---|
| Continue reading preview | `3px 4px 10px var(--shadow)` |
| Modal dialog | `0 25px 65px var(--shadow)` |
| Compact inspector drawer | `-8px 0 32px var(--shadow)` |
| Toast | `0 7px 20px #202a4929` |

The backdrop uses `--scrim`. Respect reduced motion. The PDF preview hover moves 4px and rotates 9° to 7° over 190ms with `cubic-bezier(.2,.8,.2,1)`. Graph markers and edges transition over 160ms ease; dense maps redraw on interaction.

## Shapes

Use 7px for labels and segmented buttons, 8–10px for controls, rows and tabs, 12px for graph viewports, 12px for Continue reading, and 21px for dialogs. Switch tracks use 999px corners and an 18px thumb. Keyboard focus uses a 2px `--focus-ring` outline with 3px offset. Use the outline icons in `icons.js` (18px, 1.7 stroke, round caps).

## Components

- **Buttons:** 39px minimum height, 13px horizontal padding, 10px corners. Primary uses `--accent` and white, hover `--accent-hover`. Secondary actions use a transparent surface with a subtle `--line` border and neutral hover. Compact secondary actions in the workspace and reference details use a text-first treatment with a visible hover surface. Compact buttons use 31px minimum height, 8px corners. Icon buttons are 33px squares with 9px corners and muted foreground. Disabled buttons have 48% opacity.
- **Search:** 39px high, 9px radius, working surface, subtle line border, leading search icon and muted placeholder. Focus uses the `--focus` border. The library search shows indexed PDF excerpts and reference metadata matches together. The matching-passages section opens full passage results, index coverage and advanced filters.
- **Navigation:** 37px minimum height, 7px 10px padding, 8px corners. The canvas-toned sidebar groups Library and Inbox above Map, Projects and Statistics. Inbox shows a trailing numeric badge when papers await review. Selected destinations use `--tint`, `--accent-strong`, and 650 weight. Folder links use a 34px minimum height, chevrons, a full-row selected tint, and focus path disclosure.
- **Library rows and inspector:** 58px minimum height, 6px 10px padding, icon, title, author/publication metadata, year and file indicator. Selected rows use a borderless tint and 9px corners. Inset row dividers disappear immediately above and below the highlighted or hovered row. Use unboxed file icons and file status text. The library filters, Actions menu, sort and details toggle share the list toolbar. Ctrl/Cmd-click and Shift-click highlight multiple papers without changing row alignment, and batch actions appear only while a selection is active. Checkbox selection remains available from Actions. Actions groups bibliography, exploration and library maintenance commands. The inspector lets the title wrap around star and close controls, uses the PDF thumbnail as the single Read paper action, and groups Cite, Edit, Related, and the paper actions menu underneath. Publication labels and values align in consistent columns. Folder membership and tags appear before the abstract so filing remains within easy reach. Separate sections with space and thin rules.
- **Continue reading:** compact 104px reading strip with a restrained theme sunburst toward its trailing edge, two-line editorial title, and smaller tilted PDF thumbnail of the saved page (page 1 by default). The entire reading strip is a single button that resumes the paper at the saved page. Short viewports use a single-line version. The list takes priority.
- **Reader:** active 9px tabs use tint, with separate close buttons. The back action is quiet, the paper title leads, and a filename picker appears only when there are multiple PDF attachments. 32px page and zoom controls use tabular numbers. Notes and highlights sit in the optional annotation panel. Annotation entries use warm color, 9px radius and 9px padding. Citation actions expose provenance and exact PDF page links.
- **Dialogs and settings:** 21px corners, 22px content padding, surface and thin border. Keep import decisions and primary confirmation in view; scroll long content inside. Agent permissions use labeled 42×24px switches (18px thumb), neutral when off and accent when on; include disabled and forced-color states. Show shared collections and client configuration together.
- **Context menus:** right-click or Shift+F10 opens actions specific to paper rows, folders, PDF selections and graph nodes. Menus use theme surfaces, a soft shadow, grouped actions, keyboard focus and destructive colors. Keep visible action menus available, and preserve native text-field editing.
- **Feedback:** danger and positive palettes pair readable status text with recovery actions. Sync and citation status carry provenance.
- **Research map and statistics:** show all in-scope groups initially. Node size represents paper count; connections represent shared example papers. Selection emphasizes neighbors and reveals a compact card with View papers and expandable connections. Papers mode shows directed local DOI and arXiv matches and OpenAlex citations with source provenance and local source page links. Citation coverage and lookup controls remain visible above the map. Dense maps use a viewport-sized canvas, cached overview, search and paginated lists. Stats use cobalt bars, tabular counts, clickable groups and consistent folder scope.

## Do's and Don'ts

### Do:
- **Do** use semantic CSS variables in style.css for every theme-aware surface, text color, focus ring, state, and graph color.
- **Do** use the shared button, search, navigation, field, dialog, and list patterns before introducing a component variant.
- **Do** keep the Library sidebar anchored around primary destinations, with the folder tree independently scrollable and Settings at the bottom.
- **Do** let the document title and physical PDF page lead the reader, and reserve warm annotation colors for excerpts and highlights.
- **Do** use the Continue reading sunburst and tilted PDF preview as the signature reading feature across all themes.
- **Do** keep dense map nodes on a viewport-sized canvas and defer labels until selection or zoom; preserve the list and search paths.
- **Do** test keyboard focus, reduced motion, narrow windows, and light, dark, and sepia themes.

### Don't:
- **Don't** add a repeated Library title or product logo above the sidebar navigation.
- **Don't** hard-code light-theme colors on interactive components that also appear in dark or sepia.
- **Don't** use decorative backgrounds, badges, cards, or large headings that consume research space.
- **Don't** render an artificial graph connection or label a sampled overlap as a full-membership relationship.
