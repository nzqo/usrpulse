use clap::Parser;
use config::Config;
use serde::Deserialize;
use std::error::Error;
use std::net::Ipv4Addr;
use uhd_lib::types::UsrpAddress;

/// Command server for remote USRP operation
/// Configure using either this CLI or a `config.toml` file.
#[derive(Debug, Deserialize, Parser)]
#[command(version, about, long_about = None)]
struct Settings {
    /// Address to bind to
    #[clap(long, short, help = "Address to bind to (default: 192.168.20.125)")]
    address: Option<String>,

    /// Port to listen on
    #[clap(long, short, help = "Port to bind to (default: 8080)")]
    port: Option<u16>,

    #[clap(long, help = "tracing subscriber filter (default: trace)")]
    logfilter: Option<String>,

    #[clap(long, short, help = "Mock away actual hardware (default: false)")]
    mockmode: Option<bool>,

    #[clap(long, short, help = "Specifier of the USRP address (default: Auto)")]
    usrp_addr: Option<UsrpAddress>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct AppConfig {
    pub address: Ipv4Addr,
    pub port: u16,
    pub logfilter: String,
    pub mockmode: bool,
    #[serde(deserialize_with = "deserialize_usrp_address")]
    pub usrp_addr: UsrpAddress,
}

fn deserialize_usrp_address<'de, D>(deserializer: D) -> Result<UsrpAddress, D::Error>
where
    D: serde::de::Deserializer<'de>,
{
    let s: String = Deserialize::deserialize(deserializer)?;
    Ok(UsrpAddress::from(s))
}

/// Function to handle configuration loading
pub fn load_config() -> Result<AppConfig, Box<dyn Error>> {
    // Parse CLI arguments
    let cli_settings = Settings::parse();

    // Create a configuration object
    let config = Config::builder()
        .add_source(config::File::with_name("config.toml").required(false))
        .add_source(config::Environment::with_prefix("APP"))
        .set_override_option("address", cli_settings.address)
        .unwrap()
        .set_override_option("port", cli_settings.port)
        .unwrap()
        .set_override_option("logfilter", cli_settings.logfilter)
        .unwrap()
        .set_override_option("mockmode", cli_settings.mockmode)
        .unwrap()
        .set_override_option("usrp_addr", cli_settings.usrp_addr)
        .unwrap()
        .set_default("address", "192.168.20.125")
        .unwrap()
        .set_default("port", 8080)
        .unwrap()
        .set_default("logfilter", "trace")
        .unwrap()
        .set_default("mockmode", false)
        .unwrap()
        .set_default("usrp_addr", "Auto")
        .unwrap()
        .build()
        .unwrap();

    // Deserialize final settings
    let final_settings: AppConfig = config.try_deserialize()?;

    Ok(final_settings)
}
