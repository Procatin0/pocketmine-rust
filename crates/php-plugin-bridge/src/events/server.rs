use serde_json::{json, Value};

use crate::event::Event;

/// Fired when a command is executed from the server console. Cancellable.
pub struct ServerCommandEvent {
    pub sender: String,
    pub command: String,
    pub cancelled: bool,
}

impl ServerCommandEvent {
    pub fn new(command: impl Into<String>) -> Self {
        Self {
            sender: "CONSOLE".to_string(),
            command: command.into(),
            cancelled: false,
        }
    }

    pub fn with_sender(sender: impl Into<String>, command: impl Into<String>) -> Self {
        Self {
            sender: sender.into(),
            command: command.into(),
            cancelled: false,
        }
    }
}

impl Event for ServerCommandEvent {
    fn name(&self) -> &str {
        "ServerCommandEvent"
    }

    fn is_cancellable(&self) -> bool {
        true
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled
    }

    fn set_cancelled(&mut self, cancel: bool) {
        self.cancelled = cancel;
    }

    fn to_json(&self) -> Value {
        json!({
            "sender": self.sender,
            "command": self.command,
            "cancelled": self.cancelled
        })
    }

    fn apply_json(&mut self, value: &Value) {
        if let Some(sender) = value.get("sender") {
            if let Some(name) = sender.as_str() {
                self.sender = name.to_string();
            } else if let Some(name) = sender.get("name").and_then(Value::as_str) {
                self.sender = name.to_string();
            }
        }
        if let Some(command) = value.get("command").and_then(Value::as_str) {
            self.command = command.to_string();
        }
        if let Some(cancelled) = value.get("cancelled").and_then(Value::as_bool) {
            self.cancelled = cancelled;
        }
    }

    fn encode_wire(
        &self,
        w: &mut crate::runtime::wire::IgWriter<'_>,
    ) -> Result<(), crate::error::PluginError> {
        w.write_array_header(3);
        w.write_map_entry("sender", |w| w.write_str(&self.sender));
        w.write_map_entry("command", |w| w.write_str(&self.command));
        w.write_map_entry("cancelled", |w| w.write_bool(self.cancelled));
        Ok(())
    }

    fn apply_wire(
        &mut self,
        reader: &mut crate::runtime::wire::IgReader<'_>,
    ) -> Result<(), crate::error::PluginError> {
        crate::events::apply_wire_map(reader, |key, r| {
            match key {
                "sender" => {
                    let val = r.read_value()?;
                    if let Some(name) = val.as_str() {
                        self.sender = name.to_string();
                    } else if let Some(name) = val.get("name").and_then(Value::as_str) {
                        self.sender = name.to_string();
                    }
                }
                "command" => {
                    if let Some(s) = r.read_opt_string()? {
                        self.command = s;
                    }
                }
                "cancelled" => {
                    if let Some(b) = r.read_bool_opt()? {
                        self.cancelled = b;
                    }
                }
                _ => r.skip_value()?,
            }
            Ok(())
        })
    }
}
