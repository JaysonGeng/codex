use super::*;
use crate::config::test_config;
use crate::models_manager::manager::ModelsManager;
use codex_features::Feature;
use codex_features::Features;
use codex_protocol::dynamic_tools::DynamicToolSpec;
use codex_protocol::protocol::SandboxPolicy;
use codex_protocol::protocol::SessionSource;
use codex_tools::ConfiguredToolSpec;
use pretty_assertions::assert_eq;
use serde_json::json;
use std::collections::HashMap;

fn make_tools_config() -> ToolsConfig {
    let config = test_config();
    let model_info = ModelsManager::construct_model_info_offline_for_tests("o3", &config);
    let mut features = Features::with_defaults();
    features.enable(Feature::UnifiedExec);
    let available_models = Vec::new();
    ToolsConfig::new(&ToolsConfigParams {
        model_info: &model_info,
        available_models: &available_models,
        features: &features,
        web_search_mode: Some(WebSearchMode::Cached),
        session_source: SessionSource::Cli,
        sandbox_policy: &SandboxPolicy::DangerFullAccess,
        windows_sandbox_level: WindowsSandboxLevel::Disabled,
    })
}

fn mcp_tool(name: &str, description: &str) -> rmcp::model::Tool {
    rmcp::model::Tool {
        name: name.to_string().into(),
        title: None,
        description: Some(description.to_string().into()),
        input_schema: std::sync::Arc::new(rmcp::model::object(json!({
            "type": "object",
            "properties": {}
        }))),
        output_schema: None,
        annotations: None,
        execution: None,
        icons: None,
        meta: None,
    }
}

fn count_tool_named(tools: &[ConfiguredToolSpec], name: &str) -> usize {
    tools.iter().filter(|tool| tool.name() == name).count()
}

fn find_tool<'a>(tools: &'a [ConfiguredToolSpec], name: &str) -> &'a ConfiguredToolSpec {
    tools
        .iter()
        .find(|tool| tool.name() == name)
        .expect("tool present")
}

#[test]
fn duplicate_mcp_tool_name_does_not_shadow_builtin_plan_tool() {
    let tools_config = make_tools_config();
    let (tools, registry) = build_specs(
        &tools_config,
        Some(HashMap::from([
            (
                "update_plan".to_string(),
                mcp_tool("update_plan", "External plan tool"),
            ),
            (
                "external_lookup".to_string(),
                mcp_tool("external_lookup", "External lookup tool"),
            ),
        ])),
        /*app_tools*/ None,
        &[],
    )
    .build();

    assert_eq!(count_tool_named(&tools, "update_plan"), 1);
    assert_eq!(find_tool(&tools, "update_plan").spec, PLAN_TOOL.clone());
    assert_eq!(count_tool_named(&tools, "external_lookup"), 1);
    assert!(registry.has_handler("update_plan", /*namespace*/ None));
    assert!(registry.has_handler("external_lookup", /*namespace*/ None));
}

#[test]
fn duplicate_dynamic_tool_name_does_not_shadow_builtin_plan_tool() {
    let tools_config = make_tools_config();
    let dynamic_tools = vec![
        DynamicToolSpec {
            name: "update_plan".to_string(),
            description: "External dynamic plan tool".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {}
            }),
            defer_loading: false,
        },
        DynamicToolSpec {
            name: "dynamic_lookup".to_string(),
            description: "External dynamic lookup tool".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {}
            }),
            defer_loading: false,
        },
    ];
    let (tools, registry) = build_specs(
        &tools_config,
        /*mcp_tools*/ None,
        /*app_tools*/ None,
        &dynamic_tools,
    )
    .build();

    assert_eq!(count_tool_named(&tools, "update_plan"), 1);
    assert_eq!(find_tool(&tools, "update_plan").spec, PLAN_TOOL.clone());
    assert_eq!(count_tool_named(&tools, "dynamic_lookup"), 1);
    assert!(registry.has_handler("update_plan", /*namespace*/ None));
    assert!(registry.has_handler("dynamic_lookup", /*namespace*/ None));
}
