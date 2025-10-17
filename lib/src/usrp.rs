use memmap2::Mmap;
use std::ffi::CString;
use std::fs::File;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::binding::ffi::{
    self, get_time_now, set_sync_external, set_time_now as ffi_set_time_now, set_time_pps,
    uhd_select_subdevice, uhd_set_analog_tx_bandwidth, uhd_tx_prepare, uhd_usrp_create,
    uhd_usrp_destroy,
};
use crate::errors::UsrpError;
use crate::types::{MultiSubdeviceSpec, TxMetadata, UsrpAddress};

pub use crate::types::TxTuningParameters;
use crate::util::{system_time_to_human_readable, wait_until_next_second};

use std::hint::black_box;

/// USRP struct to hold all state of the device
pub struct Usrp<S: SdrState = Uninitialized> {
    pub id: UsrpAddress,
    usrp_resource: UsrpResource,
    state: S,
    last_synced: SystemTime,
}

/**
 * USRP creation
 * -------------
 */
impl Usrp {
    /**
     * Constructor to access an actual resource
     */
    pub fn new(id: &UsrpAddress) -> Result<Self, UsrpError> {
        tracing::info!("Creating new USRP with device identifier: {:?}", id);

        // Sanity check address keys
        let address_args: String = id.clone().into();

        // Create USRP from C++ API
        // NOTE: CString required for FFI compatibility
        let address_args = CString::new(address_args).unwrap();
        let handle = unsafe { uhd_usrp_create(address_args.as_ptr()) };

        let handle = match handle {
            Ok(usrp) if !usrp.is_null() => usrp,
            Ok(_) => return Err(UsrpError::NullptrHandle),
            Err(e) => return Err(UsrpError::ForeignFunction(e)),
        };
        let usrp_resource = UsrpResource { handle };

        tracing::trace!("Created new USRP in uninitialized state.");
        Ok(Usrp {
            id: id.clone(),
            usrp_resource,
            state: Uninitialized,
            last_synced: UNIX_EPOCH, // i.e., not yet.
        })
    }

    /**
     * Dummy constructor that does not actually use a USRP resource
     */
    pub fn dummy(id: &UsrpAddress) -> Result<Self, UsrpError> {
        tracing::info!("Creating a dummy USRP");
        tracing::trace!("Enabling mock mode (making all ffi calls noops)");
        unsafe { ffi::enable_mock_mode() };
        Ok(Usrp {
            id: id.clone(),
            usrp_resource: UsrpResource::default(),
            state: Uninitialized,
            last_synced: UNIX_EPOCH, // i.e., not yet.
        })
    }
}

/**
 * Common methods
 * -------------
 *
 * The following defines and implements common methods of the USRP (common
 * as in irrespective of state).
 */
pub trait AnyUsrp {
    fn get_time_now(&self) -> Result<ffi::TimeSpec, UsrpError>;
    fn synchronize_pps(&mut self, ood_duration: Option<Duration>) -> Result<(), UsrpError>;
    fn synchronize_localhost(&mut self, ood_duration: Option<Duration>) -> Result<(), UsrpError>;
    fn get_addr(&self) -> UsrpAddress;
    fn get_usrp_rtt_stats(&self) -> Result<(SystemTime, Duration, SystemTime), UsrpError>;
}

impl<S: SdrState> AnyUsrp for Usrp<S> {
    /**
     * Get the current internal time of the USRP
     */
    fn get_time_now(&self) -> Result<ffi::TimeSpec, UsrpError> {
        let timespec = unsafe { get_time_now(self.usrp_resource.handle) }
            .map_err(UsrpError::ForeignFunction)?;

        Ok(timespec)
    }

    /**
     * Get the USRP's address (device specification)
     */
    fn get_addr(&self) -> UsrpAddress {
        self.id.clone()
    }

    /**
     * Get Round-Trip Time Statistics. Specifically:
     *  - [USRP local time, Round Trip Time, Midpoint (local time + RTT / 2) ]
     */
    fn get_usrp_rtt_stats(&self) -> Result<(SystemTime, Duration, SystemTime), UsrpError> {
        let t0 = SystemTime::now();

        // Prevent compiler from optimizing this call away.
        let usrp_time = black_box(self.get_time_now()?);

        let t1 = SystemTime::now();

        // Calculate RTT and midpoint
        let rtt = t1.duration_since(t0).unwrap_or(Duration::from_nanos(0));
        let mid = t0 + (rtt / 2);

        Ok((usrp_time.to_system_time(), rtt, mid))
    }

    /**
     * Set the internal USRP time with the current system time.
     * NOTE: This only makes sense when an external PPS/Clock are applied, and when
     * the local time is precisely synchronized to the same time source.
     *
     * Algorithm Logic
     * ---------------
     * We assume the USRP takes PPS from a source to which our local time is synchronized
     * to within good accuracy (e.g. ~1ms in local NTP). In other words, a full second at
     * local time corresponds to the USRP receiving a PPS edge. Then, we:
     *
     * 1. Busy wait until we are in the lower fraction of a full second.
     *    This gives us some buffer for processing the time setting request
     * 2. Instruct the USRP to assume our local time at the next PPS.
     *
     * Afterwards, local time and USRP internal time should be synchronized.
     */
    fn synchronize_pps(&mut self, ood_duration: Option<Duration>) -> Result<(), UsrpError> {
        if !has_duration_passed(self.last_synced, ood_duration) {
            return Ok(());
        }

        // Ensure USRP uses external sync sources
        tracing::trace!("Setting sync sources to external...");
        unsafe { set_sync_external(self.usrp_resource.handle) }
            .map_err(UsrpError::ForeignFunction)?;

        tracing::trace!("Starting busy loop to await start of full second...");
        loop {
            let now = SystemTime::now();
            let duration_since_epoch = now.duration_since(UNIX_EPOCH).unwrap();
            let elapsed_ms = duration_since_epoch.subsec_millis();

            // Check if we are in the range [current_sec, current_sec + 100ms)
            if elapsed_ms > 100 {
                continue; // Busy wait, no time to waste.
            }

            tracing::trace!("Lower fraction of second reached; Aligning USRP time with system.");
            // Now set USRP time for the next full second
            let next_sec = duration_since_epoch.as_secs() as i64 + 1;
            unsafe { set_time_pps(self.usrp_resource.handle, next_sec) }
                .map_err(UsrpError::ForeignFunction)?;

            self.last_synced = now;
            break;
        }

        // Synchronization completed. Let's see what it says.
        // Note that we have to wait until the next second, since thats when
        // set_time_pps takes effect.
        wait_until_next_second();
        let time_local = SystemTime::now();
        let time_usrp = self.get_time_now()?.to_system_time();
        tracing::info!(
            "Synchronization completed.\n\t- Local time.: {}\n\t- USRP time..: {}",
            system_time_to_human_readable(time_local),
            system_time_to_human_readable(time_usrp)
        );
        Ok(())
    }

    /**
     * Set the USRP time to the localhost time.
     *
     * Timeline and logic:
     *
     * Local (your machine):        USRP (remote device):
     *     t0
     *     |  ----------- request (get_time_now) --------->
     *     |                                                \
     *    mid = t0 + RTT/2                         usrp_now = USRP's current time
     *     |                                                 |
     *     |  <---------- response (with usrp_now) ----------
     *     t1
     *
     * We assume the network delay is symmetric, so:
     *  - Total round-trip time (RTT) = t1 - t0
     *  - The USRP sent its time at roughly halfway through RTT
     *
     * So we estimate the "midpoint" time on the local clock:
     *     mid = t0 + RTT / 2
     *
     * Finally, a better estimate of the offset between USRP and local system is:
     *     offset = usrp_now - mid
     */
    fn synchronize_localhost(&mut self, ood_duration: Option<Duration>) -> Result<(), UsrpError> {
        if !has_duration_passed(self.last_synced, ood_duration) {
            return Ok(());
        }
        tracing::info!("Synchronizing USRP time by setting to host time (RTT-compensated)");

        // 1) Measure several RTT samples and use the minimum as best estimate
        const N_SAMPLES: usize = 7;

        let mut total = Duration::ZERO;
        for _ in 0..N_SAMPLES {
            let (_usrp_time, rtt, _mid) = self.get_usrp_rtt_stats()?;
            total += rtt;
        }
        let mean_rtt = total / N_SAMPLES as u32;

        // Get an initial estimate of the correction by using half RTT as one-way delay.
        // We will look ahead, anticipating when the set_time command will be executed
        // on the USRP, by anticipating the latency.
        let mut one_way = mean_rtt / 2;
        tracing::info!(
            "Measured USRP RTT(mean): {:.3} ms (one-way ≈ {:.3} ms)",
            mean_rtt.as_secs_f64() * 1e3,
            one_way.as_secs_f64() * 1e3
        );

        // Start by declaring the residual difference between midpoint time and USRP time
        // We repeatedly set and adjust until the measured residual is sufficiently small.
        let mut residual_us: f64 = 1000.0;
        let mut max_tries: usize = N_SAMPLES;
        let mut rtt: Duration = Duration::ZERO;

        while residual_us > 250.0 && max_tries > 0 {
            // Set the mew time, adjusted by the half-way RTT
            let set_now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap() + one_way;
            let secs = set_now.as_secs() as i64;
            let frac = set_now.subsec_nanos() as f64 / 1e9;
            unsafe { ffi_set_time_now(self.usrp_resource.handle, secs, frac) };

            // Next, we check for the remaining residual
            let (usrp_now, curr_rtt, mid) = self.get_usrp_rtt_stats()?;
            let residual_s = match usrp_now.duration_since(mid) {
                Ok(d) => d.as_secs_f64(),
                Err(e) => -(e.duration().as_secs_f64()),
            };

            // Overwrite the residual in microseconds.. to check.
            residual_us = (residual_s * 1e6).abs();
            rtt = curr_rtt;

            // Adjust the one_way difference and move on
            let corr = Duration::from_secs_f64(residual_s.abs());
            one_way = if residual_s >= 0.0 {
                one_way - corr
            } else {
                one_way + corr
            };
            one_way = one_way.max(Duration::ZERO);

            max_tries -= 1;
        }

        // And log that stuff
        let num_tries = N_SAMPLES - max_tries;
        tracing::info!(
            "Set local time in USRP by synchronizing with host-time.
            - num tries.....: {}
            - Post-set RTT..: {:.3} ms
            - Residual......: {:+.3} us",
            num_tries,
            rtt.as_millis(),
            residual_us
        );

        self.last_synced = SystemTime::now();
        Ok(())
    }
}

/**
 * USRP Tuning
 * -----------
 *
 * Tuning involves setting up the RF chains of the device to perform the
 * desired transmission task, such as tuning to the correct frequency or
 * setting the gain.
 */
impl Usrp<Uninitialized> {
    /**
     * Try to tune an uninitialized USRP for transmission
     */
    pub fn try_tuning(
        self,
        tuning_params: TxTuningParameters,
    ) -> Result<Usrp<Transmitter>, UsrpError> {
        tracing::trace!(
            "Trying to tune usrp {:?} with params:\n{:#?}",
            self.id,
            tuning_params
        );

        // NOTE: We take ownership of the cstring here to ensure the
        // pointer in ffi tuning params remains valid.
        let (ffi_tuning_params, _cstr) = tuning_params.to_ffi();
        unsafe { uhd_tx_prepare(self.usrp_resource.handle, ffi_tuning_params) }
            .map_err(UsrpError::ForeignFunction)?;

        tracing::trace!("Tuning completed.");
        Ok(Usrp {
            id: self.id,
            usrp_resource: self.usrp_resource,
            state: Transmitter {
                tuning_params,
                last_tuned: SystemTime::now(), // we just tuned
            },
            last_synced: self.last_synced,
        })
    }

    pub fn select_subdevice(
        self,
        spec: MultiSubdeviceSpec,
    ) -> Result<Usrp<Uninitialized>, UsrpError> {
        tracing::trace!("Performing subdevice selection: {:?}", spec);

        // Build subdevice specification string.
        // See: https://files.ettus.com/manual/page_configuration.html
        let mboard_index = spec.mboard_index;
        let multi_subdevice_spec = CString::from(spec);

        let c_subdevice_spec = ffi::MultiSubdeviceSpec {
            multi_subdevice_spec: multi_subdevice_spec.as_ptr(),
            mboard_index,
        };

        unsafe { uhd_select_subdevice(self.usrp_resource.handle, c_subdevice_spec) }
            .map_err(UsrpError::ForeignFunction)?;

        Ok(self)
    }
}

impl Usrp<Transmitter> {
    pub fn set_analog_tx_bandwidth(
        self,
        bandwidth_hz: f64,
    ) -> Result<Usrp<Transmitter>, UsrpError> {
        tracing::trace!("Setting analog bandwidth of USRP to: {}", bandwidth_hz);

        unsafe { uhd_set_analog_tx_bandwidth(self.usrp_resource.handle, bandwidth_hz) }
            .map_err(UsrpError::ForeignFunction)?;

        Ok(self)
    }

    /**
     * Get time at which USRP was last tuned
     */
    pub fn last_tuning_time(&self) -> SystemTime {
        self.state.last_tuned
    }

    /**
     * Try to (re-) tune the USRP.
     *
     * If the parameters differ from the last tuning, it is always performed.
     * Otherwise, if check_out_of_date is given, retuning is only performed
     * if the last one was at least the given duration back in time.
     */
    pub fn try_tuning(
        &mut self,
        tuning_params: TxTuningParameters,
        ood_duration: Option<Duration>,
    ) -> Result<(), UsrpError> {
        tracing::trace!(
            "Trying to tune usrp {:?} with params:\n{:#?}",
            self.id,
            tuning_params
        );

        if tuning_params != self.state.tuning_params {
            tracing::trace!("Tuning parameters changed from current state; Retuning immediately.");
        } else if !has_duration_passed(self.state.last_tuned, ood_duration) {
            return Ok(());
        }

        // NOTE: We take ownership of the cstring here to ensure the
        // pointer in ffi tuning params remains valid.
        let (ffi_tuning_params, _cstr) = tuning_params.to_ffi();
        unsafe { uhd_tx_prepare(self.usrp_resource.handle, ffi_tuning_params) }
            .map_err(UsrpError::ForeignFunction)?;

        self.state.tuning_params = tuning_params;
        self.state.last_tuned = SystemTime::now();

        tracing::trace!("Tuning completed.");
        Ok(())
    }

    /**
     * Send IQ samples from given buffer.
     */
    pub fn send_from_buffer(
        &self,
        buffer: &[u8],
        tx_metadata: TxMetadata,
    ) -> Result<(), UsrpError> {
        let num_tx_samps = buffer.len() / (2 * std::mem::size_of::<u16>());

        // Send the batch of samples
        let samples_sent = unsafe {
            // Call the FFI function and handle the potential exception
            ffi::send_batch_u16(
                self.usrp_resource.handle,
                buffer.as_ptr(),
                num_tx_samps,
                tx_metadata.start_of_burst,
                tx_metadata.end_of_burst,
                tx_metadata.timeout.unwrap_or(0.1),
                tx_metadata.start_time.unwrap_or(0),
            )
        }
        .map_err(UsrpError::ForeignFunction)?;

        if samples_sent != num_tx_samps {
            tracing::error!(
                "The tx_stream timed out sending {} samples ({} sent).",
                num_tx_samps,
                samples_sent
            );
            return Err(UsrpError::SamplesDropped {
                samples_sent,
                total_samples: num_tx_samps,
            });
        }

        Ok(())
    }

    /**
     * Send IQ samples from file
     */
    pub fn send_from_file(
        &self,
        file: &str,
        samps_per_buf: usize,
        start_time: Option<u64>,
        timeout: Option<f64>,
    ) -> Result<(), UsrpError> {
        let mut tx_metadata = TxMetadata {
            start_of_burst: true,
            end_of_burst: false,
            start_time,
            timeout,
        };

        // Memory mapped files for the win -- that is blazing
        let infile = File::open(file)?;
        let mmap = unsafe { Mmap::map(&infile)? };

        let total_size = mmap.len();

        // Iterate over the mmap in chunks of CHUNK_SIZE
        for (i, chunk) in mmap.chunks(samps_per_buf).enumerate() {
            // Check if this is the last chunk
            if (i + 1) * samps_per_buf >= total_size {
                // This is the last chunk
                tx_metadata.end_of_burst = true;
            }

            self.send_from_buffer(chunk, tx_metadata.clone())?;
            tx_metadata.start_of_burst = false;
        }

        Ok(())
    }
}

/*-------------------------------------------------------------------------------*
 * Internal implementation
 *-------------------------------------------------------------------------------*/
/// RAII Handle to abstract away the memory issues of the FFI interface.
/// This makes sure the memory is freed once that handle is destroyed.
struct UsrpResource {
    handle: *mut ffi::UsrpHandle,
}

impl Drop for UsrpResource {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            tracing::trace!("Ensuring USRP handle is destroyed to clean up memory");
            unsafe { uhd_usrp_destroy(self.handle) };
        }
    }
}

impl Default for UsrpResource {
    fn default() -> Self {
        Self {
            handle: std::ptr::null_mut(),
        }
    }
}

impl Default for Usrp {
    fn default() -> Self {
        Self::new(&UsrpAddress::Auto).expect("Couldnt create USRP automatically")
    }
}

/**
 * Typestate states and USRP type aliases
 * --------------------------------------
 *
 * We currently implement only the Transmitter functionalities of the USRP.
 */
pub struct Uninitialized;

pub struct Transmitter {
    tuning_params: TxTuningParameters,
    last_tuned: SystemTime,
}

pub trait SdrState {}
impl SdrState for Uninitialized {}
impl SdrState for Transmitter {}

/**
 * Helpers
 */
fn has_duration_passed(last_time: SystemTime, check_out_of_date: Option<Duration>) -> bool {
    // If there's no duration to check against, consider it passed
    if check_out_of_date.is_none() {
        return true;
    }

    let duration = check_out_of_date.unwrap();
    let now = SystemTime::now();

    // Check if the last time is in the future
    if now < last_time {
        return true;
    }

    match now.duration_since(last_time) {
        Ok(elapsed) if elapsed < duration => {
            let datetime: chrono::DateTime<chrono::offset::Utc> = last_time.into();
            tracing::trace!(
                "Elapsed time ({:?}) since {:?} is below out-of-date duration of {:?}",
                elapsed,
                datetime.format("%d/%m/%Y %T").to_string(),
                duration,
            );
            false // Duration has not passed
        }
        _ => true, // Duration has passed
    }
}
