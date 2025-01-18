//use uhd_lib::test;
use uhd_lib::types::UsrpAddress;
use uhd_lib::usrp::{TxTuningParameters, Usrp};
extern crate log;
extern crate simplelog;

use log::info;
use simplelog::*;
use std::fs::File;

fn main() {
    CombinedLogger::init(vec![
        TermLogger::new(
            LevelFilter::Info,
            Config::default(),
            TerminalMode::Mixed,
            ColorChoice::Auto,
        ),
        WriteLogger::new(
            LevelFilter::Trace,
            Config::default(),
            File::create("logs.log").unwrap(),
        ),
    ])
    .unwrap();

    let tx_tuning_params = TxTuningParameters {
        integer_n_tuning: true,
        ..Default::default()
    };
    let addr = UsrpAddress::Serial("30EE7CF".to_string());

    let usrp = Usrp::dummy(&addr)
        .unwrap()
        .try_tuning(tx_tuning_params)
        .unwrap();

    info!("Completed tuning!");

    usrp.send_from_file("samples2.dat", 10000, None, None)
        .unwrap();
    info!("Completed transmission");
}
