use cxx::Exception;
use thiserror::Error;

#[allow(dead_code)]
#[derive(Debug, Error)]
pub enum UsrpError {
    #[error("Received exception from UHD: {0}")]
    ForeignFunction(#[from] Exception),

    #[error("IO Error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Used an invalid identifier: {identifier}")]
    FaultyIdentifier { identifier: String },

    #[error("Couldn't find a device")]
    DeviceNotFound,

    #[error("USRP Handle from C library is null!")]
    NullptrHandle,

    #[error("Stream timed out. Sent {samples_sent} of {total_samples}")]
    SamplesDropped {
        samples_sent: usize,
        total_samples: usize,
    },

    #[error("Transmission buffer was insufficiently sized")]
    InsufficientTxBufferSize,

    #[error("Used an empty file; Couldn't read any data from it.")]
    EmptyFile,

    #[error("Join error: {0}")]
    JoinError(#[from] tokio::task::JoinError),

    #[error("Only a single device can be controlled with this application.")]
    DeviceAddressMismatch,

    #[error("User-interrupted execution.")]
    Interrupted,

    #[error("Error from system time API: {0}")]
    Time(#[from] std::time::SystemTimeError),
}

#[derive(Debug, Error)]
pub enum InvalidTuningParams {
    #[error("Transmission gain must be positive, but is: {gain_db} dB")]
    GainNotPositive { gain_db: f64 },
    #[error("Carrier frequency must be positive, but is: {frequency_hz} Hz")]
    FrequencyNotPositive { frequency_hz: f64 },
    #[error("Sample rate must be positive, but is: {sample_rate_hz} Hz")]
    SampleRateNotPositive { sample_rate_hz: f64 },
    #[error("Invalid chanel: {channel}")]
    InvalidChannel { channel: usize },
}
