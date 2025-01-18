#![allow(dead_code)]
mod binding;
pub mod errors;
pub mod types;
pub mod usrp;
pub mod util;

use crate::types::{TxTuningParameters, UsrpAddress};
pub use crate::usrp::{Transmitter, Uninitialized, Usrp};

pub fn test() {
    let tx_tuning_params = TxTuningParameters::default();
    let addr = UsrpAddress::Serial("30EE7CF".to_string());
    let _usrp = Usrp::dummy(&addr)
        .unwrap()
        .try_tuning(tx_tuning_params)
        .unwrap();
}
