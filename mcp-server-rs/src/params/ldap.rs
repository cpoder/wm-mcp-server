use rmcp::schemars;
use serde::Deserialize;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct LdapServerSettingsParam {
    #[schemars(
        description = "JSON string with LDAP server settings: url, prin, cred, timeout, poolmin, poolmax, useaf, dnprefix, dnsuffix, uidprop, userrootdn, useremail, group, mattr, gidprop, grouprootdn; and index to edit"
    )]
    pub settings: String,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct LdapServerNameParam {
    #[schemars(
        description = "URL of the LDAP server, or its position in ConfiguredServers (from 0)"
    )]
    pub server_name: String,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}
