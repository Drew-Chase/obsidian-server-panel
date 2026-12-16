use std::future::{Future, poll_fn};
use std::pin::pin;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::Poll;

use tokio_util::sync::CancellationToken;

use crate::{CommonError, InstanceId, Result};

/// The cancel side of a task.
#[derive(Debug, Default)]
pub(crate) struct Control {
	token: CancellationToken,
	shields: AtomicUsize,
	pub created: OnceLock<InstanceId>,
}

impl Control {
	pub fn cancel(&self) {
		self.token.cancel();
	}

	pub fn is_cancelled(&self) -> bool {
		self.token.is_cancelled()
	}

	/// Drops `work` once the task is cancelled, but never in the middle of a shielded part of it.
	pub async fn run<T>(&self, work: impl Future<Output = Result<T>>) -> Result<T> {
		let mut work = pin!(work);
		let mut cancelled = pin!(self.token.cancelled());
		let mut stop = false;
		poll_fn(|cx| {
			if let Poll::Ready(outcome) = work.as_mut().poll(cx) {
				return Poll::Ready(outcome);
			}
			stop = stop || cancelled.as_mut().poll(cx).is_ready();
			if stop && self.shields.load(Ordering::Relaxed) == 0 {
				return Poll::Ready(Err(CommonError::Cancelled));
			}
			Poll::Pending
		})
		.await
	}

	pub async fn shield<T>(&self, work: impl Future<Output = T>) -> T {
		let _shield = Shield::raise(&self.shields);
		work.await
	}
}

struct Shield<'a>(&'a AtomicUsize);

impl<'a> Shield<'a> {
	fn raise(count: &'a AtomicUsize) -> Self {
		count.fetch_add(1, Ordering::Relaxed);
		Self(count)
	}
}

impl Drop for Shield<'_> {
	fn drop(&mut self) {
		self.0.fetch_sub(1, Ordering::Relaxed);
	}
}
