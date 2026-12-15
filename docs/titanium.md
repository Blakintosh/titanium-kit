# Titanium: the design system

Titanium is the shared design system for Blackbird and Apex. It is a Rust crate on top of GPUI and GPUI Kit, and it
works the way shadcn/ui does:
- **Tokens:** a small set of design values is the only source of colour, space, type and shape.
- **Ownership:** components are source we own and read, not a black box.
- **Rules as code:** the rules about using them are written as types and lints, not left to taste.

App code composes Titanium and nothing else. If a screen can't be built from Titanium, the fix is a new Titanium
component or variant, never local styling.

## Identity

**Machined, quiet, exact.** These are instruments for people who spend hours in them building maps and weapons. The
interface should feel like a well-made tool: dense without crowding, calm until something needs attention, and fast
under the hand.

| Trait | What it means in practice |
|---|---|
| Matte and sharp | `WorkArea` separates framed panes with 6 px gutters. The panes and boxed inspector sections use 6 px corners and a hairline rim. Flush edges stay square. Graphite uses OKLCH lightness 0.120 for wells, 0.136 for the chassis and 0.178 for cards. Buttons and inputs use 3 or 4 px corners. Raised controls have a top highlight in dark themes and a contact shadow in light. Floating menus and tooltips use 6 px corners, dialogs and the palette 8 px. A layered shadow distinguishes them from the workspace. Reserve translucency over content for the viewport HUD and the window backdrop. |
| One colour, one meaning | The accent (aqua; orange in Treyarch) = primary action, focus and selection. Amber = changed or warning. Rose = problem or destructive. Green = succeeded. Neutral = everything else. A hue never decorates. |
| Data is mono | Paths, asset names, log output, numbers in tables and dvars use Source Code Pro with tabular figures. Prose, labels and titles use Public Sans. |
| Quiet chrome, loud state | Toolbars and headers recede (muted text, ghost buttons). State that matters (building, errors, the game running) gets the only colour on screen. |
| Dense, then generous | Tool surfaces use the default 28 px control height and 4 px rhythm. Dialogs and empty states breathe (24 px padding, 20 px titles). |
| Instant | No motion on content. Overlays fade and slide 4 px in 120 ms ease-out and leave in 80 ms. Everything else changes on the next frame. |

There are six fixed themes, shared by Blackbird and Apex: **Graphite** (a deep dark with a faint zinc tint and an
ice-cyan accent, the default dark), **Slate** (a deep blue dark), **Midnight** (the high-contrast dark: near-black neutral surfaces, every hairline and
pane edge at 3:1 or more, text near white; what a Windows dark contrast theme maps to), **Treyarch** (graphite's steps
with no hue and the orange of the original mod tools), **Treyarch Light** (neutral paper with a burnt orange accent), and **Light**. By default the app follows Windows, using Graphite
when dark and Light when light. Picking a theme in either app updates the other. They share only the explicit choice
in `%APPDATA%\Titanium\theme.txt`. Until the first choice, each uses its saved preference. There is no theme editor.

The values come from the BO3 Mod Tools brand in the Datum design system (`brands/bo3-mod-tools`, decisions D-015 and
D-016): build it with brand-kit and copy `dist/themes.json` over `tokens/themes.json`. The deep dark ramp, the ice-cyan
accent and Light's alabaster chrome (T-015, T-017) were tuned here first and are ahead of the brand's `dist`: carry them
into the brand before the next copy, or the copy undoes them.

## Tokens

Colour tokens live in `crates/titanium/tokens/themes.json` (OKLCH, all six themes), embedded at compile time and
parsed into a `Palette` struct whose fields are all required. Scales are Rust enums in `tokens.rs`. App code never sees a number or a colour
literal. It sees `Space::S3`, `Fg::Muted` and `Intent::Danger`.

### Scales

| Token | Values |
|---|---|
| `Space` | `S0`=0, `S0_5`=2, `S1`=4, `S1_5`=6, `S2`=8, `S2_5`=10, `S3`=12, `S4`=16, `S5`=20, `S6`=24, `S8`=32, `S10`=40 px |
| `Radius` | `Xs`=3 (chips, kbd, a row's highlight), `Sm`=4 (inputs, buttons), `Md`=6 (framed panes, section cards, floating menus, popovers, flyouts, tooltips), `Lg`=8 (floating dialogs, the palette), `Xl`=0 (flush joins, edge-to-edge surfaces), `Full`=9999 (switch and slider tracks and knobs, a resize grip, a colour picker's handle) |
| `ControlSize` | `Compact`=24, `Default`=28, `Large`=32 px height. The hit area is never below 24×24. |
| `Text` | size/line height in px: `Micro` 11/14, `Caption` 12/16, `Body` 13/18 (default), `BodyStrong` 13/18 (600), `Subhead` 15/20 (500), `SectionHeading` 15/20 (600, a form's category, a dialog's title), `Overline` 11/14 (600 mono, small group labels), `Title` 18/24 (600, the editor's asset name), `Display` 22/28 (600, empty states), `Mono` 13/18, `MonoSmall` 12/16. Whole pixels on the brand steps, so DirectWrite hints every stem and baseline to the grid; text and code share a line and stay within a tenth of each other's x-height (`tests/type_scale.rs`). |
| `Weight` | 400, 500, 600 only |
| `Width` | px: `FieldShort`=160, `FieldMedium`=260, `Picker380`=380, `Picker430`=430, `Dialog430`=430, `Dialog480`=480, `Dialog560`=560, `Wide`=960 (the only wide dialog), `StepsColumn`=300, `IconSlot`=28, `Aside`=320, `Sidebar`=300 (a default; resizable panes persist their own), `Column56`=56, `Column72`=72, `Column96`=96, `Column120`=120, `Column128`=128, `SectionRail`=212 |
| `Motion` | `Enter` 120 ms ease-out, `Exit` 80 ms ease-in, `None`. Windows "Animation effects" off forces `None`. |
| `Delay` | `Spinner`=150 ms, `Debounce`=150 ms, `Tooltip`=500 ms (instant once one tooltip is open) |

### Colour roles (OKLCH, per theme)

| Role | Graphite | Slate | Midnight | Treyarch | Treyarch Light | Light | Use |
|---|---|---|---|---|---|---|---|
| `Surface::Base` | 0.136 0.006 268 | 0.146 0.018 255 | 0.100 0.000 250 | 0.136 0.000 65 | 0.945 0.000 65 | 0.945 0.004 264 | Window and outer chassis, title bar, the tab strip's ground |
| `Surface::Card` | 0.178 0.007 268 | 0.188 0.020 255 | 0.170 0.000 250 | 0.178 0.000 65 | 0.994 0.000 65 | 0.994 0.001 264 | Framed workspace pane plates and content cards |
| `Surface::Sunken` | 0.120 0.006 268 | 0.130 0.018 255 | 0.135 0.000 250 | 0.120 0.000 65 | 0.960 0.000 65 | 0.960 0.003 264 | Recessed wells: text and number fields, segmented trays, plots, log, code. The darkest surface in a dark theme |
| `Surface::Raised` | 0.224 0.008 268 | 0.234 0.022 255 | 0.220 0.000 250 | 0.224 0.000 65 | 1.000 0.000 0 | 1.000 0.000 0 | Secondary buttons and other controls a hand presses |
| `Surface::Overlay` | 0.214 0.008 268 | 0.224 0.022 255 | 0.210 0.000 250 | 0.214 0.000 65 | 1.000 0.000 0 | 1.000 0.000 0 | The floating plane: menus, popovers, tooltips, dialogs, the palette |
| `Surface::Hover` | 0.256 0.009 268 | 0.266 0.022 255 | 0.270 0.000 250 | 0.256 0.000 65 | 0.925 0.000 65 | 0.925 0.005 264 | A hovered row or control |
| `Border::Default` | 0.250 0.009 268 | 0.260 0.022 255 | 0.600 0.000 250 | 0.250 0.000 65 | 0.900 0.000 65 | 0.900 0.005 264 | Hairlines between panes and around quiet controls |
| `Border::Strong` | 0.335 0.011 268 | 0.345 0.024 255 | 0.740 0.000 250 | 0.335 0.000 65 | 0.830 0.000 65 | 0.830 0.008 264 | A hovered field's edge, dividers that carry structure |
| `Fg::Default` | 0.950 0.004 286 | 0.950 0.010 255 | 0.975 0.000 250 | 0.950 0.000 65 | 0.250 0.000 65 | 0.250 0.012 264 | Text and set values |
| `Fg::Muted` | 0.778 0.010 286 | 0.782 0.016 255 | 0.890 0.000 250 | 0.778 0.000 65 | 0.440 0.000 65 | 0.440 0.016 264 | Secondary text, property labels, labels in toolbars |
| `Fg::Subtle` | 0.635 0.012 286 | 0.642 0.016 255 | 0.820 0.000 250 | 0.635 0.000 65 | 0.495 0.000 65 | 0.510 0.016 264 | Line numbers, placeholders, hints, disabled labels |
| `Intent::Accent` | 0.835 0.122 205 | 0.835 0.118 205 | 0.850 0.120 205 | 0.800 0.152 67 | 0.505 0.138 66 | 0.505 0.085 208 | Primary button, focus ring, selection, links |
| `Intent::Caution` | 0.830 0.110 80 | 0.830 0.110 80 | 0.860 0.110 80 | 0.870 0.130 100 | 0.485 0.096 100 | 0.500 0.110 70 | Warnings, "changed this session" |
| `Intent::Danger` | 0.800 0.115 18 | 0.805 0.110 18 | 0.800 0.110 15 | 0.800 0.115 18 | 0.520 0.165 20 | 0.520 0.165 20 | Errors, destructive |
| `Intent::Positive` | 0.790 0.120 155 | 0.790 0.120 155 | 0.820 0.120 155 | 0.790 0.120 155 | 0.480 0.110 155 | 0.480 0.110 155 | Succeeded |
| `OnIntent::*` | Dark ink at 0.19–0.21 L for dark themes | same | same (0.12) | same | White | White for Light | Text on a filled intent |
| `Kind::A..F` | Six category hues (Apex asset families: sky, violet, magenta, lime, gold, jade) | | | |  | | Only as small marks (icons, 2-char badges, 6 px dots), never as body text |

Every `Fg` × `Surface` pair and every `OnIntent` × `Intent` pair is contrast-tested in all six themes, from two sides:
- APCA: body text Lc ≥ 75, muted text Lc ≥ 60, subtle text and line numbers Lc ≥ 38, intents on surfaces Lc ≥ 60.
- WCAG 2: subtle, muted, accent and danger text ≥ 4.5:1 on base, card, sunken, raised and overlay, and ≥ 4:1 on a hovered
  row; body text ≥ 7:1; text on the accent ≥ 4.5:1 (Apex's `ap_theme_04` holds the same floors, Apex 0.4.4's).

APCA barely moves with how dark a dark surface is, and WCAG 2 does, so the two together hold an ink from both sides.
Subtle's APCA floor is 38, not 45: on the deep dark ramp a subtle ink at Lc 45 sits within a few points of muted, and
the three text steps collapse into one grey. At L 0.635 it clears 4.9:1 on every surface, so hints and placeholders pass
AA while reading as a step below labels.

The surfaces keep one order in every theme (`sunken < card < raised`, `base < card`; in a dark theme `hover` is the
lightest, in Light it presses in below the window), which the token test also holds.

The test lives in `crates/titanium/tests/tokens.rs`, and changing a token without passing it fails the build.

### Fonts

| Role | Face | Why |
|---|---|---|
| Text (`Body`, `Caption`, `Subhead`, labels, `Title`, `Display`) | **Public Sans** (bundled, OFL; 400 · 500 · 600 · 700) | The BO3 Mod Tools text face (Datum D-015), chosen over Barlow on product screens. Headings stay in the text face: the brand adds no heading signature (D-016). |
| Data (`Mono`, `MonoSmall`, `Overline`) | **Source Code Pro** (bundled, OFL; 400 · 500 · 600; ligatures off) | The brand's face for code, game names and values: the same advance width as Lilex, clear `0/O` and `1/l`. |

Both are bundled and registered in `titanium::init`, so text renders the same on every machine. Public Sans regular has
heavier strokes than Barlow regular; whether the weights should drop is still open in D-015.

## Component model

### Layers

```
L0  tokens       Space, Radius, Text, Surface, Fg, Intent, …                    (generated)
L1  primitives   vstack, hstack, panel, text, icon, divider, spacer, scroll      (the only layout)
L2  controls     Button, IconButton, TextField, Select, Checkbox, …              (stateless where possible)
L3  composites   Dialog, Field, Menu, CommandPalette, VirtualList, DataTable,     (own their anatomy)
                 LogView, PropertyGrid, TitleBar, StatusBar, EmptyState, …
L4  screens      in the app crate: compose L1–L3 only, no styling surface
```

Each layer may use only the layers below it. Apps get L1–L3 from `titanium::prelude` and nothing else.

### The contract every component meets

1. **Required meaning in the constructor.** Anything a component can't be correct without is a constructor argument:
   an `id`, and an accessible label wherever there's no visible text. `IconButton::new(id, Icon::Close, "Close")`
   won't compile without the label, and the label doubles as the tooltip.
2. **Tokens in, nothing else.** Options are enums: `ButtonKind::{Primary, Secondary, Ghost, Danger}`,
   `ControlSize::*`, `Intent::*`. There's no `.bg()`, `.p_4()` or `.w(px(..))`, because Titanium types don't implement
   GPUI's `Styled`.
3. **States are built in.** Hover, pressed, focus-visible, selected, checked, busy and disabled are drawn by the
   component from tokens. A screen can set a state, but it can't restyle one.
4. **Disabled explains itself.** `.disabled(reason)` requires a reason, which is shown as a tooltip and exposed to
   accessibility. There is no `.disabled(true)`.
5. **Keyboard and accessibility are part of the component.** Each component sets its AccessKit role and name, has a
   documented key map, and takes part in Tab order. A story test asserts the role and name exist.
6. **Story and snapshot.** Each component file ends with `pub fn stories() -> Stories`: the full matrix of kinds ×
   sizes × states, rendered in the gallery and snapshotted in all six themes.
7. **Performance.** Components are `RenderOnce` unless they must hold state. No allocation in render beyond cheap
   `SharedString` clones. Collections only through `VirtualList` or `DataTable`.
8. **Documented for agents.** Each public item's rustdoc has `# Use when`, `# Don't use when` and `# Example`
   sections. `cargo xtask docs` generates `docs/titanium/catalogue.md` from them, so the docs can't drift from the
   code.

### What this looks like in app code

```rust
use titanium::prelude::*;

impl Render for BuildView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let build = self.build.read(cx);
        vstack().gap(Space::S0)                          // primitives: tokens only
            .child(StepsRow::new("steps", &self.steps))  // a Blackbird composite built from Titanium
            .child(LogHeader::new("log-header")
                .counts(build.log.errors(), build.log.warnings())
                .find(&self.find))
            .child(LogView::new("log", &build.log)       // L3: virtualised, append-only
                .filter(self.filter)
                .empty(EmptyState::new("No build output yet")
                    .hint("Build output appears here as it streams.")))
    }
}

// A dialog can't be assembled wrongly: one primary verb, Cancel, Esc, busy, and an inline error slot.
Dialog::new("rename", "Rename folder")
    .width(Width::Dialog480)
    .body(Field::new("Folder name").child(TextField::new("name", &self.name).select_all_on_focus()))
    .primary(Verb::new("Rename"), cx.listener(Self::rename))   // Verb rejects "OK", "Yes", "Submit"
    .busy(self.renaming.is_running())
    .error(self.rename_error.clone())
```

### Layout rules

- **Anatomy templates own the big shapes.**
  - `AppShell` (title bar, toolbar, content, status bar).
  - `DialogShell` (header, body, footer), used by `Dialog`.
  - `SplitLayout` (sidebar | main | aside), with hairline splitters, persisted sizes, double-click to reset. This is
    for Apex; Blackbird has no docking.

  Screens fill slots; they don't rebuild the frames.
- **Spacing depends on context, not taste.**
  - Spacing inside a control belongs to the component.
  - Between related items, `S2`. Between groups, `S4`.
  - Panel padding is `S3` vertical and `S4` horizontal. Dialog side padding is `S6`.
  - Label to field is `S2`, field to field `S4` (the dialog anatomy from `blackbird-craft`).
- **No absolute positioning** except inside Titanium's overlay layer.
- **Alignment:** numbers right-aligned with tabular figures, and label columns use a `Width` token. Text that can
  outgrow its space truncates in the middle for paths (`MiddleTrim`) and at the end for prose, with the full text as a
  tooltip.
- **Reserve space** for anything that comes and goes (field errors, counts, status lines) so nothing below it jumps.
  `Field` reserves its error line, and `StatusBar` reserves its progress line.

### Composition guarantees that come from types

| Rule (from `blackbird-craft` and `CLAUDE.md`) | How Titanium enforces it |
|---|---|
| Exactly one accent button per dialog, labelled with a verb, never "OK" | `Dialog::primary(Verb, …)` takes a `Verb` and can only be called once (typestate). `Verb::new` panics in debug on a deny-list, and titanium-lint (TI-COPY-02) checks literals. |
| Destructive buttons are never the default | `ButtonKind::Danger` can't be the default action; `Dialog::destructive(Verb, …)` puts Cancel first and makes it the default. |
| Disabled explains why | `.disabled(reason)` takes `impl Into<SharedString>`. There's no boolean form. |
| Spinners only after 150 ms | `Busy` state renders through `DelayedSpinner`. There's no raw spinner. |
| Lists over 100 items are virtualised | `List::fixed(items)` debug-asserts `len() <= 100`. Anything larger must be `VirtualList`. |
| Empty, loading and error states are designed | `Async<T>` view helper: `.ready(…)`, `.empty(EmptyState)`, `.error(ErrorState)`. Its builder needs all three before it renders. |
| One entry point per action | `CommandSpec::home` names the action's single visible home. `CommandButton::new(Command::Build)` debug-asserts it's mounted only there, and a test walks the catalogue. |
| Copy: sentence case, `…`, no exclamation marks | Lint on string literals passed to Titanium labels (see rules.md). |

## Catalogue

✓ = needed by that app. "Own" = built in Titanium; "base" = GPUI's unstyled layer (`gpui-base`) with Titanium's look. Nothing wraps GPUI Kit's styled component layer any more (decision T-009). "Not built" rows are planned parts. Blackbird's pilot builds every
row with a ✓ in its column. Apex adds the rest.

### L1 primitives

| Component | Built on | Notes |
|---|---|---|
| `vstack` / `hstack` | GPUI `div` (internal) | `.gap(Space)`, `.pad(Space)`, `.pad_x/y(Space)`, `.align(Align)`, `.justify(Justify)`, `.grow()`, `.width(Width)`, `.fill()`, `.accent_edge(on)` (a 2 px accent bar just outside the left edge: the row of a list that is in force, such as a filter that is on) |
| `panel(Surface)` | div | Surface background plus optional hairline `Border` side(s) and a `Radius` |
| `text(Text, content)` | div | Colour via `Fg`. `.mono()` switches to the mono family with tabular figures. `.truncate(Trim::Middle/End)`. |
| `icon(Icon)` | Own (`IconView`: the Lucide SVGs in `gpui-kit`'s assets) | The `Icon` enum covers both apps' glyphs (Lucide subset plus custom BO3 glyphs). Size follows the surrounding text unless `ControlSize` is set. |
| `divider()` / `spacer()` / `scroll()` | div | `scroll()` uses the themed overlay scrollbar |
| `Kbd` | Own | From `Keystroke` or an action binding, so shortcuts shown always match the real binding |

### L2 controls

| Component | Built on | BB | Apex | Notes |
|---|---|---|---|---|
| `Button` | Own (`button.rs`) | ✓ | ✓ | `Primary`/`Secondary`/`Ghost`/`Danger` × `Compact`/`Default`/`Large`. Optional leading icon and trailing `Kbd`. A ghost button that shows a state takes `.intent(..)`: the status bar's amber problem count is `Ghost` + `Icon::Warning` + `Intent::Caution`, with `.accessible_name("Problems")`. |
| `IconButton` | Own (`button.rs`) | ✓ | ✓ | Label required (becomes the tooltip). 24×24 minimum hit area. |
| `SplitButton` | Own (`menu_view`, base `Popup`) | ✓ | | Build/Run: primary half plus a mode menu. While busy, the label swaps to the cancel verb. |
| `ToggleButton` | Not built (planned) | ✓ | ✓ | Steps (Compile/Light/Link), segmented filters |
| `Segmented` | Own | ✓ | ✓ | A counted group reserves at least two digits. Intent colours the number without inserting another glyph. |
| `MenuButton` | Own (`menu_view`, base `Popup`) | ✓ | ✓ | "⋯" menus, launch config |
| `MenuBar` | Own (`ChromeButton` names, `MenuView`) | ✓ | ✓ | The title bar's File/Edit/Tools/Help. One menu open at a time; pointing at another while one is open opens it; Left/Right move along the bar. The app owns `MenuBarState` so its access keys (Alt+F, F10) can open a menu. Items show their shortcut from the real binding (`MenuEntry::keys`). |
| Focus (all controls) | `focus.rs` | ✓ | ✓ | Every Titanium control that acts (Button, IconButton, ToolButton, Checkbox, Segmented, FilterChip, TreeTable) is a tab stop while enabled, shows a 1 px accent ring under keyboard focus (an always-present transparent border, so nothing moves), and answers Enter/Space (a Checkbox Space only). A Segmented is one stop whose arrows choose. |
| `TextField` | Own `TextBox` on base `InputState` | ✓ | ✓ | `.select_all_on_focus()` for rename-style fields; prefix and suffix slots. `.selectable().style(Text::…).fg(Fg::…)` is read-only text the user can select and copy, in any type style (an asset's name in its header). |
| `SuggestPopup` | Own | | ✓ | Completions hung under or beside a text box that keeps the keyboard (↑↓ choose, Tab complete, Esc close); a press completes without taking the caret. Place it with `hang(field, popup)`. |
| `TextArea` | Own `TextBox` on base `TextareaState` | ✓ | ✓ | Notes, Workshop description and changelog (with a byte-limit counter) |
| `SearchField` | Own `TextBox` on base `InputState` | ✓ | ✓ | Built-in 150 ms debounce, clear button, result-count slot ("3 of 120 lines"), Esc clears. Ctrl+F only ever focuses it. |
| `ScrubNumber` | Own (on `TextBox`) | | ✓ | Apex `ScrubNumberBox`: drag to scrub (Shift ×10, Alt ×0.1), click or a digit to type, Ctrl+↑↓ to step. Emits steps and commits; the app does the decimal arithmetic. A drag counts as one undo step |
| `Select` / `ChoiceField` | Not built / Own (`ChoiceField`) | ✓ | ✓ | Writes only on a user pick (the Apex `ChoiceBox` rule). `ChoiceField` is the asset editor's: ↑↓ pick while closed, type-ahead, the wheel never writes. Quiet in a property row it fits its value (96 px at least, truncating at the slot's width), so the chevron sits by the label; boxed (`set_boxed`) it takes the full width. Its list is at least 180 px and as wide as its longest option (to 430). |
| `Combobox` | Not built (planned) | ✓ | ✓ | Free text plus suggestions. The list never takes focus. Alt+↓/F4 opens it. |
| `RefField` | Own | | ✓ | Asset reference: suggestions from the app's `RefSource` (sync or async, newest wins, "Loading…" after 150 ms), Tab-accept rules, Esc twice to revert, F12 or Ctrl+click to go to the asset |
| `PathField` | Own | ✓ | ✓ | Text plus Browse…, validated against a predicate with the reason inline |
| `Checkbox` / `Switch` / `Radio` | Own `Checkbox`; `Switch`, `Radio` not built | ✓ | ✓ | `Switch` is for settings that apply immediately; `Checkbox` is for choices inside forms |
| `ColorSwatch` (+ picker) | Own | | ✓ | Swatch over a checkerboard; the 232 px picker has the HSV square, hue/alpha strips, original and current hex values, RGBA `ScrubNumber`s and up to eight recent colours. Choose Original to restore. Share `RecentColors` only within the same editing context. A drag counts as one undo step. `set_hex_shown` writes the hex (and a partial alpha as a percent) beside the 36 px swatch, for a row with room. |
| `TagInput` | Own | ✓ | | Workshop tags from a fixed set |
| `Tooltip` | Own surface on base `Tooltip` | ✓ | ✓ | Text only, never interactive |
| `Badge` | Own | ✓ | ✓ | `MAP`/`MOD`, `Active`. Neutral or one `Intent`. |
| `Chip` / `FilterChip` | Own | ✓ | ✓ | "● 2 errors" toggles a filter. Apex facets with "+N" overflow. |
| `StatusPill` | Own | ✓ | | "● Game running · Close" |
| `Progress` | Own (`ProgressLine`) | ✓ | ✓ | `Line` (2 px, under the status bar) and `Bar`. Indeterminate until a percentage is known. |
| `DelayedSpinner` | Own | ✓ | ✓ | Appears after 150 ms. The only spinner. |
| `Thumbnail` | Own (GPUI `img`) | ✓ | ✓ | Fixed aspect, checkerboard for alpha, decoded off-thread, cached by path and stamp |

### L3 composites

| Component | Built on | BB | Apex | Notes |
|---|---|---|---|---|
| `AppShell` | Own | ✓ | ✓ | Title bar / command bar / card / status bar slots. Mica with a tint fallback. |
| `TitleBar` | Own (caption buttons, drag, window options) | ✓ | ✓ | App mark, menu bar, drag region, tool slots, drop target, caption buttons in a reserved 138 px column |
| `MenuBar` / `Menu` / `ContextMenu` | Own `MenuView` on base `Popup` | ✓ | ✓ | Items come from `CommandSpec`, so labels, shortcuts and enablement match the palette. Checkable and radio items. A right-click menu gets its keyboard trigger (Shift+F10, the Menu key) from `MenuKeys::menu_keys`, which right-clicks the element at a `MenuPoint`; the tree, tabs, note rows and lanes and `ToolButton` have it. A menu or submenu never runs off the window: one taller than its room scrolls (the wheel, its scroll bar, and the arrow keys, which keep the highlighted line in view). Under the menu bar or a drop-down button the room is what is below it; a right-click menu or a submenu gets the window's height and moves up to fit. The wheel over a menu stays with the menu, and scrolling a menu closes its open submenu. A menu that fits keeps its natural width and height. |
| `CommandPalette` | Own (`palette.rs`, on the dialog layer) | ✓ | ✓ | Scoring: exact, prefix, word start, substring, in order. Recents. Only runnable commands are listed. Footer hints. Optional glyph column (`PaletteItem::glyph`, tinted by `glyph_kind`). |
| `Dialog` / `DialogShell` | Own dialog layer (a base `Root` plugin) on base `Dialog` | ✓ | ✓ | Header (Title, optional subtitle), body, footer (inline status on the left, buttons on the right). Typestate primary. Busy locks inputs, and failure keeps it open. `overlay::top_dialog` returns the top of the stack as a `DialogId`. Read it right after `open_dialog`, then close your own dialog only while it is still the top: `if top_dialog(window, cx) == Some(mine) { close_dialog(window, cx) }`. |
| `MessageDialog` / `Confirm` | Dialog | ✓ | ✓ | The one shared message and confirm. `Confirm` is only for unrecoverable data loss. |
| `Field` | Own | ✓ | ✓ | Label above, `S2`, control, reserved error line. Validation runs on blur, then live once shown. |
| `FormSection` | Own | ✓ | ✓ | Heading plus fields at `S4` |
| `EmptyState` | Own | ✓ | ✓ | 96 px mark, Display title, one-line message, at most one action |
| `ErrorState` | Own | ✓ | ✓ | Plain sentence, the fix as one action, details collapsed and copyable |
| `Toast` / `Banner` | Own `Banner`; `Toast` not built | ✓ | ✓ | Optional action plus dismiss. Focus keeps it open. A live region for screen readers. |
| `Popover` | base `Popover`, own surface (`flyout::panel`) | ✓ | ✓ | Pickers (project, run map) |
| `VirtualList` | GPUI `uniform_list` | ✓ | ✓ | Fixed row height from `ControlSize`. Keyboard selection. Type-ahead. |
| `GroupedList` | VirtualList | ✓ | ✓ | Collapsible headers (project picker groups). Searching expands every group. |
| `LogView` | Own on `uniform_list` | ✓ | | Append-only `LogStore`: colour runs, error/warn flags, filter index, find with match ranges, follow-tail only while pinned to the bottom, line numbers |
| `Checklist` | VirtualList | ✓ | ✓ | Preflight and Setup Doctor rows: status glyph, title, detail, one action |
| `DropZone` | Own | ✓ | ✓ | Export2Rust queue, pin an exe on the title bar |
| `ItemDrag` / `ItemDrop` | Own | | | An in-app drag of a list item (`ListRow::drag`, `item_drag` on a tile) carrying a mime and its text; `ItemDrop` takes the mimes it accepts (Lidar's browsers onto its views) |
| `StatusBar` | Own | ✓ | ✓ | Left: outcome glyph plus the live status line. Right: last-result summary. A reserved 2 px progress line on top. Trailing `StatusField`s after the right-hand text: each its own element `status-field-<id>` with a name and a value Chase and screen readers read separately. |
| `DataGrid` | Own, on GPUI `uniform_list` | ✓ | ✓ | A fixed first column, virtual rows and virtual columns, selected rows, cell names and change/problem marks. Cells draw a resting display and swap in an editor on focus (the Apex `CellDisplay` model). Call `.editing(Some((row, column)))` when the cell contains a live editor. It fills the cell and handles clicks without activating the row. Not built yet: sorting and column resizing (Kit's DataTable had them; nothing used them). The `table/assets-125k` story holds it to a full asset index. |
| `Tree` | Own (`TreeTable`) | ✓ | ✓ | Blackbird project tree (as `DataTable` tree mode), Apex Explorer, Create local copy. A `TreeNode` can be `italic` (a thing that isn't yours: Apex's stock assets) and carry a `tag` badge after its title ("overrides stock"). A top-level group header sits on a faint plate in a hairline rim (none under a contrast theme), so a group reads apart from its items. |
| `PropertyGrid` / `PropertyRow` | Own on VirtualList | | ✓ | `PropertyRow`: state bar · label · editor · old value struck through (`changed_color`: a 12 px chip of the old colour and its hex) · problem/disabled mark · ↶ undo · ↑ parent · an optional right-click menu (`menu`), which leaves the editor its own. Editors by `FieldKind`. Rows pooled per kind. |
| `SectionCard` / `CardRow` / `FieldGroup` / `FlagGrid` / `FlagCell` | Own (`props::card`) | | ✓ | Framed micro-chamfered inspector sub-cards (`inset()` for sibling LOD cards in a `CardRow`), plus multi-column aligned toggle grids (`FlagGrid` + `FlagCell` with switches, tooltips, selection, changed/problem indicators and undo).. Each `FlagCell` is a faint plate in a hairline rim; one that is on (the asset's own, enabled, no other state) takes a breath of the accent. `FieldGroup` joins one property's related values (a vector, a base value and its multipliers) in one recessed capsule: a quiet caption beside each editor, hairlines between the parts, 30 px tall for a 32 px row. |
| `SectionSlice` / `SectionEdge` | Own (`props::card`) | | ✓ | One row of a boxed section in a virtualised form (`FlowList`): each list row wrapped in a slice draws its part of one framed plate (`Solo` the whole box, `Head` the rounded top with the divider under it, `Body` the side rims, `Tail` the rounded foot), so a section reads as a `SectionCard` while only the rows in view are built. Capped at `PropertyRow::MEASURE`; body rows 4 px inside the rim; boxes 12 px apart. Give the head `SectionHeading::boxed` (a 40 px card header bar). `SectionSlice::chrome_height` is what a slice adds to its row, for height hints (T-029). |
| `LineListEditor` / `RecordTable` / `KeyMatrix` | Own | | ✓ | Apex's structured editors. `LineListEditor`: lines or titled pairs, an Add field, ✕ on press, grows then scrolls |
| `DocTabs` | Own (`TabStrip`) | | ✓ | Sliding run that always shows the selected tab, "‹ 2 · 3 ›" overflow, MRU Ctrl+Tab. A `Tab` can be `stock` (a shipped, read-only asset: italic title, styled apart from a preview tab). |
| `OverflowToolbar` | Own | | ✓ | A toolbar row that measures its buttons and folds the ones that do not fit behind a `»` button (Qt's toolbar extension). `.item(button, MenuEntry)` pairs each button with the menu line that stands for it (label, `.icon(..)`, check state, disabled reason); `.separator()` is a divider. The folded lines open as a menu from the `»` tool button, a tab stop (Enter or Space opens it, arrows walk it). A button not measured yet is drawn once, clipped, so the widths exist before the row decides. |
| `SplitLayout` | Not built (`VerticalSplit` covers it) | ✓ | ✓ | Hairline gutters, persisted, double-click resets. Blackbird uses one vertical split (top area / log). Apex uses sidebar, main and aside. |
| `VerticalSplit` seam | base resizable, own handle (`resize_handle.rs`) | ✓ | ✓ | `.seam(h)` puts the seam back (a restored layout; acts when the value changes), `.on_change(h)` reports it as it moves, `.track(&SeamHandle)` lets the app read it when saving, `.range(min, max)` bounds the top pane. |
| `Dock` (`titanium::dock`) | base `DockArea` + Titanium skin | | ✓ | Windows the user arranges, on gpui-base's `DockArea`: base owns the layout (splits and tab groups per region, stable ids, serde), dragging a tab onto another tab (before it), into a group's middle (joins it) or onto its side (splits it), resizing, zoom and saving. Titanium draws each group as a `TabStrip` over its pane, dividers as its resize handle, and a drop as the accent placeholder. It adds floating windows (a tab let go outside the dock, or Float on its menu, opens a tool window holding its own small area; Dock puts it back) and homes (`Dock::show` puts a closed pane back in its group, else beside a pane it shared one with, else its region; one closed while floating floats again). A pane implements base's `Panel` and `Pane` (its `Tab`) and is handed over as `pane(entity)`. `Dock::dump`/`load` save the area, the floating windows and the homes (`DockSnapshot`). Menus move panes with `dock_with` (as a tab of another), `dock_beside` (a group of its own beside another), `dock_to_edge` (along a side of the centre), `float`/`float_rect`, `dock` and `close`. Lock Window Positions is `Dock::set_locked` (the main area and every floating window; a locked group offers no Float or Dock). `Dock::with_options(DockOptions { holes, float_size, float_min, float_wrap, float_opened })`: a dock in a hole window paints nothing behind a pane whose `Pane::holed` is true (a 3D viewport) and floats into hole windows; `float_opened` hands each floating window to the app (to own it), `float_wrap` wraps its content (the app's key scope). `TabStrip::on_drop` still makes a plain strip drag and accept `TabDrag`s. |
| `Viewport` | Own (patched GPUI) | | ✓ | Draws a shared D3D11 texture. Renders on demand. Orbit, pan and zoom inputs are forwarded. |
| `Timeline` | Own canvas | | ✓ | Notetrack lanes, ruler, clustered ticks |
| `MarkdownText` | Not built (planned) | ✓ | ✓ | Release notes, BBCode preview (through a converter) |

## Blackbird, composed

**Arrangement: the familiar layout.** Blackbird's main window follows the official launcher's arrangement
(`TreyarchGames/ModLauncher`, `mlMainWindow.cpp`), so modders' muscle memory carries over:
- an always-visible project tree on the left
- the steps column to its right
- the log full width underneath, in a vertical splitter
- a toolbar with New, Publish and the tools

Blackbird keeps two departures, because each removes friction the official launcher has:
- **Run is its own button** (F5), not a "Run" step checkbox.
- **Build is a split button.** Its menu picks Build, Build & run, or Build & run ignoring errors, which replaces the
  official Run and Ignore Errors checkboxes.

The placement rule behind this is in CLAUDE.md.

The screens map onto Titanium like this. The original published mockups cover five themes.

| Region | Composition |
|---|---|
| Title bar | `TitleBar` with `MenuBar` (File, Edit, Tools, Help), `Chip` for updates and Setup Doctor, and the `DropZone` overlay "Drop to pin this program to the title bar" |
| Toolbar | Ghost `Button`s: New…, Publish… · divider · Asset Editor, Radiant, Export2Rust, pinned tools, and a pin `IconButton`. This is the official toolbar without its duplicate Build. |
| Project tree | `DataTable` in tree mode (`Tree` rows plus columns). Columns: Project (code name in mono, display name muted, ★ for favourites), Workshop (`Badge`), Last build (outcome dot plus text). Groups Maps and Mods. Each mod expands to its zone files as `Checkbox` rows (the official launcher's model, and the "Zones 2 of 4" menu's job). A `SearchField` and filter `MenuButton` sit above it, and Ctrl+P focuses the search. Right-click gives the project menu: Run, Open in Radiant, Edit zone file, Open folder, Duplicate…, Delete, Clean XPaks, plus Blackbird's Workshop, Copy and Open submenus. |
| Steps column | Fixed width, `Surface::Card`. "Build preset" `MenuButton`. Step rows: `Checkbox` + `Segmented` (Compile Ents/Full, Light Low/Medium/High, Link). Spacer. Launch config `MenuButton` ("Dev · Offline"; "Launch config…" opens the dvar grid and run options). Then one row: Run `Button` (F5; mods get a `SplitButton` with the map picker) and Build `SplitButton` in `Primary`, whose menu sets the build mode. A reserved validation line sits above the buttons. |
| Log | `LogHeader` (two `FilterChip`s, a match count, a `SearchField` with `Width::FieldMedium`, "Save log…" ghost `Button`, "⋯" menu with copy and clear) over a `LogView` on `Surface::Sunken`. A hairline `Splitter` above it is persisted, and a double-click resets it. |
| Status bar | `Progress::Line`, `StatusPill` (game running), outcome glyph plus status text, right-aligned last-build summary in `Fg::Muted` |
| Empty states | `EmptyState` × 4 (Black Ops III folder needed, Finding projects, Choose a project, No maps or mods yet) |
| Dialogs | All on `Dialog` at `Dialog480` or `Dialog560`. Publish is a two-column `Dialog` (`Width::Wide`, the only exception, listed in rules.md). |

## Lints

`crates/titanium-lint` holds the lints both apps share, so Blackbird and Apex can't drift apart. It does two jobs:
- **`gen-clippy`** writes every tier's clippy.toml from one source: the kit's `clippy/base.toml` plus one file per
  tier in `clippy/tiers/`, then the app's own additions. For the app tier it reads the pinned GPUI's sources (found
  through `cargo metadata`) and lists every `gpui::Styled` and `StyledExt` method, about 3,200 of them, because
  clippy takes no globs. Each entry's reason names the token or component to use instead.
- **`lint`** runs the syn rules clippy can't express. It prints `path:line RULE-ID message → fix`, or JSON with
  `--json`.

The tool is a workspace of its own (the kit's root Cargo.toml excludes it), so it builds in seconds without GPUI. The
tier sources are compiled into the binary, so an app gets the rules of the kit revision it runs.

### Calling it from an app

1. Put a `titanium-lint.toml` beside the app's root Cargo.toml. It sets `{io}` (the crate that does the IO, used in
   the reasons), lists each clippy.toml with its tier, and adds the app's proper nouns and services crate:

   ```toml
   [vars]
   io = "bb-services"

   [[clippy.file]]
   path = "clippy.toml"          # the app tier: the crate with the screens
   tier = "app"
   crate = "blackbird"           # defaults to the folder the file is in

   [[clippy.file]]
   path = "crates/bb-core/clippy.toml"
   tier = "core"

   # An app's own entries. A path the kit already bans gets the app's reason.
   [[clippy.tier.app.methods]]
   note = "IO and blocking. The UI crate never touches the disk, processes or the network."
   ban = [{ path = "gpui::BackgroundExecutor::spawn", reason = "use guard::GuardedSpawn::guarded_spawn (BB-BOOT-04)" }]

   [lint]
   proper-nouns = ["Black Ops III", "Workshop", "Radiant"]   # TI-COPY-01 keeps their capitals
   services = ["bb_services"]                                 # TI-REN-01: no calls into it from render

   [[lint.escape]]                                            # TI-ARCH-03: may allow the API it wraps
   path = "crates/blackbird/src/guard.rs"
   reason = "GuardedSpawn is the one place plain background spawning is wrapped"
   exclude = ["vendor"]
   ```

2. Run the tool against the kit revision the app pins. Either install it once per bump:

   ```
   cargo install --locked --git https://github.com/Blakintosh/titanium-kit --rev <rev> titanium-lint
   ```

   or depend on the crate from the app's xtask, at the same `rev` as `titanium`, and forward to it:
   `titanium-lint = { git = "https://github.com/Blakintosh/titanium-kit", rev = "<rev>" }`, then
   `titanium_lint::run(args)` for `cargo xtask lint` and `cargo xtask gen-clippy`. While working on the kit beside
   the app, run the local one: `cargo run --release --manifest-path ../../titanium-kit/crates/titanium-lint/Cargo.toml -- --root . lint`.

3. The commands, from anywhere in the app's workspace (or with `--root <folder>`):

   ```
   titanium-lint lint                    # every member crate's src/ and build.rs
   titanium-lint lint path/to/file.rs    # just these files: the editor hook, about 40 ms per file
   titanium-lint lint --json             # {"version", "files", "findings": [{path, line, rule, message, fix}]}
   titanium-lint explain TI-REN-02       # what a rule wants, with a broken and a fixed example
   titanium-lint gen-clippy              # rewrite every clippy.toml; rerun on every GPUI bump
   titanium-lint gen-clippy --check      # CI: fail if a clippy.toml is stale
   titanium-lint selftest                # every rule trips its broken fixture and passes its fixed one
   ```

   Exit codes: 0 clean, 1 findings (or stale files), 2 the tool failed.

Clippy uses the nearest clippy.toml, so a crate that has none of its own uses the defaults; list every crate. To try a
generated app tier without replacing the app's file, write it elsewhere (`gen-clippy --out <folder>`) and run
`CLIPPY_CONF_DIR=<folder> cargo clippy -p <app> --no-deps`. Without `--no-deps`, the app's path dependencies get the
app tier too.

### Tiers

| Tier | For | Adds to base |
|---|---|---|
| `app` | The crate with the screens | GPUI element constructors, colour and length functions, every `Styled`/`StyledExt` method, `std::fs`, processes, sleeps, the clock, unguarded background spawns; `Div`, colour, `Pixels` and lock types |
| `core` | Pure crates | `std::fs`, processes, threads, the environment, the clock |
| `platform` | Effects crates | `std::thread::sleep` |
| `design-system` | `titanium`, `titanium-story` | Sleeps, processes and file writes (GPUI styling is allowed: this is where it belongs) |
| `base` | xtask, `chase`, this tool | Nothing: the base settings only |

### Rules

| ID | Checks |
|---|---|
| TI-COPY-01 | Literals passed to label APIs (associated functions of label types such as `Button`, `EmptyState`, `Verb`, and methods such as `.label`, `.tooltip`, `.hint`, `.title`) use sentence case. Proper nouns, acronyms, key names and quoted names keep their capitals. |
| TI-COPY-02 | No `...` (use `…`), no closing `!`, no "Oops", no OK/Yes/No/Submit/Confirm/Done on buttons and verbs |
| TI-REN-01 | No locks, `std::fs`, processes, `block_on`, blocking waits or services-crate calls inside `fn render` |
| TI-REN-02 | No `notify()` inside `fn render`, and no entity `update` whose result is thrown away (an update that returns the element, rendering through another entity, is fine) |
| TI-REN-03 | No `.sort*`, collecting into a `Vec`, or `format!` in iterator closures inside `fn render` |
| TI-ARCH-03 | An `#[allow]`/`#[expect]` of a denied lint has a reason (`reason = "…"` or `// allow: …`); `clippy::disallowed_*` is allowed only in titanium, chase and winx, in build scripts, and in the files listed under `[[lint.escape]]` (the app's one wrapper around an API, each with a reason); a stopgap names where it's tracked (an issue, a URL, a `.md` file or "tracked in …") |
| TI-DOC-01 | Every public Titanium component has `# Use when`, `# Don't use when` and `# Example` in its rustdoc, and appears in a `stories()` |

The render rules check only code that runs during the frame: the body of `fn render`, and closures handed to iterator
adapters or to builders that call them at once (`when`, `map_or_else`). Handlers and tasks run later and are skipped.
Test code (`#[cfg(test)]`, `#[test]`) is skipped too.

To accept one finding, write `// allow(<RULE-ID>): <why>` on its line or in the comment just above it. TI-ARCH-03
reports an allow without a reason, so silenced findings stay visible.

Each rule has `fixtures/<RULE-ID>/bad.rs`, which must trip it, and `good.rs`, which must come back clean.
`cargo test` and `titanium-lint selftest` check both, and `explain` prints them. A new rule comes with both files.

The kit lints itself the same way: titanium-lint.toml at the root lists its clippy files.

## Changing the system

- **New component or variant:** add it to Titanium with its story, snapshot and rustdoc sections. Then use it. If
  something is needed once, in one screen, it is still a Titanium component; it just lives in
  `titanium::app_specific::<app>`, so the rules still apply.
- **New token:** add it to the JSON with values for all six themes. Contrast tests must pass. A new hue needs a new
  meaning written into the Identity table first.
- **Breaking change:** bump Titanium's minor version and update both apps in the same change.
