//! The M0 gate of the capability framework (ADR-020): the shortcut tools
//! rendered from capabilities are exactly the tools listed before it, byte
//! for byte. `tools_list.json` is the listing as it was.

#[test]
fn shortcut_tools_are_unchanged() {
    let golden: serde_json::Value =
        serde_json::from_str(include_str!("tools_list.json")).expect("golden file");
    let tools = contentera_mcp::tools::shortcuts();
    assert_eq!(serde_json::to_value(&tools).unwrap(), golden);
    assert_eq!(
        serde_json::to_string_pretty(&tools).unwrap() + "\n",
        include_str!("tools_list.json")
    );
}
