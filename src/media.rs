use zbus::Connection;
use zbus::fdo::DBusProxy;

use crate::Result;

#[zbus::proxy(
    interface = "org.mpris.MediaPlayer2.Player",
    default_path = "/org/mpris/MediaPlayer2"
)]
trait MediaPlayer2Player {
    #[zbus(property)]
    fn playback_status(&self) -> zbus::Result<String>;
    fn pause(&self) -> zbus::Result<()>;
    fn play(&self) -> zbus::Result<()>;
}

pub struct MediaController {
    connection: Connection,
    dbus: DBusProxy<'static>,
    paused_players: Vec<String>,
}

impl MediaController {
    pub async fn new() -> Result<Self> {
        let connection = Connection::session().await?;
        let dbus = DBusProxy::new(&connection).await?;
        Ok(Self {
            connection,
            dbus,
            paused_players: Vec::new(),
        })
    }

    pub async fn pause_all(&mut self) -> Result<()> {
        self.paused_players.clear();

        let names = self.dbus.list_names().await?;

        for name in &names {
            let bus_name = name.as_str();
            if !bus_name.starts_with("org.mpris.MediaPlayer2.") {
                continue;
            }

            let proxy = match MediaPlayer2PlayerProxy::builder(&self.connection)
                .destination(bus_name)?
                .build()
                .await
            {
                Ok(p) => p,
                Err(_) => continue,
            };

            let status = match proxy.playback_status().await {
                Ok(s) => s,
                Err(_) => continue,
            };

            if status == "Playing" && proxy.pause().await.is_ok() {
                self.paused_players.push(bus_name.to_string());
            }
        }

        Ok(())
    }

    pub async fn resume_all(&mut self) -> Result<()> {
        for bus_name in std::mem::take(&mut self.paused_players) {
            if let Ok(proxy) = MediaPlayer2PlayerProxy::builder(&self.connection)
                .destination(bus_name.as_str())?
                .build()
                .await
            {
                let _ = proxy.play().await;
            }
        }
        Ok(())
    }
}
