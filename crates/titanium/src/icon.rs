//! The icon set both apps use. A closed enum, so screens can't reach for arbitrary glyphs.

use gpui_kit::assets::IconName;
use gpui_kit::{App, Hsla, IntoElement, Pixels, RenderOnce, SharedString, StyleRefinement, Styled, Window, px, svg};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    /// A hammer: compile or link on this machine (`Upload` is what leaves it).
    Build,
    Check,
    ChevronDown,
    ChevronUp,
    ChevronRight,
    /// » Two chevrons: what a toolbar folded away behind (`OverflowToolbar`).
    ChevronsRight,
    Close,
    /// A square in a circle: stop a running process (`Close` dismisses something).
    Stop,
    /// A folded map: a level.
    Map,
    /// Building blocks: a module a project switches on.
    Module,
    Folder,
    /// The app mark (Blackbird's bird; Apex swaps its own in later).
    Logo,
    Link,
    Upload,
    Star,
    Filter,
    Sun,
    Error,
    Info,
    Minus,
    Square,
    More,
    Play,
    Plus,
    Search,
    Warning,
    /// An update to download or install.
    Download,
    CircleCheck,
    CircleDashed,
    /// A program without an icon of its own.
    AppWindow,
    /// ↶ Undo a row's change; step back through history.
    Undo,
    /// ↷ Step forward through history again.
    Redo,
    /// ↑ Use the parent's value; move a row up.
    ArrowUp,
    /// ↓ Move a row down.
    ArrowDown,
    /// ◀ Copy a value leftwards (compare's take into the base).
    ArrowLeft,
    /// → Go to what a reference names.
    ArrowRight,
    /// ⊘ Disabled.
    Ban,
    /// ⏸ Pause playback.
    Pause,
    /// ⏮ One frame back.
    StepBack,
    /// ⏭ One frame on.
    StepForward,
    /// A view held on what it shows.
    Lock,
    /// A view following what's active.
    Unlock,
    /// ⤢ Give a pane the room.
    Maximize,
    /// Give the room back.
    Restore,
    /// ⧉ Into a window of its own.
    PopOut,
    /// A surface that draws nothing.
    EyeOff,
    /// A material.
    Material,
    /// ◉ The chosen one of a group (a radio menu item).
    Dot,
    /// Bring a tucked-away side pane back.
    PanelOpen,
    /// Write the document to disk.
    Save,
    /// Copy the selection.
    Copy,
    /// Cut the selection (scissors).
    Cut,
    /// Paste the clipboard.
    Paste,
    /// A weapon (a reticle): a weapon file, a weapon row.
    Weapon,
    /// A model (a cube): an xmodel.
    Model,
    /// Stacked layers: a material's layers, a material asset in a list.
    Layers,
    /// A framed picture: an image asset.
    Image,
    /// A keyframe on a track: an xanim.
    Anim,
    /// A spark: an effect.
    Fx,
    /// A waveform: a sound or a soundalias.
    Sound,
    /// A database: a GDT file.
    Gdt,
    /// Sliders: a property, a field of an asset.
    Property,
    /// A bolt: an action (a deffile's action, a palette command that does something).
    Action,
    /// `>_` A command line: the command palette, a command row.
    Command,
    /// A page with its corner folded: a file on disk.
    File,
    /// A gear: settings, preferences.
    Settings,
    /// A clock turning back: what was done before, recent items.
    History,
    /// A surface that draws (the pair of `EyeOff`).
    Eye,
    /// A pin: keep this where it is, at the top.
    Pin,
    /// Load again, look again.
    Refresh,
    /// A head and shoulders: a character, a player body.
    Character,
    /// A vehicle, side on.
    Vehicle,
    /// A tag: a label put on something, a category.
    Tag,
    /// A circled plus: a weapon attachment.
    Attachment,
    /// A diagonal swatch: a camo or camo table.
    Camo,
    /// Planks across posts: a barrier (zbarrier).
    Barrier,
    /// Opposing arrows: compare, sync.
    Compare,
    /// A pencil: rename, edit.
    Pencil,
    /// An upward dart chevron: a projectile weapon.
    Projectile,
    /// A rounded body with pin: a grenade weapon.
    Grenade,
    /// A three-circle cluster: a gas weapon.
    Gas,
    /// A diagonal blade: a melee weapon.
    Melee,
    /// A barrel on tripod legs: a turret weapon.
    Turret,
    /// Twin parallel barrels: a dual-wield weapon.
    DualWield,
    /// A circuit node with four leads: a cybercom weapon.
    Cybercom,
    /// A ringed diamond: a unique attachment.
    AttachmentUnique,
    /// Double upward chevrons: a killstreak.
    Killstreak,
    /// Twin overlapping diamonds: an xmodel alias.
    ModelAlias,
    /// A doorframe with handle: a door asset.
    Door,
    /// A pane with diagonal sheen: a glass asset.
    Glass,
    /// A diagonally fractured square: a destructible definition.
    Destructible,
    /// A ribbed crate: a container asset.
    Container,
    /// A downward vector onto a floor bar: a physics preset.
    Physics,
    /// Curly braces: a script bundle.
    ScriptBundle,
    /// A radiant emitter: a light asset.
    Light,
    /// Three stacked mist waves: a fog asset.
    Fog,
    /// A ringed four-point flare: a lens flare.
    LensFlare,
    /// Three horizontal grade sliders: a post-FX bundle.
    PostFx,
    /// Twin linked diamonds: a scripted animation (sanim).
    SAnim,
    /// A cinema camera body and lens: an xcam.
    Camera,
    /// A diagonal energy beam: a beam effect.
    Beam,
    /// A targeting line with endpoint circle: a laser.
    Laser,
    /// A streaking trail with dart head: a tracer.
    Tracer,
    /// A square speech bubble: multiplayer dialog.
    Dialog,
    /// A tactile pulse waveform: controller rumble.
    Rumble,
    /// Concentric broken shock arcs: shellshock.
    Shellshock,
    /// A bot head with antenna and eyes: an AI type.
    AiType,
    /// A two-by-two map grid: a map table.
    MapGrid,
    /// Four viewports with a brush in one: the level editor (Radiant).
    LevelEditor,
    /// A model with a pencil: the asset editor (Apex).
    AssetEditor,
    /// A hollow diamond with centre dot: an objective.
    Objective,
    /// A disc hanging from a V ribbon: a medal.
    Medal,
    /// A crest shield: an emblem.
    Emblem,
}

/// Where Titanium's own SVGs are served from (the app's asset source, `assets.rs`).
const OWN: &str = "icons/titanium/";

/// Where the bundled glyphs `Icon` draws are served from: each is the bundled SVG at Titanium's stroke weight
/// ([`restroke`]), so the two families sit in one row at one weight.
pub(crate) const RESTROKED: &str = "icons/titanium/lucide/";

/// A bundled glyph's asset path at Titanium's weight, by its file name in the bundled set.
macro_rules! lucide {
    ($name:literal) => {
        concat!("icons/titanium/lucide/", $name, ".svg")
    };
}

/// One of Titanium's own glyphs' asset path, by its file name under `assets/icons/`.
macro_rules! own {
    ($name:literal) => {
        concat!("icons/titanium/", $name, ".svg")
    };
}

/// Titanium's own SVGs, drawn on a 16-unit grid at a 1.5 stroke (1.5 px at 16 px), outline only, round caps and joins.
const EMBEDDED: &[(&str, &[u8])] = &[
    ("action.svg", include_bytes!("../assets/icons/action.svg")),
    ("ai_type.svg", include_bytes!("../assets/icons/ai_type.svg")),
    ("anim.svg", include_bytes!("../assets/icons/anim.svg")),
    ("attachment.svg", include_bytes!("../assets/icons/attachment.svg")),
    ("attachment_unique.svg", include_bytes!("../assets/icons/attachment_unique.svg")),
    ("barrier.svg", include_bytes!("../assets/icons/barrier.svg")),
    ("beam.svg", include_bytes!("../assets/icons/beam.svg")),
    ("camera.svg", include_bytes!("../assets/icons/camera.svg")),
    ("camo.svg", include_bytes!("../assets/icons/camo.svg")),
    ("character.svg", include_bytes!("../assets/icons/character.svg")),
    ("command.svg", include_bytes!("../assets/icons/command.svg")),
    ("compare.svg", include_bytes!("../assets/icons/compare.svg")),
    ("container.svg", include_bytes!("../assets/icons/container.svg")),
    ("cybercom.svg", include_bytes!("../assets/icons/cybercom.svg")),
    ("destructible.svg", include_bytes!("../assets/icons/destructible.svg")),
    ("dialog.svg", include_bytes!("../assets/icons/dialog.svg")),
    ("door.svg", include_bytes!("../assets/icons/door.svg")),
    ("dual_wield.svg", include_bytes!("../assets/icons/dual_wield.svg")),
    ("emblem.svg", include_bytes!("../assets/icons/emblem.svg")),
    ("file.svg", include_bytes!("../assets/icons/file.svg")),
    ("fog.svg", include_bytes!("../assets/icons/fog.svg")),
    ("fx.svg", include_bytes!("../assets/icons/fx.svg")),
    ("gas.svg", include_bytes!("../assets/icons/gas.svg")),
    ("gdt.svg", include_bytes!("../assets/icons/gdt.svg")),
    ("glass.svg", include_bytes!("../assets/icons/glass.svg")),
    ("grenade.svg", include_bytes!("../assets/icons/grenade.svg")),
    ("history.svg", include_bytes!("../assets/icons/history.svg")),
    ("image.svg", include_bytes!("../assets/icons/image.svg")),
    ("killstreak.svg", include_bytes!("../assets/icons/killstreak.svg")),
    ("laser.svg", include_bytes!("../assets/icons/laser.svg")),
    ("layers.svg", include_bytes!("../assets/icons/layers.svg")),
    ("lens_flare.svg", include_bytes!("../assets/icons/lens_flare.svg")),
    ("light.svg", include_bytes!("../assets/icons/light.svg")),
    ("level_editor.svg", include_bytes!("../assets/icons/level_editor.svg")),
    ("asset_editor.svg", include_bytes!("../assets/icons/asset_editor.svg")),
    ("map_grid.svg", include_bytes!("../assets/icons/map_grid.svg")),
    ("medal.svg", include_bytes!("../assets/icons/medal.svg")),
    ("melee.svg", include_bytes!("../assets/icons/melee.svg")),
    ("model.svg", include_bytes!("../assets/icons/model.svg")),
    ("model_alias.svg", include_bytes!("../assets/icons/model_alias.svg")),
    ("objective.svg", include_bytes!("../assets/icons/objective.svg")),
    ("pencil.svg", include_bytes!("../assets/icons/pencil.svg")),
    ("physics.svg", include_bytes!("../assets/icons/physics.svg")),
    ("pin.svg", include_bytes!("../assets/icons/pin.svg")),
    ("post_fx.svg", include_bytes!("../assets/icons/post_fx.svg")),
    ("projectile.svg", include_bytes!("../assets/icons/projectile.svg")),
    ("property.svg", include_bytes!("../assets/icons/property.svg")),
    ("refresh.svg", include_bytes!("../assets/icons/refresh.svg")),
    ("rumble.svg", include_bytes!("../assets/icons/rumble.svg")),
    ("sanim.svg", include_bytes!("../assets/icons/sanim.svg")),
    ("script_bundle.svg", include_bytes!("../assets/icons/script_bundle.svg")),
    ("settings.svg", include_bytes!("../assets/icons/settings.svg")),
    ("shellshock.svg", include_bytes!("../assets/icons/shellshock.svg")),
    ("sound.svg", include_bytes!("../assets/icons/sound.svg")),
    ("tag.svg", include_bytes!("../assets/icons/tag.svg")),
    ("tracer.svg", include_bytes!("../assets/icons/tracer.svg")),
    ("turret.svg", include_bytes!("../assets/icons/turret.svg")),
    ("vehicle.svg", include_bytes!("../assets/icons/vehicle.svg")),
    ("weapon.svg", include_bytes!("../assets/icons/weapon.svg")),
];

/// One of Titanium's own SVGs by its asset path (`icons/titanium/<name>.svg`), or `None` for a path the bundled icon set
/// answers. The app's asset source (`assets.rs`) asks here first.
pub(crate) fn embedded(path: &str) -> Option<&'static [u8]> {
    let name = path.strip_prefix(OWN)?;
    EMBEDDED.iter().find(|(n, _)| *n == name).map(|(_, svg)| *svg)
}

/// A bundled glyph at Titanium's weight. The bundled set is drawn on a 24-unit grid at stroke 2 (1.33 px at 16 px),
/// which reads visibly lighter beside Titanium's own 1.5 px; 2.25 on 24 units is the same 1.5 px. Only the root's
/// `stroke-width` changes, so a glyph keeps its shape and its padding.
pub(crate) fn restroke(svg: &[u8]) -> Vec<u8> {
    match std::str::from_utf8(svg) {
        Ok(text) => text.replacen("stroke-width=\"2\"", "stroke-width=\"2.25\"", 1).into_bytes(),
        Err(_) => svg.to_vec(),
    }
}

impl Icon {
    /// Every icon, in the order the gallery shows them.
    pub(crate) const ALL: [Icon; 113] = [
        Icon::Build,
        Icon::Check,
        Icon::ChevronDown,
        Icon::ChevronUp,
        Icon::ChevronRight,
        Icon::ChevronsRight,
        Icon::Close,
        Icon::Stop,
        Icon::Map,
        Icon::Module,
        Icon::Folder,
        Icon::Logo,
        Icon::Link,
        Icon::Upload,
        Icon::Star,
        Icon::Filter,
        Icon::Sun,
        Icon::Error,
        Icon::Info,
        Icon::Minus,
        Icon::Square,
        Icon::More,
        Icon::Play,
        Icon::Plus,
        Icon::Search,
        Icon::Warning,
        Icon::Download,
        Icon::CircleCheck,
        Icon::CircleDashed,
        Icon::AppWindow,
        Icon::Undo,
        Icon::Redo,
        Icon::ArrowUp,
        Icon::ArrowDown,
        Icon::ArrowLeft,
        Icon::ArrowRight,
        Icon::Ban,
        Icon::Pause,
        Icon::StepBack,
        Icon::StepForward,
        Icon::Lock,
        Icon::Unlock,
        Icon::Maximize,
        Icon::Restore,
        Icon::PopOut,
        Icon::EyeOff,
        Icon::Eye,
        Icon::Material,
        Icon::Dot,
        Icon::PanelOpen,
        Icon::Save,
        Icon::Copy,
        Icon::Cut,
        Icon::Paste,
        Icon::Weapon,
        Icon::Model,
        Icon::Layers,
        Icon::Image,
        Icon::Anim,
        Icon::Fx,
        Icon::Sound,
        Icon::Gdt,
        Icon::Property,
        Icon::Action,
        Icon::Command,
        Icon::File,
        Icon::Settings,
        Icon::History,
        Icon::Pin,
        Icon::Refresh,
        Icon::Character,
        Icon::Vehicle,
        Icon::Tag,
        Icon::Attachment,
        Icon::Camo,
        Icon::Barrier,
        Icon::Compare,
        Icon::Pencil,
        Icon::Projectile,
        Icon::Grenade,
        Icon::Gas,
        Icon::Melee,
        Icon::Turret,
        Icon::DualWield,
        Icon::Cybercom,
        Icon::AttachmentUnique,
        Icon::Killstreak,
        Icon::ModelAlias,
        Icon::Door,
        Icon::Glass,
        Icon::Destructible,
        Icon::Container,
        Icon::Physics,
        Icon::ScriptBundle,
        Icon::Light,
        Icon::Fog,
        Icon::LensFlare,
        Icon::PostFx,
        Icon::SAnim,
        Icon::Camera,
        Icon::Beam,
        Icon::Laser,
        Icon::Tracer,
        Icon::Dialog,
        Icon::Rumble,
        Icon::Shellshock,
        Icon::AiType,
        Icon::MapGrid,
        Icon::LevelEditor,
        Icon::AssetEditor,
        Icon::Objective,
        Icon::Medal,
        Icon::Emblem,
    ];

    /// The glyph's asset path: Titanium's own, or a bundled one at Titanium's weight.
    pub(crate) fn path(self) -> &'static str {
        match self {
            Icon::Build => lucide!("hammer"),
            Icon::Check => lucide!("check"),
            Icon::ChevronDown => lucide!("chevron-down"),
            Icon::ChevronUp => lucide!("chevron-up"),
            Icon::ChevronRight => lucide!("chevron-right"),
            Icon::ChevronsRight => lucide!("chevrons-right"),
            Icon::Close => lucide!("x"),
            Icon::Stop => lucide!("circle-stop"),
            Icon::Map => lucide!("map"),
            Icon::Module => lucide!("blocks"),
            Icon::Folder => lucide!("folder"),
            Icon::Logo => lucide!("bird"),
            Icon::Link => lucide!("link"),
            Icon::Upload => lucide!("upload"),
            Icon::Star => lucide!("star"),
            Icon::Filter => lucide!("funnel"),
            Icon::Sun => lucide!("sun"),
            Icon::Error => lucide!("circle-x"),
            Icon::Info => lucide!("info"),
            Icon::Minus => lucide!("minus"),
            Icon::Square => lucide!("square"),
            Icon::More => lucide!("ellipsis"),
            Icon::Play => lucide!("play"),
            Icon::Plus => lucide!("plus"),
            Icon::Search => lucide!("search"),
            Icon::Warning => lucide!("triangle-alert"),
            Icon::Download => lucide!("download"),
            Icon::ArrowDown => lucide!("arrow-down"),
            Icon::CircleCheck => lucide!("circle-check"),
            Icon::CircleDashed => lucide!("circle-dashed"),
            Icon::AppWindow => lucide!("app-window"),
            Icon::Undo => lucide!("undo-2"),
            Icon::Redo => lucide!("redo-2"),
            Icon::ArrowUp => lucide!("arrow-up"),
            Icon::ArrowLeft => lucide!("arrow-left"),
            Icon::ArrowRight => lucide!("arrow-right"),
            Icon::Ban => lucide!("ban"),
            Icon::Pause => lucide!("pause"),
            Icon::StepBack => lucide!("step-back"),
            Icon::StepForward => lucide!("step-forward"),
            Icon::Lock => lucide!("lock"),
            Icon::Unlock => lucide!("lock-open"),
            Icon::Maximize => lucide!("maximize-2"),
            Icon::Restore => lucide!("minimize-2"),
            Icon::PopOut => lucide!("picture-in-picture-2"),
            Icon::EyeOff => lucide!("eye-off"),
            // The pair of `EyeOff`, which a toggle swaps it with: the same drawing, or the two wouldn't read as one.
            Icon::Eye => lucide!("eye"),
            Icon::Material => lucide!("palette"),
            Icon::Dot => lucide!("circle-dot"),
            Icon::PanelOpen => lucide!("panel-left-open"),
            Icon::Save => lucide!("save"),
            Icon::Copy => lucide!("copy"),
                Icon::Cut => lucide!("scissors"),
            Icon::Paste => lucide!("clipboard-paste"),
            Icon::Weapon => own!("weapon"),
            Icon::Model => own!("model"),
            Icon::Layers => own!("layers"),
            Icon::Image => own!("image"),
            Icon::Anim => own!("anim"),
            Icon::Fx => own!("fx"),
            Icon::Sound => own!("sound"),
            Icon::Gdt => own!("gdt"),
            Icon::Property => own!("property"),
            Icon::Action => own!("action"),
            Icon::Command => own!("command"),
            Icon::File => own!("file"),
            Icon::Settings => own!("settings"),
            Icon::History => own!("history"),
            Icon::Pin => own!("pin"),
            Icon::Refresh => own!("refresh"),
            Icon::Character => own!("character"),
            Icon::Vehicle => own!("vehicle"),
            Icon::Tag => own!("tag"),
            Icon::Attachment => own!("attachment"),
            Icon::Camo => own!("camo"),
            Icon::Barrier => own!("barrier"),
            Icon::Compare => own!("compare"),
            Icon::Pencil => own!("pencil"),
            Icon::Projectile => own!("projectile"),
            Icon::Grenade => own!("grenade"),
            Icon::Gas => own!("gas"),
            Icon::Melee => own!("melee"),
            Icon::Turret => own!("turret"),
            Icon::DualWield => own!("dual_wield"),
            Icon::Cybercom => own!("cybercom"),
            Icon::AttachmentUnique => own!("attachment_unique"),
            Icon::Killstreak => own!("killstreak"),
            Icon::ModelAlias => own!("model_alias"),
            Icon::Door => own!("door"),
            Icon::Glass => own!("glass"),
            Icon::Destructible => own!("destructible"),
            Icon::Container => own!("container"),
            Icon::Physics => own!("physics"),
            Icon::ScriptBundle => own!("script_bundle"),
            Icon::Light => own!("light"),
            Icon::Fog => own!("fog"),
            Icon::LensFlare => own!("lens_flare"),
            Icon::PostFx => own!("post_fx"),
            Icon::SAnim => own!("sanim"),
            Icon::Camera => own!("camera"),
            Icon::Beam => own!("beam"),
            Icon::Laser => own!("laser"),
            Icon::Tracer => own!("tracer"),
            Icon::Dialog => own!("dialog"),
            Icon::Rumble => own!("rumble"),
            Icon::Shellshock => own!("shellshock"),
            Icon::AiType => own!("ai_type"),
            Icon::MapGrid => own!("map_grid"),
            Icon::LevelEditor => own!("level_editor"),
            Icon::AssetEditor => own!("asset_editor"),
            Icon::Objective => own!("objective"),
            Icon::Medal => own!("medal"),
            Icon::Emblem => own!("emblem"),
        }
    }

    fn glyph(self) -> IconView {
        IconView::new(SharedString::new_static(self.path()))
    }

    /// At the surrounding text's size (or the size a control gives it).
    pub(crate) fn view(self) -> IconView {
        self.glyph()
    }

    /// 12 px.
    pub(crate) fn xsmall(self) -> IconView {
        self.glyph().sized(px(12.))
    }

    /// 24 px.
    pub(crate) fn large(self) -> IconView {
        self.glyph().sized(px(24.))
    }

    /// 14 px.
    pub(crate) fn small(self) -> IconView {
        self.glyph().sized(px(14.))
    }

    /// 16 px: the size the glyphs are drawn for, where their stems land on the pixel grid.
    pub(crate) fn medium(self) -> IconView {
        self.glyph().sized(px(16.))
    }
}

/// An icon drawn by Titanium: the glyph's SVG (Titanium's own or the bundled set's), tinted with the text colour (or its own), at a
/// fixed size or the surrounding text's.
#[derive(IntoElement)]
pub(crate) struct IconView {
    path: SharedString,
    size: Option<Pixels>,
    color: Option<Hsla>,
    style: StyleRefinement,
}

impl IconView {
    pub(crate) fn new(path: SharedString) -> Self {
        IconView { path, size: None, color: None, style: StyleRefinement::default() }
    }

    /// A raw glyph from the icon set by name, for the few that aren't in [`Icon`] (the caption buttons').
    pub(crate) fn named(name: IconName) -> Self {
        Self::new(name.path())
    }

    pub(crate) fn sized(mut self, size: Pixels) -> Self {
        self.size = Some(size);
        self
    }
}

impl Styled for IconView {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }

    fn text_color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }
}

impl RenderOnce for IconView {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let text_size = window.text_style().font_size.to_pixels(window.rem_size());
        let color = self.color.unwrap_or(window.text_style().color);
        let has_size = self.style.size.width.is_some() || self.style.size.height.is_some();
        let mut icon = svg();
        *icon.style() = self.style;
        let icon = icon.flex_shrink_0().text_color(color);
        let icon = if has_size { icon } else { icon.size(text_size) };
        let icon = match self.size {
            Some(size) => icon.size(size),
            None => icon,
        };
        icon.path(self.path)
    }
}

/// A 2-character micro-code tile for niche/table asset types without a dedicated picture: a crisp 16×13 px chamfered
/// plate in the family's hue so every outlier type stays unique and readable at 12–14 px. Under a contrast theme the
/// tile drops its fill and keeps a solid 1 px edge.
pub(crate) fn code_badge(code: SharedString, color: crate::color::Oklch, forced: bool) -> gpui_kit::AnyElement {
    use gpui_kit::{FontWeight, IntoElement as _, ParentElement as _, div};
    let tile = div()
        .flex_none()
        .w(px(16.))
        .h(px(13.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::tokens::Radius::Xs.px())
        .border_1()
        .font_family(crate::tokens::Text::Mono.family())
        .text_size(px(8.))
        .line_height(px(8.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color.hsla())
        .child(code);
    let tile = if forced {
        tile.border_color(color.hsla())
    } else {
        tile.bg(color.with_alpha(0.14).hsla()).border_color(color.with_alpha(0.55).hsla())
    };
    tile.into_any_element()
}

// ── Story ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// One icon at 12, 14 and 16 px over its name, so weight and alignment read across sizes.
fn specimen(icon: Icon, name: SharedString, fg: Hsla, muted: Hsla) -> gpui_kit::Div {
    use gpui_kit::{ParentElement as _, div};
    div()
        .w(px(95.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_color(fg)
                .child(icon.xsmall())
                .child(icon.small())
                .child(icon.medium()),
        )
        .child(div().text_size(px(crate::tokens::Text::Micro.size_px())).text_color(muted).truncate().child(name))
}

/// A strip of every icon at 14 px on `bg`, in `color`.
fn strip(icons: &[Icon], bg: Hsla, edge: Hsla, color: Hsla) -> gpui_kit::Div {
    use gpui_kit::{ParentElement as _, div};
    let mut row = div().flex().flex_wrap().items_center().gap(px(8.)).p(px(10.)).bg(bg).border_1().border_color(edge).text_color(color);
    for icon in icons {
        row = row.child(icon.small());
    }
    row
}

/// Stories: every icon at 12, 14 and 16 px on a card; then every icon on a well, in the accent, and the bundled glyphs
/// at their own weight beside Titanium's.
pub fn stories() -> crate::story::Stories {
    vec![
        crate::story::Story {
            name: "icons/all",
            render: |_, cx| {
                use gpui_kit::{IntoElement as _, ParentElement as _, div};
                let p = crate::theme::Theme::get(cx).palette;
                let (fg, muted) = (p.fg.hsla(), p.muted.hsla());
                let mut grid = div().flex().flex_wrap().gap_x(px(4.)).gap_y(px(10.));
                for icon in Icon::ALL {
                    grid = grid.child(specimen(icon, SharedString::from(format!("{icon:?}")), fg, muted));
                }
                div().w(px(820.)).p(px(12.)).bg(p.card.hsla()).border_1().border_color(p.border.hsla()).child(grid).into_any_element()
            },
        },
        crate::story::Story {
            name: "icons/asset-types",
            render: |_, cx| {
                use crate::theme::{Kind, Theme};
                use crate::tokens::{Radius, Text};
                use gpui_kit::{FontWeight, IntoElement as _, ParentElement as _, div};
                let p = Theme::get(cx).palette;
                let forced = crate::theme::forced_colors(cx);
                let groups: &[(&str, Option<Kind>, &[Icon], &[(&str, &str)])] = &[
                    (
                        "WEAPONS & COMBAT",
                        Some(Kind::D),
                        &[
                            Icon::Weapon,
                            Icon::Projectile,
                            Icon::Grenade,
                            Icon::Gas,
                            Icon::Melee,
                            Icon::Turret,
                            Icon::DualWield,
                            Icon::Cybercom,
                            Icon::Attachment,
                            Icon::AttachmentUnique,
                            Icon::Camo,
                            Icon::Killstreak,
                        ],
                        &[("DP", "dualwieldprojectile"), ("AV", "attachmentvariant"), ("CT", "camotable"), ("BP", "penetration")],
                    ),
                    (
                        "MODELS & WORLD",
                        Some(Kind::A),
                        &[
                            Icon::Model,
                            Icon::ModelAlias,
                            Icon::Vehicle,
                            Icon::Barrier,
                            Icon::Door,
                            Icon::Glass,
                            Icon::Destructible,
                            Icon::Container,
                            Icon::Physics,
                            Icon::ScriptBundle,
                        ],
                        &[("PC", "physconstraints"), ("RG", "ragdoll"), ("DX", "destructiblepiece"), ("VC", "vehiclecustom")],
                    ),
                    (
                        "SURFACES & OPTICS",
                        Some(Kind::B),
                        &[Icon::Layers, Icon::Image, Icon::Light, Icon::Fog, Icon::LensFlare, Icon::PostFx],
                        &[("LD", "lightdescription"), ("GI", "gallery_image"), ("CC", "color"), ("DR", "duprender")],
                    ),
                    (
                        "MOTION & FX",
                        Some(Kind::C),
                        &[Icon::Anim, Icon::SAnim, Icon::Camera, Icon::Fx, Icon::Beam, Icon::Laser, Icon::Tracer],
                        &[("FL", "flametable"), ("TF", "tagfx"), ("VF", "vehiclefx"), ("SF", "surfacefx")],
                    ),
                    (
                        "AUDIO & TACTILE",
                        Some(Kind::E),
                        &[Icon::Sound, Icon::Dialog, Icon::Rumble, Icon::Shellshock],
                        &[("MC", "commander"), ("SS", "surfacesound"), ("VS", "vehiclesound"), ("FS", "footsteps")],
                    ),
                    (
                        "CHARACTERS & AI",
                        Some(Kind::F),
                        &[Icon::Character, Icon::AiType],
                        &[("BS", "botsettings"), ("GB", "gibcharacter"), ("PH", "playerhead"), ("VR", "vehicleriders")],
                    ),
                    (
                        "DATA & PROGRESSION",
                        None,
                        &[Icon::MapGrid, Icon::Objective, Icon::Medal, Icon::Emblem],
                        &[("DM", "locdmgtable"), ("GD", "difficulty"), ("SR", "sitrep"), ("AC", "accolade")],
                    ),
                ];
                let mut sheet = div().w(px(820.)).flex().flex_col().gap(px(8.));
                for &(title, kind, icons, codes) in groups {
                    let color = kind.map_or(p.muted, |k| p.kind(k));
                    let mut row = div().flex().items_center().gap(px(10.)).px(px(10.)).py(px(6.)).rounded(Radius::Sm.px()).bg(p.card.hsla()).border_1().border_color(p.border.hsla());
                    row = row.child(
                        div()
                            .w(px(126.))
                            .flex_none()
                            .text_size(px(Text::Micro.size_px()))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color.hsla())
                            .child(title),
                    );
                    let mut marks = div().flex().items_center().gap(px(8.)).text_color(color.hsla());
                    for &icon in icons {
                        marks = marks.child(icon.small());
                    }
                    let mut pills = div().flex().items_center().gap(px(6.)).ml_auto();
                    for &(code, _) in codes {
                        pills = pills.child(code_badge(SharedString::new_static(code), color, forced));
                    }
                    sheet = sheet.child(row.child(marks).child(pills));
                }
                sheet.into_any_element()
            },
        },
        crate::story::Story {
            name: "icons/on-surfaces",
            render: |_, cx| {
                use gpui_kit::{IntoElement as _, ParentElement as _, div};
                let p = crate::theme::Theme::get(cx).palette;
                let edge = p.border.hsla();
                // The bundled glyphs at their own stroke (2 on 24 units), then the same glyphs at Titanium's, then
                // Titanium's own: the second and third rows should read as one weight.
                let bundled = ["check", "folder", "search", "copy", "lock", "save", "eye", "star", "link", "sun"];
                let mut before = div().flex().items_center().gap(px(8.)).p(px(10.)).bg(p.card.hsla()).border_1().border_color(edge).text_color(p.fg.hsla());
                for name in bundled {
                    before = before.child(IconView::new(SharedString::from(format!("icons/{name}.svg"))).sized(px(14.)));
                }
                let restroked = [Icon::Check, Icon::Folder, Icon::Search, Icon::Copy, Icon::Lock, Icon::Save, Icon::Eye, Icon::Star, Icon::Link, Icon::Sun];
                let own = [Icon::Weapon, Icon::Model, Icon::Layers, Icon::Image, Icon::Anim, Icon::Fx, Icon::Sound, Icon::Gdt, Icon::Property, Icon::Action];
                div()
                    .w(px(820.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(strip(&Icon::ALL, p.sunken.hsla(), edge, p.muted.hsla()))
                    .child(strip(&Icon::ALL, p.card.hsla(), edge, p.accent.hsla()))
                    .child(before)
                    .child(strip(&restroked, p.card.hsla(), edge, p.fg.hsla()))
                    .child(strip(&own, p.card.hsla(), edge, p.fg.hsla()))
                    .into_any_element()
            },
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::AssetSource as _;

    #[test]
    fn every_bundled_glyph_is_in_the_bundled_set() {
        for icon in Icon::ALL {
            if let Some(name) = icon.path().strip_prefix(RESTROKED) {
                let path = format!("icons/{name}");
                let found = gpui_kit::assets::AllAssets.load(&path).ok().flatten();
                assert!(found.is_some(), "{icon:?}: {path} is not in the bundled set");
            }
        }
    }

    #[test]
    fn every_own_glyph_is_embedded_and_drawn_to_the_grid() {
        for icon in Icon::ALL {
            if icon.path().starts_with(RESTROKED) {
                continue;
            }
            let svg = embedded(icon.path()).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
            assert!(svg.contains("viewBox=\"0 0 16 16\""), "{icon:?} isn't on the 16-unit grid");
            assert!(svg.contains("stroke-width=\"1.5\""), "{icon:?} isn't at the 1.5 stroke");
            assert!(svg.contains("stroke=\"currentColor\"") && svg.contains("fill=\"none\""), "{icon:?} isn't an outline");
            assert!(svg.contains("stroke-linecap=\"round\"") && svg.contains("stroke-linejoin=\"round\""), "{icon:?} isn't rounded");
        }
    }

    #[test]
    fn every_embedded_svg_is_drawn_by_an_icon() {
        for (name, _) in EMBEDDED {
            let path = format!("{OWN}{name}");
            assert!(Icon::ALL.iter().any(|i| i.path() == path), "{name} is embedded but no icon draws it");
        }
        assert!(embedded("icons/x.svg").is_none());
        assert!(embedded("icons/titanium/nothing.svg").is_none());
    }

    #[test]
    fn the_list_names_each_icon_once() {
        for (i, a) in Icon::ALL.iter().enumerate() {
            assert!(!Icon::ALL[i + 1..].contains(a), "{a:?} is listed twice");
        }
    }

    #[test]
    fn restroking_changes_only_the_root_weight() {
        let svg = br#"<svg stroke-width="2"><path stroke-width="2" d="M0 0"/></svg>"#;
        let out = String::from_utf8(restroke(svg)).unwrap_or_default();
        assert_eq!(out, r#"<svg stroke-width="2.25"><path stroke-width="2" d="M0 0"/></svg>"#);
    }
}
