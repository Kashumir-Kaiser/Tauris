//! MCP operations on the same memberships and manual edges as the desktop map.
use super::*;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ConnectionQuery {
    kind: ItemKind,
    id: String,
    offset: Option<u32>,
    limit: Option<u16>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListItems {
    project_id: Option<String>,
    kind: Option<ItemKind>,
    query: Option<String>,
    standalone: Option<bool>,
    offset: Option<u32>,
    limit: Option<u16>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SaveProject {
    operation_id: String,
    group_id: Option<String>,
    /// For edits use the ID from get_context. Omit to create.
    id: Option<String>,
    name: String,
    /// Six-digit hex color including the leading #.
    color: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Placement {
    operation_id: String,
    group_id: Option<String>,
    project_id: String,
    kind: ItemKind,
    id: String,
    x: Option<f64>,
    y: Option<f64>,
    label: Option<String>,
    group: Option<String>,
    pinned: Option<bool>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Membership {
    operation_id: String,
    group_id: Option<String>,
    project_id: String,
    kind: ItemKind,
    id: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProjectItem {
    kind: ItemKind,
    id: String,
    x: Option<f64>,
    y: Option<f64>,
    label: Option<String>,
    group: Option<String>,
    pinned: Option<bool>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddItems {
    operation_id: String,
    group_id: Option<String>,
    project_id: String,
    #[schemars(length(min = 1, max = 100))]
    items: Vec<ProjectItem>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProjectLink {
    from_kind: ItemKind,
    from_id: String,
    to_kind: ItemKind,
    to_id: String,
    label: Option<String>,
    locator: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddLinks {
    operation_id: String,
    group_id: Option<String>,
    #[schemars(length(min = 1, max = 100))]
    links: Vec<ProjectLink>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Unlink {
    operation_id: String,
    group_id: Option<String>,
    from_kind: ItemKind,
    from_id: String,
    to_kind: ItemKind,
    to_id: String,
    locator: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocumentInfo {
    operation_id: String,
    group_id: Option<String>,
    id: String,
    title: String,
    word_target: u32,
    original_title: String,
    original_target: u32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum FocusKind {
    Project,
    Document,
    Deadline,
    Sheet,
    Source,
    Note,
    Issue,
    Entity,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetFocus {
    operation_id: String,
    group_id: Option<String>,
    kind: Option<FocusKind>,
    id: Option<String>,
}

pub(super) fn tools() -> Vec<Endpoint> {
    use Access::*;
    vec![
        endpoint::<ListItems>("list_items", Read,
            "Search existing items across the workspace or inside a project. Use the returned kind and id for map membership."),
        endpoint::<SaveProject>("save_project", Update,
            "Create a project with a name and #RRGGBB color, or supply its ID to rename or recolor it."),
        endpoint::<Placement>("add_project_item", Update,
            "Include an existing item on a project map. Use project_id personal for Personal. Optional layout fields change only this membership. Supply x and y together."),
        endpoint::<AddItems>("bulk_add_project_items", Update,
            "Add 1 to 100 existing items to a project map together. Each row can set a group, label, pinned flag and paired x/y coordinates. An invalid row rejects the whole batch."),
        endpoint::<AddLinks>("bulk_link_items", Create,
            "Add 1 to 100 labeled manual links together. Existing links keep their labels. Both endpoints must belong to the project to appear on its map. Use bulk_add_project_items for membership."),
        endpoint::<Placement>("save_position", Update,
            "Update a project map item's group, display label, pinned flag or paired x/y coordinates. Omitted fields stay unchanged. Use an empty string to clear a label or group."),
        endpoint::<Membership>("remove_project_item", Update,
            "Remove a shared membership from one map. The item is kept. Inherited membership and a source's last project cannot be removed."),
        endpoint::<Unlink>("unlink_items", Update,
            "Remove a manual workspace link with its original direction and locator. This affects every map showing that link. Automatic links are preserved."),
        endpoint::<SetFocus>("set_focus", Update,
            "Set ChatGPT focus to a project or item only on explicit request. Supply both kind and id, or omit both to clear focus."),
        endpoint::<DocumentInfo>("update_document_info", Update,
            "Rename a standalone draft or change its word goal. Include the original title and word target for conflict detection."),
    ]
}
