//! Namespace locks. Under `watt.server.ns.lockingMode=full` (the MSR 12.1
//! default) creating a node (serviceAdd, makeNode, a folder, moveNode) or
//! writing it with putNode locks it for the caller, and nothing releases the
//! lock: Designer users working with another account then find the node
//! "locked by another user". Verified on MSR 12.1 (2026-11-26).
//!
//! `LOCK_STATUS` (NSLockManager): 2 unlocked, 3 locked by you, 4 locked by
//! another user, 5 locked by the system.

use serde_json::{Map, Value, json};

pub(crate) const UNLOCKED: i64 = 2;
pub(crate) const LOCKED_BY_YOU: i64 = 3;

fn status_of(v: &Value) -> Option<i64> {
    let s = v.get("LOCK_STATUS")?;
    s.as_i64().or_else(|| s.as_str()?.trim().parse().ok())
}

fn status_text(status: i64) -> &'static str {
    match status {
        UNLOCKED => "not locked",
        LOCKED_BY_YOU => "locked by you",
        4 => "locked by another user (release it as that user or from the admin console)",
        5 => "locked by the system",
        _ => "unknown lock state",
    }
}

/// Inside `folder` (the folder itself or anything under it).
fn under(name: &str, folder: &str) -> bool {
    name == folder
        || name
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('.') || rest.starts_with(':'))
}

impl super::ISClient {
    pub(crate) async fn node_lock_status(&self, name: &str) -> Result<i64, String> {
        let v = self
            .invoke_post(
                "wm.server.ns:getNodeLockStatus",
                &json!({"node_nsName": name}),
            )
            .await?;
        status_of(&v).ok_or_else(|| format!("no LOCK_STATUS for {name}"))
    }

    pub(crate) async fn node_unlock_one(&self, name: &str) -> Result<(), String> {
        let v = self
            .invoke_post("wm.server.ns:unLockNode", &json!({"node_nsName": name}))
            .await?;
        let after = status_of(&v);
        if v.get("status").and_then(Value::as_str) == Some("true") || after == Some(UNLOCKED) {
            Ok(())
        } else {
            Err(format!(
                "IS kept the lock on {name} ({})",
                after.map_or("unknown state", status_text)
            ))
        }
    }

    /// Give back the lock a write took: unlock when the caller did not hold
    /// it before (`before` None = the node did not exist). Never fails the
    /// write: problems come back as `lock_warning`.
    pub(crate) async fn release_lock_taken(
        &self,
        name: &str,
        before: Option<i64>,
    ) -> Map<String, Value> {
        let mut out = Map::new();
        if before == Some(LOCKED_BY_YOU) {
            out.insert("lock".into(), json!("kept: you held it before this write"));
            return out;
        }
        match self.node_lock_status(name).await {
            Ok(LOCKED_BY_YOU) => match self.node_unlock_one(name).await {
                Ok(()) => {
                    out.insert("lock".into(), json!("released"));
                }
                Err(e) => {
                    out.insert(
                        "lock_warning".into(),
                        json!(format!("{name} stays locked by you: {e} (node_unlock)")),
                    );
                }
            },
            Ok(_) => {}
            Err(e) => {
                out.insert(
                    "lock_warning".into(),
                    json!(format!("lock state of {name} unknown: {e}")),
                );
            }
        }
        out
    }

    /// Nodes locked by the current user: name -> {OWNER, HOST, LOCK_TIME}.
    pub(crate) async fn locks_held(&self) -> Result<Map<String, Value>, String> {
        let v = self
            .invoke_post("wm.server.ns:getLockedNodesForUser", &json!({}))
            .await?;
        Ok(v.get("USER_LOCKS")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default())
    }

    /// node_unlock: release the caller's locks on `names` and/or everything
    /// under `folder`; other users' locks are reported, never forced.
    pub(crate) async fn node_unlock_report(
        &self,
        names: &[String],
        folder: Option<&str>,
        dry_run: bool,
    ) -> Result<Value, String> {
        let held = self.locks_held().await?;
        let mut targets: Vec<String> = names.iter().map(|n| n.trim().to_string()).collect();
        if let Some(f) = folder {
            targets.extend(held.keys().filter(|k| under(k, f)).cloned());
        }
        targets.retain(|t| !t.is_empty());
        // Children before their folders.
        targets.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        targets.dedup();
        let mut released = Vec::new();
        let mut not_yours = Map::new();
        let mut failed = Map::new();
        for t in &targets {
            if !held.contains_key(t) {
                let why = match self.node_lock_status(t).await {
                    Ok(s) => status_text(s).to_string(),
                    Err(e) => e,
                };
                not_yours.insert(t.clone(), json!(why));
                continue;
            }
            if dry_run {
                released.push(t.clone());
                continue;
            }
            match self.node_unlock_one(t).await {
                Ok(()) => released.push(t.clone()),
                Err(e) => {
                    failed.insert(t.clone(), json!(e));
                }
            }
        }
        released.sort();
        let mut out = json!({"dry_run": dry_run});
        out[if dry_run { "would_release" } else { "released" }] = json!(released);
        if !not_yours.is_empty() {
            out["not_locked_by_you"] = Value::Object(not_yours);
        }
        if !failed.is_empty() {
            out["failed"] = Value::Object(failed);
        }
        if !dry_run {
            let left = self.locks_held().await?;
            let scope_left: Vec<&String> = left
                .keys()
                .filter(|k| {
                    folder.is_some_and(|f| under(k, f))
                        || names.iter().any(|n| n.trim() == k.as_str())
                })
                .collect();
            out["still_locked_by_you"] = json!(scope_left);
        }
        if targets.is_empty() {
            out["note"] = json!("you hold no lock there");
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_matches_folder_and_children_only() {
        assert!(under("a.b", "a.b"));
        assert!(under("a.b.c", "a.b"));
        assert!(under("a.b:svc", "a.b"));
        assert!(!under("a.bc:svc", "a.b"));
        assert!(!under("a", "a.b"));
    }

    #[test]
    fn lock_status_reads_numbers_and_strings() {
        assert_eq!(status_of(&json!({"LOCK_STATUS": 3})), Some(3));
        assert_eq!(status_of(&json!({"LOCK_STATUS": "2"})), Some(2));
        assert_eq!(status_of(&json!({})), None);
    }
}
