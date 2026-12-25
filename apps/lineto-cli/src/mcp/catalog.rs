use serde_json::{Value, json};

pub fn list(desktop: bool) -> Value {
    let string = || json!({"type":"string","minLength":1});
    let version =
        || json!({"type":"string","description":"Version from the latest document response"});
    let id = || json!({"type":"string","description":"Document handle from open_document"});
    let bounds = || {
        json!({"type":"array","items":{"type":"number"},"minItems":4,"maxItems":4,
        "description":"Canvas coordinates [x,y,width,height]"})
    };
    let ids = || json!({"type":"array","items":{"type":"string"}});
    let size = || json!({"type":"integer","minimum":1,"maximum":8192});
    let mut result = json!({"tools":[
        tool("capabilities","Get supported operations and output formats.",json!({}),&[],true),
        tool("open_document","Open a saved .lto document in an isolated headless session.",
            json!({"path":string()}),&["path"],false),
        tool("list_documents","List open document handles, versions and unsaved status.",json!({}),&[],true),
        tool("inspect_document","Read objects, geometry, layers and connections. Pass the cursor for the next page.",
            json!({"document":id(),"expected_version":version(),"query":{"type":"object","properties":{
                "ids":ids(),"layer":string(),"kind":string(),"region":bounds(),
                "cursor":string(),"limit":{"type":"integer","minimum":1,"maximum":256}
            },"additionalProperties":false}}),&["document"],true),
        tool("render_view","Render the whole canvas, a region, or the area occupied by objects. Returns PNG inline unless output is supplied.",
            json!({"document":id(),"expected_version":version(),"output":string(),"width":size(),"height":size(),
                "format":{"enum":["png","svg"]},
                "background":{"enum":["white","document","transparent"],"default":"white"},"scope":{"oneOf":[
                    scope("all",json!({}),&["type"]),
                    scope("region",json!({"bounds":bounds()}),&["type","bounds"]),
                    scope("objects",json!({"ids":ids(),"isolate":{"type":"boolean"}}),&["type","ids"])
                ]}}),&["document"],false),
        tool("apply_batch","Apply an atomic batch with one undo step. Add-shape refs may be used as @ref in later steps.",
            json!({"document":id(),"expected_version":version(),"dry_run":{"type":"boolean"},
                "operations":{"type":"array","minItems":1,"maxItems":256,"items":{"oneOf":[
                    op("add_shape",json!({"kind":{"enum":["rect","rectangle","rounded_rect","diamond","ellipse","circle","terminator"]},
                        "bounds":bounds(),"ref":string()}),&["kind","bounds"]),
                    op("move",json!({"ids":ids(),"dx":{"type":"number"},"dy":{"type":"number"}}),&["ids","dx","dy"]),
                    op("resize",json!({"id":string(),"bounds":bounds()}),&["id","bounds"]),
                    op("set_text",json!({"id":string(),"text":{"type":"string"}}),&["id","text"]),
                    op("connect",json!({"from":string(),"to":string()}),&["from","to"]),
                    op("delete",json!({"ids":ids()}),&["ids"]),
                    op("set_style",json!({"id":string(),"fill":rgba(),"stroke":rgba(),"stroke_width":{"type":"number","exclusiveMinimum":0,"maximum":128}}),&["id"])
                ]}}}),&["document","expected_version","operations"],false),
        tool("undo","Undo the last committed edit.",json!({"document":id(),"expected_version":version()}),&["document","expected_version"],false),
        tool("redo","Redo the last undone edit.",json!({"document":id(),"expected_version":version()}),&["document","expected_version"],false),
        tool("save_document","Publish a new .lto copy and verify it by reading it back.",json!({"document":id(),
            "expected_version":version(),"output":string(),"key":string()}),&["document","expected_version","output","key"],false),
        tool("operation_status","Verify the destination of a prior file save by its retry key.",json!({"key":string()}),&["key"],true),
        tool("close_document","Release a session. Unsaved edits require discard=true.",
            json!({"document":id(),"discard":{"type":"boolean"}}),&["document"],false)
    ]});
    if desktop && let Some(tools) = result["tools"].as_array_mut() {
        tools.retain(|tool| {
            !matches!(
                tool["name"].as_str(),
                Some("open_document" | "close_document")
            )
        });
        for tool in tools {
            if matches!(tool["name"].as_str(), Some("apply_batch" | "undo" | "redo")) {
                tool["inputSchema"]["properties"]["key"] = string();
                if let Some(required) = tool["inputSchema"]["required"].as_array_mut() {
                    required.push(json!("key"));
                }
            }
        }
    }
    result
}

fn tool(
    name: &str,
    description: &str,
    mut fields: Value,
    required: &[&str],
    read_only: bool,
) -> Value {
    fields["workflow_id"] =
        json!({"type":"string","description":"Correlation ID returned by a prior request"});
    json!({"name":name,"description":description,"inputSchema":schema(fields,required),
        "annotations":{"readOnlyHint":read_only,"openWorldHint":false}})
}

fn schema(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}

fn op(name: &str, mut fields: Value, required: &[&str]) -> Value {
    fields["op"] = json!({"const":name});
    let mut required = required.to_vec();
    required.push("op");
    schema(fields, &required)
}

fn scope(name: &str, mut fields: Value, required: &[&str]) -> Value {
    fields["type"] = json!({"const":name});
    schema(fields, required)
}

fn rgba() -> Value {
    json!({"type":"array","items":{"type":"integer","minimum":0,"maximum":255},"minItems":4,"maxItems":4})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_background_catalog_matches_both_backends() -> Result<(), &'static str> {
        for desktop in [false, true] {
            let catalog = list(desktop);
            let tool = catalog["tools"]
                .as_array()
                .ok_or("missing tools")?
                .iter()
                .find(|tool| tool["name"] == "render_view")
                .ok_or("missing render tool")?;
            let field = &tool["inputSchema"]["properties"]["background"];
            assert_eq!(field["enum"], json!(["white", "document", "transparent"]));
            assert_eq!(field["default"], "white");
            assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        }
        Ok(())
    }
}
