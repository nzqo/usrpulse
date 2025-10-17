/**
 * A few types abstracted to better interface with uhd but leveraging
 * the type safety and expressiveness of rust.
 */
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::ffi::CString;
use std::net::Ipv4Addr;

use crate::errors::InvalidTuningParams;

/// Module constants
const ALL_MOTHERBOARDS: isize = -1;

/// Possible addressing parameters to identify the USRP device
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema, PartialEq)]
pub enum UsrpAddress {
    Auto,                 // Just dont specify address
    Serial(String),       // Serial address
    Address(Ipv4Addr),    // network address
    Resource(String),     // RIO PCIE unique ID
    Name(String),         // User-defined value
    Type(String),         // by type (n300, b200, ...)
    VidPid(usize, usize), // A pair of VID and PID
}

/// Subdevice specs allow to specifically address a subdevice, such as
/// the RF A: TX/RX port. Some settings can be done for a subselection
/// of all available such devices.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct SubdeviceSpec {
    pub mboard: String, // Motherboard slot name       (e.g. "A" for RF A chain)
    pub dboard: String, // Daugherboard frontend name  (e.g. "TX/RX" for tx/rx port)
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct MultiSubdeviceSpec {
    pub subdevice_specs: Vec<SubdeviceSpec>,
    pub mboard_index: isize,
}

/// Modeled after:
/// https://files.ettus.com/manual/structuhd_1_1tx__metadata__t.html
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct TxMetadata {
    pub start_of_burst: bool,
    pub end_of_burst: bool,
    pub start_time: Option<u64>, // Optional start time (in seconds since epoch)
    pub timeout: Option<f64>,    // transmit timeout
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema, PartialEq)]
pub enum IqSampleFormat {
    ComplexFloat64,  // each I and Q are 64-bit floats
    ComplexFloat32,  // each I and Q are 32-bit floats
    ComplexSigned16, // each I and Q are 16-bit ints
    ComplexSigned8,  // each I and Q are 8-bit ints
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct TxTuningParameters {
    pub sample_rate_hz: f64, // Rate at which to send out samples (note: complex rate)
    pub frequency_hz: f64,   // Frequency to tune to in Hertz

    #[serde(default)]
    pub gain_db: f64, // Transmit gain in dB

    #[serde(default)]
    pub lo_offset: f64, // Offset of the local oscillator (optional, default: 0.0)

    #[serde(default)]
    pub channel: usize, // Subselect channel without subdevice select (only non-RFNoC).

    #[serde(default = "default_int_n_tuning")]
    pub integer_n_tuning: bool, // whether to use integer-N over fractional tuning.

    #[serde(default)]
    pub format: IqSampleFormat, // The format of the IQ samples shown during transmission
}

/*-------------------------------------------------------------------------------*
 * Implementations
 *-------------------------------------------------------------------------------*/
fn default_int_n_tuning() -> bool {
    true
}

impl TxTuningParameters {
    pub fn new(
        gain_db: f64,
        sample_rate_hz: f64,
        frequency_hz: f64,
        lo_offset: f64,
        channel: usize,
        integer_n_tuning: bool,
        format: IqSampleFormat,
    ) -> Result<Self, InvalidTuningParams> {
        if gain_db <= 0.0 {
            return Err(InvalidTuningParams::GainNotPositive { gain_db });
        }

        if frequency_hz <= 0.0 {
            return Err(InvalidTuningParams::FrequencyNotPositive { frequency_hz });
        }

        if sample_rate_hz <= 0.0 {
            return Err(InvalidTuningParams::SampleRateNotPositive { sample_rate_hz });
        }

        if channel > 2 {
            return Err(InvalidTuningParams::InvalidChannel { channel });
        }

        Ok(Self {
            gain_db,
            sample_rate_hz,
            frequency_hz,
            lo_offset,
            channel,
            integer_n_tuning,
            format,
        })
    }
}

impl Default for TxTuningParameters {
    fn default() -> Self {
        Self::new(
            1.0,
            20000000.0,
            2437000000.0,
            0.0,
            0,
            false,
            IqSampleFormat::ComplexSigned16,
        )
        .unwrap()
    }
}

impl Default for IqSampleFormat {
    fn default() -> Self {
        Self::ComplexSigned16
    }
}

impl Default for TxMetadata {
    fn default() -> Self {
        Self {
            start_of_burst: true,
            end_of_burst: false,
            start_time: None,
            timeout: None,
        }
    }
}

/*-------------------------------------------------------------------------------*
 * Trait implementations
 *-------------------------------------------------------------------------------*/
impl std::convert::From<UsrpAddress> for String {
    fn from(value: UsrpAddress) -> Self {
        match value {
            UsrpAddress::Auto => "".to_string(),
            UsrpAddress::Serial(port) => format!("serial={}", port),
            UsrpAddress::Address(addr) => format!("addr={}", addr),
            UsrpAddress::Resource(resource) => format!("resource={}", resource),
            UsrpAddress::Name(name) => format!("name={}", name),
            UsrpAddress::Type(name) => format!("type={}", name),
            UsrpAddress::VidPid(vid, pid) => format!("vid=0x{:04},pid=0x{:04}", vid, pid),
        }
    }
}

impl From<String> for UsrpAddress {
    fn from(value: String) -> Self {
        // Check for the empty string which corresponds to UsrpAddress::Auto
        if value.is_empty() || (value.to_lowercase() == "auto") {
            return UsrpAddress::Auto;
        }

        // Split the input string into key-value pairs
        let parts: Vec<&str> = value.split('=').collect();
        if parts.len() != 2 {
            panic!(
                "Invalid USRP address input format: {}. Expected 'key=value', 'auto' or ''.",
                value
            ); // Critical error
        }

        let key = parts[0].trim();
        let value = parts[1].trim();

        match key {
            "serial" => UsrpAddress::Serial(value.to_string()),
            "addr" => UsrpAddress::Address(value.parse::<Ipv4Addr>().unwrap()),
            "resource" => UsrpAddress::Resource(value.to_string()),
            "name" => UsrpAddress::Name(value.to_string()),
            "type" => UsrpAddress::Type(value.to_string()),
            "vid" => {
                // Assuming the following format for VID and PID: "vid=0x1234,pid=0x5678"
                let vid_pid: Vec<&str> = value.split(',').collect();
                if vid_pid.len() != 2 {
                    panic!("Invalid VID and PID format: {}", value); // Critical error
                }

                let vid = usize::from_str_radix(vid_pid[0].trim_start_matches("0x"), 16).unwrap(); // Will panic on error
                let pid = usize::from_str_radix(vid_pid[1].trim_start_matches("0x"), 16).unwrap(); // Will panic on error

                UsrpAddress::VidPid(vid, pid)
            }
            _ => panic!("Unknown key: {}", key), // Critical error for unknown keys
        }
    }
}

impl From<UsrpAddress> for config::Value {
    fn from(addr: UsrpAddress) -> Self {
        config::Value::from(String::from(addr))
    }
}

impl std::convert::From<MultiSubdeviceSpec> for CString {
    fn from(value: MultiSubdeviceSpec) -> Self {
        let multi_subdevice_spec = value
            .subdevice_specs
            .iter()
            .map(|spec| format!("{}:{}", spec.mboard, spec.dboard))
            .collect::<Vec<String>>()
            .join(" ");

        CString::new(multi_subdevice_spec).unwrap()
    }
}

impl std::convert::From<&IqSampleFormat> for &str {
    fn from(value: &IqSampleFormat) -> Self {
        match value {
            IqSampleFormat::ComplexFloat64 => "fc64",
            IqSampleFormat::ComplexFloat32 => "fc32",
            IqSampleFormat::ComplexSigned16 => "sc16",
            IqSampleFormat::ComplexSigned8 => "sc8",
        }
    }
}

impl TxTuningParameters {
    pub fn to_ffi(&self) -> (crate::binding::ffi::TxTuningParameters, CString) {
        let iq_fmt: &str = (&self.format).into();
        let iq_fmt = CString::new(iq_fmt).unwrap();

        (
            crate::binding::ffi::TxTuningParameters {
                gain_db: self.gain_db,
                sample_rate_hz: self.sample_rate_hz,
                frequency_hz: self.frequency_hz,
                lo_offset: self.lo_offset,
                channel: self.channel,
                integer_n_tuning: self.integer_n_tuning,
                iq_fmt: iq_fmt.as_ptr(),
            },
            iq_fmt,
        )
    }
}
