use rmcp::schemars;
use serde::Deserialize;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct JwtIssuerCreateParam {
    #[schemars(
        description = "JSON string with JWT issuer settings: issuer, alias, jwksUrl, description"
    )]
    pub settings: String,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct JwtIssuerNameParam {
    #[schemars(description = "Issuer, as given in `issuer` (often a URL), not its alias")]
    pub issuer_name: String,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct JwtSettingsUpdateParam {
    #[schemars(
        description = "JSON string with JWT global settings: audience, maxGlobalSkew, jwtPublicKeysSyncInterval"
    )]
    pub settings: String,
    #[schemars(description = "Target IS instance name (omit for default)")]
    pub instance: Option<String>,
}
