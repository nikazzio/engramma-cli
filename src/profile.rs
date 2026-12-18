use crate::{
    Result,
    config::{AgentProfile, Config},
    integrations::Selection,
    storage,
    style::Style,
};
use std::path::Path;

pub(crate) struct ComputerProfile {
    pub(crate) archive_key: String,
    pub(crate) agents: AgentProfile,
    pub(crate) integrations: Selection,
}

impl ComputerProfile {
    pub(crate) fn load(archive: &Path, config: &Config, style: &Style) -> Result<Self> {
        let archive_key = storage::path_hash(archive)?;
        let agents = config.agent_profile(archive, &archive_key, style)?;
        let integrations = Selection::load(&archive_key, style)?;
        Ok(Self {
            archive_key,
            agents,
            integrations,
        })
    }
}
