use serde_json::{Value, json};

impl super::ISClient {
    pub async fn scheduler_state(&self) -> Result<Value, String> {
        self.invoke_get("wm.server.schedule:getSchedulerState")
            .await
    }

    pub async fn scheduler_task_list(&self) -> Result<Value, String> {
        self.invoke_get("wm.server.schedule:getUserTaskList").await
    }

    /// `wm.server.schedule:addTask`, with the two traps of that service fixed:
    /// `interval` is in SECONDS (IS multiplies it by 1000), and a task without
    /// `runAsUser` runs with no rights ([ISS.0084.9004] Access Denied, seen
    /// only in lastError). The task is read back with getUserTask; when its
    /// first run is due within a minute, the outcome of that run is awaited
    /// and a lastError fails the call.
    pub async fn scheduler_task_add(&self, settings: &Value) -> Result<Value, String> {
        let (payload, notes) = self.schedule_payload(settings, true)?;
        let added = self
            .invoke_post("wm.server.schedule:addTask", &payload)
            .await?;
        let oid = added
            .get("oid")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("addTask answered without an oid: {added}"))?
            .to_string();
        self.schedule_readback(&oid, notes).await
    }

    /// Normalise addTask / updateTask settings; returns the payload and notes.
    fn schedule_payload(
        &self,
        settings: &Value,
        adding: bool,
    ) -> Result<(Value, Vec<String>), String> {
        let mut p = settings.clone();
        let o = p.as_object_mut().ok_or("settings must be a JSON object")?;
        let mut notes = Vec::new();
        let num = |v: &Value| -> Option<f64> {
            match v {
                Value::Number(n) => n.as_f64(),
                Value::String(s) => s.trim().parse().ok(),
                _ => None,
            }
        };
        if let Some(ms) = o.remove("interval_ms") {
            if o.contains_key("interval") {
                return Err("give interval (seconds) OR interval_ms, not both".into());
            }
            let ms = num(&ms).ok_or("interval_ms must be a number of milliseconds")?;
            if ms < 1000.0 || ms % 1000.0 != 0.0 {
                return Err(format!(
                    "interval_ms {ms}: IS schedules in whole seconds, give a multiple of 1000"
                ));
            }
            o.insert("interval".into(), json!(((ms / 1000.0) as u64).to_string()));
        }
        if let Some(v) = o.get("interval").cloned() {
            let secs = num(&v)
                .filter(|s| *s >= 1.0 && s.fract() == 0.0)
                .ok_or_else(|| {
                    format!("interval must be a whole number of SECONDS (>= 1), got {v}")
                })?;
            o.insert("interval".into(), json!((secs as u64).to_string()));
            notes.push(format!(
                "interval = {} s{}",
                secs as u64,
                if secs >= 3600.0 {
                    format!(" ({:.1} h)", secs / 3600.0)
                } else if secs >= 120.0 {
                    format!(" ({:.1} min)", secs / 60.0)
                } else {
                    String::new()
                }
            ));
        }
        // addTask reads start-date / start-time / end-date / end-time (repeat,
        // complex) and date / time (once), as yyyy/MM/dd and HH:mm:ss; any
        // other key is ignored silently and the task starts NOW, forever.
        let once = o.get("type").and_then(Value::as_str) == Some("once");
        let renames: [(&str, &str); 4] = if once {
            [
                ("startDate", "date"),
                ("startTime", "time"),
                ("start-date", "date"),
                ("start-time", "time"),
            ]
        } else {
            [
                ("startDate", "start-date"),
                ("startTime", "start-time"),
                ("endDate", "end-date"),
                ("endTime", "end-time"),
            ]
        };
        for (from, to) in renames {
            if let Some(v) = o.remove(from) {
                if o.contains_key(to) {
                    return Err(format!("give {to} or {from}, not both"));
                }
                o.insert(to.into(), v);
            }
        }
        for k in ["start-date", "end-date", "date"] {
            if let Some(v) = o
                .get(k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|v| !v.is_empty())
            {
                let d = normalize_date(v).ok_or_else(|| {
                    format!("{k} \"{v}\": expected yyyy/MM/dd (or MM/dd/yyyy, yyyy-MM-dd)")
                })?;
                o.insert(k.into(), json!(d));
            }
        }
        for k in ["start-time", "end-time", "time"] {
            if let Some(v) = o
                .get(k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|v| !v.is_empty())
            {
                let t = if v.len() == 5 {
                    format!("{v}:00")
                } else {
                    v.to_string()
                };
                let ok = t.len() == 8
                    && t.split(':').count() == 3
                    && t.split(':')
                        .all(|x| x.len() == 2 && x.chars().all(|c| c.is_ascii_digit()));
                if !ok {
                    return Err(format!("{k} \"{v}\": expected HH:mm:ss"));
                }
                o.insert(k.into(), json!(t));
            }
        }
        for k in ["doNotOverlap"] {
            if let Some(Value::Bool(b)) = o.get(k).cloned() {
                o.insert(k.into(), json!(b.to_string()));
            }
        }
        let run_as = o
            .get("runAsUser")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if run_as.is_none() && adding {
            o.insert("runAsUser".into(), json!(self.username));
            notes.push(format!(
                "runAsUser defaulted to {} (the MCP account): without it the task runs with no rights \
                 and fails with [ISS.0084.9004] Access Denied",
                self.username
            ));
        }
        Ok((p, notes))
    }

    /// Read a task back; wait for its first run when it is due within 60 s.
    async fn schedule_readback(&self, oid: &str, notes: Vec<String>) -> Result<Value, String> {
        let mut task = self.scheduler_task_get(oid).await?;
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let next = task
            .get("nextRun")
            .and_then(|v| v.as_i64().or_else(|| v.as_str()?.parse().ok()));
        let mut waited = false;
        if let Some(next) = next.filter(|n| *n > 0 && *n - now_ms <= 60_000) {
            let wait = (next - now_ms).max(0) as u64 + 3_000;
            tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
            task = self.scheduler_task_get(oid).await?;
            waited = true;
        }
        let last_error = task
            .get("lastError")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string);
        let mut out = json!({"oid": oid, "task": task});
        if !notes.is_empty() {
            out["notes"] = json!(notes);
        }
        if waited {
            out["first_run"] = json!(if last_error.is_none() { "ok" } else { "failed" });
        } else {
            out["first_run"] =
                json!("not yet due: check lastError with scheduler_task_get after it runs");
        }
        if let Some(e) = last_error {
            return Err(serde_json::to_string_pretty(&json!({
                "error": format!("task {oid} was created but its run failed: {e}"),
                "hint": "Access Denied = runAsUser lacks the rights (or is missing); the task keeps its schedule -- \
                         fix it with scheduler_task_update or cancel it with scheduler_task_cancel",
                "task": out["task"],
            }))
            .unwrap_or_default());
        }
        Ok(out)
    }

    pub async fn scheduler_task_get(&self, oid: &str) -> Result<Value, String> {
        self.invoke_post("wm.server.schedule:getUserTask", &json!({"oid": oid}))
            .await
    }

    pub async fn scheduler_task_update(
        &self,
        oid: &str,
        settings: &Value,
    ) -> Result<Value, String> {
        let (settings, notes) = self.schedule_payload(settings, false)?;
        let settings = &settings;
        let mut payload = json!({"oid": oid});
        if let Some(obj) = settings.as_object() {
            for (k, v) in obj {
                payload
                    .as_object_mut()
                    .unwrap()
                    .insert(k.clone(), v.clone());
            }
        }
        self.invoke_post("wm.server.schedule:updateTask", &payload)
            .await?;
        self.schedule_readback(oid, notes).await
    }

    pub async fn scheduler_task_cancel(&self, oid: &str) -> Result<Value, String> {
        self.invoke_post("wm.server.schedule:cancelUserTask", &json!({"oid": oid}))
            .await
    }

    pub async fn scheduler_task_suspend(&self, oid: &str) -> Result<Value, String> {
        self.invoke_post("wm.server.schedule:suspendUserTask", &json!({"oid": oid}))
            .await
    }

    pub async fn scheduler_task_resume(&self, oid: &str) -> Result<Value, String> {
        self.invoke_post("wm.server.schedule:wakeupUserTask", &json!({"oid": oid}))
            .await
    }

    pub async fn scheduler_pause(&self) -> Result<Value, String> {
        self.invoke_post("wm.server.schedule:pauseScheduler", &json!({}))
            .await
    }

    pub async fn scheduler_resume(&self) -> Result<Value, String> {
        self.invoke_post("wm.server.schedule:resumeScheduler", &json!({}))
            .await
    }
}

/// A schedule date as yyyy/MM/dd, from yyyy/MM/dd, yyyy-MM-dd or MM/dd/yyyy.
fn normalize_date(v: &str) -> Option<String> {
    let parts: Vec<&str> = v.split(['/', '-']).collect();
    let [a, b, c] = parts.as_slice() else {
        return None;
    };
    let (y, m, d) = if a.len() == 4 {
        (*a, *b, *c)
    } else if c.len() == 4 {
        (*c, *a, *b)
    } else {
        return None;
    };
    let (y, m, d): (u32, u32, u32) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some(format!("{y:04}/{m:02}/{d:02}"))
}

#[cfg(test)]
mod tests {
    use super::normalize_date;

    #[test]
    fn schedule_dates_are_normalized() {
        assert_eq!(normalize_date("2026/11/27").as_deref(), Some("2026/11/27"));
        assert_eq!(normalize_date("2026-1-5").as_deref(), Some("2026/01/05"));
        assert_eq!(normalize_date("11/27/2026").as_deref(), Some("2026/11/27"));
        assert_eq!(normalize_date("27/13/2026"), None);
        assert_eq!(normalize_date("tomorrow"), None);
    }
}
