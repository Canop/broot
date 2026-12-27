use {
    super::*,
    crate::{
        command::*,
        display::{
            Areas,
            Screen,
        },
        skin::PanelSkin,
    },
};

/// short lived wrapping of a few things which are needed for the handling
/// of a command in a panel and won't be modified during the operation.
pub struct CmdContext<'c> {
    pub cmd: &'c Command,
    pub app: &'c AppCmdContext<'c>,
    pub panel: PanelCmdContext<'c>,
}

impl CmdContext<'_> {
    /// Whether a preview can be opened as a new panel to the right of this one
    pub fn can_open_preview_on_right(&self) -> bool {
        self.app.preview_panel.is_none()
            && self.panel.areas.is_last()
            && self.panel.areas.nb_pos < self.app.con.max_panels_count
    }
}

/// the part of the immutable command execution context which comes from the app
pub struct AppCmdContext<'c> {
    pub panel_skin: &'c PanelSkin, // needed for example by print_tree verbs
    pub preview_panel: Option<PanelId>, // id of the app's preview panel
    pub stage_panel: Option<PanelId>, // id of the app's stage panel
    pub screen: Screen,
    pub con: &'c AppContext,
}

/// the part of the command execution context which comes from the panel
///  in which the command is executed.
pub struct PanelCmdContext<'c> {
    pub areas: &'c Areas,
    pub purpose: PanelPurpose,
}
