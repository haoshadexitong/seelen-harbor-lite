pub use slu_ipc::commands::TaskSwitcherClient;
use slu_ipc::commands::TaskSwitcherCommand;

use seelen_core::resource::WidgetTriggerPayload;

use crate::{error::Result, widgets::trigger_widget_internal};

pub fn process(cmd: TaskSwitcherClient) -> Result<()> {
    match cmd.command {
        TaskSwitcherCommand::SelectNextTask { auto_confirm } => {
            let mut args = WidgetTriggerPayload::new("@seelen/task-switcher".into());
            args.add_custom_arg("direction", "next");
            args.add_custom_arg("autoConfirm", auto_confirm);
            trigger_widget_internal(args)?;
        }
        TaskSwitcherCommand::SelectPreviousTask { auto_confirm } => {
            let mut args = WidgetTriggerPayload::new("@seelen/task-switcher".into());
            args.add_custom_arg("direction", "previous");
            args.add_custom_arg("autoConfirm", auto_confirm);
            trigger_widget_internal(args)?;
        }
    }
    Ok(())
}
