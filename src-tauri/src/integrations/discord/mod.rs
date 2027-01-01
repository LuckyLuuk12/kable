use discord_rich_presence::{activity::Activity, DiscordIpc, DiscordIpcClient};

pub struct DiscordClient {
    client: Option<DiscordIpcClient>,
    app_id: &'static str,
}

impl DiscordClient {
    pub fn new(app_id: &'static str) -> Self {
        Self { client: None, app_id }
    }

    pub fn connect(&mut self) -> Result<(), String> {
        if self.client.is_some() {
            return Ok(());
        }

        let mut client = DiscordIpcClient::new(self.app_id);

        client.connect().map_err(|e| format!("Failed to connect to Discord: {e}"))?;

        self.client = Some(client);
        Ok(())
    }

    pub fn set_activity(&mut self, activity: Activity) -> Result<(), String> {
        self.send(|client| client.set_activity(activity)).map_err(|e| format!("Failed to set Discord activity: {e}"))
    }

    pub fn clear_activity(&mut self) -> Result<(), String> {
        self.send(DiscordIpc::clear_activity).map_err(|e| format!("Failed to clear Discord activity: {e}"))
    }

    pub fn disconnect(&mut self) -> Result<(), String> {
        if let Some(mut client) = self.client.take() {
            client.close().map_err(|e| format!("Failed to close Discord connection: {e}"))?;
        }

        Ok(())
    }

    /// Connects if needed. A failed connection is dropped, so that the next call connects again after Discord restarted.
    fn send<E: std::fmt::Display>(&mut self, action: impl FnOnce(&mut DiscordIpcClient) -> Result<(), E>) -> Result<(), String> {
        self.connect()?;

        let mut client = self.client.take().ok_or_else(|| "Discord is not connected".to_string())?;

        action(&mut client).map_err(|error| error.to_string())?;
        self.client = Some(client);

        Ok(())
    }
}
