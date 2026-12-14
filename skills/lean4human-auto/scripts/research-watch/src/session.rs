//! One foreground process owns the connection, run lock, and durable pending event.
use super::*;
use std::os::fd::RawFd;

// verus-boundary c1b1bd814f65456f86f6a21df5b8e4510299315052338016def754e89c84ed7a Read operating system entropy and encode the wire UUID.
pub(super) fn session_id() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|err| err.to_string())?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = format!("{:032x}", u128::from_be_bytes(bytes));
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

// Wait on input, network, or a deadline without a timer thread or a file watcher.
// verus-boundary 504b33a0619126acc402c08b2868b94c202c3035ad1f775952ef2c43568fe9b6 Poll the control and network file descriptors against the system clock.
pub(super) fn input_ready(input: RawFd, network: RawFd, deadline: Instant) -> io::Result<bool> {
    let mut fds = [input, network].map(|fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    });
    loop {
        let ms = deadline
            .saturating_duration_since(Instant::now())
            .as_millis();
        // SAFETY: the array is writable for exactly two pollfd records. A negative
        // network descriptor disables that entry while waiting to reconnect.
        let count = unsafe { libc::poll(fds.as_mut_ptr(), 2, ms.min(i32::MAX as u128) as i32) };
        if count >= 0 {
            return Ok(fds[0].revents != 0);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}
