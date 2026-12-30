pub use slu_ipc::commands::WidgetCli;
use slu_ipc::commands::WidgetCommand;

use seelen_core::resource::{WidgetId, WidgetTriggerPayload};

use crate::{
    error::Result,
    server::api,
    widgets::{dismiss_widget_internal, manager::WIDGET_MANAGER, trigger_widget_internal},
};

pub fn run(cmd: WidgetCli, json_output: bool) -> Result<Option<String>> {
    match cmd.command {
        WidgetCommand::List => {
            let val = api::build_widgets_json();
            if json_output {
                return Ok(Some(serde_json::to_string_pretty(&val)?));
            }
            let lines: Vec<String> = val["widgets"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .map(|w| {
                            format!(
                                "{}\t{}\tlazy={}\tkeepAlive={}",
                                w["id"].as_str().unwrap_or("?"),
                                w["status"].as_str().unwrap_or("?"),
                                w["lazy"],
                                w["keepAlive"],
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            Ok(Some(lines.join("\n")))
        }
        WidgetCommand::Status { widget_id } => {
            let val = api::build_widget_status_json(widget_id.as_deref());
            if json_output {
                return Ok(Some(serde_json::to_string_pretty(&val)?));
            }
            Ok(Some(serde_json::to_string_pretty(&val)?))
        }
        WidgetCommand::Trigger { widget_id } => {
            trigger_widget_internal(WidgetTriggerPayload::new(widget_id.clone().into()))?;
            if json_output {
                return Ok(Some(
                    serde_json::json!({ "ok": true, "id": widget_id, "action": "trigger" })
                        .to_string(),
                ));
            }
            Ok(None)
        }
        WidgetCommand::Dismiss { widget_id } => {
            dismiss_widget_internal(WidgetId::from(widget_id.clone()))?;
            if json_output {
                return Ok(Some(
                    serde_json::json!({ "ok": true, "id": widget_id, "action": "dismiss" })
                        .to_string(),
                ));
            }
            Ok(None)
        }
        WidgetCommand::Reload { widget_id } => {
            let count = WIDGET_MANAGER.reload_widget(&WidgetId::from(widget_id.clone()))?;
            if json_output {
                return Ok(Some(
                    serde_json::json!({ "ok": true, "id": widget_id, "action": "reload", "reloaded": count })
                        .to_string(),
                ));
            }
            Ok(Some(format!("reloaded {count} instance(s) of {widget_id}")))
        }
        WidgetCommand::Prewarm { widget_id } => {
            let count = WIDGET_MANAGER.prewarm_widget(&WidgetId::from(widget_id.clone()))?;
            if json_output {
                return Ok(Some(
                    serde_json::json!({ "ok": true, "id": widget_id, "action": "prewarm", "started": count })
                        .to_string(),
                ));
            }
            Ok(Some(format!("prewarmed {count} instance(s) of {widget_id}")))
        }
    }
}
