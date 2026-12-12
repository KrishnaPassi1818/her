use crate::{
    AppEntry, AppId, CommandOutput, CommandSpec, Image, InputEvent, Pid, PlatformBackend,
    PlatformError, SystemInfo, Target, UiTree, Window, WindowId,
};

/// macOS platform backend stub (ADR-014: not implemented in this Linux-first release).
#[derive(Debug, Default)]
pub struct MacosBackend;

impl MacosBackend {
    pub fn new() -> Self {
        Self
    }
}

impl PlatformBackend for MacosBackend {
    fn list_apps(&self) -> Result<Vec<AppEntry>, PlatformError> {
        Err(PlatformError::Unsupported(
            "macos::list_apps is not implemented",
        ))
    }
    fn launch(&self, _app: &AppId, _args: &[String]) -> Result<Pid, PlatformError> {
        Err(PlatformError::Unsupported(
            "macos::launch is not implemented",
        ))
    }
    fn open_url(&self, _url: &str, _browser: Option<&str>) -> Result<Pid, PlatformError> {
        Err(PlatformError::Unsupported(
            "macos::open_url is not implemented",
        ))
    }
    fn list_windows(&self) -> Result<Vec<Window>, PlatformError> {
        Err(PlatformError::Unsupported(
            "macos::list_windows is not implemented",
        ))
    }
    fn focus(&self, _win: &WindowId) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "macos::focus is not implemented",
        ))
    }
    fn close(&self, _win: &WindowId, _force: bool) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "macos::close is not implemented",
        ))
    }
    fn system_info(&self) -> Result<SystemInfo, PlatformError> {
        Err(PlatformError::Unsupported(
            "macos::system_info is not implemented",
        ))
    }
    fn screenshot(&self, _target: &Target) -> Result<Image, PlatformError> {
        Err(PlatformError::Unsupported(
            "macos::screenshot is not implemented",
        ))
    }
    fn input(&self, _ev: &InputEvent) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "macos::input is not implemented",
        ))
    }
    fn ui_tree(&self, _win: &WindowId) -> Result<UiTree, PlatformError> {
        Err(PlatformError::Unsupported(
            "macos::ui_tree is not implemented",
        ))
    }
    fn elevate(&self, spec: &CommandSpec) -> Result<CommandOutput, PlatformError> {
        spec.validate()?;
        Err(PlatformError::Unsupported(
            "macos::elevate is not implemented",
        ))
    }
}
