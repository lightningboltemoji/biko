//! Login and signup rate limits (PLAN §10.5).

use governor::clock::DefaultClock;
use governor::state::keyed::DefaultKeyedStateStore;
use governor::{Quota, RateLimiter};
use std::num::NonZeroU32;

type Keyed = RateLimiter<String, DefaultKeyedStateStore<String>, DefaultClock>;

pub struct Limits {
    login_user: Keyed,
    login_ip: Keyed,
    signup_ip: Keyed,
}

fn n(v: u32) -> NonZeroU32 {
    NonZeroU32::new(v).unwrap()
}

impl Limits {
    pub fn new() -> Limits {
        Limits {
            login_user: RateLimiter::keyed(Quota::per_minute(n(10))),
            login_ip: RateLimiter::keyed(Quota::per_minute(n(30))),
            signup_ip: RateLimiter::keyed(Quota::per_hour(n(5))),
        }
    }

    /// Effectively unlimited: for tests, and the server inside the Mac app,
    /// whose only client is the app itself.
    pub fn relaxed() -> Limits {
        Limits {
            login_user: RateLimiter::keyed(Quota::per_second(n(1000))),
            login_ip: RateLimiter::keyed(Quota::per_second(n(1000))),
            signup_ip: RateLimiter::keyed(Quota::per_second(n(1000))),
        }
    }

    pub fn login(&self, username: &str, ip: &str) -> bool {
        // Check both so one doesn't consume a token when the other refuses.
        let u = self.login_user.check_key(&username.to_string()).is_ok();
        let i = self.login_ip.check_key(&ip.to_string()).is_ok();
        u && i
    }

    pub fn signup(&self, ip: &str) -> bool {
        self.signup_ip.check_key(&ip.to_string()).is_ok()
    }

    pub fn cleanup(&self) {
        self.login_user.retain_recent();
        self.login_ip.retain_recent();
        self.signup_ip.retain_recent();
    }
}

impl Default for Limits {
    fn default() -> Self {
        Limits::new()
    }
}
