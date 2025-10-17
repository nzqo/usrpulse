#include "uhd_lib/wrapper/include/api.h"

#include <uhd/utils/log.h>
#include <uhd/types/tune_request.hpp>
#include <uhd/usrp/multi_usrp.hpp>
#include <uhd/utils/safe_main.hpp>
#include <uhd/utils/thread.hpp>

#include <iostream>
#include <chrono>
#include <thread>
#include <vector>
#include <algorithm>


// Macro to check for mock mode
#define CHECK_MOCK_MODE() \
    if (mock_mode) { return; }


/**
 * Mock mode to mock away the actual hardware
 */
static bool mock_mode = false;
void enable_mock_mode() {
    mock_mode = true;
}


/**
 * Helper to check whether a vector contains an element
 */
template<typename T>
bool contains(std::vector<T> const& vec, T const& element) {
    return std::find(vec.begin(), vec.end(), element) != vec.end();
}


/**
 * Nullptr check helper
 */
template<typename T>
void check_null(T const& ptr, char const* message = "Received a nullpointer!") {
    if (!ptr) {
        throw std::runtime_error(message);
    }
}


/**
 * Get timespec from local time
 */
auto get_current_local_time() -> TimeSpec {
    // Get the current time as a time point
    auto now = std::chrono::system_clock::now();

    // Convert to time since epoch (duration)
    auto duration = now.time_since_epoch();

    // Get full seconds
    auto full_seconds = std::chrono::duration_cast<std::chrono::seconds>(duration).count();

    // Get fractional seconds
    auto fractional_duration = duration - std::chrono::seconds(full_seconds);
    double frac_seconds = std::chrono::duration_cast<std::chrono::nanoseconds>(fractional_duration).count() / 1e9;

    return {full_seconds, frac_seconds};
}


struct UsrpHandle {
    uhd::usrp::multi_usrp::sptr usrp {nullptr};  /* internal usrp object */
    uhd::tx_streamer::sptr tx_stream {nullptr};  /* internal tx stream object */
};


UsrpHandle* uhd_usrp_create(char const* address_args) {
    if (mock_mode) { return nullptr; }

    UsrpHandle* handle = nullptr;

    uhd::usrp::multi_usrp::sptr usrp = uhd::usrp::multi_usrp::make(address_args);
    handle = new UsrpHandle();
    handle->usrp = usrp;

    return handle;
}

void set_sync_external(UsrpHandle* usrp) {
    CHECK_MOCK_MODE();
    check_null(usrp);
    usrp->usrp->set_sync_source("external", "external");
}

void set_time_pps(UsrpHandle* usrp, int64_t seconds) {
    CHECK_MOCK_MODE();
    check_null(usrp);
    uhd::time_spec_t const timespec{seconds};
    usrp->usrp->set_time_next_pps(timespec);
}

void set_time_now(UsrpHandle* usrp, int64_t seconds, double frac_seconds) {
    CHECK_MOCK_MODE();
    check_null(usrp);
    uhd::time_spec_t const timespec(static_cast<double>(seconds) + frac_seconds);
    usrp->usrp->set_time_now(timespec);
}

auto get_time_now(UsrpHandle const* usrp) -> TimeSpec {
    if (mock_mode) { return get_current_local_time(); }
    check_null(usrp);
    auto timespec = usrp->usrp->get_time_now();
    
    return TimeSpec {
        /* full_secs:  */ timespec.get_full_secs(),
        /* frac_secs:  */ timespec.get_frac_secs(),
    };
}

void uhd_select_subdevice(UsrpHandle* usrp, MultiSubdeviceSpec spec) {
    CHECK_MOCK_MODE();
    check_null(usrp);

    // Default value to specify all motherboards
    size_t mboard_index = size_t(~0);

    if (spec.mboard_index >= 0) {
        mboard_index = spec.mboard_index;
    }

    usrp->usrp->set_tx_subdev_spec(
        std::string(spec.multi_subdevice_spec), mboard_index
    );
}


void uhd_tx_prepare(UsrpHandle* usrp, TxTuningParameters tuning_params) {
    CHECK_MOCK_MODE();
    check_null(usrp);

    uhd::usrp::multi_usrp::sptr handle = usrp->usrp;
    check_null(handle);


    // Explicitly reset txstream in case prior tuning was done
    if (usrp->tx_stream) {
        usrp->tx_stream.reset();
        usrp->tx_stream = nullptr;
        std::this_thread::sleep_for(std::chrono::milliseconds(100));
    }


    // Construct frequency tuning request
    uhd::tune_request_t tune_request = uhd::tune_request_t(
        tuning_params.frequency_hz,
        tuning_params.lo_offset
    );

    if (tuning_params.integer_n_tuning) {
        tune_request.args = uhd::device_addr_t("mode_n=integer");
    }

    handle->set_tx_rate(tuning_params.sample_rate_hz);    
    handle->set_tx_freq(tune_request);
    handle->set_tx_gain(tuning_params.gain_db);


    // Dealing with stream-settling time, as suggested in:
    // https://files.ettus.com/manual/page_general.html
    if(contains(handle->get_tx_sensor_names(), std::string("lo_locked"))) {
        static size_t const NUM_RETRIES = 1000;
        size_t n_try = 0;

        while (not handle->get_tx_sensor("lo_locked").to_bool()){
            std::this_thread::sleep_for(std::chrono::milliseconds(10));

            n_try++;
            if (n_try > NUM_RETRIES){
                throw std::runtime_error("LO locked condition not met after maximum retries");
            }
        }
    }
    

    // create a transmit streamer
    std::vector<size_t> channel_nums{};
    channel_nums.push_back(tuning_params.channel);
    std::string const cpu_format = std::string(tuning_params.cpu_format);
    std::string const wirefmt = "sc16";
    uhd::stream_args_t stream_args(cpu_format, wirefmt);

    stream_args.channels = channel_nums;
    usrp->tx_stream = handle->get_tx_stream(stream_args);
}



void uhd_set_analog_tx_bandwidth(UsrpHandle* usrp, double bandwidth_hz) {
    CHECK_MOCK_MODE();
    check_null(usrp);
    usrp->usrp->set_tx_bandwidth(bandwidth_hz);
}


void uhd_usrp_destroy(UsrpHandle* handle) {
    if (handle != nullptr) {
        handle->usrp.reset();
        delete handle;
    }
}


/**
 * Generic send template
 */
template<typename T>
auto send_batch(
    UsrpHandle* usrp,
    uint8_t const* iq_buf,
    size_t num_tx_samps,
    double timeout,
    uhd::tx_metadata_t meta
) -> size_t {
    if (mock_mode) { return num_tx_samps; }
    check_null(usrp);

    uhd::tx_streamer::sptr tx_stream = usrp->tx_stream;
    auto* iq_samples = reinterpret_cast<std::complex<T> const*>(iq_buf);
    size_t const samples_sent = tx_stream->send(iq_samples, num_tx_samps, meta, timeout);
    return samples_sent;
}


/**
 * Transmit batch of ComplexSigned16
 */
auto send_batch_u16(
    UsrpHandle* usrp,
    uint8_t const* iq_buf,
    size_t num_tx_samps,
    bool start_of_burst,
    bool end_of_burst,
    double timeout,
    uint64_t start_time
) -> size_t {
    uhd::tx_metadata_t meta;
    meta.start_of_burst = start_of_burst;
    meta.end_of_burst = end_of_burst;

    // If desired, append a start time
    if (start_time > 0) {
        uhd::time_spec_t const timespec{static_cast<int64_t>(start_time)};
        meta.has_time_spec = true;
        meta.time_spec = timespec;
    }

    return send_batch<short>(usrp, iq_buf, num_tx_samps, timeout, meta);
}
