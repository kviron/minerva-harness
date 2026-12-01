use std::{collections::BTreeMap, env, fs, path::Path};

use serde::{Deserialize, Serialize};

const MARKER: &str = "# Generated MCP declarations. Edit src/<module>/tools.toml.";
const SYNC: &str = "EAST_EXPRESS_SYNC_MANIFEST";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    tools: Vec<Tool>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Tool {
    name: String,
    description: String,
    input_schema: String,
    read_only: bool,
    destructive: bool,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-env-changed={SYNC}");
    println!("cargo:rerun-if-changed=plugin.toml");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=schemas/mcp");

    let mut tools = BTreeMap::new();
    for entry in fs::read_dir("src")? {
        let entry = entry?;
        let fragment = entry.path().join("tools.toml");
        if !fragment.is_file() {
            continue;
        }
        let module = entry.file_name().into_string().map_err(|_| "Invalid MCP module name")?;
        assert!(
            module.starts_with(|c: char| c.is_ascii_lowercase()) && valid_identifier(&module),
            "Invalid MCP module name: {module}"
        );
        let catalog: Catalog = toml::from_str(&fs::read_to_string(&fragment)?)
            .map_err(|error| format!("{}: {error}", fragment.display()))?;
        for tool in catalog.tools {
            validate(&module, &tool)?;
            let name = tool.name.clone();
            if tools.insert(name.clone(), (module.clone(), tool)).is_some() {
                return Err(format!("Duplicate MCP tool: {name}").into());
            }
        }
    }

    let manifest = fs::read_to_string("plugin.toml")?.replace("\r\n", "\n");
    let (base, _) = manifest.split_once(MARKER).ok_or("Missing generated MCP section in plugin.toml")?;
    let manifest_base: toml::Value = toml::from_str(base)?;
    if manifest_base.get("contributes").and_then(|value| value.get("mcpTools")).is_some() {
        return Err("Move MCP declarations into src/<module>/tools.toml".into());
    }
    let mut expected = format!("{base}{MARKER}\n");
    let mut routes = String::from("const ROUTES: &[(&str, Handler)] = &[\n");
    for (name, (module, tool)) in tools {
        expected.push_str("\n[[contributes.mcpTools]]\n");
        expected.push_str(&toml::to_string(&tool)?);
        routes.push_str(&format!("    ({name:?}, crate::{module}::mcp::r#{name}),\n"));
    }
    routes.push_str("];\n");
    if manifest != expected {
        if env::var(SYNC).as_deref() == Ok("1") {
            fs::write("plugin.toml", expected)?;
        } else {
            return Err(format!("MCP declarations are out of sync. Run cargo build with {SYNC}=1.").into());
        }
    }
    fs::write(Path::new(&env::var("OUT_DIR")?).join("mcp_routes.rs"), routes)?;
    Ok(())
}

fn valid_identifier(value: &str) -> bool {
    value.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn validate(module: &str, tool: &Tool) -> Result<(), Box<dyn std::error::Error>> {
    let name = &tool.name;
    if !name.starts_with(|c: char| c.is_ascii_lowercase()) || name.len() > 40 || !valid_identifier(name) {
        return Err(format!("Invalid MCP tool name: {name}").into());
    }
    if tool.description.trim().is_empty() || tool.description.len() > 4096 || tool.read_only && tool.destructive {
        return Err(format!("Invalid MCP tool metadata: {name}").into());
    }
    let parent = format!("schemas/mcp/{module}");
    let path = Path::new(&tool.input_schema);
    if path.parent() != Some(Path::new(&parent)) || path.extension().and_then(|ext| ext.to_str()) != Some("json") {
        return Err(format!("{name}: expected a JSON schema in {parent}").into());
    }
    let schema = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let value: serde_json::Value =
        serde_json::from_str(&schema).map_err(|error| format!("{}: {error}", path.display()))?;
    if schema.len() > 256 << 10 || value["type"] != "object" {
        return Err(format!("{name}: expected an object schema no larger than 256 KiB").into());
    }
    Ok(())
}
