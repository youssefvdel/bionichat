//! One poll of the hub: the only things that change under the window.

use super::ServerInfo;

pub(crate) struct Polled {
    pub(crate) entries: Vec<bionichat_core::ActivityEntry>,
    pub(crate) visits: Vec<bionichat_core::ChatSession>,
    pub(crate) projects: Vec<String>,
    pub(crate) project_error: Option<String>,
    pub(crate) busy: Vec<String>,
    pub(crate) link: Option<String>,
    /// The registry's servers, with the tools each advertises and the decision
    /// in force for each: the Servers page draws exactly this.
    pub(crate) servers: Vec<ServerInfo>,
    /// Live OAuth grants, newest first. Each is a client that holds a token.
    pub(crate) grants: Vec<bionichat_core::oauth::GrantView>,
    /// Whether `/mcp` demands a bearer. Settings owns the switch.
    pub(crate) require_auth: bool,
    /// The update state the About page draws.
    pub(crate) update: super::update::UpdateView,
}
