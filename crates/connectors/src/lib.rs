//! Account connectors (Gmail, Google Calendar, GitHub, Slack, Linear, Notion, Outlook)
//! using OAuth2 PKCE with a loopback redirect. Tokens live in the OS keychain.

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "prism-connectors");
    }
}
