#[zbus::proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1"
)]
trait Login1Manager {
    fn suspend(&self, interactive: bool) -> zbus::Result<()>;
}

pub async fn suspend() -> crate::Result<()> {
    let connection = zbus::Connection::system().await?;
    let proxy = Login1ManagerProxy::new(&connection).await?;
    proxy.suspend(false).await?;
    Ok(())
}
