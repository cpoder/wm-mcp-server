use serde::Deserialize;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NsDepNodeParam {
    #[schemars(
        description = "Fully qualified node name (e.g. \"mypkg.services:myService\"). ns_dep_get_dependents also accepts a folder (\"mypkg.services\"): every node under it is checked and only users OUTSIDE the folder count."
    )]
    #[serde(alias = "name", alias = "node_nsName")]
    pub node_name: String,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NsDepUnresolvedParam {
    #[schemars(
        description = "Package whose nodes to check (all of them). Give this or node_name."
    )]
    pub package_name: Option<String>,
    #[schemars(
        description = "A node, or a folder (every node under it), to check instead of a whole package"
    )]
    pub node_name: Option<String>,
    #[schemars(
        description = "true: counts only (missing name -> number of nodes holding it), for big packages. Default false: one entry per problem with its holder, paths and the checked nodes reaching it."
    )]
    pub summary: Option<bool>,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NsDepSearchParam {
    #[schemars(
        description = "Text the node name must contain (case-insensitive, taken literally)"
    )]
    pub search_string: String,
    #[schemars(
        description = "Node type filter: service, flow, java, document_type, specification (omit for all)"
    )]
    pub node_type: Option<String>,
    #[schemars(description = "Only nodes of this package (exact, case-sensitive name)")]
    pub package_name: Option<String>,
    #[schemars(
        description = "Maximum results returned (default 200, max 2000); `count` gives the total"
    )]
    pub limit: Option<usize>,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NsDepRefactorParam {
    #[schemars(
        description = "Current fully qualified name of the node (\"folder.sub:name\"); folders cannot be renamed this way"
    )]
    pub old_name: String,
    #[schemars(
        description = "New fully qualified name. Missing intermediate folders are created by IS; a missing TOP-LEVEL folder is refused (it almost always means a package-name prefix). Same as old_name with target_package = move to another package."
    )]
    pub new_name: String,
    #[schemars(description = "Package to move the node into (default: stays in its package)")]
    pub target_package: Option<String>,
    #[schemars(
        description = "Rewrite every reference to the node (INVOKE targets, signature document references, typed map paths). Default true; false leaves the dependents pointing to a missing node."
    )]
    pub update_references: Option<bool>,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}
