use crate::cli::AppConfig;
pub use crate::usrp_endpoints::CommandServerState;

/// Represents the overall web application state
#[derive(Clone)]
pub struct ApplicationState {
    pub server_state: CommandServerState, // txtask substate
}

impl ApplicationState {
    pub fn new(config: AppConfig) -> Self {
        Self {
            server_state: CommandServerState::new(config),
        }
    }
}
