pub use crate::binding::ffi::TimeSpec;
use chrono::{DateTime, Utc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

impl TimeSpec {
    pub fn from_local_time() -> Self {
        let now = SystemTime::now();
        let duration = now.duration_since(UNIX_EPOCH).unwrap();
        let full_secs = duration.as_secs() as i64;
        let frac_secs = duration.subsec_nanos() as f64 / 1_000_000_000.0;

        TimeSpec {
            full_secs,
            frac_secs,
        }
    }

    pub fn to_human_readable(&self) -> String {
        let total_secs = self.full_secs as u64;
        let hours = total_secs / 3600;
        let minutes = (total_secs % 3600) / 60;
        let seconds = total_secs % 60;
        let micros = (self.frac_secs * 1_000_000.0).round() as u64;

        format!("{:02}:{:02}:{:02}.{:06}", hours, minutes, seconds, micros)
    }

    pub fn to_system_time(&self) -> SystemTime {
        // Convert full seconds to Duration
        let full_duration = Duration::from_secs(self.full_secs as u64);

        // Convert fractional seconds to Duration
        let frac_duration = Duration::from_nanos((self.frac_secs * 1_000_000_000.0) as u64);

        // Combine both durations
        let total_duration = full_duration + frac_duration;
        UNIX_EPOCH + total_duration
    }
}

pub fn system_time_to_human_readable(time: SystemTime) -> String {
    // Format as a DateTime<Utc>
    let datetime: DateTime<Utc> = time.into();
    datetime.format("%Y-%m-%d %H:%M:%S.%f %Z").to_string()
}

pub fn duration_to_micros(duration: std::time::Duration) -> f64 {
    duration.as_secs_f64() * 1000000.0
}

pub fn wait_until_next_second() {
    let now = SystemTime::now();
    if let Ok(elapsed) = now.duration_since(now - Duration::from_secs(1)) {
        let remaining_ms = 1000 - elapsed.subsec_millis();
        std::thread::sleep(Duration::from_millis(remaining_ms as u64));
    }
}
