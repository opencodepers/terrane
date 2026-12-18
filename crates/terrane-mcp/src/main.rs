//! `terrane-mcp` binary: runs the Terrane MCP server on stdio.

fn main() {
    if let Err(e) = terrane_mcp::serve_stdio() {
        eprintln!("terrane-mcp: {e}");
        std::process::exit(1);
    }
}
