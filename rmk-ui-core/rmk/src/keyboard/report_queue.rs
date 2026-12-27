//! Do not resume a blocked report after disconnect and reconnect to the
//! same output. An all-up from the route change must remain the last report.
use core::future::poll_fn;

use embassy_sync::blocking_mutex::raw::RawMutex;
use embassy_sync::channel::{Channel, TrySendError};

pub(crate) async fn send<M: RawMutex, T, const N: usize>(
    channel: &Channel<M, T, N>,
    mut report: T,
    generation: u32,
) {
    while generation == crate::state::route_generation() {
        match channel.try_send(report) {
            Ok(()) => return,
            Err(TrySendError::Full(r)) => report = r,
        }
        poll_fn(|cx| channel.poll_ready_to_send(cx)).await;
    }
}
