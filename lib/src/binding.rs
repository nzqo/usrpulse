#[cxx::bridge]
pub(crate) mod ffi {
    /// Parameters to configure a USRP for transmission
    /// NOTE: Redefinition of c++ counterpart from `api.h` to allow
    /// explicit and non-opaque use in the Rust API as well.
    ///
    /// WARNING: CAREFULLY MATCH THE TYPES HERE. On type mismatch (e.g. u32 vs usize), you
    /// will just encounter a Segmentation Fault.
    #[derive(Clone, Debug)]
    struct TxTuningParameters {
        gain_db: f64,           // Transmit gain in dB
        sample_rate_hz: f64,    // Rate at which to send out samples (note: complex rate)
        frequency_hz: f64,      // Frequency to tune to in Hertz
        lo_offset: f64,         // Offset of the local oscillator (optional, default: 0.0)
        channel: usize,         // Subselect channel without subdevice select (only non-RFNoC).
        integer_n_tuning: bool, // whether to use integer-N over fractional tuning.
        iq_fmt: *const c_char,  // The format of the IQ samples shown during transmission
    }

    pub struct MultiSubdeviceSpec {
        multi_subdevice_spec: *const c_char,
        mboard_index: isize,
    }

    #[derive(Clone, Debug)]
    pub struct TimeSpec {
        full_secs: i64, // Full seconds
        frac_secs: f64, // Fractional seconds after
    }

    unsafe extern "C++" {
        include!("uhd_lib/wrapper/include/api.h");
        type UsrpHandle;
        type TxTuningParameters;
        type MultiSubdeviceSpec;
        type TimeSpec;

        /**
         * Create a USRP handle to use within the library
         */
        unsafe fn uhd_usrp_create(address_args: *const c_char) -> Result<*mut UsrpHandle>;

        /**
         * Configure USRP to synchronize to external PPS/Clock pulses. Required when
         * wanting to set time with `set_time_pps`.
         */
        unsafe fn set_sync_external(usrp: *mut UsrpHandle) -> Result<()>;

        /**
         * Set the internal USRP time to given `seconds` at the next received PPS
         */
        unsafe fn set_time_pps(usrp: *mut UsrpHandle, seconds: i64) -> Result<()>;

        /**
         * Set the USRP time to the provided time: seconds + frac_seconds
         */
        unsafe fn set_time_now(
            usrp: *mut UsrpHandle,
            seconds: i64,
            frac_seconds: f64,
        );

        /**
         * Get current internal time of the USRP
         */
        unsafe fn get_time_now(usrp: *const UsrpHandle) -> Result<TimeSpec>;

        /**
         * (Optional) Select a subdevice to operate on
         */
        unsafe fn uhd_select_subdevice(
            usrp: *mut UsrpHandle,
            spec: MultiSubdeviceSpec,
        ) -> Result<()>;

        /*
         * Tune the USRP
         */
        unsafe fn uhd_tx_prepare(
            usrp: *mut UsrpHandle,
            tuning_params: TxTuningParameters,
        ) -> Result<()>;

        /*
         * Set an analog filter to be applied
         */
        unsafe fn uhd_set_analog_tx_bandwidth(
            usrp: *mut UsrpHandle,
            bandwidth_hz: f64,
        ) -> Result<()>;

        /*
         * Send a batch of u16 iq samples, i.e. from a sample file where
         * each sample is itself u16.
         * num_tx_samps is the number of complex IQ sample pairs in the buffer
         */
        unsafe fn send_batch_u16(
            usrp: *mut UsrpHandle,
            iq_buf: *const u8,
            num_tx_samps: usize,
            start_of_burst: bool,
            end_of_burst: bool,
            timeout: f64,
            start_time_s: u64,
        ) -> Result<usize>;

        /**
         * Return a created handle for cleanup
         */
        unsafe fn uhd_usrp_destroy(usrp: *mut UsrpHandle);

        /**
         * Enable mock mode, in which all of the above calls become noopts.
         */
        unsafe fn enable_mock_mode();
    }
}
