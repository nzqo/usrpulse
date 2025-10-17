/*****************************************************************************
 * This is a highly simplified binding to the UHD USRP C++ library.
 * It contains a few, mostly selected and partially grouped, common functions
 * used to set up a USRP as streaming device.
 * Multiple things are currently not considered, e.g. addressing different
 * channels, grouping USRPs, etc., for the sake of simplicity, but may be
 * extended in the future.
 *****************************************************************************/
#ifndef _WRAPPER_INCLUDE_API_H
#define _WRAPPER_INCLUDE_API_H

extern "C" {

#include <stddef.h>
#include <stdint.h>

/* Opaque handle type */
struct UsrpHandle;

/* USRP tuning parameter struct */
struct TxTuningParameters {
	double const gain_db;         // Transmission gain in decibels
	double const sample_rate_hz;  // Sample rate (of complex samples) in Hz
	double const frequency_hz;    // Carrier frequency to upconvert to in Hz
	double const lo_offset;       // Local Oscillator offset in Hz
	size_t const channel;         // Channel on the USRP to use for transmission (currently only single channel mode supported)
	bool const  integer_n_tuning; // whether to use intenger-n tuning
	char const* cpu_format;       // Format of samples during streaming
};

struct SubdeviceSpec {
	char const* mboard;   // Motherboard slot name
	char const* dboard;   // Daughterboard frontend name
};

struct MultiSubdeviceSpec {
	char const* multi_subdevice_spec;    // String of "motherboard:daughterboard ..." type
	int mboard_index;                    // Motherboard index of the multi USRP
};

struct TimeSpec {
	int64_t full_secs;   // Full seconds 
	double  frac_secs;   // Fractional seconds afters
};

/*
 * Create a USRP handle to use within the library
 *
 * Models:
 * https://files.ettus.com/manual/classuhd_1_1usrp_1_1multi__usrp.html#af0d3809a8f8dcd3c962ad5b9a0a6456c
 */
auto uhd_usrp_create(char const* address_args) -> UsrpHandle*;

/*
 * Set time and clock source to external
 * 
 * Models:
 * https://files.ettus.com/manual/classuhd_1_1usrp_1_1multi__usrp.html#ac840a47c402b60b3a5d7fd6aac914300
 */
void set_sync_external(UsrpHandle* usrp);

/*
 * Set time at next PPS
 *
 * Models:
 * https://files.ettus.com/manual/classuhd_1_1usrp_1_1multi__usrp.html#a75b1c5375549e6a446d686ee7d9b4e14
 */
void set_time_pps(UsrpHandle* usrp, int64_t seconds);

/*
 * Set the device time to the provided time: seconds + frac_seconds
 *
 * Models:
 * https://files.ettus.com/manual/classuhd_1_1usrp_1_1multi__usrp.html#a6a8245b17e07a7a8ac08c991694a9fad
 */
void set_time_now(UsrpHandle* usrp, int64_t seconds, double frac_seconds);

/*
 * Get current time of the device
 */
auto get_time_now(UsrpHandle const* usrp) -> TimeSpec;

/*
 * Select subdevices (i.e. motherboard/daughterboard combinations)
 * NOTE: If desired, perform this call before any other.
 *
 * Models:
 * https://files.ettus.com/manual/classuhd_1_1usrp_1_1multi__usrp.html#a3b8d9d9fb9a1ec51e81a207cd299e517
 */
void uhd_select_subdevice(UsrpHandle* usrp, MultiSubdeviceSpec spec);

/*
 * Tune the USRP
 *
 * Models:
 * https://files.ettus.com/manual/classuhd_1_1usrp_1_1multi__usrp.html#ab8bc17744d3ee94b7c5cdcb75457bd6b
 * https://files.ettus.com/manual/classuhd_1_1usrp_1_1multi__usrp.html#ae7a674a9d012a78dd4f2ded478839124
 * https://files.ettus.com/manual/classuhd_1_1usrp_1_1multi__usrp.html#a41cc3c774451d0a2c5f69cd8df0f9f06
 */
void uhd_tx_prepare(UsrpHandle* usrp, TxTuningParameters tuning_params);

/*
 * Set an analog filter to be applied
 *
 * Models:
 * https://files.ettus.com/manual/classuhd_1_1usrp_1_1multi__usrp.html#ad04bfc300735435a7937d4eb37e5523d
 */
void uhd_set_analog_tx_bandwidth(UsrpHandle* usrp, double bandwidth_hz);

/**
 * Transmit from IQ sample buffer, where every individual sample is an u16.
 * Buffer will be reinterpreted as complex<u16> type.
 * num_tx_samples is the number of _complex_ IQ pairs in the buffer.
 *
 * Args
 *    usrp           : Handle to USRP resource
 * 	  iq_buf         : Pointer to buffer containing IQ samples to send
 *    num_tx_samps   : Number of u16 samples to read from `iq_buf`
 * 	  start_of_burst : Whether this transmission is the start of a burst
 *    end_of_burst   : Whether this transmission is the end of a burst
 *    start_time_s   : A seconds timestamp on which to start sending. Use 0 for immediate.
 *   	Note that this must match with the USRP device time. Consider `set_time_pps`.
 * Models:
 * https://files.ettus.com/manual/classuhd_1_1tx__streamer.html#aeb2e0f44810693d9da99ea1e04fad21f
 */
auto send_batch_u16(
	UsrpHandle* usrp,
	uint8_t const* iq_buf,
	size_t num_tx_samps,
	bool start_of_burst,
	bool end_of_burst,
	double timeout,
	uint64_t start_time_s
) -> size_t;

/*
 * Return a created handle for cleanup
 */
void uhd_usrp_destroy(UsrpHandle* usrp);

/*
 * For testing the rest of the framework, we expose a mock mode in which
 * none of the above functions do anything. In this mock mode, we expect
 * the UsrpHandle to be a nullpointer.
 */
void enable_mock_mode();

}

#endif
