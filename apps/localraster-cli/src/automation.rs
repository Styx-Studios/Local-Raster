use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr};

use serde_json::Value;

use localraster_automation::{Headless, LocalRasterMcp, security};

use crate::{
    CliError, Result,
    args::{CommandsArgs, McpArgs, ServeArgs},
    output::{JsonStyle, print_json},
};

pub(crate) fn commands(a: &CommandsArgs, out: &mut dyn Write) -> Result {
    let h = Headless::new();
    let list = h.command_list();
    let needle = a.filter.as_deref().map(str::to_lowercase);
    let items: Vec<&Value> = list
        .as_array()
        .map(|v| v.iter().collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|c| needle.as_ref().is_none_or(|n| localraster_engine::commands::list_entry_matches(c, n)))
        .collect();
    if a.json {
        return print_json(out, &Value::Array(items.into_iter().cloned().collect()), JsonStyle::Pretty);
    }
    for c in items {
        let menu = c["menu"].as_array().map(|m| m.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" > ")).unwrap_or_default();
        writeln!(out, "{:<44} {:<32} {}", c["id"].as_str().unwrap_or(""), c["label"].as_str().unwrap_or(""), menu)?;
    }
    Ok(())
}

pub(crate) fn serve(a: &ServeArgs, err: &mut dyn Write) -> Result {
    use std::sync::{Arc, Mutex};
    let h = Arc::new(Mutex::new(Headless::with_workspace(a.automation.workspace()?)));
    match a.port {
        Some(port) => {
            if a.port_from_env {
                // Name the mode switch: an exported variable changes what this command does, and
                // unsetting it (or setting it empty) is the way back to stdio.
                let _ = writeln!(err, "localraster-cli: LOCALRASTER_CONTROL_PORT={port} is set; serving on TCP instead of stdio (unset it to serve stdio)");
            }
            let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port)).to_string();
            let (supplied, token_file) = (a.control.control_token.as_deref(), a.control.control_token_file.as_deref());
            // A generated token is kept in a private file named after the bound port (`--port 0`
            // picks one), and only the file's path is printed, never the token.
            let generated = supplied.is_none() && token_file.is_none();
            let token = if generated { security::generate_token()? } else { security::server_token(supplied, token_file)? };
            if let Some(path) = token_file {
                let _ = writeln!(err, "localraster-cli control token file: {}", path.display());
            }
            let kept = token.clone();
            localraster_automation::rpc::serve_tcp(&addr, h, token, |local| {
                if generated {
                    let path = security::keep_generated_token(security::generated_token_dir().as_deref(), local.port(), &kept)?;
                    let _ = writeln!(err, "localraster-cli control token file: {}", path.display());
                }
                let _ = writeln!(err, "localraster-cli serving on {local}");
                Ok(())
            })?;
            Ok(())
        }
        None => {
            let stdin = std::io::stdin();
            Ok(localraster_automation::rpc::serve_lines(&h, stdin.lock(), std::io::stdout())?)
        }
    }
}

pub(crate) fn mcp(a: &McpArgs, err: &mut dyn Write) -> Result {
    let server = match &a.bridge {
        Some(addr) => {
            // `--connect` (the same flag as `--bridge`): a bare port means loopback, and a host
            // that isn't loopback is refused before the bridge connects.
            let addr = craft_mcp::remote::normalize_addr(&addr.to_string()).map_err(CliError::Connect)?;
            if a.bridge_from_env {
                // Name the mode switch, as `serve` does: the way back to headless is to unset it.
                let _ = writeln!(
                    err,
                    "localraster-cli: LOCALRASTER_CONTROL_PORT is set; bridging to the app on {addr} instead of a headless engine (unset it to run headless)"
                );
            }
            let token = security::client_token(a.control.control_token.as_deref(), a.control.control_token_file.as_deref())?;
            LocalRasterMcp::bridge(&addr, &token)?
        }
        None => LocalRasterMcp::headless_with_workspace(a.automation.workspace()?),
    };
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    Ok(rt.block_on(server.serve_stdio())?)
}
