//! Translate function names at the Codex boundary so the host keeps its registered tool identities.
use futures_util::StreamExt;
use rig_core::{
    completion::CompletionRequest,
    effect::{family, Answered, EffectKind, HandlerDescriptor},
    message::{AssistantContent, Message, ToolChoice, ToolName, UserContent},
    serve::{Dispatch, Reply, Serve},
    streaming::{Item, Relayed, StreamEvent},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub struct CodexToolNames<H>(pub(super) H);

impl<H: Serve<Family = family::Completion>> Serve for CodexToolNames<H> {
    type Family = family::Completion;

    fn descriptor(&self) -> HandlerDescriptor {
        self.0.descriptor()
    }

    fn check(&self, kind: &EffectKind) -> Vec<rig_core::completion::UnsupportedOption> {
        self.0.check(kind)
    }

    async fn serve(&self, mut kind: EffectKind, dispatch: Dispatch) -> Reply {
        let EffectKind::Completion { request, .. } = &mut kind else {
            return self.0.serve(kind, dispatch).await;
        };
        let aliases = Aliases::for_request(request);
        if aliases.outbound.is_empty() {
            return self.0.serve(kind, dispatch).await;
        }
        aliases.apply(Arc::make_mut(request));
        match self.0.serve(kind, dispatch).await {
            Reply::Outcome(Ok(Answered::Completion(mut response))) => {
                aliases.restore_content(&mut Arc::make_mut(&mut response).choice);
                Reply::Outcome(Ok(Answered::Completion(response)))
            }
            Reply::Stream(events) => Reply::Stream(Box::pin(events.map(move |event| {
                event.map(|mut event| {
                    match &mut event {
                        Relayed::Item(Item::Event(StreamEvent::Start { name: Some(name), .. })) => {
                            rename(name, &aliases.inbound);
                        }
                        Relayed::Item(Item::Event(StreamEvent::End { content, .. })) => {
                            aliases.restore_content(std::slice::from_mut(content));
                        }
                        Relayed::Done(response) => aliases.restore_content(&mut Arc::make_mut(response).choice),
                        _ => {}
                    }
                    event
                })
            }))),
            reply => reply,
        }
    }
}

#[derive(Default)]
struct Aliases {
    outbound: BTreeMap<String, ToolName>,
    inbound: BTreeMap<String, ToolName>,
}

impl Aliases {
    fn for_request(request: &CompletionRequest) -> Self {
        let mut names = BTreeSet::new();
        names.extend(request.tools.iter().map(|tool| tool.name.as_str()));
        if let Some(ToolChoice::Specific { function_names }) = &request.tool_choice {
            names.extend(function_names.iter().map(ToolName::as_str));
        }
        for message in &request.chat_history {
            match message.as_ref() {
                Message::Assistant(message) => {
                    names.extend(message.tool_calls().map(|call| call.function.name.as_str()))
                }
                Message::User { content } => names.extend(content.iter().filter_map(|part| match part {
                    UserContent::ToolResult(result) => Some(result.name.as_str()),
                    _ => None,
                })),
                Message::System { .. } => {}
            }
        }

        // Codex requests are stateless. Reserve every name in this request, including replayed calls.
        let mut candidates = (0..).map(|index| format!("minerva_tool_{index}"));
        let mut aliases = Self::default();
        for original in names.iter().copied().filter(|name| !valid_name(name)) {
            let alias =
                candidates.find(|candidate| !names.contains(candidate.as_str())).expect("tool aliases are available");
            aliases.outbound.insert(original.to_string(), ToolName::new(alias.clone()).expect("valid alias"));
            aliases.inbound.insert(alias, ToolName::new(original).expect("existing tool name"));
        }
        aliases
    }

    fn apply(&self, request: &mut CompletionRequest) {
        for tool in &mut request.tools {
            if let Some(alias) = self.outbound.get(tool.name.as_str()) {
                Arc::make_mut(tool).name = alias.clone();
            }
        }
        if let Some(ToolChoice::Specific { function_names }) = &mut request.tool_choice {
            for name in function_names {
                rename(name, &self.outbound);
            }
        }
        for message in &mut request.chat_history {
            let needs_alias = match message.as_ref() {
                Message::Assistant(message) => {
                    message.tool_calls().any(|call| self.outbound.contains_key(call.function.name.as_str()))
                }
                Message::User { content } => content.iter().any(|part| {
                    matches!(part, UserContent::ToolResult(result) if self.outbound.contains_key(result.name.as_str()))
                }),
                Message::System { .. } => false,
            };
            if !needs_alias {
                continue;
            }
            match Arc::make_mut(message) {
                Message::Assistant(message) => {
                    for part in &mut message.content {
                        if let AssistantContent::ToolCall(call) = part {
                            rename(&mut call.function.name, &self.outbound);
                        }
                    }
                }
                Message::User { content } => {
                    for part in content {
                        if let UserContent::ToolResult(result) = part {
                            rename(&mut result.name, &self.outbound);
                        }
                    }
                }
                Message::System { .. } => {}
            }
        }
    }

    fn restore_content(&self, content: &mut [AssistantContent]) {
        for part in content {
            if let AssistantContent::ToolCall(call) = part {
                rename(&mut call.function.name, &self.inbound);
            }
        }
    }
}

fn valid_name(name: &str) -> bool {
    name.len() <= 64 && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn rename(name: &mut ToolName, aliases: &BTreeMap<String, ToolName>) {
    if let Some(alias) = aliases.get(name.as_str()) {
        *name = alias.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rig_core::{
        completion::ToolDefinition,
        message::{AssistantMessage, ProviderCallId, ToolCall, ToolFunction, ToolResultContent},
    };
    use serde_json::json;

    #[test]
    fn aliases_reserved_names_history_and_restricted_choice() {
        let retired = ToolName::new("migration.old:tool").unwrap();
        let long = ToolName::new("x".repeat(65)).unwrap();
        let reserved = ToolName::new("minerva_tool_0").unwrap();
        let call_id = ProviderCallId::new("fixture-call").unwrap();
        let call = ToolCall::new(call_id.into(), ToolFunction::new(retired.clone(), json!({})));
        let result = call.result(vec![ToolResultContent::Json { value: json!("fixture") }]);

        let mut request = CompletionRequest::new("continue");
        request.chat_history.insert(0, Arc::new(Message::User { content: vec![UserContent::ToolResult(result)] }));
        request
            .chat_history
            .insert(0, Arc::new(Message::Assistant(AssistantMessage::new(vec![AssistantContent::ToolCall(call)]))));
        request.tools = [&long, &reserved]
            .into_iter()
            .map(|name| Arc::new(ToolDefinition::new(name.clone(), "fixture", json!({}))))
            .collect();
        request.tool_choice = Some(ToolChoice::Specific { function_names: vec![long.clone()] });

        let aliases = Aliases::for_request(&request);
        aliases.apply(&mut request);

        let Message::Assistant(message) = request.chat_history[0].as_ref() else { panic!("missing call") };
        let Message::User { content } = request.chat_history[1].as_ref() else { panic!("missing result") };
        let UserContent::ToolResult(result) = &content[0] else { panic!("missing result") };
        let name = &message.tool_calls().next().unwrap().function.name;
        assert_eq!(name.as_str(), "minerva_tool_1");
        assert_eq!(&result.name, name);
        assert_eq!(aliases.inbound[name.as_str()], retired);
        assert_eq!(request.tools[0].name.as_str(), "minerva_tool_2");
        assert_eq!(request.tools[1].name, reserved);
        assert_eq!(
            request.tool_choice,
            Some(ToolChoice::Specific { function_names: vec![request.tools[0].name.clone()] })
        );
    }
}
