mod config;
mod idle;
mod media;
mod power;
mod terminal;
mod time;

use config::Config;
use idle::{IdleEvent, IdleMonitor};
use media::MediaController;
use time::Time;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

enum LullError {
    Init(Box<dyn std::error::Error + Send + Sync>),
    Runtime(Box<dyn std::error::Error + Send + Sync>),
}

fn main() -> Result<()> {
    let Some(config) = Config::parse_args()? else {
        return Ok(());
    };
    std::panic::set_hook(Box::new(|info| {
        use std::sync::atomic::{AtomicU8, Ordering};
        static DEPTH: AtomicU8 = AtomicU8::new(0);
        if DEPTH.fetch_add(1, Ordering::Relaxed) >= 2 {
            return;
        }
        eprintln!("[{}] panic: {info}", Time::now());

        let result = std::thread::spawn(|| -> Result<()> {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| format!("failed to build runtime: {e}"))?
                .block_on(power::suspend())
                .map_err(|e| format!("suspend failed: {e}"))?;
            Ok(())
        })
        .join();

        match result {
            Ok(Ok(())) => {}
            Ok(Err(e)) => eprintln!("[{}] {e}", Time::now()),
            Err(e) => eprintln!("[{}] suspend thread panicked: {e:?}", Time::now()),
        }
        // equivalent panic=abort
        // std::process::exit(1);
    }));

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("failed to build runtime: {e}"))?;
    // tokio::task::LocalSet::new().block_on(&rt, async {
    rt.block_on(async {
        match run(config).await {
            Ok(()) => Ok(()),
            Err(LullError::Init(e)) => {
                eprintln!("[{}] init error: {e}", Time::now());
                Ok(())
            }
            Err(LullError::Runtime(e)) => {
                eprintln!("[{}] runtime error: {e}, suspending", Time::now());
                if let Err(se) = power::suspend().await {
                    eprintln!("[{}] suspend failed: {se}", Time::now());
                }
                Ok(())
            }
        }
    })
}

async fn run(config: Config) -> std::result::Result<(), LullError> {
    let terminal = terminal::RawTerminal::new().map_err(|e| LullError::Init(e.into()))?;
    let mut media = MediaController::new().await.map_err(LullError::Init)?;
    let (mut idle, wayland_fut) = IdleMonitor::create(config.media_pause_timeout_ms);

    println!("[{}] start (press 'qu' to force quit)", Time::now());
    tokio::select! {
        biased;
        result = wayland_fut => result.map_err(|e| LullError::Runtime(format!("wayland task: {e}").into()))?,
        result = async {
            enum State { WaitingForIdle, WaitingForResume }
            let mut state = State::WaitingForIdle;
            loop {
                match state {
                    State::WaitingForIdle => match idle.changed().await? {
                        IdleEvent::Idled => {
                            media.pause_all().await?;
                            if config.pause_only {
                                println!("[{}] end", Time::now());
                                break;
                            }
                            state = State::WaitingForResume;
                        }
                        IdleEvent::Resumed =>
                            eprintln!("[{}] unexpected idle event: Resumed after Resumed", Time::now()),
                    },
                    State::WaitingForResume => tokio::select! {
                        result = idle.changed() => match result? {
                            IdleEvent::Resumed => {
                                media.resume_all().await?;
                                state = State::WaitingForIdle;
                            }
                            IdleEvent::Idled =>
                                eprintln!("[{}] unexpected idle event: Idled after Idled", Time::now()),
                        },
                        _ = tokio::time::sleep(std::time::Duration::from_millis(config.suspend_timeout_ms as u64)) => {
                            println!("[{}] suspend", Time::now());
                            power::suspend().await?;
                            break;
                        }
                    },
                }
            }
            Result::Ok(())
        } => result.map_err(LullError::Runtime)?,
        _ = tokio::time::sleep(std::time::Duration::from_hours(2)) => {
            media.pause_all().await.map_err(LullError::Runtime)?;
            println!("[{}] deadline", Time::now());
            if !config.pause_only {
                power::suspend().await.map_err(LullError::Runtime)?;
            }
        }
        result = terminal.wait_for_quit() => {
            result.map_err(LullError::Runtime)?;
            println!("[{}] quit", Time::now());
        }
        result = tokio::signal::ctrl_c() => {
            result.map_err(|e| LullError::Runtime(e.into()))?;
            println!("[{}] interrupted", Time::now());
        }
    }
    Ok(())
}
