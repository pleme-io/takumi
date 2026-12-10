use crate::resolve::ResolvedOp;

/// A group of operations that form a CRUD set for a resource.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrudGroup {
    pub name: String,
    pub create: Option<ResolvedOp>,
    pub read: Option<ResolvedOp>,
    pub update: Option<ResolvedOp>,
    pub delete: Option<ResolvedOp>,
    pub list: Option<ResolvedOp>,
}

impl CrudGroup {
    /// Returns an iterator over all populated operations in the group.
    pub fn operations(&self) -> impl Iterator<Item = &ResolvedOp> {
        [
            self.create.as_ref(),
            self.read.as_ref(),
            self.update.as_ref(),
            self.delete.as_ref(),
            self.list.as_ref(),
        ]
        .into_iter()
        .flatten()
    }

    /// Returns the count of populated CRUD slots (0–5).
    #[must_use]
    pub fn operation_count(&self) -> usize {
        self.operations().count()
    }

    /// Returns `true` when all five CRUD slots are populated.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.operation_count() == 5
    }
}

/// Trait for customizing CRUD grouping logic.
///
/// Default implementation groups by HTTP method + path patterns.
/// Consumers can override for custom resource grouping strategies.
pub trait CrudGrouper: Send + Sync {
    /// Group operations into CRUD sets.
    #[must_use]
    fn group(&self, ops: &[ResolvedOp]) -> Vec<CrudGroup>;
}

/// Default grouper based on HTTP method + path patterns.
pub struct PathBasedGrouper;

impl CrudGrouper for PathBasedGrouper {
    fn group(&self, ops: &[ResolvedOp]) -> Vec<CrudGroup> {
        group_crud(ops)
    }
}

/// Group resolved operations into CRUD sets based on HTTP method + path patterns.
///
/// Groups operations by path prefix (e.g. `/pets` and `/pets/{id}` share a group).
#[must_use]
pub fn group_crud(ops: &[ResolvedOp]) -> Vec<CrudGroup> {
    let mut groups: indexmap::IndexMap<String, CrudGroup> = indexmap::IndexMap::new();

    for op in ops {
        let base_path = extract_base_path(&op.path);
        let resource_name = path_to_resource_name(&base_path);
        let is_collection = !op.path.contains('{');

        let group = groups
            .entry(resource_name.clone())
            .or_insert_with(|| CrudGroup {
                name: resource_name,
                create: None,
                read: None,
                update: None,
                delete: None,
                list: None,
            });

        match (op.method.as_str(), is_collection) {
            ("get", true) => group.list = Some(op.clone()),
            ("get", false) => group.read = Some(op.clone()),
            ("post", _) => group.create = Some(op.clone()),
            ("put" | "patch", _) => group.update = Some(op.clone()),
            ("delete", _) => group.delete = Some(op.clone()),
            _ => {}
        }
    }

    groups.into_values().collect()
}

/// Extract the base path without parameter segments.
/// `/pets/{petId}/toys/{toyId}` -> `/pets`
fn extract_base_path(path: &str) -> String {
    let result: String = path
        .split('/')
        .take_while(|seg| !seg.starts_with('{'))
        .collect::<Vec<_>>()
        .join("/");

    if result.is_empty() {
        "/".into()
    } else {
        result
    }
}

/// Convert a path to a resource name.
/// `/pets` -> `pets`, `/api/v1/users` -> `users`
fn path_to_resource_name(path: &str) -> String {
    path.rsplit('/')
        .find(|s| !s.is_empty())
        .unwrap_or("root")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_op(method: &str, path: &str, id: &str) -> ResolvedOp {
        ResolvedOp {
            id: Some(id.to_string()),
            method: method.to_string(),
            path: path.to_string(),
            summary: None,
            description: None,
            parameters: vec![],
            request_body: None,
            response_type: None,
            tags: vec![],
            extensions: crate::Extensions::new(),
        }
    }

    #[test]
    fn basic_crud_grouping() {
        let ops = vec![
            make_op("get", "/pets", "listPets"),
            make_op("post", "/pets", "createPet"),
            make_op("get", "/pets/{petId}", "getPet"),
            make_op("put", "/pets/{petId}", "updatePet"),
            make_op("delete", "/pets/{petId}", "deletePet"),
        ];
        let groups = group_crud(&ops);
        assert_eq!(groups.len(), 1);
        let g = &groups[0];
        assert_eq!(g.name, "pets");
        assert!(g.list.is_some());
        assert!(g.create.is_some());
        assert!(g.read.is_some());
        assert!(g.update.is_some());
        assert!(g.delete.is_some());
    }

    #[test]
    fn multiple_resources() {
        let ops = vec![
            make_op("get", "/pets", "listPets"),
            make_op("get", "/users", "listUsers"),
        ];
        let groups = group_crud(&ops);
        assert_eq!(groups.len(), 2);
    }

    #[test]
    fn extract_base_path_simple() {
        assert_eq!(extract_base_path("/pets"), "/pets");
        assert_eq!(extract_base_path("/pets/{petId}"), "/pets");
        assert_eq!(extract_base_path("/api/v1/pets/{petId}"), "/api/v1/pets");
    }

    #[test]
    fn path_to_resource_name_simple() {
        assert_eq!(path_to_resource_name("/pets"), "pets");
        assert_eq!(path_to_resource_name("/api/v1/users"), "users");
        assert_eq!(path_to_resource_name("/"), "root");
    }

    #[test]
    fn empty_ops() {
        let groups = group_crud(&[]);
        assert!(groups.is_empty());
    }

    #[test]
    fn patch_treated_as_update() {
        let ops = vec![make_op("patch", "/pets/{petId}", "patchPet")];
        let groups = group_crud(&ops);
        assert!(groups[0].update.is_some());
    }

    // ── CrudGrouper trait ────────────────────────────────────────

    #[test]
    fn path_based_grouper_delegates_to_group_crud() {
        let grouper = PathBasedGrouper;
        let ops = vec![
            make_op("get", "/pets", "listPets"),
            make_op("post", "/pets", "createPet"),
            make_op("get", "/pets/{petId}", "getPet"),
        ];
        let groups = grouper.group(&ops);
        assert_eq!(groups.len(), 1);
        assert!(groups[0].list.is_some());
        assert!(groups[0].create.is_some());
        assert!(groups[0].read.is_some());
    }

    // ── CRUD edge cases ─────────────────────────────────────────

    #[test]
    fn crud_nested_path() {
        let ops = vec![
            make_op("get", "/users/{userId}/posts", "listUserPosts"),
            make_op("post", "/users/{userId}/posts", "createUserPost"),
        ];
        let groups = group_crud(&ops);
        assert!(!groups.is_empty());
        // Nested resources group under the base path before the first param
        let user_group = groups.iter().find(|g| g.name == "users");
        assert!(user_group.is_some());
    }

    #[test]
    fn crud_api_versioned_path() {
        let ops = vec![
            make_op("get", "/api/v1/items", "listItems"),
            make_op("get", "/api/v1/items/{id}", "getItem"),
            make_op("delete", "/api/v1/items/{id}", "deleteItem"),
        ];
        let groups = group_crud(&ops);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "items");
        assert!(groups[0].list.is_some());
        assert!(groups[0].read.is_some());
        assert!(groups[0].delete.is_some());
    }

    #[test]
    fn crud_single_operation() {
        let ops = vec![make_op("get", "/health", "healthCheck")];
        let groups = group_crud(&ops);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "health");
        assert!(groups[0].list.is_some()); // GET on collection path
    }

    #[test]
    fn unknown_method_ignored() {
        let ops = vec![make_op("options", "/pets", "optionsPets")];
        let groups = group_crud(&ops);
        assert_eq!(groups.len(), 1);
        let g = &groups[0];
        assert!(g.list.is_none());
        assert!(g.create.is_none());
        assert!(g.read.is_none());
        assert!(g.update.is_none());
        assert!(g.delete.is_none());
    }

    #[test]
    fn head_method_ignored() {
        let ops = vec![make_op("head", "/pets", "headPets")];
        let groups = group_crud(&ops);
        assert_eq!(groups.len(), 1);
        assert!(groups[0].list.is_none());
    }

    #[test]
    fn put_on_collection_is_create() {
        let ops = vec![make_op("put", "/pets", "replacePets")];
        let groups = group_crud(&ops);
        assert!(groups[0].update.is_some());
    }

    #[test]
    fn delete_on_collection() {
        let ops = vec![make_op("delete", "/pets", "deleteAllPets")];
        let groups = group_crud(&ops);
        assert!(groups[0].delete.is_some());
    }

    #[test]
    fn post_on_resource_path() {
        let ops = vec![make_op("post", "/pets/{petId}", "doSomething")];
        let groups = group_crud(&ops);
        assert!(groups[0].create.is_some());
    }

    #[test]
    fn last_operation_wins_for_same_slot() {
        let ops = vec![
            make_op("get", "/pets", "listPets1"),
            make_op("get", "/pets", "listPets2"),
        ];
        let groups = group_crud(&ops);
        assert_eq!(groups.len(), 1);
        assert_eq!(
            groups[0].list.as_ref().unwrap().id.as_deref(),
            Some("listPets2")
        );
    }

    #[test]
    fn group_preserves_operation_data() {
        let mut op = make_op("get", "/pets", "listPets");
        op.summary = Some("List all pets".to_string());
        op.tags = vec!["pets".to_string()];
        let groups = group_crud(&[op]);
        let list = groups[0].list.as_ref().unwrap();
        assert_eq!(list.summary.as_deref(), Some("List all pets"));
        assert_eq!(list.tags, vec!["pets"]);
    }

    #[test]
    fn extract_base_path_root_only() {
        assert_eq!(extract_base_path("/"), "/");
    }

    #[test]
    fn extract_base_path_param_at_start() {
        assert_eq!(extract_base_path("/{id}"), "/");
    }

    #[test]
    fn extract_base_path_deeply_nested() {
        assert_eq!(
            extract_base_path("/api/v1/users/{userId}/posts/{postId}/comments"),
            "/api/v1/users"
        );
    }

    #[test]
    fn path_to_resource_name_empty() {
        assert_eq!(path_to_resource_name(""), "root");
    }

    #[test]
    fn path_to_resource_name_single_segment() {
        assert_eq!(path_to_resource_name("items"), "items");
    }

    #[test]
    fn multiple_resource_groups_independent() {
        let ops = vec![
            make_op("get", "/pets", "listPets"),
            make_op("post", "/pets", "createPet"),
            make_op("get", "/users", "listUsers"),
            make_op("post", "/users", "createUser"),
            make_op("get", "/orders", "listOrders"),
        ];
        let groups = group_crud(&ops);
        assert_eq!(groups.len(), 3);
        let pets = groups.iter().find(|g| g.name == "pets").unwrap();
        assert!(pets.list.is_some());
        assert!(pets.create.is_some());
        let users = groups.iter().find(|g| g.name == "users").unwrap();
        assert!(users.list.is_some());
        assert!(users.create.is_some());
        let orders = groups.iter().find(|g| g.name == "orders").unwrap();
        assert!(orders.list.is_some());
        assert!(orders.create.is_none());
    }

    #[test]
    fn crud_group_name_field() {
        let ops = vec![make_op("get", "/api/v2/widgets", "listWidgets")];
        let groups = group_crud(&ops);
        assert_eq!(groups[0].name, "widgets");
    }

    #[test]
    fn crud_grouper_trait_object() {
        let grouper: Box<dyn CrudGrouper> = Box::new(PathBasedGrouper);
        let ops = vec![make_op("get", "/pets", "listPets")];
        let groups = grouper.group(&ops);
        assert_eq!(groups.len(), 1);
    }

    // ── CrudGroup helper methods ─────────────────────────────────

    #[test]
    fn crud_group_operations_iterator() {
        let ops = vec![
            make_op("get", "/pets", "listPets"),
            make_op("post", "/pets", "createPet"),
            make_op("get", "/pets/{petId}", "getPet"),
        ];
        let groups = group_crud(&ops);
        let g = &groups[0];
        assert_eq!(g.operations().count(), 3);
    }

    #[test]
    fn crud_group_operation_count() {
        let ops = vec![
            make_op("get", "/pets", "listPets"),
            make_op("post", "/pets", "createPet"),
        ];
        let groups = group_crud(&ops);
        assert_eq!(groups[0].operation_count(), 2);
    }

    #[test]
    fn crud_group_is_complete() {
        let ops = vec![
            make_op("get", "/pets", "listPets"),
            make_op("post", "/pets", "createPet"),
            make_op("get", "/pets/{petId}", "getPet"),
            make_op("put", "/pets/{petId}", "updatePet"),
            make_op("delete", "/pets/{petId}", "deletePet"),
        ];
        let groups = group_crud(&ops);
        assert!(groups[0].is_complete());
    }

    #[test]
    fn crud_group_not_complete() {
        let ops = vec![make_op("get", "/pets", "listPets")];
        let groups = group_crud(&ops);
        assert!(!groups[0].is_complete());
    }

    #[test]
    fn crud_group_empty_operations_count() {
        let ops = vec![make_op("options", "/pets", "optionsPets")];
        let groups = group_crud(&ops);
        assert_eq!(groups[0].operation_count(), 0);
    }

    // ── CrudGroup operations iterator order ─────────────────────

    #[test]
    fn crud_group_operations_yields_in_create_read_update_delete_list_order() {
        let ops = vec![
            make_op("get", "/pets", "listPets"),
            make_op("post", "/pets", "createPet"),
            make_op("get", "/pets/{petId}", "getPet"),
            make_op("put", "/pets/{petId}", "updatePet"),
            make_op("delete", "/pets/{petId}", "deletePet"),
        ];
        let groups = group_crud(&ops);
        let g = &groups[0];
        let ids: Vec<Option<&str>> = g.operations().map(|o| o.id.as_deref()).collect();
        // Order is: create, read, update, delete, list (as defined in operations())
        assert_eq!(
            ids,
            vec![
                Some("createPet"),
                Some("getPet"),
                Some("updatePet"),
                Some("deletePet"),
                Some("listPets"),
            ]
        );
    }

    // ── CrudGroup with only update and delete ───────────────────

    #[test]
    fn crud_group_partial_update_and_delete_only() {
        let ops = vec![
            make_op("put", "/items/{id}", "updateItem"),
            make_op("delete", "/items/{id}", "deleteItem"),
        ];
        let groups = group_crud(&ops);
        assert_eq!(groups.len(), 1);
        let g = &groups[0];
        assert!(g.create.is_none());
        assert!(g.read.is_none());
        assert!(g.update.is_some());
        assert!(g.delete.is_some());
        assert!(g.list.is_none());
        assert_eq!(g.operation_count(), 2);
        assert!(!g.is_complete());
    }

    // ── CrudGroup with exactly 4 ops is not complete ────────────

    #[test]
    fn crud_group_four_ops_is_not_complete() {
        let ops = vec![
            make_op("get", "/pets", "listPets"),
            make_op("post", "/pets", "createPet"),
            make_op("get", "/pets/{petId}", "getPet"),
            make_op("delete", "/pets/{petId}", "deletePet"),
        ];
        let groups = group_crud(&ops);
        assert_eq!(groups[0].operation_count(), 4);
        assert!(!groups[0].is_complete());
    }

    // ── CrudGroup equality and clone ────────────────────────────

    #[test]
    fn crud_group_clone_equals_original() {
        let ops = vec![
            make_op("get", "/pets", "listPets"),
            make_op("post", "/pets", "createPet"),
        ];
        let groups = group_crud(&ops);
        let cloned = groups[0].clone();
        assert_eq!(groups[0], cloned);
    }

    #[test]
    fn crud_group_different_groups_not_equal() {
        let ops1 = vec![make_op("get", "/pets", "listPets")];
        let ops2 = vec![make_op("get", "/users", "listUsers")];
        let g1 = &group_crud(&ops1)[0];
        let g2 = &group_crud(&ops2)[0];
        assert_ne!(g1, g2);
    }

    // ── CRUD grouping: PATCH vs PUT on same resource ────────────

    #[test]
    fn patch_overwrites_put_for_update_slot() {
        let ops = vec![
            make_op("put", "/items/{id}", "replaceItem"),
            make_op("patch", "/items/{id}", "patchItem"),
        ];
        let groups = group_crud(&ops);
        // PATCH comes after PUT, so it should overwrite
        assert_eq!(
            groups[0].update.as_ref().unwrap().id.as_deref(),
            Some("patchItem")
        );
    }

    // ── CRUD grouping: multiple subresources ────────────────────

    #[test]
    fn nested_subresources_group_under_parent() {
        let ops = vec![
            make_op("get", "/users/{userId}/posts", "listUserPosts"),
            make_op("post", "/users/{userId}/posts", "createUserPost"),
            make_op("get", "/users/{userId}/comments", "listUserComments"),
        ];
        let groups = group_crud(&ops);
        // All group under "users" since base path extraction stops at first param
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "users");
    }

    // ── PathBasedGrouper trait ───────────────────────────────────

    #[test]
    fn path_based_grouper_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<PathBasedGrouper>();
    }

    #[test]
    fn crud_grouper_as_trait_object() {
        let grouper: Box<dyn CrudGrouper> = Box::new(PathBasedGrouper);
        let ops = vec![
            make_op("get", "/pets", "listPets"),
            make_op("post", "/pets", "createPet"),
            make_op("get", "/pets/{petId}", "getPet"),
            make_op("put", "/pets/{petId}", "updatePet"),
            make_op("delete", "/pets/{petId}", "deletePet"),
        ];
        let groups = grouper.group(&ops);
        assert_eq!(groups.len(), 1);
        assert!(groups[0].is_complete());
    }

    // ── extract_base_path edge cases ────────────────────────────

    #[test]
    fn extract_base_path_no_leading_slash() {
        assert_eq!(extract_base_path("pets"), "pets");
    }

    #[test]
    fn extract_base_path_double_slash() {
        assert_eq!(extract_base_path("//items"), "//items");
    }

    // ── path_to_resource_name edge cases ────────────────────────

    #[test]
    fn path_to_resource_name_trailing_slash() {
        assert_eq!(path_to_resource_name("/items/"), "items");
    }

    #[test]
    fn path_to_resource_name_deeply_nested() {
        assert_eq!(
            path_to_resource_name("/api/v1/org/teams/members"),
            "members"
        );
    }
}
