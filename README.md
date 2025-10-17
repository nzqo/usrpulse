# USRPulse

## Overview

USRPulse is a Rust project providing tools for operating a Software-Defined Radio (SDR)
as transmitter using the UHD C++ library. It includes:

1. **UHD Wrapper Library**: A Rust library for configuring and triggering transmissions with USRP devices.
1. **uhdaemon**: A server application that controls a USRP device via commands received over a web interface.
1. **CLI Application**: A command-line tool for direct interaction with the USRP.

## Installation

1. Ensure you have [Rust](https://www.rust-lang.org/tools/install) and [Cargo](https://doc.rust-lang.org/cargo/) installed.
2. Clone the repository:

   ```bash
   git clone https://github.com/yourusername/usrpulse.git
   cd usrpulse
   ```

3. Build the workspace

    ```bash
    cargo build
    ```

## Usage

Run by specifying the package name. For example, to view the command-line options:

```bash
cargo run --package uhdaemon -- --help
cargo run --package cli -- --help
```

## Contributing

Contributions are welcome! Please fork the repo, create a new branch, and submit a pull request.

## Time synchronisation
Synchronisation via PPS:
```bash
curl -X POST http://192.168.1.3:8080/sync \
  -H 'Content-Type: application/json' \
  -d '{"sync_source":"pps"}'
```

Synchronisation via localhost time:
```bash
curl -X POST http://192.168.1.3:8080/sync \
  -H 'Content-Type: application/json' \
  -d '{"sync_source":"local"}'
```