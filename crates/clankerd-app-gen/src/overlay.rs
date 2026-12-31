use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Overlay {
    pub constants: Constants,
    pub status_words: StatusWords,
    pub texts: Texts,
    #[serde(default)]
    pub diagnostics: Vec<DiagnosticText>,
    pub pages: Vec<Page>,
    pub menus: Vec<Menu>,
    pub context_menus: Vec<ContextMenu>,
    pub arguments: BTreeMap<String, ArgumentPlacement>,
    pub forms: BTreeMap<String, Form>,
    pub inspector: Vec<InspectorSection>,
    pub exclusions: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Constants {
    pub refresh_interval: u32,
    /// The guest memory clankerd raises smaller values to; the contract does not say.
    pub min_memory: u64,
}

/// GUI wording the contract does not carry. `{size}` is the minimum memory.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Texts {
    pub memory_raised: String,
    /// `{id}` is the image ID.
    pub image_tagged_twice: String,
    /// `{id}` is the image ID, `{count}` the number of references.
    pub image_tagged_many: String,
    /// `{name}` is the machine a batch could not find.
    pub machine_removed_elsewhere: String,
}

/// How an error of `kind` on `argument`'s value reads in the app. `{value}` is the value the error names.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiagnosticText {
    pub argument: String,
    pub kind: String,
    pub text: String,
    /// The same finding shown while the user types, when the app can know it before the call.
    pub live: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusWords {
    pub state: BTreeMap<String, String>,
    pub workload_exited: String,
    pub starting: String,
    pub stopping: String,
    pub removing: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub id: String,
    pub title: String,
    pub section: String,
    pub symbol: String,
    pub list: Option<String>,
    pub key: Option<String>,
    #[serde(default)]
    pub args: BTreeMap<String, bool>,
    pub expand: Option<String>,
    pub columns: Vec<Column>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub id: String,
    pub label: String,
    pub field: Option<String>,
    pub argument: Option<String>,
    pub derived: Option<Derived>,
    /// Points; the others share the rest, the first most of all.
    pub width: Option<u32>,
    #[serde(default)]
    pub format: Format,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Derived {
    StatusWord,
    Members,
    Users,
    NetworkName,
    StartsAfterCreating,
}

impl Derived {
    pub fn case(self) -> &'static str {
        match self {
            Self::StatusWord => ".statusWord",
            Self::Members => ".members",
            Self::Users => ".users",
            Self::NetworkName => ".networkName",
            Self::StartsAfterCreating => ".startsAfterCreating",
        }
    }
}

#[derive(Deserialize, Default, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    #[default]
    Text,
    Bytes,
    List,
    ShortId,
    Time,
    Subnets,
    /// Network rows only: the mode word, with the bridge interface.
    NetworkMode,
    /// Network rows only: subnets, a dash for a bridged network.
    NetworkSubnets,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InspectorSection {
    pub section: String,
    pub id: Option<String>,
    pub fields: Vec<InspectorField>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum InspectorField {
    Path(String),
    Detail(InspectorDetail),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InspectorDetail {
    pub field: String,
    pub label: Option<String>,
    pub format: Option<InspectorFormat>,
    #[serde(default)]
    pub copy: bool,
    pub empty: Option<String>,
    /// Machine statuses in which the field shows; all when absent.
    pub statuses: Option<Vec<String>>,
}

impl InspectorSection {
    pub fn id(&self) -> String {
        self.id
            .clone()
            .unwrap_or_else(|| self.section.to_lowercase())
    }
}

impl InspectorField {
    pub fn path(&self) -> &str {
        match self {
            Self::Path(path) => path,
            Self::Detail(detail) => &detail.field,
        }
    }
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InspectorFormat {
    Bytes,
    Time,
    Workload,
    Mount,
    Socket,
    Route,
    Command,
    Subnet,
    Count,
    /// Machine only: the status word the table shows.
    StatusWord,
    /// Network only: the mode word the table shows.
    NetworkMode,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Menu {
    pub id: String,
    pub title: String,
    pub role: Option<Role>,
    pub items: Vec<Item>,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Window,
    Help,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    #[serde(default)]
    pub separator: bool,
    pub id: Option<String>,
    pub label: Option<String>,
    pub key: Option<String>,
    pub selector: Option<String>,
    #[serde(default)]
    pub actions: Vec<String>,
    #[serde(default)]
    pub submenu: bool,
    #[serde(default)]
    pub alternate: bool,
    pub active_label: Option<String>,
    pub selection: Option<Selection>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub statuses: Vec<String>,
    #[serde(default)]
    pub exactly_one: bool,
    #[serde(default)]
    pub allow_pending: bool,
    #[serde(default)]
    pub workload_runs: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextMenu {
    pub pages: Vec<String>,
    /// A whole menu's items, or `items`.
    pub menu: Option<String>,
    #[serde(default)]
    pub items: Vec<ContextItem>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum ContextItem {
    /// `menu.item`: an item of a menu.
    Reference(String),
    /// An item that only this context menu has.
    Own(Item),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArgumentPlacement {
    pub component: String,
    pub tab: Option<String>,
    pub label: String,
    /// Replaces the contract's accepted values as the form's choices.
    #[serde(default)]
    pub choices: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Form {
    pub title: String,
    pub confirm: String,
    pub tabs: Vec<String>,
    pub fields: Vec<String>,
    /// Fields of another action, shown read-only in this form's order.
    #[serde(default)]
    pub fixed: Vec<String>,
}
