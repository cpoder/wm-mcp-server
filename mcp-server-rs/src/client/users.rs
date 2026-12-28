use super::restricted::{self, is_restricted, names, no_admin_api, pick, segment, succeeded};
use serde_json::{Value, json};

/// Short answer of a write: what was done and what the server said about it.
/// The administration services also give back their input (password included)
/// and the list of every user or group.
fn done(status: &str, key: &str, name: &str, said: &Value) -> Value {
    let mut out = json!({"status": status, key: name});
    if let Some(m) = said
        .get("message")
        .and_then(Value::as_str)
        .filter(|m| !m.is_empty())
    {
        out["message"] = json!(m);
    }
    out
}

/// `what` only works through the Administrator API: the old service answers
/// HTTP 200 without doing it when it is called with JSON.
fn admin_api_only(what: &str, err: String) -> String {
    if no_admin_api(&err) {
        format!(
            "{what} needs the Administrator API (/admin/...), which this server does not have: \
             use its administration pages. Server said: {err}"
        )
    } else {
        err
    }
}

const ADMINISTRATORS: &str = "Administrators";

/// The server lets an administrator leave the Administrators group: the MCP
/// server would then lose every right, and nobody might be left to put it back.
fn stays_administrator(me: &str, now: &[String], wanted: &[String]) -> Result<(), String> {
    if now.iter().any(|u| u == me) && !wanted.iter().any(|u| u == me) {
        return Err(format!(
            "refused: {me} is the account this MCP server works with, and it would no longer be an \
             administrator. Keep it in the list."
        ));
    }
    Ok(())
}

impl super::ISClient {
    pub async fn user_list(&self) -> Result<Value, String> {
        match self.invoke_get("wm.server.access:userList").await {
            Err(e) if is_restricted(&e) => {
                let v = self.admin_get("/admin/user/?expand=true").await?;
                Ok(restricted::users(&v))
            }
            r => r,
        }
    }

    pub async fn user_add(&self, username: &str, password: &str) -> Result<Value, String> {
        let account = json!({"username": username, "password": password});
        let said = match self.invoke_post("wm.server.access:userAdd", &account).await {
            Err(e) if is_restricted(&e) => self.admin_post("/admin/user/", &account).await?,
            r => succeeded(r?)?,
        };
        Ok(done("created", "username", username, &said))
    }

    pub async fn user_delete(&self, username: &str) -> Result<Value, String> {
        let said = match self
            .invoke_post(
                "wm.server.access:userDelete",
                &json!({"username": username}),
            )
            .await
        {
            Err(e) if is_restricted(&e) => {
                self.admin_delete(&format!("/admin/user/{}", segment(username)?))
                    .await?
            }
            r => succeeded(r?)?,
        };
        Ok(done("deleted", "username", username, &said))
    }

    /// `wm.server.access:setUserDisabled` leaves the account as it is when it
    /// is called over HTTP, whatever the input: Administrator API.
    pub async fn user_set_disabled(&self, username: &str, disabled: bool) -> Result<Value, String> {
        if disabled && username == self.username {
            return Err(format!(
                "refused: {username} is the account this MCP server works with"
            ));
        }
        let action = if disabled { "disable" } else { "enable" };
        let v = self
            .admin_post(
                &format!("/admin/user/{}?action={action}", segment(username)?),
                &json!({}),
            )
            .await
            .map_err(|e| admin_api_only("enabling or disabling a user", e))?;
        if v.get("enabled").and_then(Value::as_bool) != Some(!disabled) {
            return Err(format!("the server did not {action} {username}"));
        }
        Ok(json!({"status": format!("{action}d"), "username": username}))
    }

    pub async fn group_list(&self) -> Result<Value, String> {
        match self.invoke_get("wm.server.access:groupList").await {
            Err(e) if is_restricted(&e) => {
                let v = self.admin_get("/admin/group/?expand=true").await?;
                Ok(restricted::groups(&v))
            }
            r => r,
        }
    }

    pub async fn group_add(&self, groupname: &str) -> Result<Value, String> {
        let said = self
            .invoke_post(
                "wm.server.access:groupAdd",
                &json!({"groupname": groupname}),
            )
            .await?;
        Ok(done("created", "groupname", groupname, &succeeded(said)?))
    }

    pub async fn group_delete(&self, groupname: &str) -> Result<Value, String> {
        let said = match self
            .invoke_post(
                "wm.server.access:groupDelete",
                &json!({"groupname": groupname}),
            )
            .await
        {
            Err(e) if is_restricted(&e) => {
                self.admin_delete(&format!("/admin/group/{}", segment(groupname)?))
                    .await?
            }
            r => succeeded(r?)?,
        };
        Ok(done("deleted", "groupname", groupname, &said))
    }

    /// `wm.server.access:groupChange` ignores a JSON list (HTTP 200, same
    /// members as before): Administrator API. PATCH ignores an empty list, and
    /// PUT is refused for the predefined groups: PUT only to empty a group. The
    /// answer holds the members really stored.
    pub async fn group_change(&self, groupname: &str, membership: &Value) -> Result<Value, String> {
        if !membership.is_array() {
            return Err(
                "membership must be a JSON array of user names ([] to empty the group)".to_string(),
            );
        }
        let mut wanted = names(membership)?;
        wanted.sort();
        wanted.dedup();
        let path = format!("/admin/group/{}", segment(groupname)?);
        let only_api = |e| admin_api_only("changing the members of a group", e);
        if groupname == ADMINISTRATORS {
            let now = names(&self.admin_get(&path).await.map_err(only_api)?["users"])?;
            stays_administrator(&self.username, &now, &wanted)?;
        }
        let body = json!({"users": wanted});
        let v = if wanted.is_empty() {
            self.admin_put(&path, &body).await
        } else {
            self.admin_patch(&path, &body).await
        }
        .map_err(only_api)?;
        let mut now = names(&v["users"])?;
        now.sort();
        if now != wanted {
            return Err(format!(
                "the server kept other members in {groupname}: {}",
                now.join(", ")
            ));
        }
        Ok(json!({"status": "changed", "groupname": groupname, "membership": now}))
    }

    pub async fn acl_list(&self) -> Result<Value, String> {
        self.invoke_get("wm.server.access:aclList").await
    }

    async fn acl_names(&self) -> Result<Vec<String>, String> {
        let v = self.acl_list().await?;
        Ok(v.get("aclgroups")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|g| g.get("name").and_then(Value::as_str))
            .map(str::to_string)
            .collect())
    }

    /// `wm.server.access:aclAdd` does not read `aclName` nor JSON lists (it
    /// used to create an ACL without a name): Administrator API, which also
    /// checks that the groups exist.
    pub async fn acl_add(&self, settings: &Value) -> Result<Value, String> {
        let name = pick(settings, &["aclName", "name"])
            .and_then(|v| v.as_str().map(|s| s.trim().to_string()))
            .filter(|n| !n.is_empty())
            .ok_or("aclName is required")?;
        let of = |keys: &[&str]| names(&pick(settings, keys).unwrap_or_default());
        let (allow, deny) = (of(&["allowList", "allow"])?, of(&["denyList", "deny"])?);
        self.admin_post(
            "/admin/acl/",
            &json!({"name": name, "allow": allow, "deny": deny}),
        )
        .await
        .map_err(|e| admin_api_only("creating an ACL", e))?;
        Ok(json!({"status": "created", "aclName": name, "allowList": allow, "denyList": deny}))
    }

    /// `wm.server.access:aclDelete` does not read `aclName` (it looks for an
    /// ACL without a name and answers HTTP 200): Administrator API.
    pub async fn acl_delete(&self, acl_name: &str) -> Result<Value, String> {
        self.admin_delete(&format!("/admin/acl/{}", segment(acl_name)?))
            .await
            .map_err(|e| admin_api_only("deleting an ACL", e))?;
        Ok(json!({"status": "deleted", "aclName": acl_name}))
    }

    pub async fn account_locking_get(&self) -> Result<Value, String> {
        match self
            .invoke_get("wm.server.access:getAccountLockingSettings")
            .await
        {
            Err(e) if is_restricted(&e) => {
                let v = self.admin_get("/admin/account/locking").await?;
                Ok(restricted::account_locking(&v))
            }
            r => r,
        }
    }

    pub async fn disabled_user_list(&self) -> Result<Value, String> {
        self.invoke_get("wm.server.access:getDisabledUserList")
            .await
    }

    // ── ACL Extended ─────────────────────────────────────────────

    /// `wm.server.access:aclAssign(target, acl?, browseaclgroup?, readaclgroup?,
    /// writeaclgroup?)` -- `acl` is the EXECUTE ACL. The service answers
    /// HTTP 200 whatever happens and only its `message` tells the truth
    /// (`Changed permissions for <node>` on success; with the wrong parameter
    /// names it used to say `Cannot invoke NSName.getFullName() because
    /// "nsName" is null` and change nothing). The node is read back through
    /// `getNodeNameListForAcl` to prove the execute ACL took.
    pub async fn acl_assign(
        &self,
        node_name: &str,
        acl_name: &str,
        browse_acl: Option<&str>,
        read_acl: Option<&str>,
        write_acl: Option<&str>,
    ) -> Result<Value, String> {
        // IS stores ANY name as the ACL, existing or not, and the node then
        // answers 403 to everyone: check the names against aclList first.
        let known = self.acl_names().await?;
        for name in [Some(acl_name), browse_acl, read_acl, write_acl]
            .into_iter()
            .flatten()
        {
            if !name.is_empty() && !known.iter().any(|k| k == name) {
                return Err(format!(
                    "ACL \"{name}\" does not exist (IS would store it anyway and lock the node out); existing ACLs: {}",
                    known.join(", ")
                ));
            }
        }
        let mut payload = json!({"target": node_name, "acl": acl_name});
        for (key, value) in [
            ("browseaclgroup", browse_acl),
            ("readaclgroup", read_acl),
            ("writeaclgroup", write_acl),
        ] {
            if let Some(v) = value.filter(|v| !v.is_empty()) {
                payload[key] = json!(v);
            }
        }
        let v = self
            .invoke_post("wm.server.access:aclAssign", &payload)
            .await?;
        let message = v
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if !message.starts_with("Changed permissions") {
            return Err(format!(
                "aclAssign did not change {node_name}: IS answered \"{message}\" (does the node exist? is \"{acl_name}\" an existing ACL? see acl_list)"
            ));
        }
        let listed = self
            .acl_get_nodes_for_acl(acl_name)
            .await
            .ok()
            .and_then(|l| {
                l.get("nameList")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().any(|n| n.as_str() == Some(node_name)))
            });
        let mut out = json!({
            "status": "assigned",
            "node": node_name,
            "execute_acl": acl_name,
            "message": message,
        });
        if let Some(b) = browse_acl {
            out["browse_acl"] = json!(b);
        }
        if let Some(r) = read_acl {
            out["read_acl"] = json!(r);
        }
        if let Some(w) = write_acl {
            out["write_acl"] = json!(w);
        }
        if let Some(seen) = listed {
            out["verified"] = json!(seen);
        }
        Ok(out)
    }

    /// `wm.server.access:getNodeNameListForAcl(acl)` -> `nameList`.
    pub async fn acl_get_nodes_for_acl(&self, acl_name: &str) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.access:getNodeNameListForAcl",
            &json!({"acl": acl_name}),
        )
        .await
    }

    pub async fn acl_get_default_access(&self) -> Result<Value, String> {
        self.invoke_get("wm.server.access:getDefaultAccess").await
    }

    pub async fn acl_set_default_access(&self, settings: &Value) -> Result<Value, String> {
        self.invoke_post("wm.server.access:setDefaultAccess", settings)
            .await
    }

    // ── Account Locking Extended ─────────────────────────────────

    pub async fn account_locking_update(&self, settings: &Value) -> Result<Value, String> {
        self.invoke_post("wm.server.access:updateAccountLockingSettings", settings)
            .await
    }

    pub async fn account_locking_reset(&self) -> Result<Value, String> {
        self.invoke_post("wm.server.access:resetAccountLockingSettings", &json!({}))
            .await
    }

    pub async fn account_locked_list(&self) -> Result<Value, String> {
        self.invoke_get("wm.server.access:listLockedAccounts").await
    }

    pub async fn account_unlock(&self, username: &str) -> Result<Value, String> {
        self.invoke_post(
            "wm.server.access:unlockAccount",
            &json!({"userName": username}),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_answers_without_the_password_nor_the_other_users() {
        // Answer of wm.server.access:userAdd on a 12.1 server, shortened.
        let said = json!({"username":"zz","password":"clear","success":true,"message":"","users":[{"name":"Administrator"}]});
        assert_eq!(
            done("created", "username", "zz", &said),
            json!({"status": "created", "username": "zz"})
        );
    }

    #[test]
    fn the_working_account_stays_an_administrator() {
        let of = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let now = of(&["Administrator", "zz"]);
        assert!(stays_administrator("Administrator", &now, &of(&["zz"])).is_err());
        assert!(stays_administrator("Administrator", &now, &of(&[])).is_err());
        assert!(stays_administrator("Administrator", &now, &of(&["Administrator"])).is_ok());
        // Administrator through another group or an LDAP role: not concerned.
        assert!(stays_administrator("other", &now, &of(&["zz"])).is_ok());
    }
}
