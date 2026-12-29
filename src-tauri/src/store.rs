//! What is different when the app comes from the Microsoft Store. Windows then
//! keeps the registry apart, so the usual start-up entry has no effect, and
//! notifications belong to the package.

#[cfg(windows)]
mod package {
    use tekadrop_core::{Error, Result};
    use windows::core::HSTRING;
    use windows::ApplicationModel::{Package, StartupTask, StartupTaskState};
    use windows::UI::Notifications::{
        ToastNotification, ToastNotificationManager, ToastTemplateType,
    };

    /// The same name as in `windows/msix.py`.
    const TASK: &str = "TekaDropStart";

    fn failed(error: windows::core::Error) -> Error {
        Error::System(error.to_string())
    }

    pub fn is_package() -> bool {
        Package::Current().is_ok()
    }

    fn task() -> Result<StartupTask> {
        StartupTask::GetAsync(&HSTRING::from(TASK))
            .and_then(|wait| wait.join())
            .map_err(failed)
    }

    fn on(state: StartupTaskState) -> bool {
        state == StartupTaskState::Enabled || state == StartupTaskState::EnabledByPolicy
    }

    pub fn autostart() -> Result<bool> {
        Ok(on(task()?.State().map_err(failed)?))
    }

    /// Windows does not switch it on again if the person switched it off in
    /// the Task Manager. The switch in the settings then stays off.
    pub fn set_autostart(enabled: bool) -> Result<()> {
        let task = task()?;
        if enabled {
            task.RequestEnableAsync()
                .and_then(|wait| wait.join())
                .map_err(failed)?;
        } else {
            task.Disable().map_err(failed)?;
        }
        Ok(())
    }

    pub fn notify(title: &str, body: &str) -> Result<()> {
        let show = || {
            let toast =
                ToastNotificationManager::GetTemplateContent(ToastTemplateType::ToastText02)?;
            let lines = toast.GetElementsByTagName(&HSTRING::from("text"))?;
            for (line, text) in [title, body].into_iter().enumerate() {
                let text = toast.CreateTextNode(&HSTRING::from(text))?;
                lines.Item(line as u32)?.AppendChild(&text)?;
            }
            ToastNotificationManager::CreateToastNotifier()?
                .Show(&ToastNotification::CreateToastNotification(&toast)?)
        };
        show().map_err(failed)
    }
}

#[cfg(not(windows))]
mod package {
    use tekadrop_core::Result;

    pub fn is_package() -> bool {
        false
    }
    pub fn autostart() -> Result<bool> {
        Ok(false)
    }
    pub fn set_autostart(_enabled: bool) -> Result<()> {
        Ok(())
    }
    pub fn notify(_title: &str, _body: &str) -> Result<()> {
        Ok(())
    }
}

pub use package::*;
