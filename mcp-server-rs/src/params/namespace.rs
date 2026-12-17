use rmcp::schemars;
use serde::Deserialize;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NodeListParam {
    #[schemars(description = "Package name")]
    pub package: String,
    #[schemars(
        description = "Optional folder path (e.g., \"services.utils\"). Empty = package root."
    )]
    pub folder: Option<String>,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NodeNameParam {
    #[schemars(description = "Full namespace path (e.g., \"claudedemo.services:helloWorld\")")]
    #[serde(alias = "node_name", alias = "node_nsName")]
    pub name: String,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NodeDeleteParam {
    #[schemars(
        description = "Full namespace path of the service, document type or folder to delete"
    )]
    #[serde(alias = "node_name", alias = "node_nsName")]
    pub name: String,
    #[schemars(
        description = "Package that owns the node. Needed by IS for a FOLDER (a folder path can exist in several packages); inferred from the nodes under it, or above it, when omitted."
    )]
    #[serde(alias = "node_pkg", alias = "package_name")]
    pub package: Option<String>,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NodeUnlockParam {
    #[schemars(description = "Nodes to release (services, document types, folders...)")]
    pub names: Option<Vec<String>>,
    #[schemars(
        description = "Release every lock you hold on this folder and everything under it (e.g. the package root folder \"mypkg\")"
    )]
    pub folder: Option<String>,
    #[schemars(description = "Only list what would be released (default false)")]
    pub dry_run: Option<bool>,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FolderCreateParam {
    #[schemars(description = "Package name")]
    pub package: String,
    #[schemars(
        description = "Dot-separated folder path, WITHOUT the package name. The root folder of a package is the package name in lowercase, and everything nests under it: \"petstoreapi\", then \"petstoreapi.api\", then \"petstoreapi.api.pets\". Create each level with its own call -- parents are not created implicitly."
    )]
    pub folder_path: String,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}
