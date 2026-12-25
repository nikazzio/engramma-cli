use crate::{
    Result,
    config::{AgentProfile, Config},
    integrations::Selection,
    manifest,
    storage,
    style::Style,
};
use std::path::Path;

pub(crate) struct ComputerProfile {
    pub(crate) archive_key: String,
    pub(crate) agents: AgentProfile,
    pub(crate) integrations: Selection,
    /// What the archive declares for every computer.
    pub(crate) manifest: manifest::Archive,
}

impl ComputerProfile {
    pub(crate) fn load(archive: &Path, config: &Config, style: &Style) -> Result<Self> {
        let archive_key = storage::path_hash(archive)?;
        let agents = config.agent_profile(archive, &archive_key, style)?;
        let integrations = Selection::load(&archive_key, style)?;
        let manifest = manifest::Archive::load(archive)?;
        Ok(Self {
            archive_key,
            agents,
            integrations,
            manifest,
        })
    }
    pub(crate) fn active_integrations(&self) -> impl Iterator<Item = &str> {
        self.manifest
            .integrations
            .iter()
            .map(|integration| integration.name.as_str())
            .filter(|name| self.integrations.includes(name))
    }

    pub(crate) fn integration_active(&self, name: &str) -> bool {
        self.active_integrations().any(|active| active == name)
    }
}
