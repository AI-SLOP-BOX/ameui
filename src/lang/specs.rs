use super::*;

#[derive(Debug, Clone)]
pub(crate) enum ProgressBarValue {
    Literal(u8),
    Binding(String),
}

#[derive(Debug, Clone)]
pub(crate) struct TabItem {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) content: Widget,
}

#[derive(Debug, Clone)]
pub(crate) struct TableColumn {
    pub(crate) field: String,
    pub(crate) label: String,
    pub(crate) width: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ThemeMode {
    #[default]
    Light,
    Dark,
}

/// A single mutation to a host-owned `List<Record>` binding, applied atomically
/// as part of `AmeRuntime::apply_list_patch`. All indices are zero-based and
/// the list is edited strictly left-to-right; every edit in one call sees the
/// cumulative effect of the preceding edits.
///
/// Fields validated per edit: record field set and per-field types. Key-field
/// uniqueness is additionally validated for the complete patched list before
/// the write is committed, so a duplicate key rejects the whole patch even if
/// it was introduced by an earlier edit in the same call.
#[derive(Debug, Clone, PartialEq)]
pub enum ListEdit {
    /// Replace the record at `index`.
    Replace { index: usize, record: Value },
    /// Insert the record so it lands at `index`; `index == len` appends.
    Insert { index: usize, record: Value },
    /// Remove the record at `index`.
    Delete { index: usize },
    /// Move the record at `from` so it lands at `to` (after removal).
    Move { from: usize, to: usize },
}

/// A UI event returned to an embedding host. Text inputs carry `Text`; checkboxes carry `Checked`.
#[derive(Debug, Clone, PartialEq)]
pub struct HostAction {
    pub name: String,
    pub value: Option<ActionValue>,
    /// Stable structural target path, populated for native UI events so a host
    /// can identify the keyed list row that emitted an action.
    pub target: Option<NodePath>,
}

impl HostAction {
    /// Returns the host-owned binding changed by a direct `bind:` control.
    ///
    /// Direct-binding events use an internal action ID on the wire for
    /// backwards compatibility. Hosts should use this accessor instead of
    /// parsing that reserved ID themselves. Named actions return `None`.
    pub fn binding_name(&self) -> Option<&str> {
        self.name.strip_prefix(IMPLICIT_BINDING_ACTION_PREFIX)
    }

    /// Returns whether this event represents a direct binding update.
    pub fn is_binding_update(&self) -> bool {
        self.binding_name().is_some()
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ShortcutModifiers {
    pub primary: bool,
    pub shift: bool,
    pub alt: bool,
    pub control: bool,
    pub super_key: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectionMode {
    #[default]
    Single,
    Multiple,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionModel {
    pub mode: SelectionMode,
    pub keyboard_nav: bool,
    pub range_key_shift: bool,
    pub toggle_key_primary: bool,
}

impl Default for SelectionModel {
    fn default() -> Self {
        Self {
            mode: SelectionMode::Multiple,
            keyboard_nav: true,
            range_key_shift: true,
            toggle_key_primary: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub command_name: String,
    pub undo_action: Option<String>,
    pub redo_action: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccessibilityAdaptation {
    pub high_contrast: bool,
    pub reduced_motion: bool,
    /// When true, subtree roots that disappear between frames are retained
    /// as fading ghosts (REQ-357 exit presence retention), driven by the host
    /// runtime for `.ame` apps that render ephemeral branches.
    pub exit_retention: bool,
    /// When true, `.ame` apps opt into REQ-358 layout-motion interpolation
    /// (paint positions lerp toward the new layout over 200 ms). Rust hosts
    /// use `AmeRuntime::set_layout_motion_interpolation` directly.
    pub layout_motion: bool,
    /// When false, the inbox global focus ring is painted by `set_focus_ring_visible(false)`
    /// hosts; .ame apps declare `accessibility { focus_ring: false }` to opt out of
    /// the default ring paint (e.g. embeddable toolbars presenting their own focus treatment).
    /// Default remains true — keyboard users must see focus.
    pub focus_ring: bool,
}

impl Default for AccessibilityAdaptation {
    fn default() -> Self {
        Self {
            high_contrast: false,
            reduced_motion: false,
            exit_retention: false,
            layout_motion: false,
            focus_ring: true,
        }
    }
}

/// Options for the automatic `.ame` `undoable bind` history.
///
/// `limit` caps the number of recorded steps; `byte_budget` caps the estimated
/// sum of retained snapshot bytes (undo + redo + open transaction). When both
/// are set, whichever bound trips first evicts the oldest entries. Omitted
/// fields keep the compiled-in defaults (100 steps, unbounded bytes).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UndoSpec {
    pub limit: Option<usize>,
    pub byte_budget: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MaterialKind {
    #[default]
    LiquidGlass,
    Neumorphic,
    Bloom,
    MeshGradient,
    Iridescent,
    LiquidShape,
    Grain,
    GradientBorder,
    Custom(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MaterialSpec {
    pub kind: MaterialKind,
    pub blur: f32,
    pub refraction: f32,
    pub tint: Option<[f32; 4]>,
    pub specular_border: f32,
    pub iridescence: f32,
    pub intensity: f32,
    pub radius: f32,
    pub elevation: f32,
    pub light_angle: f32,
    pub roughness: f32,
    pub grain_density: f32,
    pub border_width: f32,
    /// Amplitude of molecule drift for `MeshGradient` materials. `0` keeps
    /// the static four-point layout the engine has had since the initial
    /// release. `(0, 1]` enables a slow, organic rotation of the control
    /// points driven by the renderer clock.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub drift: f32,
    /// REQ-427: optional custom WGSL fragment shader source, validated at
    /// parse time. Not compiled/executed yet — the GPU path is pending.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wgsl: Option<String>,
}

fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

impl Default for MaterialSpec {
    fn default() -> Self {
        Self {
            kind: MaterialKind::LiquidGlass,
            blur: 0.0,
            refraction: 0.0,
            tint: None,
            specular_border: 0.0,
            iridescence: 0.0,
            intensity: 1.0,
            radius: 16.0,
            elevation: 0.0,
            light_angle: 0.0,
            roughness: 0.0,
            grain_density: 0.0,
            border_width: 0.0,
            drift: 0.0,
            wgsl: None,
        }
    }
}

impl MaterialSpec {
    pub fn is_valid(&self) -> bool {
        let finite = [
            self.blur,
            self.refraction,
            self.specular_border,
            self.iridescence,
            self.intensity,
            self.radius,
            self.elevation,
            self.light_angle,
            self.roughness,
            self.grain_density,
            self.border_width,
            self.drift,
        ]
        .into_iter()
        .all(f32::is_finite);
        finite
            && (0.0..=128.0).contains(&self.blur)
            && (0.0..=1.0).contains(&self.refraction)
            && (0.0..=100.0).contains(&self.specular_border)
            && (0.0..=1.0).contains(&self.iridescence)
            && (0.0..=1.0).contains(&self.intensity)
            && (0.0..=128.0).contains(&self.radius)
            && (0.0..=256.0).contains(&self.elevation)
            && (0.0..=360.0).contains(&self.light_angle)
            && (0.0..=1.0).contains(&self.roughness)
            && (0.0..=1.0).contains(&self.grain_density)
            && (0.0..=16.0).contains(&self.border_width)
            && (0.0..=1.0).contains(&self.drift)
            && self.tint.is_none_or(|rgba| {
                rgba.into_iter()
                    .all(|value| value.is_finite() && (0.0..=1.0).contains(&value))
            })
    }

    /// Returns whether every configured material effect is implemented by the
    /// current renderer. Values may be structurally valid while still being
    /// unsupported; rejecting those values prevents silent visual no-ops.
    pub fn is_render_supported(&self) -> bool {
        // Honest gate: a declared WGSL shader is validated at parse time but is
        // NOT compiled/executed by the raster path. Reject it at build time so
        // the app cannot silently paint a generic effect instead.
        if self.wgsl.is_some() {
            return false;
        }
        self.blur == 0.0
            && self.refraction == 0.0
            && self.grain_density == 0.0
            && match self.kind {
                MaterialKind::LiquidGlass => true,
                MaterialKind::Iridescent => self.specular_border > 0.0 && self.iridescence > 0.0,
                MaterialKind::GradientBorder => {
                    self.border_width > 0.0 || self.specular_border > 0.0
                }
                MaterialKind::Neumorphic => self.elevation > 0.0,
                MaterialKind::Bloom => true,
                MaterialKind::MeshGradient => true,
                MaterialKind::LiquidShape | MaterialKind::Grain | MaterialKind::Custom(_) => false,
            }
    }
}

/// CLDR plural categories (REQ-388): a translation entry may declare any
/// subset of the six categories; missing ones fall back to `other`, which is
/// the only required branch. `one` is optional — it defaults to `other`,
/// matching the CLDR root rule and every `other`-only locale (e.g. `ja`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PluralForms {
    pub(crate) zero: Option<String>,
    pub(crate) one: Option<String>,
    pub(crate) two: Option<String>,
    pub(crate) few: Option<String>,
    pub(crate) many: Option<String>,
    pub(crate) other: String,
}

/// CLDR plural category selected for a concrete count in a locale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PluralCategory {
    Zero,
    One,
    Two,
    Few,
    Many,
    Other,
}

/// Selects the CLDR plural category for `count` under `locale`.
/// Root rule for unknown locales (`en`-like): `one` when the count is
/// integral and equals 1. French treats both 0 and 1 as `one`.
/// CJK and Southeast-Asian locales select `other` for every count.
/// Slavic/Arabic/Welsh/Celtic/Baltic rules cover the full category set.
pub(crate) fn select_plural_category(locale: &str, count: f64) -> PluralCategory {
    let tag = locale.trim().to_ascii_lowercase().replace('_', "-");
    let family = tag.split('-').next().unwrap_or("");
    let integral = count.fract() == 0.0;
    let n = count as i64;
    let mod10 = n.rem_euclid(10);
    let mod100 = n.rem_euclid(100);
    match family {
        // Always `other` (CJK & most SE-Asian families).
        "ja" | "zh" | "ko" | "vi" | "th" | "lo" | "km" | "my" | "id" | "ms" => {
            PluralCategory::Other
        }
        // French (and French-like families such as Brazilian fractions):
        // 0 and 1 are `one`.
        "fr" => {
            if integral && (n == 0 || n == 1) {
                PluralCategory::One
            } else {
                PluralCategory::Other
            }
        }
        // Arabic: 0 zero, 1 one, 2 two, 3-10 few, 11-99 many.
        "ar" => {
            if !integral {
                PluralCategory::Other
            } else if n == 0 {
                PluralCategory::Zero
            } else if n == 1 {
                PluralCategory::One
            } else if n == 2 {
                PluralCategory::Two
            } else if (3..=10).contains(&mod100) {
                PluralCategory::Few
            } else if (11..=99).contains(&mod100) {
                PluralCategory::Many
            } else {
                PluralCategory::Other
            }
        }
        // Polish: 1 one; 2-4 (not 12-14) few; rest many.
        "pl" => {
            if !integral {
                PluralCategory::Other
            } else if n == 1 {
                PluralCategory::One
            } else if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
                PluralCategory::Few
            } else if mod10 <= 1 || mod10 >= 5 || (12..=14).contains(&mod100) {
                PluralCategory::Many
            } else {
                PluralCategory::Other
            }
        }
        // Russian/Ukrainian: 1 (not 11) one; 2-4 (not 12-14) few; rest many.
        "ru" | "uk" => {
            if !integral {
                PluralCategory::Other
            } else if mod10 == 1 && mod100 != 11 {
                PluralCategory::One
            } else if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
                PluralCategory::Few
            } else if mod10 == 0 || (5..=9).contains(&mod10) || (11..=14).contains(&mod100) {
                PluralCategory::Many
            } else {
                PluralCategory::Other
            }
        }
        // Bosnian/Croatian/Serbian: 1 one; 2-4 (not 12-14) few; other.
        "bs" | "hr" | "sr" => {
            if !integral {
                PluralCategory::Other
            } else if n == 1 {
                PluralCategory::One
            } else if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) && n != 1 {
                PluralCategory::Few
            } else {
                PluralCategory::Other
            }
        }
        // Welsh: 0 zero, 1 one, 2 two, 3 few, 6 many, else other.
        "cy" => {
            if !integral {
                PluralCategory::Other
            } else {
                match n {
                    0 => PluralCategory::Zero,
                    1 => PluralCategory::One,
                    2 => PluralCategory::Two,
                    3 => PluralCategory::Few,
                    6 => PluralCategory::Many,
                    _ => PluralCategory::Other,
                }
            }
        }
        // Irish: 1 one, 2 two, 3-6 few, 7-10 many, else other.
        "ga" => {
            if !integral {
                PluralCategory::Other
            } else {
                match n {
                    1 => PluralCategory::One,
                    2 => PluralCategory::Two,
                    x if (3..=6).contains(&x) => PluralCategory::Few,
                    x if (7..=10).contains(&x) => PluralCategory::Many,
                    _ => PluralCategory::Other,
                }
            }
        }
        // Lithuanian: 1 (not 11-19) one; 2-9 (not 11-19) few; else other.
        "lt" => {
            if !integral {
                PluralCategory::Other
            } else if mod10 == 1 && !(11..=19).contains(&mod100) {
                PluralCategory::One
            } else if (2..=9).contains(&mod10) && !(11..=19).contains(&mod100) {
                PluralCategory::Few
            } else {
                PluralCategory::Other
            }
        }
        // Latvian: 0 or 11-19 many; 1 (not 11) one; 0-inclusive zero; else other.
        "lv" => {
            if !integral {
                PluralCategory::Other
            } else if n == 0 || mod10 == 0 || (11..=19).contains(&mod100) {
                PluralCategory::Zero
            } else if mod10 == 1 && mod100 != 11 {
                PluralCategory::One
            } else {
                PluralCategory::Other
            }
        }
        // Macedonian: one for 1.
        "mk" => {
            if integral && mod10 == 1 {
                PluralCategory::One
            } else {
                PluralCategory::Other
            }
        }
        // Root rule (en-like): `one` for exactly 1 (integral only).
        _ => {
            if integral && n == 1 {
                PluralCategory::One
            } else {
                PluralCategory::Other
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TranslationEntry {
    Plain(String),
    Plural(PluralForms),
}

impl TranslationEntry {
    pub(crate) fn templates(&self) -> Vec<&str> {
        match self {
            Self::Plain(template) => vec![template.as_str()],
            Self::Plural(forms) => forms
                .zero
                .as_deref()
                .into_iter()
                .chain(forms.one.as_deref())
                .chain(forms.two.as_deref())
                .chain(forms.few.as_deref())
                .chain(forms.many.as_deref())
                .chain(Some(forms.other.as_str()))
                .collect(),
        }
    }

    /// Template used when no count is supplied to the placeholder;
    /// the `other` branch is the only count-less choice.
    pub(crate) fn fallback_template(&self) -> &str {
        match self {
            Self::Plain(template) => template.as_str(),
            Self::Plural(forms) => forms.other.as_str(),
        }
    }

    /// Selects the branch for `count` using CLDR rules for `locale`.
    pub(crate) fn for_count(&self, locale: &str, count: f64) -> &str {
        match self {
            Self::Plain(template) => template.as_str(),
            Self::Plural(forms) => {
                let category = select_plural_category(locale, count);
                match category {
                    PluralCategory::Zero => forms.zero.as_deref().unwrap_or(&forms.other),
                    PluralCategory::One => forms.one.as_deref().unwrap_or(&forms.other),
                    PluralCategory::Two => forms.two.as_deref().unwrap_or(&forms.other),
                    PluralCategory::Few => forms.few.as_deref().unwrap_or(&forms.other),
                    PluralCategory::Many => forms.many.as_deref().unwrap_or(&forms.other),
                    PluralCategory::Other => forms.other.as_str(),
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingSpec {
    pub key: String,
    pub ty_name: String,
    pub label: Option<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub default_value: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct WindowSnapRules {
    pub snap_to: Vec<String>,
    pub gap: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct WorkspaceRestoreSpec {
    pub persist_items: Vec<String>,
    pub restore_on_launch: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShortcutConflictSpec {
    pub strategy: String,
    pub log_conflicts: bool,
}

impl Default for ShortcutConflictSpec {
    fn default() -> Self {
        Self {
            strategy: "first_wins".to_string(),
            log_conflicts: true,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CommandHistory {
    pub undo_stack: Vec<HistoryEntry>,
    pub redo_stack: Vec<HistoryEntry>,
    pub max_depth: usize,
}

impl CommandHistory {
    pub fn new(max_depth: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_depth: max_depth.max(10),
        }
    }

    pub fn record(&mut self, entry: HistoryEntry) {
        if entry.undo_action.is_some() {
            self.undo_stack.push(entry);
            if self.undo_stack.len() > self.max_depth {
                self.undo_stack.remove(0);
            }
            self.redo_stack.clear();
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn pop_undo(&mut self) -> Option<HistoryEntry> {
        let entry = self.undo_stack.pop()?;
        self.redo_stack.push(entry.clone());
        Some(entry)
    }

    pub fn pop_redo(&mut self) -> Option<HistoryEntry> {
        let entry = self.redo_stack.pop()?;
        self.undo_stack.push(entry.clone());
        Some(entry)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionMetadata {
    pub label: Option<String>,
    pub shortcut: Option<String>,
    pub palette: bool,
    pub context_menu: bool,
    pub description: Option<String>,
    pub undo_action: Option<String>,
    pub redo_action: Option<String>,
    pub file_dialog: Option<FileDialogAction>,
    pub file_read: Option<FileReadAction>,
    pub file_write: Option<FileWriteAction>,
}

/// A standard file-read action: loads `path` (a String state holding a file
/// path) into `into` (a `String?` or String state) with UTF-8 contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileReadAction {
    pub path: String,
    pub into: String,
}

/// A standard file-write action: writes `from` (a String state) to the file
/// at `path` (a String state), reporting success through the optional
/// `status` Bool?/Bool state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileWriteAction {
    pub path: String,
    pub from: String,
    pub status: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileDialogOperation {
    PickFile,
    SaveFile,
    PickFolder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDialogAction {
    pub operation: FileDialogOperation,
    pub binding: String,
    pub title: Option<String>,
    pub filter_name: Option<String>,
    pub extensions: Vec<String>,
    pub directory: Option<String>,
    pub file_name: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct FileDialogCompletion {
    pub(crate) binding: String,
    pub(crate) path: Option<String>,
    /// Name of the action that launched this dialog, used to chain standard
    /// file I/O (file_read/file_write declared on the same action). Empty when
    /// the completion came from a host without action scoping (test hooks).
    #[serde(default)]
    pub(crate) launched_by: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct FileReadCompletion {
    pub(crate) into: String,
    pub(crate) content: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct FileWriteCompletion {
    pub(crate) status: String,
    pub(crate) success: bool,
}

pub(crate) const FILE_DIALOG_COMPLETION_PREFIX: &str = "__ame_file_dialog_completion__";
pub(crate) const FILE_READ_COMPLETION_PREFIX: &str = "__ame_file_read_completion__";
pub(crate) const FILE_WRITE_COMPLETION_PREFIX: &str = "__ame_file_write_completion__";

#[derive(Debug, Clone)]
pub(crate) struct Shortcut {
    pub key: String,
    pub modifiers: ShortcutModifiers,
    pub action: String,
}
