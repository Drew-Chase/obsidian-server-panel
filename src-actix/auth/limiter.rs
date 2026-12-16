use std::net::IpAddr;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use actix_governor::governor::{DefaultKeyedRateLimiter, Quota, RateLimiter};
use ipnet::Ipv6Net;

const REFILL: Duration = Duration::from_secs(6);
const BURST: NonZeroU32 = NonZeroU32::new(10).unwrap();
const IPV6_BUCKET_PREFIX: u8 = 64;
const PRUNE_ABOVE: usize = 1024;

/// Password guesses allowed per address, shared by the web login and SFTP.
#[derive(Clone)]
pub struct LoginLimiter(Arc<DefaultKeyedRateLimiter<IpAddr>>);

impl LoginLimiter {
	pub fn allow(&self, ip: IpAddr) -> bool {
		if self.0.len() > PRUNE_ABOVE {
			self.0.retain_recent();
		}
		self.0.check_key(&bucket(ip)).is_ok()
	}
}

impl Default for LoginLimiter {
	fn default() -> Self {
		let quota = Quota::with_period(REFILL).expect("the refill period is not zero").allow_burst(BURST);
		Self(Arc::new(RateLimiter::keyed(quota)))
	}
}

/// IPv6 clients usually own a whole /64, so per-address buckets would be trivial to rotate around.
pub fn bucket(ip: IpAddr) -> IpAddr {
	match ip {
		IpAddr::V6(v6) => Ipv6Net::new(v6, IPV6_BUCKET_PREFIX).map_or(ip, |net| net.network().into()),
		IpAddr::V4(_) => ip,
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn each_address_gets_its_own_attempts() {
		let limiter = LoginLimiter::default();
		let first: IpAddr = "203.0.113.7".parse().unwrap();
		assert!((0..BURST.get()).all(|_| limiter.allow(first)));
		assert!(!limiter.clone().allow(first));
		assert!(limiter.allow("203.0.113.8".parse().unwrap()));
	}
}
