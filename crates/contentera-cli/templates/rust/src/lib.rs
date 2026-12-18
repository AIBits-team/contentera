wit_bindgen::generate!({ world: "plugin" });

struct Plugin;

impl Guest for Plugin {
    fn invoke(kind: Extension, input: String) -> String {
        let value: serde_json::Value = serde_json::from_str(&input).unwrap();
        handler::handle(kind, value).to_string()
    }
}

mod handler;
export!(Plugin);
