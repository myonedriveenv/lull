use std::os::fd::AsFd;
use tokio::io::unix::AsyncFd;
use tokio::sync::watch;
use wayland_client::{Connection, Dispatch, QueueHandle, protocol::wl_registry};
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1, ext_idle_notifier_v1,
};

use crate::Result;

#[derive(Clone, Copy, PartialEq)]
pub enum IdleEvent {
    Idled,
    Resumed,
}

pub struct IdleMonitor {
    rx: watch::Receiver<IdleEvent>,
}

impl IdleMonitor {
    pub fn create(timeout_ms: u32) -> (Self, impl std::future::Future<Output = Result<()>>) {
        let (tx, rx) = watch::channel(IdleEvent::Resumed);
        (Self { rx }, wayland_task(tx, timeout_ms))
    }

    pub async fn changed(&mut self) -> Result<IdleEvent> {
        self.rx
            .changed()
            .await
            .map_err(|_| "wayland task stopped")?;

        // we can use borrow() instead borrow_and_update() in this case,
        // cause we use single_thread, so no one can send a new value between changed() and borrow() calls
        Ok(*self.rx.borrow())
    }
}

async fn wayland_task(tx: watch::Sender<IdleEvent>, timeout_ms: u32) -> Result<()> {
    let conn =
        Connection::connect_to_env().map_err(|_| "failed to connect to Wayland compositor")?;

    let (globals, mut event_queue) =
        wayland_client::globals::registry_queue_init::<WaylandState>(&conn)
            .map_err(|_| "failed to init Wayland registry")?;
    let qh = event_queue.handle();
    let seat = globals
        .bind::<wayland_client::protocol::wl_seat::WlSeat, _, _>(&qh, 1..=1, ())
        .map_err(|_| "failed to retrieve the seat from global.")?;
    let notifier = globals
        .bind::<ext_idle_notifier_v1::ExtIdleNotifierV1, _, _>(&qh, 1..=1, ())
        .map_err(|_| "compositor does not implement idle notifier method (v1).")?;

    let notifier = DestroyOnDrop(notifier);
    let _notification = DestroyOnDrop(notifier.0.get_idle_notification(timeout_ms, &seat, &qh, tx));

    let mut state = WaylandState;
    event_queue.roundtrip(&mut state)?;

    let async_fd = AsyncFd::new(conn.as_fd())?;
    // The unbounded channel has no backpressure: if events accumulate faster
    // than wait_for drains them, memory grows without bound. To fix this:
    //
    // 1. Collect events into a Vec in the synchronous Dispatch::event handler
    //    (since await is not available there), then after dispatch_pending
    //    forward them through a bounded channel with tx.send().await —
    //    this gives backpressure because the async loop can wait.
    //
    // 2. Extract the loop body into poll_wayland and call it from wait_for
    //    directly. This eliminates the separate wayland future from main —
    //    Wayland is polled implicitly via wait_for_idle/wait_for_activity.
    //
    // 3. However, after a long pause dispatch_pending may deliver a batch of
    //    events (Idled, Resumed, Idled, …) at once. Only the latest state
    //    matters, so the Vec and bounded channel are unnecessary complexity.
    //    A watch channel fits better: it stores only the last value,
    //    send() is synchronous (callable from Dispatch::event directly),
    //    and the receiver always sees the current state.
    //
    // For this reason a watch channel is used: it stores only the last value,
    // send() is synchronous (callable from Dispatch::event), and the receiver
    // always sees the current state.
    loop {
        event_queue.dispatch_pending(&mut state)?;
        // Alternative equivalent approach: await writable first, then flush.
        // Works the same because writable().await returns immediately when
        // readiness is already set, and clear_ready() is only called on WouldBlock.
        //
        // loop {
        //     let mut guard = async_fd.writable().await?;
        //     match conn.flush() {
        //         Ok(()) => break,
        //         Err(wayland_client::backend::WaylandError::Io(ref io))
        //             if io.kind() == std::io::ErrorKind::WouldBlock =>
        //         {
        //             guard.clear_ready();
        //         }
        //         Err(e) => return Err(e.into()),
        //     }
        // }
        loop {
            match conn.flush() {
                Ok(()) => break,
                Err(wayland_client::backend::WaylandError::Io(ref io))
                    if io.kind() == std::io::ErrorKind::WouldBlock =>
                {
                    async_fd.writable().await?.clear_ready();
                }
                Err(e) => return Err(e.into()),
            }
        }

        let mut guard = async_fd.readable().await?;
        loop {
            if let Some(read_guard) = event_queue.prepare_read() {
                match read_guard.read() {
                    Ok(_) => {}
                    Err(wayland_client::backend::WaylandError::Io(ref io))
                        if io.kind() == std::io::ErrorKind::WouldBlock =>
                    {
                        guard.clear_ready();
                        break;
                    }
                    Err(e) => return Err(e.into()),
                }
            }
        }
    }
}

struct DestroyOnDrop<T: WaylandDestroyable>(T);

impl<T: WaylandDestroyable> Drop for DestroyOnDrop<T> {
    fn drop(&mut self) {
        self.0.destroy();
    }
}

trait WaylandDestroyable {
    fn destroy(&self);
}

impl WaylandDestroyable for ext_idle_notification_v1::ExtIdleNotificationV1 {
    fn destroy(&self) {
        self.destroy();
    }
}

impl WaylandDestroyable for ext_idle_notifier_v1::ExtIdleNotifierV1 {
    fn destroy(&self) {
        self.destroy();
    }
}

struct WaylandState;

impl Dispatch<wl_registry::WlRegistry, wayland_client::globals::GlobalListContents>
    for WaylandState
{
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &wayland_client::globals::GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

wayland_client::delegate_noop!(WaylandState: ignore wayland_client::protocol::wl_seat::WlSeat);
wayland_client::delegate_noop!(WaylandState: ignore ext_idle_notifier_v1::ExtIdleNotifierV1);

impl Dispatch<ext_idle_notification_v1::ExtIdleNotificationV1, watch::Sender<IdleEvent>>
    for WaylandState
{
    fn event(
        _: &mut Self,
        _: &ext_idle_notification_v1::ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        tx: &watch::Sender<IdleEvent>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let idle_event = match event {
            ext_idle_notification_v1::Event::Idled => IdleEvent::Idled,
            ext_idle_notification_v1::Event::Resumed => IdleEvent::Resumed,
            _ => return,
        };
        tx.send_replace(idle_event);
    }
}
