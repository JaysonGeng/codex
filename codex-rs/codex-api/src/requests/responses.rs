use codex_protocol::models::ResponseItem;
use serde_json::Value;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Compression {
    #[default]
    None,
    Zstd,
}

const COMPLETED_STATUS: &str = "completed";

/// Restores output-item fields that `ResponseItem` intentionally skips so replayed
/// assistant history remains valid Responses API input on full-create requests.
pub(crate) fn attach_preserved_item_metadata(
    payload_json: &mut Value,
    original_items: &[ResponseItem],
) {
    let Some(input_value) = payload_json.get_mut("input") else {
        return;
    };
    let Value::Array(items) = input_value else {
        return;
    };

    for (value, item) in items.iter_mut().zip(original_items.iter()) {
        let Some(obj) = value.as_object_mut() else {
            continue;
        };

        match item {
            ResponseItem::Reasoning { id, .. }
            | ResponseItem::WebSearchCall { id: Some(id), .. }
            | ResponseItem::FunctionCall { id: Some(id), .. }
            | ResponseItem::ToolSearchCall { id: Some(id), .. }
            | ResponseItem::LocalShellCall { id: Some(id), .. }
            | ResponseItem::CustomToolCall { id: Some(id), .. } => {
                if !id.is_empty() {
                    obj.insert("id".to_string(), Value::String(id.clone()));
                }
            }
            ResponseItem::Message {
                id: Some(id), role, ..
            } => {
                if id.is_empty() {
                    continue;
                }

                obj.insert("id".to_string(), Value::String(id.clone()));
                if role == "assistant" {
                    obj.insert(
                        "status".to_string(),
                        Value::String(COMPLETED_STATUS.to_string()),
                    );
                }
            }
            _ => {}
        }
    }
}
