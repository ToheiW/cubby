use std::fmt;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum HlcError {
    #[error("Invalid HLC timestamp '{0}': expected <wall_ms_16hex>-<counter_4hex>-<device_id>")]
    InvalidFormat(String),

    #[error("Invalid HLC device_id '{0}': must be non-empty without whitespace or control chars")]
    InvalidDeviceId(String),
}

/// Lexicographically sortable Hybrid Logical Clock (HLC) timestamp (`ADR-0015`).
///
/// Canonical wire and SQLite representation: `<wall_ms_16hex>-<counter_4hex>-<device_id>`
/// where `wall_ms_16hex` and `counter_4hex` are fixed-width lowercase hexadecimal strings.
/// ASCII string ordering matches tuple ordering `(wall_ms, counter, device_id)` exactly.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HlcTimestamp {
    pub wall_ms: u64,
    pub counter: u16,
    pub device_id: String,
}

impl HlcTimestamp {
    pub fn new(wall_ms: u64, counter: u16, device_id: impl Into<String>) -> Result<Self, HlcError> {
        let device_id = device_id.into();
        validate_device_id(&device_id)?;
        Ok(Self {
            wall_ms,
            counter,
            device_id,
        })
    }

    pub fn zero(device_id: impl Into<String>) -> Result<Self, HlcError> {
        Self::new(0, 0, device_id)
    }

    pub fn parse(raw: &str) -> Result<Self, HlcError> {
        // Minimum length: 16 + 1 + 4 + 1 + 1 = 23 ASCII bytes.
        let bytes = raw.as_bytes();
        if bytes.len() < 23 || bytes[16] != b'-' || bytes[21] != b'-' {
            return Err(HlcError::InvalidFormat(raw.to_string()));
        }

        let wall_hex = &raw[..16];
        let counter_hex = &raw[17..21];
        let device_id = &raw[22..];

        if !is_lowercase_hex(wall_hex) || !is_lowercase_hex(counter_hex) {
            return Err(HlcError::InvalidFormat(raw.to_string()));
        }

        let wall_ms = u64::from_str_radix(wall_hex, 16)
            .map_err(|_| HlcError::InvalidFormat(raw.to_string()))?;
        let counter = u16::from_str_radix(counter_hex, 16)
            .map_err(|_| HlcError::InvalidFormat(raw.to_string()))?;

        validate_device_id(device_id)?;

        Ok(Self {
            wall_ms,
            counter,
            device_id: device_id.to_string(),
        })
    }

    pub fn to_canonical_string(&self) -> String {
        format!("{:016x}-{:04x}-{}", self.wall_ms, self.counter, self.device_id)
    }
}

impl fmt::Display for HlcTimestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:016x}-{:04x}-{}",
            self.wall_ms, self.counter, self.device_id
        )
    }
}

impl FromStr for HlcTimestamp {
    type Err = HlcError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

/// Monotonic per-device Hybrid Logical Clock supporting local ticks and remote HLC absorption.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HlcClock {
    device_id: String,
    last: HlcTimestamp,
}

impl HlcClock {
    pub fn new(device_id: impl Into<String>, last: HlcTimestamp) -> Result<Self, HlcError> {
        let device_id = device_id.into();
        validate_device_id(&device_id)?;
        Ok(Self { device_id, last })
    }

    pub fn from_zero(device_id: impl Into<String>) -> Result<Self, HlcError> {
        let device_id = device_id.into();
        let zero = HlcTimestamp::zero(device_id.clone())?;
        Ok(Self {
            device_id,
            last: zero,
        })
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn last(&self) -> &HlcTimestamp {
        &self.last
    }

    /// Generates a strictly monotonic local HLC timestamp using the current system wall clock.
    pub fn tick(&mut self) -> HlcTimestamp {
        self.tick_at(current_wall_ms())
    }

    /// Generates a strictly monotonic local HLC timestamp at an explicit physical wall-clock ms.
    pub fn tick_at(&mut self, physical_wall_ms: u64) -> HlcTimestamp {
        let (wall_ms, counter) = if physical_wall_ms > self.last.wall_ms {
            (physical_wall_ms, 0)
        } else {
            increment_logical(self.last.wall_ms, self.last.counter)
        };

        let next = HlcTimestamp {
            wall_ms,
            counter,
            device_id: self.device_id.clone(),
        };
        self.last = next.clone();
        next
    }

    /// Absorbs a remote peer's HLC timestamp using the current system wall clock, advancing the
    /// local clock so the returned timestamp is strictly greater than both `self.last` and `remote`.
    pub fn absorb(&mut self, remote: &HlcTimestamp) -> HlcTimestamp {
        self.absorb_at(remote, current_wall_ms())
    }

    /// Absorbs a remote peer's HLC timestamp at an explicit physical wall-clock ms.
    pub fn absorb_at(&mut self, remote: &HlcTimestamp, physical_wall_ms: u64) -> HlcTimestamp {
        let max_wall = physical_wall_ms
            .max(self.last.wall_ms)
            .max(remote.wall_ms);

        let (wall_ms, counter) = if max_wall == self.last.wall_ms && max_wall == remote.wall_ms {
            increment_logical(max_wall, self.last.counter.max(remote.counter))
        } else if max_wall == self.last.wall_ms {
            increment_logical(max_wall, self.last.counter)
        } else if max_wall == remote.wall_ms {
            increment_logical(max_wall, remote.counter)
        } else {
            (max_wall, 0)
        };

        let next = HlcTimestamp {
            wall_ms,
            counter,
            device_id: self.device_id.clone(),
        };
        self.last = next.clone();
        next
    }
}

fn increment_logical(wall_ms: u64, counter: u16) -> (u64, u16) {
    if let Some(next_counter) = counter.checked_add(1) {
        (wall_ms, next_counter)
    } else {
        (wall_ms.saturating_add(1), 0)
    }
}

fn is_lowercase_hex(raw: &str) -> bool {
    raw.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn validate_device_id(device_id: &str) -> Result<(), HlcError> {
    if device_id.is_empty()
        || device_id
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(HlcError::InvalidDeviceId(device_id.to_string()));
    }
    Ok(())
}

pub fn current_wall_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hlc_canonical_format_parses_and_preserves_lexicographic_order() {
        let a = HlcTimestamp::new(1_700_000_000_000, 0, "dev-a").expect("a");
        let b = HlcTimestamp::new(1_700_000_000_000, 1, "dev-a").expect("b");
        let c = HlcTimestamp::new(1_700_000_000_000, 1, "dev-b").expect("c");
        let d = HlcTimestamp::new(1_700_000_000_001, 0, "dev-a").expect("d");

        let rendered: Vec<String> = [&a, &b, &c, &d].iter().map(|t| t.to_string()).collect();
        assert_eq!(rendered[0], "0000018bcfe56800-0000-dev-a");
        assert_eq!(rendered[1], "0000018bcfe56800-0001-dev-a");
        assert_eq!(rendered[2], "0000018bcfe56800-0001-dev-b");
        assert_eq!(rendered[3], "0000018bcfe56801-0000-dev-a");

        for win in rendered.windows(2) {
            assert!(win[0] < win[1], "expected {} < {}", win[0], win[1]);
        }
        assert!(a < b && b < c && c < d);

        for (ts, text) in [&a, &b, &c, &d].into_iter().zip(rendered.iter()) {
            assert_eq!(&HlcTimestamp::parse(text).expect("roundtrip parse"), ts);
        }

        // Reject malformed or non-canonical (uppercase hex, wrong widths, blank device_id)
        for bad in [
            "",
            "0000018BCFE56800-0000-dev-a",
            "0000018bcfe56800-000A-dev-a",
            "018bcfe56800-0000-dev-a",
            "0000018bcfe56800-000-dev-a",
            "0000018bcfe56800-0000-",
            "0000018bcfe56800-0000-dev a",
        ] {
            assert!(HlcTimestamp::parse(bad).is_err(), "must reject '{bad}'");
        }
    }

    #[test]
    fn hlc_clock_ticks_strictly_monotonically_under_same_ms_clock_skew_and_counter_overflow() {
        let mut clock = HlcClock::from_zero("device-1").expect("clock");

        let t1 = clock.tick_at(5_000);
        let t2 = clock.tick_at(5_000);
        let t3 = clock.tick_at(4_900); // physical clock jumped backwards
        let t4 = clock.tick_at(5_001);

        assert_eq!(t1.to_string(), "0000000000001388-0000-device-1");
        assert_eq!(t2.to_string(), "0000000000001388-0001-device-1");
        assert_eq!(t3.to_string(), "0000000000001388-0002-device-1");
        assert_eq!(t4.to_string(), "0000000000001389-0000-device-1");
        assert!(t1 < t2 && t2 < t3 && t3 < t4);
        assert!(t1.to_string() < t2.to_string());
        assert!(t2.to_string() < t3.to_string());
        assert!(t3.to_string() < t4.to_string());

        // Counter saturation at 0xffff rolls wall_ms forward by 1ms and resets counter to 0.
        let saturated = HlcTimestamp::new(5_001, u16::MAX, "device-1").expect("saturated");
        let mut sat_clock = HlcClock::new("device-1", saturated.clone()).expect("sat clock");
        let rolled = sat_clock.tick_at(5_001);
        assert_eq!(rolled.wall_ms, 5_002);
        assert_eq!(rolled.counter, 0);
        assert!(rolled > saturated);
        assert!(rolled.to_string() > saturated.to_string());
    }

    #[test]
    fn hlc_clock_absorbs_remote_timestamps_strictly_ahead_behind_and_tied() {
        // Local device_id "aaaa" is lexicographically < remote "zzzz" to test tie-breaking safety.
        let mut clock = HlcClock::from_zero("aaaa").expect("clock");
        let local_1 = clock.tick_at(10_000);

        // 1. Remote timestamp is far ahead in wall_ms
        let remote_ahead = HlcTimestamp::new(50_000, 7, "zzzz").expect("remote ahead");
        let after_ahead = clock.absorb_at(&remote_ahead, 10_005);
        assert_eq!(after_ahead.wall_ms, 50_000);
        assert_eq!(after_ahead.counter, 8);
        assert_eq!(after_ahead.device_id, "aaaa");
        assert!(after_ahead > remote_ahead && after_ahead > local_1);
        assert!(after_ahead.to_string() > remote_ahead.to_string());

        // 2. Remote timestamp has exact same wall_ms and higher counter
        let remote_same_wall = HlcTimestamp::new(50_000, 12, "zzzz").expect("remote same");
        let after_same = clock.absorb_at(&remote_same_wall, 10_010);
        assert_eq!(after_same.wall_ms, 50_000);
        assert_eq!(after_same.counter, 13);
        assert!(after_same > remote_same_wall && after_same > after_ahead);

        // 3. Remote timestamp is behind local clock; local still advances strictly monotonically
        let remote_behind = HlcTimestamp::new(20_000, 99, "zzzz").expect("remote behind");
        let after_behind = clock.absorb_at(&remote_behind, 10_020);
        assert_eq!(after_behind.wall_ms, 50_000);
        assert_eq!(after_behind.counter, 14);
        assert!(after_behind > after_same && after_behind > remote_behind);

        // 4. Physical wall clock catches up past both local and remote
        let after_catchup = clock.absorb_at(&remote_behind, 60_000);
        assert_eq!(after_catchup.wall_ms, 60_000);
        assert_eq!(after_catchup.counter, 0);
        assert!(after_catchup > after_behind);
    }
}
