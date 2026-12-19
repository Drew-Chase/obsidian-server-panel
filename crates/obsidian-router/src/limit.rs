use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
	/// Open connections one client may hold. IPv6 clients are counted per /64, the block one
	/// subscriber usually gets.
	pub per_ip: u32,
	/// Open connections across every client, which bounds the agent's file descriptors.
	pub total: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct ConnectionLimiter(Arc<Inner>);

#[derive(Debug)]
struct Inner {
	per_ip: u32,
	open: Mutex<HashMap<IpAddr, u32>>,
	total: Arc<Semaphore>,
}

/// Holds one connection's place until dropped.
#[derive(Debug)]
pub(crate) struct ConnectionSlot {
	limiter: Arc<Inner>,
	key: IpAddr,
	_permit: OwnedSemaphorePermit,
}

impl ConnectionLimiter {
	pub(crate) fn new(limits: Limits) -> Self {
		Self(Arc::new(Inner {
			per_ip: limits.per_ip,
			open: Mutex::new(HashMap::new()),
			total: Arc::new(Semaphore::new(limits.total)),
		}))
	}

	pub(crate) fn try_acquire(&self, ip: IpAddr) -> Option<ConnectionSlot> {
		let permit = Arc::clone(&self.0.total).try_acquire_owned().ok()?;
		let key = client_key(ip);
		let mut open = self.0.open.lock().unwrap_or_else(PoisonError::into_inner);
		let count = open.entry(key).or_insert(0);
		if *count >= self.0.per_ip {
			if *count == 0 {
				open.remove(&key);
			}
			return None;
		}
		*count += 1;
		Some(ConnectionSlot { limiter: Arc::clone(&self.0), key, _permit: permit })
	}

	#[cfg(test)]
	fn tracked(&self) -> usize {
		self.0.open.lock().unwrap_or_else(PoisonError::into_inner).len()
	}
}

impl Drop for ConnectionSlot {
	fn drop(&mut self) {
		let mut open = self.limiter.open.lock().unwrap_or_else(PoisonError::into_inner);
		if let Some(count) = open.get_mut(&self.key) {
			*count -= 1;
			if *count == 0 {
				open.remove(&self.key);
			}
		}
	}
}

fn client_key(ip: IpAddr) -> IpAddr {
	match ip.to_canonical() {
		IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from(v6.to_bits() & !u128::from(u64::MAX))),
		v4 => v4,
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn limiter(per_ip: u32, total: usize) -> ConnectionLimiter {
		ConnectionLimiter::new(Limits { per_ip, total })
	}

	#[test]
	fn each_client_gets_its_own_allowance() {
		let limiter = limiter(2, 100);
		let a: IpAddr = "203.0.113.1".parse().unwrap();
		let b: IpAddr = "203.0.113.2".parse().unwrap();
		let first = limiter.try_acquire(a).unwrap();
		let _second = limiter.try_acquire(a).unwrap();
		assert!(limiter.try_acquire(a).is_none());
		assert!(limiter.try_acquire(b).is_some());
		drop(first);
		assert!(limiter.try_acquire(a).is_some());
	}

	#[test]
	fn mapped_ipv4_counts_as_ipv4() {
		let limiter = limiter(1, 100);
		let _slot = limiter.try_acquire("203.0.113.1".parse().unwrap()).unwrap();
		assert!(limiter.try_acquire("::ffff:203.0.113.1".parse().unwrap()).is_none());
	}

	#[test]
	fn ipv6_clients_share_their_64() {
		let limiter = limiter(1, 100);
		let _slot = limiter.try_acquire("2001:db8:1:2::1".parse().unwrap()).unwrap();
		assert!(limiter.try_acquire("2001:db8:1:2:ffff::9".parse().unwrap()).is_none());
		assert!(limiter.try_acquire("2001:db8:1:3::1".parse().unwrap()).is_some());
	}

	#[test]
	fn the_total_caps_every_client_together() {
		let limiter = limiter(10, 2);
		let _a = limiter.try_acquire("203.0.113.1".parse().unwrap()).unwrap();
		let _b = limiter.try_acquire("203.0.113.2".parse().unwrap()).unwrap();
		assert!(limiter.try_acquire("203.0.113.3".parse().unwrap()).is_none());
	}

	#[test]
	fn released_clients_are_forgotten() {
		let limiter = limiter(0, 10);
		assert!(limiter.try_acquire("203.0.113.1".parse().unwrap()).is_none());
		let limiter2 = ConnectionLimiter::new(Limits { per_ip: 3, total: 10 });
		drop(limiter2.try_acquire("203.0.113.1".parse().unwrap()));
		assert_eq!(limiter.tracked(), 0);
		assert_eq!(limiter2.tracked(), 0);
	}
}
