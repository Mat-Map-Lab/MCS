//! mcs-mcp: started by an AI assistant, which talks to it on stdin and stdout.

use std::process::ExitCode;

const USAGE: &str = "\
mcs-mcp: mission planning for AI assistants (Model Context Protocol, stdio)

An assistant starts it; it takes no options. Add it to the assistant's MCP servers:
  { \"mcpServers\": { \"mcs\": { \"command\": \"<install folder>/bin/mcs-mcp\" } } }

It works on .mission files, and on the mission open in MCS while
SETTINGS > AI assistants allows it. It never talks to a vehicle.";

fn main() -> ExitCode {
    if std::env::args_os().skip(1).any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match mcs_mcp::rpc::serve(std::io::stdin().lock(), std::io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mcs-mcp: {e}");
            ExitCode::FAILURE
        }
    }
}
