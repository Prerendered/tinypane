// Finds the real Screen by its USB ids and carries bytes to it over the serial port.

use std::io::{ErrorKind, Read, Write};
use std::time::{Duration, Instant};

use crate::constants::screen::{
    ACCESS_DENIED_OS_CODE, SCREEN_BAUD_RATE, SCREEN_PRODUCT_ID, SCREEN_VENDOR_ID,
    SCREEN_WRITE_TIMEOUT,
};
use crate::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};

/// The seam to the operating system's serial ports; tests fake it so no real port is opened.
pub trait SerialPorts {
    /// Never opens a port.
    fn list_ports(&self) -> serialport::Result<Vec<serialport::SerialPortInfo>>;

    fn open_port(&self, port_name: &str) -> serialport::Result<Box<dyn OpenSerialPort>>;
}

pub trait OpenSerialPort: Send + Read + Write {
    /// Applies to reads and writes.
    fn set_timeout(&mut self, timeout: Duration) -> serialport::Result<()>;
}

impl OpenSerialPort for Box<dyn serialport::SerialPort> {
    fn set_timeout(&mut self, timeout: Duration) -> serialport::Result<()> {
        serialport::SerialPort::set_timeout(self.as_mut(), timeout)
    }
}

pub struct SystemSerialPorts;

impl SerialPorts for SystemSerialPorts {
    fn list_ports(&self) -> serialport::Result<Vec<serialport::SerialPortInfo>> {
        serialport::available_ports()
    }

    fn open_port(&self, port_name: &str) -> serialport::Result<Box<dyn OpenSerialPort>> {
        let port = build_port_settings(port_name).open()?;
        Ok(Box::new(port))
    }
}

/// Names of the ports with the Screen's USB ids: no empty names, no duplicates, COM9 before COM10.
pub fn find_screen_ports(ports: &[serialport::SerialPortInfo]) -> Vec<String> {
    let mut names: Vec<String> = ports
        .iter()
        .filter(|port| match &port.port_type {
            serialport::SerialPortType::UsbPort(usb) => {
                usb.vid == SCREEN_VENDOR_ID && usb.pid == SCREEN_PRODUCT_ID
            }
            _ => false,
        })
        .map(|port| port.port_name.clone())
        .filter(|name| !name.is_empty())
        .collect();
    names.sort_by(|a, b| (a.len(), a).cmp(&(b.len(), b)));
    names.dedup();
    names
}

pub fn build_port_settings(port_name: &str) -> serialport::SerialPortBuilder {
    serialport::new(port_name, SCREEN_BAUD_RATE)
        .data_bits(serialport::DataBits::Eight)
        .parity(serialport::Parity::None)
        .stop_bits(serialport::StopBits::One)
        .flow_control(serialport::FlowControl::None)
        // UNCONFIRMED: tells the Screen a host is present, as USB serial hosts do by convention.
        .dtr_on_open(true)
        .timeout(SCREEN_WRITE_TIMEOUT)
}

/// The crate drops the OS code and keeps only Windows' text for it, so the error is compared with
/// the text Windows gives for `ACCESS_DENIED_OS_CODE`, in whatever language.
pub fn is_access_denied(error: &serialport::Error) -> bool {
    std::io::Error::from_raw_os_error(ACCESS_DENIED_OS_CODE).to_string()
        == format!("{} (os error {ACCESS_DENIED_OS_CODE})", error.description)
}

/// After any error from `write_packet` or `read_reply` other than `TimedOut`, the Screen may be
/// mid-command: the caller drops the transport, which closes the port.
pub struct SerialTransport {
    port: Box<dyn OpenSerialPort>,
    port_name: String,
}

impl SerialTransport {
    /// One attempt; retry and backoff belong to the caller.
    pub fn connect(
        serial_ports: &dyn SerialPorts,
    ) -> Result<SerialTransport, ScreenTransportError> {
        let not_found = ScreenTransportError::NotFound {
            vendor_id: SCREEN_VENDOR_ID,
            product_id: SCREEN_PRODUCT_ID,
        };
        let listed = match serial_ports.list_ports() {
            Ok(listed) => listed,
            Err(error) => {
                tracing::warn!(error = %error, "could not list the serial ports");
                return Err(not_found);
            }
        };
        let names = find_screen_ports(&listed);
        let Some((port_name, ignored)) = names.split_first() else {
            return Err(not_found);
        };
        if !ignored.is_empty() {
            tracing::warn!(
                port_name = %port_name,
                ignored_port_names = %ignored.join(", "),
                "several ports have the screen's usb id; using the first"
            );
        }
        match serial_ports.open_port(port_name) {
            Ok(port) => Ok(SerialTransport {
                port,
                port_name: port_name.clone(),
            }),
            Err(error) if is_access_denied(&error) => Err(ScreenTransportError::PortBusy {
                port_name: port_name.clone(),
            }),
            Err(error) => Err(ScreenTransportError::Disconnected {
                port_name: port_name.clone(),
                source: std::io::Error::from(error),
            }),
        }
    }

    pub fn port_name(&self) -> &str {
        &self.port_name
    }

    fn disconnected(&self, source: std::io::Error) -> ScreenTransportError {
        ScreenTransportError::Disconnected {
            port_name: self.port_name.clone(),
            source,
        }
    }

    fn fill(&mut self, buffer: &mut [u8], timeout: Duration) -> Result<(), ScreenTransportError> {
        let deadline = Instant::now() + timeout;
        let mut filled = 0;
        while filled < buffer.len() {
            let left = deadline
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1));
            self.port
                .set_timeout(left)
                .map_err(|error| self.disconnected(error.into()))?;
            match self.port.read(&mut buffer[filled..]) {
                Ok(0) => return Err(self.disconnected(ErrorKind::UnexpectedEof.into())),
                Ok(count) => filled += count,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) if error.kind() == ErrorKind::TimedOut => {
                    return Err(ScreenTransportError::TimedOut {
                        port_name: self.port_name.clone(),
                        timeout,
                    });
                }
                Err(error) => return Err(self.disconnected(error)),
            }
        }
        Ok(())
    }
}

impl ScreenTransport for SerialTransport {
    fn write_packet(&mut self, bytes: &[u8]) -> Result<(), ScreenTransportError> {
        // One write, never `write_all`: the rest of a short write would reach the Screen as a
        // second command.
        match self.port.write(bytes) {
            Ok(written) if written == bytes.len() => Ok(()),
            Ok(_) => Err(self.disconnected(ErrorKind::TimedOut.into())),
            Err(error) => Err(self.disconnected(error)),
        }
    }

    fn read_reply(
        &mut self,
        buffer: &mut [u8],
        timeout: Duration,
    ) -> Result<(), ScreenTransportError> {
        let result = self.fill(buffer, timeout);
        // The crate has one timeout for both directions; a short one left behind would cut off
        // the next pixel write.
        let restored = self.port.set_timeout(SCREEN_WRITE_TIMEOUT);
        result?;
        restored.map_err(|error| self.disconnected(error.into()))
    }
}
