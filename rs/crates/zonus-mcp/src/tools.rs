//! Project the tagged wire request schema into one MCP input object per tool.

use rmcp::model::Tool;
use schemars::generate::SchemaSettings;
use serde_json::Value;
use zonus_agent_protocol::Request;

pub(crate) fn from_protocol() -> Vec<Tool> {
    let schema = SchemaSettings::draft2020_12()
        .with(|settings| settings.inline_subschemas = true)
        .into_generator()
        .into_root_schema_for::<Request>();
    let mut tools = Vec::new();
    collect_tools(schema.to_value(), &mut tools);
    tools
}

fn collect_tools(schema: Value, tools: &mut Vec<Tool>) {
    let Value::Object(mut object) = schema else {
        panic!("request schema must be an object");
    };
    if let Some(Value::Array(variants)) = object.remove("anyOf").or_else(|| object.remove("oneOf"))
    {
        for variant in variants {
            collect_tools(variant, tools);
        }
        return;
    }
    let properties = object
        .get_mut("properties")
        .and_then(Value::as_object_mut)
        .expect("tool properties");
    let tag = properties.remove("tool").expect("tool discriminator");
    let name = tag["const"].as_str().expect("tool name").to_owned();
    let required = object
        .get_mut("required")
        .and_then(Value::as_array_mut)
        .expect("required tool discriminator");
    required.retain(|field| field != "tool");
    if required.is_empty() {
        object.remove("required");
    }
    let description = object
        .remove("description")
        .and_then(|value| value.as_str().map(str::to_owned));
    tools.push(Tool::new_with_raw(
        name,
        description.map(Into::into),
        object,
    ));
}
