//! Embedded model/API engine. Uses the same in-process event normalization as native drivers.
mod context;
mod delegation;
mod jobs;
#[cfg(test)]
mod jobs_tests;
#[cfg(test)]
mod live_selection_tests;
#[cfg(test)]
mod permission_tests;
mod selection;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod test_http;
mod tool_updates;
use ide_jsonrpc::{Handler, Peer, codes};
use ide_minerva::{
    Service,
    minerva_runtime::{RunMessage, Runtime, StartRunRequest, run_supervisor::CheckoutWriteLease},
};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub(crate) async fn discover(
    shared: &Arc<crate::Shared>,
    spec: &crate::provider::ProviderSpec,
    model: Option<&str>,
) -> Result<crate::catalogs::Discovered, String> {
    let peer =
        (shared.connector)(spec, &shared.paths.project_root, Arc::new(ide_jsonrpc::NoopHandler), Box::new(|_| {}))
            .map_err(|e| e.to_string())?;
    let _kill = crate::catalogs::KillPeer(peer.clone());
    let reply: Value =
        tokio::time::timeout(Duration::from_secs(20), peer.request("_minerva/config", json!({"model":model}), None))
            .await
            .map_err(|_| "Minerva model discovery timed out")?
            .map_err(|e| e.to_string())?;
    Ok(crate::catalogs::Discovered {
        config: crate::config::options_of(&reply),
        commands: None,
        levels: reply["thoughtLevels"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(model, options)| (model.clone(), crate::config::options_of(&json!({"configOptions":options}))))
            .collect(),
    })
}

pub(crate) fn connect(
    service: Arc<Service>,
    cwd: &Path,
    client: Arc<dyn Handler>,
    model_prefix: Option<String>,
) -> Peer {
    super::serve(
        Arc::new(Engine {
            service,
            model_prefix,
            cwd: cwd.to_path_buf(),
            client: OnceLock::new(),
            runs: Arc::new(Mutex::new(HashMap::new())),
            early_cancel: Mutex::new(HashMap::new()),
            job_sessions: Arc::new(Mutex::new(HashSet::new())),
            delegation_sessions: Arc::new(Mutex::new(HashSet::new())),
            delegated_runs: Arc::new(Mutex::new(HashMap::new())),
            runtime: tokio::runtime::Handle::current(),
        }),
        client,
    )
}

struct Engine {
    service: Arc<Service>,
    model_prefix: Option<String>,
    cwd: PathBuf,
    client: OnceLock<Peer>,
    runs: Arc<Mutex<HashMap<String, ActiveRun>>>,
    early_cancel: Mutex<HashMap<String, Instant>>,
    job_sessions: Arc<Mutex<HashSet<String>>>,
    delegation_sessions: Arc<Mutex<HashSet<String>>>,
    delegated_runs: Arc<Mutex<HashMap<String, (String, String)>>>,
    runtime: tokio::runtime::Handle,
}

#[derive(Clone)]
struct ActiveRun {
    compact: bool,
    id: String,
    cancelled: Arc<AtomicBool>,
}

fn effort_label(value: &str) -> String {
    match value {
        "xhigh" => "Extra high".into(),
        value => {
            let mut chars = value.chars();
            chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
        }
    }
}

fn has_choice(option: &Value, value: &Value) -> bool {
    option["options"].as_array().into_iter().flatten().any(|choice| &choice["value"] == value)
}

fn transcript_part_update(run: &str, index: usize, thought: bool, text: &str) -> Value {
    json!({
        "sessionUpdate": "openidea_minerva_transcript_part",
        "partId": format!("{run}:{index}:{thought}"),
        "thought": thought,
        "text": text,
    })
}

impl Engine {
    fn update(&self, session: &str, update: Value) -> Result<(), String> {
        self.client
            .get()
            .ok_or("Minerva connection is closed")?
            .notify("session/update", json!({"sessionId":session,"update":update}))
            .map_err(|e| e.to_string())
    }

    async fn catalog(&self, runtime: &Runtime) -> Result<(Vec<Value>, BTreeMap<String, Vec<Value>>), String> {
        let providers = serde_json::to_value(runtime.plugins.providers()?.list().await).map_err(|e| e.to_string())?;
        let mut models = Vec::new();
        let mut levels = BTreeMap::new();
        for provider in providers.as_array().ok_or("Invalid provider catalog")? {
            let id = provider["id"].as_str().ok_or("Provider has no ID")?;
            let prefix = format!("api:{id}/");
            for model in provider["models"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                let value = format!("{prefix}{model}");
                models.push(json!({"value":value,"name":model,"description":provider["name"]}));
                let choices = provider["reasoning"][model]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(|choice| json!({"value":choice,"name":effort_label(choice)}))
                    .collect::<Vec<_>>();
                let model_levels = if choices.is_empty() {
                    Vec::new()
                } else {
                    vec![json!({"id":"reasoning_effort","name":"Reasoning","category":"thought_level",
                        "type":"select","currentValue":"default","options":choices})]
                };
                levels.insert(value, model_levels);
            }
        }
        // Legacy provider-specific connections keep their initial choice, but share the full catalog.
        if let Some(prefix) = &self.model_prefix {
            models.sort_by_key(|model| !model["value"].as_str().is_some_and(|value| value.starts_with(prefix)));
        }
        Ok((models, levels))
    }

    async fn check_session(&self, runtime: &Arc<Runtime>, id: &str) -> Result<(), String> {
        let workspace = self.service.workspace(&self.cwd).await?;
        if !workspace.session_ids.iter().any(|session| session == id) {
            return Err("Session belongs to another project".into());
        }
        runtime.sessions.get(id)?;
        Ok(())
    }

    async fn handle(&self, method: &str, params: Value) -> Result<Value, String> {
        if method == "initialize" {
            return Ok(
                json!({"protocolVersion":1,"agentInfo":{"name":"minerva","title":"Minerva","version":env!("CARGO_PKG_VERSION")},"authMethods":[],"agentCapabilities":{"loadSession":true,"promptCapabilities":{"image":true,"embeddedContext":true},"_meta":{"openidea":{"backgroundTasks":true,"contextUsage":true}}}}),
            );
        }
        let runtime = self.service.runtime().await?;
        match method {
            "_openidea/context_usage" => {
                let id = string(&params, "sessionId")?;
                self.check_session(&runtime, id).await?;
                self.context_details(&runtime, id).await
            }
            "_minerva/config" => {
                let (models, levels) = self.catalog(&runtime).await?;
                let options = Self::options(models, &levels, params["model"].as_str(), &Value::Null);
                Ok(json!({"configOptions":options,"thoughtLevels":levels}))
            }
            "session/new" => {
                let workspace = self.service.workspace(&self.cwd).await?;
                let id = uuid::Uuid::new_v4().to_string();
                runtime.create_session(&id, Some(&workspace.id))?;
                let mut settings = runtime.harness_call("workspace.get", json!({"sessionId":id})).await?;
                settings["permissionPolicy"] = json!("ask");
                runtime.harness_call("workspace.save", json!({"sessionId":id,"settings":settings})).await?;
                let (models, levels) = self.catalog(&runtime).await?;
                let options = Self::options(models, &levels, None, &Value::Null);
                let model = options[0]["currentValue"].as_str().unwrap_or_default();
                if !model.is_empty() {
                    runtime.sessions.request_selection(&id, model, None)?;
                }
                self.compact_command(&id)?;
                self.publish_context(&runtime, &id).await;
                self.watch_jobs(&runtime, &id)?;
                if let Err(error) = self.watch_delegation(&runtime, &id) {
                    tracing::warn!(%error, "Could not observe Minerva delegates");
                }
                Ok(json!({"sessionId":id,"configOptions":options}))
            }
            "session/load" | "session/resume" => {
                let id = string(&params, "sessionId")?;
                self.check_session(&runtime, id).await?;
                if method == "session/load" {
                    let messages = runtime.sessions.load(id)?;
                    let manager_inputs: HashSet<_> = messages
                        .iter()
                        .filter(|message| {
                            message.extensions.get("minerva.origin").and_then(Value::as_str) == Some("manager")
                        })
                        .map(|message| message.id.clone())
                        .collect();
                    for message in messages {
                        if message.extensions.get("minerva.origin").and_then(Value::as_str) == Some("manager")
                            || message.parent_id.as_ref().is_some_and(|id| manager_inputs.contains(id))
                        {
                            continue;
                        }
                        for part in message.parts {
                            let kind = match (message.role.as_str(), part.kind.as_str()) {
                                ("user", "text") => "user_message_chunk",
                                (_, "reasoning") => "agent_thought_chunk",
                                (_, "text") => "agent_message_chunk",
                                _ => continue,
                            };
                            if let Some(text) = part.data["text"].as_str() {
                                self.update(id, json!({"sessionUpdate":kind,"content":{"type":"text","text":text}}))?;
                            }
                        }
                    }
                }
                let options = self.session_options(&runtime, id).await?;
                self.compact_command(id)?;
                self.publish_context(&runtime, id).await;
                self.watch_jobs(&runtime, id)?;
                if let Err(error) = self.watch_delegation(&runtime, id) {
                    tracing::warn!(%error, "Could not observe Minerva delegates");
                }
                Ok(json!({"configOptions":options}))
            }
            "_openidea/prepare_task_removal" => {
                let id = string(&params, "sessionId")?;
                self.check_session(&runtime, id).await?;
                let workspace = self.service.workspace(&self.cwd).await?;
                let settings = runtime.plugins.harness.context.workspace_get(id)?;
                let caller = runtime
                    .sessions
                    .delegation_caller(id, &workspace.id, settings.cwd.as_deref().ok_or("Session has no workspace")?)
                    .map_err(|error| error.to_string())?;
                if caller.session_id != caller.root_session_id {
                    return Err("Only the root conversation can prepare its delegated tree for removal".into());
                }
                let repository = runtime.sessions.delegation_repository();
                let children = repository.list(&caller).map_err(|error| error.to_string())?;
                if children.is_empty() {
                    repository.request_stop_tree(&caller).map_err(|error| error.to_string())?;
                } else {
                    runtime.interrupt_delegation_tree(&caller).await?;
                }
                let children = repository.list(&caller).map_err(|error| error.to_string())?;
                if children.iter().any(|child| {
                    !child.state.terminal()
                        || child.state == ide_minerva::minerva_runtime::delegation_contract::ActivationState::Unknown
                }) {
                    return Err("Delegated work is stopping or has an unknown outcome. Inspect the children and retry archive or delete after their execution is reconciled.".into());
                }
                Ok(json!({}))
            }
            "_openidea/stop_delegation_tree" => {
                let id = string(&params, "sessionId")?;
                self.check_session(&runtime, id).await?;
                let workspace = self.service.workspace(&self.cwd).await?;
                let settings = runtime.plugins.harness.context.workspace_get(id)?;
                let cwd = settings.cwd.as_deref().ok_or("Session has no workspace")?;
                let caller = runtime.sessions.delegation_caller(id, &workspace.id, cwd).map_err(|e| e.to_string())?;
                runtime.interrupt_delegation_tree(&caller).await?;
                Ok(json!({}))
            }
            "_openidea/answer_delegation_question" => {
                let id = string(&params, "sessionId")?;
                self.check_session(&runtime, id).await?;
                let workspace = self.service.workspace(&self.cwd).await?;
                let settings = runtime.plugins.harness.context.workspace_get(id)?;
                let cwd = settings.cwd.as_deref().ok_or("Session has no workspace")?;
                let caller = runtime.sessions.delegation_caller(id, &workspace.id, cwd).map_err(|e| e.to_string())?;
                let question = string(&params, "questionId")?;
                let state = runtime.answer_delegation_question(
                    &caller,
                    string(&params, "childId")?,
                    question,
                    &format!("openidea-{question}"),
                    string(&params, "answer")?,
                )?;
                Ok(json!({"state":state}))
            }
            "_openidea/delegation_prefer_followup" => {
                let id = string(&params, "sessionId")?;
                self.check_session(&runtime, id).await?;
                let workspace = self.service.workspace(&self.cwd).await?;
                let settings = runtime.plugins.harness.context.workspace_get(id)?;
                let caller = runtime
                    .sessions
                    .delegation_caller(id, &workspace.id, settings.cwd.as_deref().ok_or("Session has no workspace")?)
                    .map_err(|error| error.to_string())?;
                if caller.session_id != caller.root_session_id {
                    return Err("Only the root conversation can request user follow-up delivery".into());
                }
                let child_id = string(&params, "childId")?;
                let child = runtime
                    .sessions
                    .delegation_repository()
                    .get(&caller, child_id)
                    .map_err(|error| error.to_string())?;
                let Some(handle) = child.handle else {
                    return Ok(json!(false));
                };
                if handle.run_id != string(&params, "expectedRunId")? {
                    return Ok(json!(false));
                }
                runtime
                    .sessions
                    .prefer_delegation_followup_in_run(child_id, &handle, string(&params, "workItemId")?)
                    .map(|accepted| json!(accepted))
                    .map_err(|error| error.to_string())
            }
            "_openidea/delegation_followup" => {
                let id = string(&params, "sessionId")?;
                self.check_session(&runtime, id).await?;
                let workspace = self.service.workspace(&self.cwd).await?;
                let settings = runtime.plugins.harness.context.workspace_get(id)?;
                let cwd = settings.cwd.as_deref().ok_or("Session has no workspace")?;
                let caller = runtime.sessions.delegation_caller(id, &workspace.id, cwd).map_err(|e| e.to_string())?;
                let receipt = runtime
                    .followup_delegation_from_user(
                        &caller,
                        string(&params, "childId")?,
                        string(&params, "operationId")?,
                        string(&params, "prompt")?.to_owned(),
                    )
                    .await?;
                serde_json::to_value(receipt).map_err(|error| error.to_string())
            }
            "_openidea/stop_task" => {
                let id = string(&params, "sessionId")?;
                self.check_session(&runtime, id).await?;
                runtime.plugins.jobs()?.kill(id, string(&params, "taskId")?)?;
                Ok(json!({}))
            }
            "session/set_config_option" => {
                let id = string(&params, "sessionId")?;
                self.check_session(&runtime, id).await?;
                match string(&params, "configId")? {
                    "model" => {
                        self.select_model(&runtime, id, string(&params, "value")?).await?;
                        self.publish_context(&runtime, id).await;
                    }
                    "reasoning_effort" => self.select_effort(&runtime, id, string(&params, "value")?).await?,
                    "mode" => {
                        let policy = string(&params, "value")?;
                        if !matches!(policy, "read-only" | "ask" | "allow") {
                            return Err("Unknown permission mode".into());
                        }
                        runtime
                            .harness_call(
                                "workspace.set_permission_policy",
                                json!({"sessionId":id,"permissionPolicy":policy}),
                            )
                            .await?;
                    }
                    _ => return Err("Unsupported Minerva option".into()),
                }
                Ok(json!({"configOptions":self.session_options(&runtime,id).await?}))
            }
            "session/prompt" => self.prompt(runtime, params).await,
            _ => Err(format!("Unsupported Minerva method: {method}")),
        }
    }

    async fn prompt(&self, runtime: Arc<Runtime>, params: Value) -> Result<Value, String> {
        let id = string(&params, "sessionId")?;
        let run = match params.pointer("/_meta/openidea/nativeRunId") {
            Some(value) => value
                .as_str()
                .and_then(|value| uuid::Uuid::parse_str(value).ok())
                .filter(|id| id.get_version() == Some(uuid::Version::Random))
                .ok_or("Invalid native run ID")?
                .to_string(),
            None => uuid::Uuid::new_v4().to_string(),
        };
        let lease = if params.pointer("/_meta/openidea/nativeRunId").is_some() {
            let lease = self.service.native_run_lease(id, &run).ok_or("Native run has no active checkout lease")?;
            if !lease.parent_holds_write() {
                return Err("Native run checkout lease is assigned to a child".into());
            }
            Some(lease)
        } else {
            None
        };
        self.check_session(&runtime, id).await?;
        self.watch_jobs(&runtime, id)?;
        if self.early_cancel.lock().remove(id).is_some_and(|time| time.elapsed() < Duration::from_secs(2)) {
            return Ok(json!({"stopReason":"cancelled"}));
        }
        let (model, effort) = self.prompt_selection(&runtime, id).await?;
        let content = params["prompt"].as_array().ok_or("Missing prompt")?;
        let compact = matches!(content.as_slice(), [block] if block["type"] == "text"
            && block["text"].as_str().is_some_and(|s| s.trim() == "/compact"));
        let mut text = String::new();
        let mut attachments = Vec::new();
        for block in content {
            match block["type"].as_str() {
                Some("text") => text.push_str(block["text"].as_str().ok_or("Invalid text block")?),
                Some("resource") => text
                    .push_str(block["resource"]["text"].as_str().ok_or("Only embedded text resources are supported")?),
                Some("image") => {
                    if attachments.len() >= 8 {
                        return Err("At most eight images are supported".into());
                    }
                    let mime = string(block, "mimeType")?;
                    if !matches!(mime, "image/png" | "image/jpeg" | "image/gif" | "image/webp") {
                        return Err("Unsupported image type".into());
                    }
                    attachments.push(runtime.harness_call("attachments.put",json!({"sessionId":id,"name":format!("image-{}",attachments.len()),"mimeType":mime,"data":string(block,"data")?})).await?);
                }
                _ => return Err("Unsupported prompt content".into()),
            }
            text.push('\n');
            if text.len() > 2_000_000 {
                return Err("Prompt exceeds 2 MB".into());
            }
        }
        if text.trim().is_empty() && attachments.is_empty() {
            return Err("Prompt is empty".into());
        }
        let mut options = json!({"attachments":attachments,"liveSelection":true});
        if let Some(effort) = effort {
            options["reasoningEffort"] = effort;
        }
        let active = ActiveRun { compact, id: run.clone(), cancelled: Arc::new(AtomicBool::new(false)) };
        {
            let mut runs = self.runs.lock();
            if runs.contains_key(id) {
                return Err("A turn is already running".into());
            }
            if runtime.get_run(id, &run).is_ok() {
                return Err("Native run ID was already used".into());
            }
            runs.insert(id.into(), active.clone());
        }
        if self.client.get().is_none_or(Peer::is_closed)
            || self.early_cancel.lock().remove(id).is_some_and(|time| time.elapsed() < Duration::from_secs(2))
        {
            active.cancelled.store(true, Ordering::Release);
        }
        let request = StartRunRequest {
            session_id: id.into(),
            request_id: run.clone(),
            parent_id: None,
            message: RunMessage { id: uuid::Uuid::new_v4().to_string(), text },
            model,
            options,
        };
        let checkout_lease = lease.map(|lease| Arc::new(lease) as Arc<dyn CheckoutWriteLease>);
        let mut result = if compact {
            self.run_compact(&runtime, id, &active).await
        } else {
            self.run_prompt(&runtime, &active, request, checkout_lease).await
        };
        if result.is_err() {
            let _ = runtime.cancel_run(id, &run);
        }
        self.runs.lock().remove(id);
        if runtime.get_run(id, &run).is_ok_and(|snapshot| snapshot.status == "cancelled") {
            result = Ok(json!({"stopReason":"cancelled"}));
        }
        let mut reply = match result {
            Ok(reply) => reply,
            Err(message) => json!({"_meta":{"openidea":{"turnError":message}}}),
        };
        let (revision, tasks, _) = jobs::snapshot(&runtime, id)?;
        reply["_meta"]["openidea"]["backgroundTasks"] = json!(tasks);
        reply["_meta"]["openidea"]["backgroundRevision"] = json!(revision);
        Ok(reply)
    }

    async fn run_prompt(
        &self,
        runtime: &Arc<Runtime>,
        active: &ActiveRun,
        mut request: StartRunRequest,
        checkout_lease: Option<Arc<dyn CheckoutWriteLease>>,
    ) -> Result<Value, String> {
        if active.cancelled.load(Ordering::Acquire) || self.client.get().is_none_or(Peer::is_closed) {
            return Ok(json!({"stopReason":"cancelled"}));
        }
        let id = request.session_id.clone();
        let id = id.as_str();
        let run = active.id.as_str();
        let baseline = runtime.sessions.baseline(id)?;
        request.parent_id = baseline.messages.last().map(|m| m.id.clone());
        runtime.start_native_api_run(request, checkout_lease).await?;
        let mut last_measure = None;
        let mut rendered = HashMap::<(usize, bool), String>::new();
        let mut tools = HashMap::<String, Value>::new();
        loop {
            if active.cancelled.load(Ordering::Acquire) {
                let _ = runtime.cancel_run(id, run);
            }
            let snapshot = runtime.get_run(id, run)?;
            let mut next_rendered = HashMap::new();
            for (index, part) in snapshot.parts.iter().enumerate() {
                match part.kind.as_str() {
                    "text" | "reasoning" => {
                        let text = part.data["text"].as_str().unwrap_or_default();
                        let thought = part.kind == "reasoning";
                        let key = (index, thought);
                        if rendered.remove(&key).as_deref().unwrap_or_default() != text {
                            self.update(id, transcript_part_update(run, index, thought, text))?;
                        }
                        next_rendered.insert(key, text.to_owned());
                    }
                    "tool-call" => {
                        let call = &part.data;
                        let call_id = call["callId"].as_str().unwrap_or_default();
                        if tools.get(call_id) != Some(call) {
                            self.update(id, tool_updates::call_update(call, tools.contains_key(call_id)))?;
                            tools.insert(call_id.into(), call.clone());
                        }
                    }
                    "tool-result" => {
                        let result = &part.data;
                        let key = format!("result:{}", result["callId"]);
                        if tools.get(&key) != Some(result) {
                            self.update(id,json!({"sessionUpdate":"tool_call_update","toolCallId":result["callId"],"status":if result["isError"]==true{"failed"}else{"completed"},"rawOutput":result["output"]}))?;
                            tools.insert(key, result.clone());
                        }
                    }
                    _ => {}
                }
            }
            for ((index, thought), _) in rendered.drain() {
                self.update(id, transcript_part_update(run, index, thought, ""))?;
            }
            rendered = next_rendered;
            if let Some(report) = runtime.plugins.harness.context.last_request(id)?
                && report.head == run
                && last_measure.as_ref() != Some(&report)
            {
                if runtime.sessions.selection(id)?.is_none_or(|s| s.model == report.model) {
                    self.usage_update(id, &report)?;
                }
                last_measure = Some(report);
            }
            if snapshot.status != "running" {
                if let Some(error) = snapshot.error {
                    return Err(error);
                }
                return Ok(json!({"stopReason":if snapshot.status=="cancelled"{"cancelled"}else{"end_turn"}}));
            }
            let interactions = runtime.harness_call("interactions.list", json!({"sessionId":id})).await?;
            for pending in interactions.as_array().into_iter().flatten() {
                self.interaction(runtime, id, id, pending).await?;
            }
            if let Some((child, activation)) =
                self.service.native_run_lease(id, run).and_then(|lease| lease.active_child())
            {
                for pending in runtime.plugins.harness.interactions.list(&child) {
                    if pending.run_id == activation && pending.kind == "approval" {
                        let pending = serde_json::to_value(pending).map_err(|error| error.to_string())?;
                        self.interaction(runtime, id, &child, &pending).await?;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn interaction(&self, runtime: &Arc<Runtime>, id: &str, owner: &str, pending: &Value) -> Result<(), String> {
        let scoped_approval = pending["kind"] == "approval"
            && (owner != id || pending["callId"].as_str().is_some_and(|call| call.starts_with("delegation:")));
        let mut tool =
            json!({"toolCallId":pending["callId"],"title":pending["prompt"],"kind":"other","status":"pending"});
        if owner != id {
            tool["toolCallId"] = json!(format!("{owner}:{}", string(pending, "callId")?));
            let model = runtime.sessions.get(owner)?.model;
            let model = model.as_deref().and_then(|route| route.strip_prefix("api:")).unwrap_or("Minerva");
            tool["title"] = json!(format!("Subagent ({model}): {}", string(pending, "prompt")?));
        } else if scoped_approval {
            let agent = delegation::approval_agent(runtime, id, pending);
            let prompt = string(pending, "prompt")?;
            tool["title"] = json!(match agent.as_deref() {
                Some(agent) => format!("Subagent ({agent}): {prompt}"),
                None => format!("Subagent: {prompt}"),
            });
        }
        let question = pending["kind"] == "question";
        let options = if question {
            tool["_meta"] = json!({"questions":[{"answerKey":"answer","header":pending["title"],"question":pending["prompt"],"multiSelect":false,"options":pending["options"].as_array().into_iter().flatten().map(|label|json!({"label":label})).collect::<Vec<_>>()}]});
            json!([{"optionId":"submit","name":"Submit","kind":"allow_once"}])
        } else {
            json!([{"optionId":"allow","name":"Allow once","kind":"allow_once"},{"optionId":"deny","name":"Deny","kind":"reject_once"}])
        };
        let peer = self.client.get().ok_or("Connection closed")?;
        let mut params = json!({"sessionId":id,"toolCall":tool,"options":options});
        if scoped_approval {
            params["_meta"]["openidea"]["childApproval"] = json!({
                "sessionId": owner,
                "runId": pending["runId"],
                "id": pending["id"],
            });
        }
        let request = peer.request::<_, Value>("session/request_permission", params, None);
        tokio::pin!(request);
        let deadline = tokio::time::sleep(ide_minerva::minerva_runtime::tools::INTERACTION_TIMEOUT);
        tokio::pin!(deadline);
        let response: Value = loop {
            tokio::select! {
                response = &mut request => break response.map_err(|e|e.to_string())?,
                _ = &mut deadline => return Err("Minerva interaction timed out".into()),
                _ = tokio::time::sleep(Duration::from_millis(100)) => {
                    let run = pending["runId"].as_str().ok_or("Interaction has no run ID")?;
                    if scoped_approval && !runtime.plugins.harness.interactions.list(owner).iter()
                        .any(|item| item.run_id == run && pending["id"].as_str() == Some(&item.id))
                    {
                        return Ok(());
                    }
                    if runtime.get_run(owner,run)?.status != "running" {
                        if scoped_approval { return Ok(()); }
                        return Err("Minerva turn stopped".into());
                    }
                }
            }
        };
        let choice = response.pointer("/outcome/optionId").and_then(Value::as_str).unwrap_or("deny");
        let answer = if question {
            serde_json::from_str::<Value>(choice).ok().and_then(|v| v["answer"][0].as_str().map(str::to_owned))
        } else {
            None
        };
        if question && answer.is_none() {
            let run = string(pending, "runId")?;
            let _ = runtime.cancel_run(owner, run);
            return Err("Minerva question cancelled".into());
        }
        let accepted = runtime.harness_call("interactions.answer",json!({"sessionId":owner,"id":pending["id"],"decision":if question{"answer"}else if choice=="allow"{"allow"}else{"deny"},"answer":answer})).await?;
        if accepted != true && !scoped_approval {
            return Err("Minerva interaction is no longer pending".into());
        }
        Ok(())
    }
}

pub(crate) struct ChildApproval<'a> {
    session: &'a str,
    run: &'a str,
    id: &'a str,
}

impl<'a> ChildApproval<'a> {
    pub(crate) fn from_permission(params: &'a Value) -> Option<Self> {
        let owner = params.pointer("/_meta/openidea/childApproval")?;
        Some(Self { session: owner["sessionId"].as_str()?, run: owner["runId"].as_str()?, id: owner["id"].as_str()? })
    }

    pub(crate) fn is_pending(&self, shared: &crate::Shared) -> bool {
        let Some(service) = shared.minerva.get() else { return false };
        shared.runtime.block_on(async {
            let Ok(runtime) = service.runtime().await else { return false };
            runtime
                .plugins
                .harness
                .interactions
                .list(self.session)
                .iter()
                .any(|pending| pending.run_id == self.run && pending.id == self.id && pending.kind == "approval")
        })
    }
}

fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value[key].as_str().ok_or_else(|| format!("Missing {key}"))
}

impl Handler for Engine {
    fn on_notification(&self, method: &str, params: Value) {
        if method == "session/cancel"
            && let Some(id) = params["sessionId"].as_str()
        {
            let run = self.runs.lock().get(id).cloned();
            if let Some(run) = run {
                run.cancelled.store(true, Ordering::Release);
                let service = self.service.clone();
                let id = id.to_owned();
                self.runtime.spawn(async move {
                    if let Ok(runtime) = service.runtime().await {
                        let stopped = if run.compact {
                            runtime.cancel_run(&id, &run.id)
                        } else {
                            runtime.stop_native_run(&id, &run.id)
                        };
                        if let Err(error) = stopped {
                            tracing::warn!(%error, "Could not persist Minerva user stop");
                        }
                    }
                });
            } else if self.cancel_delegated(id) {
                // Child controls are addressed through the backend-owned projection.
            } else {
                let mut cancelled = self.early_cancel.lock();
                cancelled.retain(|_, time| time.elapsed() < Duration::from_secs(2));
                cancelled.insert(id.into(), Instant::now());
            }
        }
    }
    fn on_request(&self, method: &str, params: Value) -> Result<Value, (i64, String)> {
        self.runtime.block_on(self.handle(method, params)).map_err(|error| (codes::INTERNAL_ERROR, error))
    }
}

impl super::Shim for Engine {
    fn attach(&self, client: Peer) {
        let _ = self.client.set(client.clone());
        let runs = self.runs.clone();
        let service = self.service.clone();
        self.runtime.spawn(async move {
            client.closed().await;
            let pending: Vec<_> = runs.lock().iter().map(|(id, run)| (id.clone(), run.clone())).collect();
            if !pending.is_empty()
                && let Ok(runtime) = service.runtime().await
            {
                for (id, run) in pending {
                    run.cancelled.store(true, Ordering::Release);
                    let _ = runtime.cancel_run(&id, &run.id);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) struct Client(pub(super) Arc<Mutex<Vec<Value>>>);
    impl Handler for Client {
        fn on_notification(&self, _: &str, params: Value) {
            self.0.lock().push(params);
        }
        fn on_request(&self, _: &str, _: Value) -> Result<Value, (i64, String)> {
            Ok(json!({"outcome":{"outcome":"selected","optionId":"deny"}}))
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn legacy_connection_can_switch_providers_without_replacing_its_session() {
        let dir = tempfile::tempdir().unwrap();
        let service = Arc::new(Service::new(dir.path().join("data"), dir.path().join("config")));
        let runtime = service.runtime().await.unwrap();
        for id in ["one", "two"] {
            runtime.plugins.providers().unwrap().save(serde_json::from_value(json!({
                "id":id,"name":id,"baseUrl":"http://localhost:1234/v1","models":["model"],"apiKey":null,"isNew":true,"protocol":"ollama"
            })).unwrap()).await.unwrap();
        }
        let peer = connect(service.clone(), dir.path(), Arc::new(Client(Arc::default())), Some("api:one/".into()));
        let new: Value = peer.request("session/new", json!({}), None).await.unwrap();
        assert_eq!(new["configOptions"][0]["options"].as_array().unwrap().len(), 2);
        assert_eq!(new["configOptions"][0]["currentValue"], "api:one/model");
        assert_eq!(new["configOptions"][0]["options"][1]["description"], "two");
        peer.request::<_, Value>(
            "session/set_config_option",
            json!({"sessionId":new["sessionId"],"configId":"model","value":"api:two/model"}),
            None,
        )
        .await
        .unwrap();
        assert_eq!(
            runtime.sessions.selection(new["sessionId"].as_str().unwrap()).unwrap().unwrap().model,
            "api:two/model"
        );
        let loaded: Value = peer.request("session/resume", json!({"sessionId":new["sessionId"]}), None).await.unwrap();
        assert_eq!(loaded["configOptions"][0]["currentValue"], "api:two/model");
        peer.kill();
        service.shutdown().await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn known_api_models_report_and_restore_their_reasoning_effort() {
        let dir = tempfile::tempdir().unwrap();
        let provider_id = format!("effort-{}", uuid::Uuid::new_v4());
        let service = Arc::new(Service::new(dir.path().join("data"), dir.path().join("config")));
        let runtime = service.runtime().await.unwrap();
        runtime.plugins.providers().unwrap().save(serde_json::from_value(json!({
            "id":provider_id,"name":"OpenCode Go","baseUrl":"https://opencode.ai/inference/go",
            "models":["deepseek-v4.1-flash","unknown-fixture-model"],"apiKey":null,"isNew":true,"protocol":"openai-chat"
        })).unwrap()).await.unwrap();
        let peer =
            connect(service.clone(), dir.path(), Arc::new(Client(Arc::default())), Some(format!("api:{provider_id}/")));
        let known = format!("api:{provider_id}/deepseek-v4.1-flash");
        let unknown = format!("api:{provider_id}/unknown-fixture-model");
        let catalog: Value = peer.request("_minerva/config", json!({}), None).await.unwrap();
        assert_eq!(catalog["configOptions"][0]["options"][0]["name"], "deepseek-v4.1-flash");
        assert!(has_choice(&catalog["thoughtLevels"][&known][0], &json!("high")));
        assert_eq!(catalog["thoughtLevels"][&unknown], json!([]));
        let new: Value = peer.request("session/new", json!({}), None).await.unwrap();
        let session = &new["sessionId"];
        let set = |option, value| json!({"sessionId":session,"configId":option,"value":value});
        let _: Value = peer.request("session/set_config_option", set("reasoning_effort", "high"), None).await.unwrap();
        let loaded: Value = peer.request("session/load", json!({"sessionId":session}), None).await.unwrap();
        assert_eq!(loaded["configOptions"][2]["currentValue"], "high");
        let selection = runtime.sessions.selection(session.as_str().unwrap()).unwrap().unwrap();
        assert_eq!(selection.reasoning_effort.as_deref(), Some("high"));
        let _: Value = peer.request("session/set_config_option", set("model", &known), None).await.unwrap();
        assert_eq!(runtime.sessions.selection(session.as_str().unwrap()).unwrap().unwrap(), selection);
        let switched: Value = peer.request("session/set_config_option", set("model", &unknown), None).await.unwrap();
        assert_eq!(switched["configOptions"].as_array().unwrap().len(), 2);
        let replacement = runtime.sessions.selection(session.as_str().unwrap()).unwrap().unwrap();
        assert_eq!(replacement.model, unknown);
        assert_eq!(replacement.reasoning_effort, None);
        assert!(replacement.revision > selection.revision);
        assert!(
            peer.request::<_, Value>("session/set_config_option", set("reasoning_effort", "high"), None).await.is_err()
        );
        peer.kill();
        service.shutdown().await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn embedded_sessions_are_project_scoped_and_models_are_validated() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        let service = Arc::new(Service::new(dir.path().join("data"), dir.path().join("config")));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let peer = connect(service.clone(), &a, Arc::new(Client(seen.clone())), None);
        let init: Value = peer.request("initialize", json!({}), None).await.unwrap();
        assert_eq!(init["agentInfo"]["name"], "minerva");
        let _: Value = peer.request("_minerva/config", json!({}), None).await.unwrap();
        assert!(service.runtime().await.unwrap().sessions.list().unwrap().is_empty());
        let new: Value = peer.request("session/new", json!({}), None).await.unwrap();
        let id = new["sessionId"].as_str().unwrap();
        let _: Value = peer.request("_openidea/prepare_task_removal", json!({"sessionId":id}), None).await.unwrap();
        assert!(
            peer.request::<_, Value>(
                "_openidea/delegation_prefer_followup",
                json!({"sessionId":id,"childId":"missing","workItemId":"work","expectedRunId":"run"}),
                None,
            )
            .await
            .is_err()
        );
        assert_eq!(new["configOptions"][1]["currentValue"], "ask");
        let runtime = service.runtime().await.unwrap();
        let settings = runtime.harness_call("workspace.get", json!({"sessionId":id})).await.unwrap();
        assert_eq!(settings["permissionPolicy"], "ask");
        let readonly: Value = peer
            .request("session/set_config_option", json!({"sessionId":id,"configId":"mode","value":"read-only"}), None)
            .await
            .unwrap();
        assert_eq!(readonly["configOptions"][1]["currentValue"], "read-only");
        let resumed: Value = peer.request("session/resume", json!({"sessionId":id}), None).await.unwrap();
        assert_eq!(resumed["configOptions"][1]["currentValue"], "read-only");
        let stored = runtime.harness_call("workspace.get", json!({"sessionId":id})).await.unwrap();
        assert_eq!(stored["permissionPolicy"], "read-only");
        assert!(
            peer.request::<_, Value>(
                "session/set_config_option",
                json!({"sessionId":id,"configId":"model","value":"api:missing/model"}),
                None
            )
            .await
            .is_err()
        );
        let other = connect(service.clone(), &b, Arc::new(Client(seen.clone())), None);
        assert!(
            other.request::<_, Value>("_openidea/prepare_task_removal", json!({"sessionId":id}), None).await.is_err()
        );
        assert!(
            other
                .request::<_, Value>(
                    "_openidea/delegation_prefer_followup",
                    json!({"sessionId":id,"childId":"missing","workItemId":"work","expectedRunId":"run"}),
                    None,
                )
                .await
                .is_err()
        );
        assert!(other.request::<_, Value>("session/load", json!({"sessionId":id}), None).await.is_err());
        let _: Value = peer.request("session/load", json!({"sessionId":id}), None).await.unwrap();
        let _: Value = peer
            .request("session/set_config_option", json!({"sessionId":id,"configId":"mode","value":"allow"}), None)
            .await
            .unwrap();
        let loaded: Value = peer.request("session/load", json!({"sessionId":id}), None).await.unwrap();
        assert_eq!(loaded["configOptions"][1]["currentValue"], "allow");
        peer.notify("session/cancel", json!({"sessionId":id})).unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        let cancelled: Value = peer
            .request(
                "session/prompt",
                json!({"sessionId":id,"prompt":[{"type":"text","text":"cancel before start"}]}),
                None,
            )
            .await
            .unwrap();
        assert_eq!(cancelled["stopReason"], "cancelled");
        assert!(
            peer.request::<_, Value>(
                "session/prompt",
                json!({"sessionId":id,"prompt":[{"type":"image","data":"x"}]}),
                None
            )
            .await
            .is_err()
        );
        peer.kill();
        other.kill();
        service.shutdown().await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn task_removal_is_blocked_by_an_unreconciled_child() {
        use ide_minerva::minerva_runtime::delegation_contract::{StartRequest, Target};
        let dir = tempfile::tempdir().unwrap();
        let service = Arc::new(Service::new(dir.path().join("data"), dir.path().join("config")));
        let peer = connect(service.clone(), dir.path(), Arc::new(Client(Arc::default())), None);
        let new: Value = peer.request("session/new", json!({}), None).await.unwrap();
        let id = new["sessionId"].as_str().unwrap();
        let runtime = service.runtime().await.unwrap();
        let workspace = service.workspace(dir.path()).await.unwrap();
        let settings = runtime.plugins.harness.context.workspace_get(id).unwrap();
        let caller = runtime.sessions.delegation_caller(id, &workspace.id, settings.cwd.as_deref().unwrap()).unwrap();
        let repository = runtime.sessions.delegation_repository();
        let child = repository
            .admit(
                &caller,
                &StartRequest {
                    origin_run: None,
                    tool_registrations: Default::default(),
                    operation_id: "unreconciled-child".into(),
                    target: Target::Minerva { route: "api:fixture/model".into(), effort: None },
                    prompt: "Inspect files".into(),
                },
                &Default::default(),
            )
            .unwrap()
            .snapshot;
        repository.mark_unknown(&child.id, &child.activation_id, "Lost execution receipt").unwrap();
        let result = peer.request::<_, Value>("_openidea/prepare_task_removal", json!({"sessionId":id}), None).await;
        assert!(result.unwrap_err().to_string().contains("reconciled"));
        assert!(runtime.sessions.get(id).is_ok());
        peer.kill();
        service.shutdown().await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn direct_api_turn_streams_into_the_existing_agent_chat() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut input = Vec::new();
            let mut chunk = [0; 4096];
            loop {
                let n = socket.read(&mut chunk).await.unwrap();
                if n == 0 {
                    break;
                }
                input.extend_from_slice(&chunk[..n]);
                if let Some(end) = input.windows(4).position(|w| w == b"\r\n\r\n") {
                    let header = String::from_utf8_lossy(&input[..end]);
                    let length = header
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|n| n.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if input.len() >= end + 4 + length {
                        break;
                    }
                }
                assert!(input.len() < 2_000_000);
            }
            assert!(String::from_utf8_lossy(&input).contains("fixture question"));
            assert!(String::from_utf8_lossy(&input).contains("data:image/png;base64,"));
            let body = "data: {\"id\":\"test\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"test\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"fixture answer\"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"test\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"test\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
            socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
        });
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("project");
        std::fs::create_dir(&root).unwrap();
        let service = Arc::new(Service::new(dir.path().join("data"), dir.path().join("config")));
        let runtime = service.runtime().await.unwrap();
        runtime.plugins.providers().unwrap().save(serde_json::from_value(json!({"id":"fixture","name":"Fixture","baseUrl":format!("http://{address}/v1"),"models":["test"],"apiKey":null,"isNew":true,"protocol":"ollama"})).unwrap()).await.unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let peer = connect(service.clone(), &root, Arc::new(Client(seen.clone())), None);
        let new: Value = peer.request("session/new", json!({}), None).await.unwrap();
        assert_eq!(new["configOptions"][0]["currentValue"], "api:fixture/test");
        let reply: Value = peer
            .request(
                "session/prompt",
                json!({"sessionId":new["sessionId"],"prompt":[{"type":"text","text":"fixture question"},{"type":"image","mimeType":"image/png","data":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg=="}]}),
                None,
            )
            .await
            .unwrap();
        assert_eq!(reply["stopReason"], "end_turn");
        server.await.unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if seen.lock().iter().any(|event| {
                    event["sessionId"] == new["sessionId"]
                        && event["update"]["sessionUpdate"] == "openidea_minerva_transcript_part"
                        && event["update"]["thought"] == false
                        && event["update"]["text"] == "fixture answer"
                        && event["update"]["partId"].as_str().is_some_and(|id| !id.is_empty())
                }) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the answer transcript must reach the existing chat");
        peer.kill();
        service.shutdown().await.unwrap();
    }
}
