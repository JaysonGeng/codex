use crate::function_tool::FunctionCallError;
use crate::mcp_connection_manager::ToolInfo;
use crate::tools::context::ToolInvocation;
use crate::tools::context::ToolPayload;
use crate::tools::context::ToolSearchOutput;
use crate::tools::registry::ToolHandler;
use crate::tools::registry::ToolKind;
use async_trait::async_trait;
use bm25::Document;
use bm25::Language;
use bm25::SearchEngineBuilder;
use codex_tools::ResponsesApiNamespace;
use codex_tools::ResponsesApiNamespaceTool;
use codex_tools::ToolSearchOutputTool;
use codex_tools::mcp_tool_to_deferred_responses_api_tool;
use std::collections::HashMap;

pub struct ToolSearchHandler {
    tools: HashMap<String, ToolInfo>,
}

pub(crate) const TOOL_SEARCH_TOOL_NAME: &str = "tool_search";
pub(crate) const DEFAULT_LIMIT: usize = 8;

impl ToolSearchHandler {
    pub fn new(tools: HashMap<String, ToolInfo>) -> Self {
        Self { tools }
    }
}

#[async_trait]
impl ToolHandler for ToolSearchHandler {
    type Output = ToolSearchOutput;

    fn kind(&self) -> ToolKind {
        ToolKind::Function
    }

    async fn handle(
        &self,
        invocation: ToolInvocation,
    ) -> Result<ToolSearchOutput, FunctionCallError> {
        let ToolInvocation { payload, .. } = invocation;

        let args = match payload {
            ToolPayload::ToolSearch { arguments } => arguments,
            _ => {
                return Err(FunctionCallError::Fatal(format!(
                    "{TOOL_SEARCH_TOOL_NAME} handler received unsupported payload"
                )));
            }
        };

        let query = args.query.trim();
        if query.is_empty() {
            return Err(FunctionCallError::RespondToModel(
                "query must not be empty".to_string(),
            ));
        }
        let limit = args.limit.unwrap_or(DEFAULT_LIMIT);

        if limit == 0 {
            return Err(FunctionCallError::RespondToModel(
                "limit must be greater than zero".to_string(),
            ));
        }

        let mut entries: Vec<(String, ToolInfo)> = self.tools.clone().into_iter().collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));

        if entries.is_empty() {
            return Ok(ToolSearchOutput { tools: Vec::new() });
        }

        let documents: Vec<Document<usize>> = entries
            .iter()
            .enumerate()
            .map(|(idx, (name, info))| Document::new(idx, build_search_text(name, info)))
            .collect();
        let search_engine =
            SearchEngineBuilder::<usize>::with_documents(Language::English, documents).build();
        let results = search_engine.search(query, limit);

        let matched_entries = results
            .into_iter()
            .filter_map(|result| entries.get(result.document.id))
            .collect::<Vec<_>>();
        let tools = serialize_tool_search_output_tools(&matched_entries).map_err(|err| {
            FunctionCallError::Fatal(format!("failed to encode tool_search output: {err}"))
        })?;

        Ok(ToolSearchOutput { tools })
    }
}

fn serialize_tool_search_output_tools(
    matched_entries: &[&(String, ToolInfo)],
) -> Result<Vec<ToolSearchOutputTool>, serde_json::Error> {
    let mut grouped: Vec<(String, String, Vec<ToolInfo>)> = Vec::new();
    for (_name, tool) in matched_entries {
        if let Some((_, _, tools)) = grouped
            .iter_mut()
            .find(|(namespace, _, _)| namespace == &tool.tool_namespace)
        {
            tools.push(tool.clone());
        } else {
            grouped.push((
                tool.tool_namespace.clone(),
                namespace_description(tool),
                vec![tool.clone()],
            ));
        }
    }

    let mut results = Vec::with_capacity(grouped.len());
    for (namespace, description, mut tools) in grouped {
        tools.sort_by(|left, right| {
            left.tool_name
                .cmp(&right.tool_name)
                .then_with(|| left.tool.name.as_ref().cmp(right.tool.name.as_ref()))
        });
        let tools = tools
            .iter()
            .map(|tool| {
                mcp_tool_to_deferred_responses_api_tool(tool.tool_name.clone(), &tool.tool)
                    .map(ResponsesApiNamespaceTool::Function)
            })
            .collect::<Result<Vec<_>, _>>()?;

        results.push(ToolSearchOutputTool::Namespace(ResponsesApiNamespace {
            name: namespace,
            description,
            tools,
        }));
    }

    Ok(results)
}

fn namespace_description(tool: &ToolInfo) -> String {
    let description = tool
        .connector_description
        .as_deref()
        .map(str::trim)
        .filter(|connector_description| !connector_description.is_empty())
        .map(str::to_string)
        .or_else(|| {
            tool.connector_name
                .as_deref()
                .map(str::trim)
                .filter(|connector_name| !connector_name.is_empty())
                .map(|connector_name| format!("Tools for working with {connector_name}."))
        });

    let mut plugin_display_names = tool
        .plugin_display_names
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|plugin_name| !plugin_name.is_empty())
        .map(str::to_string)
        .collect::<Vec<_>>();
    plugin_display_names.sort_unstable();
    plugin_display_names.dedup();

    if plugin_display_names.is_empty() {
        return description.unwrap_or_default();
    }

    let plugin_provenance = format!(
        "Available via plugins: {}.",
        plugin_display_names.join(", ")
    );
    match description {
        Some(description) if description.ends_with('.') => {
            format!("{description} {plugin_provenance}")
        }
        Some(description) => format!("{description}. {plugin_provenance}"),
        None => plugin_provenance,
    }
}

fn build_search_text(name: &str, info: &ToolInfo) -> String {
    let mut parts = vec![
        name.to_string(),
        info.tool_name.clone(),
        info.server_name.clone(),
    ];

    if let Some(title) = info.tool.title.as_deref()
        && !title.trim().is_empty()
    {
        parts.push(title.to_string());
    }

    if let Some(description) = info.tool.description.as_deref()
        && !description.trim().is_empty()
    {
        parts.push(description.to_string());
    }

    if let Some(connector_name) = info.connector_name.as_deref()
        && !connector_name.trim().is_empty()
    {
        parts.push(connector_name.to_string());
    }

    if let Some(connector_id) = info.connector_id.as_deref()
        && !connector_id.trim().is_empty()
    {
        parts.push(connector_id.to_string());
    }

    if let Some(connector_description) = info.connector_description.as_deref()
        && !connector_description.trim().is_empty()
    {
        parts.push(connector_description.to_string());
    }

    parts.extend(
        info.plugin_display_names
            .iter()
            .map(String::as_str)
            .map(str::trim)
            .filter(|plugin_name| !plugin_name.is_empty())
            .map(str::to_string),
    );

    parts.extend(
        info.tool
            .input_schema
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .map(|map| map.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default(),
    );

    parts.join(" ")
}

#[cfg(test)]
#[path = "tool_search_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "tool_search_metadata_tests.rs"]
mod metadata_tests;
