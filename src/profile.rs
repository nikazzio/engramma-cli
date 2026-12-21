use crate::{
    Result,
    config::{AgentProfile, Config},
    integrations::Selection,
    storage,
    style::Style,
};
use std::{collections::BTreeSet, path::Path};

pub(crate) struct ComputerProfile {
    pub(crate) archive_key: String,
    pub(crate) agents: AgentProfile,
    pub(crate) integrations: Selection,
    declared_integrations: BTreeSet<String>,
}

impl ComputerProfile {
    pub(crate) fn load(archive: &Path, config: &Config, style: &Style) -> Result<Self> {
        let archive_key = storage::path_hash(archive)?;
        let agents = config.agent_profile(archive, &archive_key, style)?;
        let integrations = Selection::load(&archive_key, style)?;
        let list = storage::read_optional(&archive.join("global/integrations.txt"))?;
        let declared_integrations = list
            .lines()
            .filter_map(|line| {
                line.split('#')
                    .next()?
                    .split_whitespace()
                    .next()
                    .map(str::to_owned)
            })
            .collect();
        Ok(Self {
            archive_key,
            agents,
            integrations,
            declared_integrations,
        })
    }
    pub(crate) fn active_integrations(&self) -> impl Iterator<Item = &str> {
        self.declared_integrations
            .iter()
            .filter(|name| self.integrations.includes(name))
            .map(String::as_str)
    }

    pub(crate) fn integration_active(&self, name: &str) -> bool {
        self.declared_integrations.contains(name) && self.integrations.includes(name)
    }
}
