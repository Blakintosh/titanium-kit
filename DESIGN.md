# Titanium

Titanium is the design system of the Rust/GPUI apps (Apex, Blackbird, Lidar): a kit of components over GPUI, six
OKLCH themes (graphite, slate, midnight, treyarch, treyarch-light, light), and the lints that hold an app to them. Its look is a dense Windows
tool: a Mica window, framed panes with 6 px gutters and hairline joins, one accent (aqua; orange in Treyarch), Public Sans for
text and Source Code Pro for data.

This file is the index and the rules that apply to every line of UI. The long form is [docs/titanium.md](docs/titanium.md)
(identity, component contract, catalogue, lints) and [docs/kit-notes.md](docs/kit-notes.md) (what GPUI does that costs
time). The tables in the generated block below come from the code and are checked by `titanium-lint doc-check`, so
they are the truth when prose disagrees.

## Rules that apply to every line of UI

1. **Use a component before you build an element.** If the closed list below has it, use it. A hand-rolled copy drifts
   from the focus, hover, disabled and busy states the component already draws.
2. **Tokens only.** Every length is `Space`, `ControlSize`, `Width` or `Radius`; every colour is a `Surface`, `Fg`,
   `Border` or `Intent` role; every type style is `Text`. Never `px()`, `rems()`, `rgb()`, `hsla()` or a number that
   stands for one. The app tier of clippy bans them (`titanium-lint gen-clippy`).
3. **No GPUI styling in a screen.** Titanium types do not implement `Styled`, and the app tier bans every `Styled` and
   `StyledExt` method on a plain element (`.p_4()`, `.gap_2()`, `.bg()`, `.text_color()`, `.rounded_md()`). Layout is
   `vstack`, `hstack`, `panel`, `text`, `divider`, `spacer`, `scroll` with token setters.
4. **Roles by meaning, not by look.** `Fg::Muted` for secondary text, `Intent::Danger` for errors and destruction,
   `Kind::A..F` for small family marks, glyphs and two-character codes. Colour never carries meaning alone: status and errors also carry a word or
   a shape.
5. **Every theme.** Check each change in graphite, slate, midnight, treyarch, treyarch-light and light. A role pair that fails its APCA floor
   (body Lc 75, muted 60, subtle 38, intents 60) fails `cargo test -p titanium`. The guide also specifies WCAG floors by surface.
6. **Meaning is a constructor argument.** An `id`, and an accessible label wherever there is no visible text
   (`IconButton::new(id, Icon::Close, "Close")`). A disabled control gives its reason (`.disabled(reason)`), shown as a
   tooltip where needed and exposed to accessibility. There is no `.disabled(true)`.
7. **Keyboard and focus are part of the control.** Every control that acts is a tab stop while enabled, shows the
   1 px accent ring under keyboard focus (an always-present transparent border, so nothing moves), and answers
   Enter and Space. Hit areas are 24 × 24 minimum. Dialogs move focus in and return it.
8. **Sentence case and calm words.** Labels, titles, hints and tooltips are sentences. One ellipsis character `…`,
   never `...`. No "Oops", no closing `!`. A button names its action; `Verb` blocks OK, Yes, No, Submit, Confirm,
   Done.
9. **Motion is the tokens.** The shared entrance is `motion::OPEN` (160 ms, strong ease-out, 6 px rise). Nothing
   bounces, overshoots or animates layout. Windows "Animation effects" off turns motion off (`motion::sync`).
10. **A control keeps its box.** Hover, focus, pending, failed and done never move or resize a control; messages go in
    space reserved beforehand. A write cannot fire twice, and input survives a failure.
11. **Render is for drawing.** No locks, IO, sleeps or `block_on` in `fn render` (TI-REN-01), no `cx.notify()` or
    discarded entity updates in it (TI-REN-02), no sorting, `Vec` collecting or `format!` in its iterator closures
    (TI-REN-03). Long lists are `VirtualList` or `DataTable`, never a `Vec` of children.
12. **An escape hatch needs a reason.** `// allow(TI-…): <why>` or `#[allow(…, reason = "…")]`, never bare. A
    `clippy::disallowed_*` allow belongs only in titanium, chase and winx. A stopgap says where its real fix is tracked
    (TI-ARCH-03). `check.sh` prints each app's counts; they go down, not up.

## The component set is closed

Everything that exists is a public struct that renders in the `titanium` crate, listed in the generated block below. A
component's variants are the enum it takes; the generated block lists every public enum with its complete variants.
**An unlisted component, variant, size or option is a bug, not an option.** If a screen needs one, add it to the kit
with its rustdoc (`# Use when`, `# Don't use when`, `# Example`), a story and a row in
[docs/decisions.md](docs/decisions.md), then use it. Lidar's D-120 says the same of gaps: a gap is fixed in the kit,
never worked around in the app.

A component's closed variant list is its enum's row in the generated block. Adding a variant changes the enum, so
`titanium-lint doc-check` fails until `titanium-lint design-md` rewrites the block in the same commit; the diff of this
file is where a new variant gets noticed and justified. `titanium-lint lint` (TI-DOC-01) fails a component without its
rustdoc sections and a story.

## Generated from the code

<!-- generated by `titanium-lint design-md`: do not edit between the markers -->

### Scales

From `crates/titanium/src/tokens.rs`. Only these values exist; a screen names a token, never a number.

- **ControlSize** (px): `Compact` 24, `Default` 28, `Large` 32
- **Radius** (px): `Xs` 3, `Sm` 4, `Md` 6, `Lg` 8, `Xl` 0, `Full` 9999
- **Space** (px): `S0` 0, `S0_5` 2, `S1` 4, `S1_5` 6, `S2` 8, `S2_5` 10, `S3` 12, `S4` 16, `S5` 20, `S6` 24, `S8` 32, `S10` 40
- **Text** (size/line height, px): `Micro` 11/14, `Caption` 12/16, `Body` 13/18, `BodyStrong` 13/18, `Subhead` 15/20, `SectionHeading` 15/20, `Overline` 11/14, `Title` 18/24, `Display` 22/28, `Mono` 13/18, `MonoSmall` 12/16
- **Width** (px): `FieldShort` 160, `FieldMedium` 260, `Picker380` 380, `Picker430` 430, `Dialog430` 430, `Dialog480` 480, `Dialog560` 560, `Wide` 960, `StepsColumn` 300, `IconSlot` 28, `Aside` 320, `Sidebar` 300, `Column72` 72, `Column96` 96, `Column56` 56, `Column128` 128, `Column120` 120, `SectionRail` 212

### Components (122): the closed list

Every public struct that renders. If a screen needs one that isn't here, it is added to the kit (rustdoc with `# Use when`, `# Don't use when` and `# Example`, and a story), never built in the app.

- `button`: `Button`, `IconButton`
- `chips`: `ChipSearchField`
- `column_header`: `ColumnHeader`
- `controls`: `Badge`, `Checkbox`, `Dot`, `EmptyState`, `FilterChip`, `Kbd`, `ProgressLine`, `Radio`, `Segmented`, `StatusPill`
- `dialog`: `Field`
- `field`: `SearchField`, `TextField`
- `flow_list`: `FlowList`
- `flyout`: `FlyoutButton`
- `grid`: `DataGrid`
- `hscroll`: `HScrollBar`
- `key_capture`: `KeyCapture`
- `list`: `VirtualList`
- `lists`: `Banner`, `CheckRow`, `Glyph`, `ItemDrop`, `ListRow`
- `loader_canvas`: `LoaderCanvas`
- `logview`: `LogView`
- `media`: `DropZone`, `TextArea`, `Thumbnail`
- `menu`: `MenuBar`, `MenuButton`, `SplitButton`
- `mouse_capture`: `MouseCapture`
- `note_picker`: `NotePicker`
- `note_strip`: `NoteStrip`
- `notes`: `DockBody`, `NoteLanes`, `NoteRowFrame`, `NoteTableHeader`, `RowSplitter`, `ScrollBand`
- `overflow_toolbar`: `OverflowToolbar`
- `picklist`: `PickList`
- `plot`: `Plot`
- `preview_parts`: `ActiveSpacer`, `ChannelPills`, `CheckerImage`, `CornerGrip`, `HoldButton`, `HoldScope`, `ImageTile`, `ImageTiles`, `KeepRoom`, `SprayOverlay`
- `primitives`: `Divider`, `KeyScope`, `Label`, `Measured`, `Spacer`, `Stack`, `VerticalDivider`
- `props::card`: `CardRow`, `FieldGroup`, `FlagCell`, `FlagGrid`, `SectionCard`, `SectionSlice`
- `props::choice`: `ChoiceField`
- `props::chooser`: `ColorChooser`
- `props::color`: `ColorSwatch`
- `props::completer`: `Completer`
- `props::line_list`: `LineListEditor`
- `props::line_summary`: `LineSummary`
- `props::matrix`: `KeyMatrix`
- `props::path`: `PathField`
- `props::record_table`: `RecordTable`
- `props::reference`: `RefField`
- `props::row`: `PropertyRow`
- `props::scrub`: `ScrubNumber`
- `props::section`: `CollapsibleHeader`, `FormSubheading`, `RailItem`, `SectionHeading`
- `props::slots`: `SlotList`
- `props::suggest`: `SuggestField`
- `reorder`: `ReorderRow`
- `shell`: `BannerHost`, `Card`, `HoldRegion`, `Popup`, `SidebarFoot`, `StatusBar`, `TitleBar`, `Toolbar`, `VerticalSplit`
- `slider`: `Slider`, `SliderMarks`
- `spinbox`: `SpinBox`
- `splitter`: `CollapsedPane`, `SizedPane`, `Splitter`
- `suggest_popup`: `SuggestPopup`
- `tabs`: `TabStrip`
- `thumb_tile`: `ThumbTile`
- `titlebar_parts`: `DropOverlay`, `SearchTrigger`, `ToolButton`, `UpdateChip`
- `tool_window`: `ToolShell`
- `tree`: `TreeTable`
- `viewport_ui`: `OverlayChip`, `OverlayGroup`, `OverlayStatus`, `OverlayText`, `ViewportFrame`
- `workspace`: `Column`, `TopRow`, `WorkArea`

### Variants (72 public enums): the closed lists

The complete unions from the code. An unlisted variant, size or option is a bug, not an option.

| Enum | Module | Variants | Meaning |
|---|---|---|---|
| `Align` | `primitives` | `Start`, `Center`, `End`, `Stretch` |  |
| `AreaHeight` | `media` | `Short`, `Tall` | How tall a `TextArea` is. |
| `Border` | `theme` | `Default`, `Strong` |  |
| `Borders` | `shell` | `All`, `TopBottom`, `Sides`, `None` | Which edges of a [`Card`] draw its border. |
| `Browse` | `props::path` | `Ready`, `Disabled` | The Browse button's state. |
| `ButtonKind` | `button` | `Primary`, `Secondary`, `Ghost`, `Danger`, `Link` | The kinds. A dialog has exactly one `Primary`. `Link` is for names that open something (asset names: mono). |
| `Cell` | `tree` | `Empty`, `Text`, `Badge`, `Status` | One cell after the first column. |
| `CheckStatus` | `lists` | `Passed`, `Missing`, `Optional`, `Warning`, `Unknown` | What a check found (Setup Doctor, First Run). |
| `ChipEvent` | `chips` | `Remove`, `Clear`, `FocusOut` | What the user did in the field besides typing (typing arrives as the [`TextInput`]'s own events). |
| `Choice` | `message` | `Primary`, `Secondary` | What the user chose. Closing (Esc, Cancel, Close) never calls back. |
| `ChoiceEvent` | `props::choice` | `Pick` | The user picked an option (by index). Only the user's actions emit it: a key, a click in the list, type-ahead. |
| `ChooserEvent` | `props::chooser` | `Change`, `SaveCustom` | What a [`ColorChooser`] tells the app. |
| `ChooserSlider` | `props::chooser` | `Hue`, `Saturation`, `Luminance`, `Alpha` | A slider of the chooser in HSL slider mode. |
| `ColorEvent` | `props::color` | `Change` | The user moved the colour. `continuous` is true for the square, the strips and their arrow keys (a drag, or a run |
| `CompleterEvent` | `props::completer` | `Picked` | What a [`Completer`] tells the app. The input's own events still reach the app as before. |
| `ControlSize` | `tokens` | `Compact`, `Default`, `Large` | Control heights. The hit area is never below 24 × 24. |
| `DockEvent` | `dock::mod` | `Changed` | What the dock reports: save the layout ([`Dock::dump`]) on `Changed`, debounced. |
| `Edge` | `splitter` | `Leading`, `Trailing` | Which pane the handle sizes. |
| `Fg` | `theme` | `Default`, `Muted`, `Subtle`, `OnIntent` | Text colours. |
| `HslEvent` | `props::chooser` | `Slider`, `AlphaSpin` | What a [`ColorChooser`] in HSL slider mode ([`ColorChooser::set_hsl_mode`]) tells the app besides [`ChooserEvent`]. The chooser's colour does not |
| `Icon` | `icon` | `Build`, `Check`, `ChevronDown`, `ChevronUp`, `ChevronRight`, `ChevronsRight`, `Close`, `Folder`, `Logo`, `Link`, `Upload`, `Star`, `Filter`, `Sun`, `Error`, `Info`, `Minus`, `Square`, `More`, `Play`, `Plus`, `Search`, `Warning`, `Download`, `CircleCheck`, `CircleDashed`, `AppWindow`, `Undo`, `Redo`, `ArrowUp`, `ArrowDown`, `ArrowLeft`, `ArrowRight`, `Ban`, `Pause`, `StepBack`, `StepForward`, `Lock`, `Unlock`, `Maximize`, `Restore`, `PopOut`, `EyeOff`, `Material`, `Dot`, `PanelOpen`, `Save`, `Copy`, `Cut`, `Paste`, `Weapon`, `Model`, `Layers`, `Image`, `Anim`, `Fx`, `Sound`, `Gdt`, `Property`, `Action`, `Command`, `File`, `Settings`, `History`, `Eye`, `Pin`, `Refresh`, `Character`, `Vehicle`, `Tag`, `Attachment`, `Camo`, `Barrier`, `Compare`, `Pencil`, `Projectile`, `Grenade`, `Gas`, `Melee`, `Turret`, `DualWield`, `Cybercom`, `AttachmentUnique`, `Killstreak`, `ModelAlias`, `Door`, `Glass`, `Destructible`, `Container`, `Physics`, `ScriptBundle`, `Light`, `Fog`, `LensFlare`, `PostFx`, `SAnim`, `Camera`, `Beam`, `Laser`, `Tracer`, `Dialog`, `Rumble`, `Shellshock`, `AiType`, `MapGrid`, `Objective`, `Medal`, `Emblem` |  |
| `Intent` | `theme` | `Accent`, `Caution`, `Danger`, `Positive` | The coloured meanings. One hue, one meaning. |
| `ItemEditor` | `props::line_list` | `Text`, `Reference`, `Suggest` | How one column of items is edited. |
| `Justify` | `primitives` | `Start`, `Center`, `End`, `Between` |  |
| `KeyCaptureEvent` | `key_capture` | `Captured`, `Cleared` | What a [`KeyCapture`] tells the app. It never changes its own value: the app checks the shortcut and calls [`KeyCapture::set_value`]. |
| `Kind` | `theme` | `A`, `B`, `C`, `D`, `E`, `F` | Six category hues, for telling an app's kinds of thing apart (Apex's asset families). Drawn only as small marks |
| `LanesPointer` | `notes` | `Down`, `Move`, `Up`, `Context` | Pointer input on the lanes, in their own coordinates. |
| `LineListEvent` | `props::line_list` | `Change` | The list changed: an item was edited, added or removed. Each is one edit; the whole list comes with it. |
| `LineSummaryEvent` | `props::line_summary` | `Opened`, `Closed` | The popup opened or closed. |
| `ListHeight` | `list` | `Fill`, `Short`, `Medium`, `Tall` | How tall a list inside a dialog is. Lists in panels fill their parent instead. |
| `LoaderMotif` | `loader_canvas` | `Constellation`, `Texels` | What a [`LoaderCanvas`] draws. |
| `LogTone` | `logview` | `Danger`, `Positive`, `Caution`, `Blue`, `Accent`, `Magenta`, `Bright` | The log colours BO3 output uses (`^1`–`^7`), mapped onto the theme's roles. |
| `MarkArt` | `mark` | `Png`, `Svg` | The art of the mark for one theme (`set_app_mark_themed`). |
| `MarkSize` | `mark` | `Small`, `Large` | Where a mark is drawn, which picks the PNG drawn there. |
| `MatchMode` | `props::completer` | `Prefix`, `Contains` | How typed text is compared with a name. |
| `MatrixCellState` | `props::matrix` | `Value`, `Changed`, `Problem`, `None` | What a square holds. |
| `MenuEntry` | `menu` | `Item`, `Separator`, `Header`, `Submenu`, `Element` | One line in a menu. |
| `MenuPoint` | `menu` | `FromLeft`, `FromRight` | Where the keyboard opens an element's right-click menu: this far in from its left or right edge, at mid-height. |
| `MouseButtonKind` | `mouse_capture` | `Left`, `Middle`, `Right` | The mouse buttons a binding can use. |
| `MouseCaptureEvent` | `mouse_capture` | `Captured`, `Cleared` | What a [`MouseCapture`] tells the app. It never changes its own value: the app checks the chord and calls [`MouseCapture::set_value`]. |
| `NotePickerEvent` | `note_picker` | `Pick` | The user took an action from the list (or typed one exactly). Setting the value never emits it. |
| `PathEvent` | `props::path` | `Commit`, `Browse` | What a [`PathField`] asks the app to do. |
| `PickListEvent` | `picklist` | `Query`, `Picked` | What a [`PickList`] tells the app. |
| `PlotMouseKind` | `plot` | `Down`, `Drag`, `Up` | What the pointer did. |
| `PlotTone` | `plot` | `Accent`, `Strong`, `Muted` | Which palette colour a line takes. |
| `Radius` | `tokens` | `Xs`, `Sm`, `Md`, `Lg`, `Xl`, `Full` | Corner radii by plane. Flush joins are square, framed panes use 6 px and controls use 3 or 4 px. |
| `RecordAction` | `props::record_table` | `Up`, `Down`, `Remove`, `Add` | A press on the table's own buttons. |
| `RecordKey` | `props::record_table` | `Up`, `Down`, `MarkUp`, `MarkDown`, `MoveUp`, `MoveDown`, `Remove`, `InsertBelow`, `Copy`, `Paste`, `Escape` | A key the table gives the app, with the row and column the keyboard was in. |
| `RefEvent` | `props::reference` | `Commit`, `Follow` | What a [`RefField`] asks the app to do. |
| `RefQuery` | `props::reference` | `Typed`, `All` | What the field asks its source for. |
| `ReorderPlacement` | `reorder` | `OnTarget`, `BeforeTarget` | Where a drop puts the dragged item. |
| `RowHeight` | `list` | `Single`, `Double` | A fixed height for every row, when rows shouldn't take the first row's. |
| `ScrubEvent` | `props::scrub` | `Step`, `Commit`, `Cancel` | What a [`ScrubNumber`] asks the app to do. It never changes its own value: the app applies these (stepping in |
| `ScrubSpeed` | `props::scrub` | `Normal`, `Coarse`, `Fine` | How far a step goes, from the modifiers held: Shift ×10, Alt ×0.1. |
| `SectionEdge` | `props::card` | `Solo`, `Head`, `Body`, `Tail` | Where one row of a boxed section sits in its box, for [`SectionSlice`]: the whole box (a folded heading, a lone |
| `SliderChange` | `slider` | `Moved`, `Released` | What the user did to a slider. |
| `SlotEvent` | `props::slots` | `Set`, `Open` | What a [`SlotList`] asks the app to do. |
| `Space` | `tokens` | `S0`, `S0_5`, `S1`, `S1_5`, `S2`, `S2_5`, `S3`, `S4`, `S5`, `S6`, `S8`, `S10` | Spacing on a 4 px rhythm. Use for gaps and padding. |
| `SpinEvent` | `spinbox` | `Changed`, `Focused` | What a spin box tells its owner. |
| `StripLane` | `note_strip` | `FromAnim`, `Gdt` | Which lane a note is drawn in. |
| `SuggestAnchor` | `suggest_popup` | `Below`, `Beside` | Where the popup sits against the box it hangs from. |
| `SuggestEvent` | `props::suggest` | `Commit` | What a [`SuggestField`] asks the app to do. |
| `Surface` | `theme` | `Base`, `Card`, `Sunken`, `Raised`, `Overlay`, `Hover` | Surfaces, back to front. |
| `SwatchEvent` | `props::chooser` | `Press`, `Release`, `Move` | What a mouse does to a swatch: Radiant's swatch event filter (`0x140C1F010`) sets the colour on a press, a release and a move (Qt event types 2, 3 and 5). |
| `TabEvent` | `tabs` | `Select`, `Close`, `Keep`, `Menu` | What the user did on the strip. The index is into the tabs the app passed. |
| `Text` | `tokens` | `Micro`, `Caption`, `Body`, `BodyStrong`, `Subhead`, `SectionHeading`, `Overline`, `Title`, `Display`, `Mono`, `MonoSmall` | Text styles: size / line height / weight, and the face they use. |
| `ThemeId` | `theme` | `Graphite`, `Slate`, `Midnight`, `Treyarch`, `TreyarchLight`, `Light` | The fixed themes. There is no theme editor. Treyarch is graphite's steps with no hue and the original tools' orange |
| `ThumbSize` | `media` | `Large`, `Small` | How big a `Thumbnail` is. |
| `TileTone` | `thumb_tile` | `Normal`, `Danger`, `Dim` | The look of one line under the picture. |
| `TreeEvent` | `tree` | `Select`, `Activate`, `ToggleGroup`, `Check`, `Context` |  |
| `TreeRow` | `tree` | `Header`, `Item`, `Check`, `Node`, `Group` |  |
| `Width` | `tokens` | `FieldShort`, `FieldMedium`, `Picker380`, `Picker430`, `Dialog430`, `Dialog480`, `Dialog560`, `Wide`, `StepsColumn`, `IconSlot`, `Aside`, `Sidebar`, `Column72`, `Column96`, `Column56`, `Column128`, `Column120`, `SectionRail` | Fixed widths for fields, pickers, dialogs and the steps column. |

<!-- end generated -->

## Colour roles

Twenty-one roles per theme, in `crates/titanium/tokens/themes.json` (OKLCH, `deny_unknown_fields`, live reload through
`TITANIUM_THEMES`). The role table with every value is in [docs/titanium.md](docs/titanium.md#colour-roles-oklch-per-theme).
`node J:/Github/design-system/brand-kit/bin/brand.mjs check crates/titanium/tokens/themes.json` checks contrast and
gamut: it currently finds no errors and six DEPTH-04 warnings (`border_strong` on `base` and `card` is under 3:1 where
it is the only edge of a control).

## Before you hand back UI

```sh
sh tools/check.sh                        # kit and tests, lint selftest, doc-check, then Apex, Blackbird, Lidar compile against it
titanium-lint lint                       # in an app: the syn rules
titanium-lint gen-clippy --check         # in an app: the clippy.toml files are not stale
cargo test -p titanium                   # tokens, contrast, field keys, shell
chase sweep --out before                 # on main: every story in every theme, one process, seconds
chase sweep --out after                  # on your branch
chase review after before                # the changed shots side by side; click what's wrong to note it
```

Show the owner `chase review` rather than single screenshots. Their notes land in `after/notes.json`, each with the story,
the theme and the element's chase selector: fix each one, re-sweep, and tick it done on the page.

A rule is never silenced to get a build through unless the line is a deliberate exception and says why.

### Hand-back

End every piece of UI work with:

- **What was built**, and which screen, flow or component.
- **Kit parts and tokens used.**
- **New tokens or kit parts proposed**, with the reason.
- **Kit issues:** bugs, gaps and workarounds found in Titanium or GPUI. One line each: what, where (file or
  component), what the app did meanwhile. An app that worked around a kit gap says so here and does not leave the
  workaround as the only record. If there are none, write "none".
- **Escape hatches:** the counts of `clippy::disallowed` allows and `allow(TI-…)` before and after.
- **Checks run**, and **what was not verified**.
