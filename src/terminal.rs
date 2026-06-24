use std::fs::File;
use std::io::Read;
use std::os::fd::{AsFd, AsRawFd};

use crate::Result;

fn get_termios(fd: i32) -> std::io::Result<libc::termios> {
    let mut termios = unsafe { std::mem::zeroed() };
    if unsafe { libc::tcgetattr(fd, &mut termios) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(termios)
}

fn set_termios(fd: i32, termios: &libc::termios) -> std::io::Result<()> {
    if unsafe { libc::tcsetattr(fd, libc::TCSANOW, termios) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

pub struct RawTerminal {
    original_termios: libc::termios,
    async_fd: tokio::io::unix::AsyncFd<File>,
}

impl Drop for RawTerminal {
    fn drop(&mut self) {
        let _ = set_termios(self.async_fd.as_raw_fd(), &self.original_termios);
    }
}

impl RawTerminal {
    pub fn new() -> std::io::Result<Self> {
        let stdin = std::io::stdin();
        let fd = stdin.as_fd().try_clone_to_owned()?;
        let raw_fd = fd.as_raw_fd();
        let original_termios = get_termios(raw_fd)?;

        let file = File::from(fd);
        let async_fd =
            tokio::io::unix::AsyncFd::with_interest(file, tokio::io::Interest::READABLE)?;

        let mut raw_termios = original_termios;
        raw_termios.c_lflag &= !(libc::ICANON | libc::ECHO);
        raw_termios.c_cc[libc::VMIN] = 0;
        raw_termios.c_cc[libc::VTIME] = 0;
        // Applied last so that all fallible operations above complete
        // before modifying terminal state, avoiding raw mode leak on error via drop
        set_termios(async_fd.as_raw_fd(), &raw_termios)?;

        Ok(Self {
            original_termios,
            async_fd,
        })
    }

    pub async fn read_key(&self) -> Result<u8> {
        let mut buf = [0u8; 1];
        loop {
            let mut guard = self.async_fd.readable().await?;
            match guard.try_io(|inner| inner.get_ref().read(&mut buf)) {
                // With VMIN=0, VTIME=0, read returns 0 when no data is available
                // instead of WouldBlock. Clear readiness manually to avoid busy loop.
                Ok(Ok(0)) => guard.clear_ready(),
                Ok(Ok(1)) => return Ok(buf[0]),
                Ok(Ok(_)) => return Err("unexpected read size".into()),
                Ok(Err(e)) => return Err(e.into()),
                Err(_would_block) => return Err("unexpected would block".into()),
                // Err(_would_block) => {}
            }
        }
    }

    pub async fn wait_for_quit(&self) -> Result<()> {
        let mut got_q = false;
        loop {
            let key = self.read_key().await?;
            if key == b'q' {
                got_q = true;
            } else if got_q && key == b'u' {
                break;
            } else {
                got_q = false;
            }
        }
        Ok(())
    }
}
