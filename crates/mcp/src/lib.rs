//! MCP server (rmcp) exposing Prism over stdio and streamable HTTP on localhost.

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "prism-mcp");
    }
}
