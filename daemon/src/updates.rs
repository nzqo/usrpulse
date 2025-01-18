use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{json, to_string};
use std::time::{Duration, SystemTime};

use uhd_lib::types::TxTuningParameters;
use uhd_lib::util::{duration_to_micros, system_time_to_human_readable};

// TaskProgress Enum encapsulates all progress states
#[derive(Clone, Serialize, JsonSchema)]
pub enum Update {
    Tuning(Tuning),
    Synchronizing(Synchronizing),
    SyncReport(SyncReport),
    Transmitting(Transmitting),
    CompletedTransmission(Completed),
    Errored(Errored),
}

// --------------------------------------------------------------------------
// Separate types for each state for clarity and compiler-guidance :)
#[derive(Clone, Serialize, JsonSchema)]
pub struct Tuning {
    pub config: TxTuningParameters,
    pub last_tuned: Option<SystemTime>,
}

#[derive(Clone, Serialize, JsonSchema)]
pub struct Synchronizing {
    pub current_time: SystemTime,
    pub message: String,
}

#[derive(Clone, Serialize, JsonSchema)]
pub struct SyncReport {
    pub local_time_now: SystemTime, // Local time of server
    pub usrp_time_now: SystemTime,  // Time reported by USRP
    pub round_time_avg: Duration,   // Mean of round trip time
    pub round_time_std: Duration,   // Standard deviation of round trip time
    pub offset_sym_avg: Duration, // Mean of offset, assuming symmetry (latency to and from device)
    pub offset_sym_std: Duration, // Standard deviation of offset, assuming symmetry (latency to and from device)
    pub num_samples: usize,       // Number of samples taken to calculate the above statistics
}

#[derive(Clone, Serialize, JsonSchema)]
pub struct Transmitting {
    pub completed_steps: usize,
    pub expected_steps: usize,
    pub last_update: SystemTime,
}

#[derive(Clone, Serialize, JsonSchema)]
pub struct Completed {
    pub last_update: SystemTime,
}

#[derive(Clone, Serialize, JsonSchema)]
pub struct Errored {
    pub last_update: SystemTime,
    pub error: String,
}

// --------------------------------------------------------------------------
impl Tuning {
    pub fn new(config: TxTuningParameters, last_tuned: Option<SystemTime>) -> Self {
        Self { config, last_tuned }
    }
}

impl Synchronizing {
    pub fn new() -> Self {
        Self {
            current_time: SystemTime::now(),
            message: "Synchronizing ...".into(),
        }
    }

    pub fn finish(mut self) -> Self {
        self.message = "Finished synchronization".into();
        self
    }
}

impl Transmitting {
    pub fn new(expected_steps: usize) -> Self {
        Self {
            completed_steps: 0,
            expected_steps,
            last_update: SystemTime::now(),
        }
    }
}

// Implementations of Running, Completed, and Errored
impl Transmitting {
    pub fn update(mut self, increment: usize) -> Self {
        self.completed_steps += increment;
        self.last_update = SystemTime::now();
        self
    }

    pub fn complete(self) -> Completed {
        Completed {
            last_update: SystemTime::now(),
        }
    }

    pub fn error(self, error: String) -> Errored {
        Errored {
            last_update: SystemTime::now(),
            error,
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        json!({
            "status": "Running",
            "completed_steps": self.completed_steps,
            "expected_steps": self.expected_steps,
            "last_update": system_time_to_human_readable(self.last_update),
        })
    }
}

impl Completed {
    pub fn to_json(&self) -> serde_json::Value {
        json!({
            "status": "Completed",
            "last_update": system_time_to_human_readable(self.last_update),
        })
    }
}

impl Errored {
    pub fn to_json(&self) -> serde_json::Value {
        json!({
            "status": "Errored",
            "error": self.error,
            "last_update": system_time_to_human_readable(self.last_update),
        })
    }
}

impl Tuning {
    pub fn to_json(&self) -> serde_json::Value {
        json!({
            "status": "Tuning",
            "parameters": to_string(&self.config).unwrap_or("Errored - Failed to serialize config to string".into()),
        })
    }
}

impl Synchronizing {
    pub fn to_json(&self) -> serde_json::Value {
        json!({
            "status": self.message,
            "current_time": system_time_to_human_readable(self.current_time),
        })
    }
}

impl SyncReport {
    pub fn to_json(&self) -> serde_json::Value {
        json!({
            "status": "Synchronization statistics",
            "Number of samples": self.num_samples,
            "Local server time": system_time_to_human_readable(self.local_time_now),
            "Local USRP time"  : system_time_to_human_readable(self.usrp_time_now),
            "Statistics"       :json!({
                "Round trip time"  : json!({
                    "mean [us]"   : duration_to_micros(self.round_time_avg),
                    "stddev [us]" : duration_to_micros(self.round_time_std),
                }),
                "Estimated offsets (assuming symmetry)"  : json!({
                    "mean [us]"   : duration_to_micros(self.offset_sym_avg),
                    "stddev [us]" : duration_to_micros(self.offset_sym_std),
                }),
            }),
        })
    }
}

// --------------------------------------------------------------------------
// Wrap in enum so that it may be used as a single cohesive type
impl Update {
    pub fn to_json(&self) -> String {
        let report = match self {
            Update::Tuning(tuning) => tuning.to_json(),
            Update::Synchronizing(sync) => sync.to_json(),
            Update::SyncReport(report) => report.to_json(),
            Update::Transmitting(running) => running.to_json(),
            Update::CompletedTransmission(completed) => completed.to_json(),
            Update::Errored(errored) => errored.to_json(),
        };
        report.to_string()
    }
}

impl From<Transmitting> for Update {
    fn from(running: Transmitting) -> Self {
        Update::Transmitting(running)
    }
}

impl From<Completed> for Update {
    fn from(completed: Completed) -> Self {
        Update::CompletedTransmission(completed)
    }
}

impl From<Errored> for Update {
    fn from(errored: Errored) -> Self {
        Update::Errored(errored)
    }
}
