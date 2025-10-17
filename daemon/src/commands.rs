use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::time::Duration;

use uhd_lib::types::{TxTuningParameters, UsrpAddress};

/**
 * Available commands for remote execution
 */
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub enum Command {
    Tune(TuningConfig),                // Tune USRP
    Synchronize(SyncConfig),           // Perform time sync
    ReportSyncState(SyncReportConfig), // Report sync state (round-trip measurement)
    Transmit(TransmissionConfig),      // Transmit from sample file
    Reset,                             // Reset the whole state of this webserver
}

/**
 * Tune a USRP to specified parameters
 */
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct TuningConfig {
    pub parameters: TxTuningParameters,
    pub address: Option<UsrpAddress>,
    pub out_of_date: Option<Duration>,
}

/**
 * Config for performing time synchronization
 */
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct SyncConfig {
    pub address: Option<UsrpAddress>,
    pub out_of_date: Option<Duration>,
    #[serde(default = "default_sync_source")]
    pub sync_source: SyncSource,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SyncSource {
    Pps,
    Local,
}

/**
 * Config for performing time synchronization
 */
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct SyncReportConfig {
    pub address: Option<UsrpAddress>,
    #[serde(default = "default_n_repeats")]
    pub n_repeats: usize,
}

/**
 * Config parameters to perform a transmission
 */
#[derive(Debug, Clone, Deserialize, JsonSchema, serde::Serialize)]
pub struct TransmissionConfig {
    pub sample_file: String,
    #[serde(default = "default_chunk_size")]
    pub chunk_size: usize,
    #[serde(default = "default_reps")]
    pub num_reps: usize,
    #[serde(default = "default_pause_ms")]
    pub pause_ms: usize,
    #[serde(default)]
    pub start_time: Option<u64>,
}

impl Default for SyncReportConfig {
    fn default() -> Self {
        Self {
            address: None,
            n_repeats: default_n_repeats(),
        }
    }
}

fn default_sync_source() -> SyncSource {
    SyncSource::Pps
}

fn default_n_repeats() -> usize {
    50
}

fn default_chunk_size() -> usize {
    10000
}

fn default_reps() -> usize {
    1
}

fn default_pause_ms() -> usize {
    0
}
