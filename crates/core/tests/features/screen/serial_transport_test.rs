// Covers finding, opening, writing and reading a port, with fake ports.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serialport::{ErrorKind, SerialPortInfo, SerialPortType, UsbPortInfo};
use tinypane_core::constants::screen::{
    ACCESS_DENIED_OS_CODE, SCREEN_BAUD_RATE, SCREEN_PRODUCT_ID, SCREEN_VENDOR_ID,
    SCREEN_WRITE_TIMEOUT,
};
use tinypane_core::features::screen::screen_transport::{ScreenTransport, ScreenTransportError};
use tinypane_core::features::screen::serial_transport::{
    OpenSerialPort, SerialPorts, SerialTransport, SystemSerialPorts, build_port_settings,
    find_screen_ports, is_access_denied,
};

use crate::tools::log_capture::capture_logs;

const GENERAL_FAILURE_OS_CODE: i32 = 31;

enum ReadStep {
    Bytes(Vec<u8>),
    Fail(io::ErrorKind),
    EndOfStream,
}

#[derive(Default)]
struct PortRecord {
    writes: Vec<Vec<u8>>,
    flush_count: usize,
    timeouts: Vec<Duration>,
    write_script: VecDeque<io::Result<usize>>,
    read_script: VecDeque<ReadStep>,
    is_restore_failing: bool,
    is_always_interrupted: bool,
    read_delay: Duration,
    read_count: usize,
    max_reads: usize,
}

type SharedRecord = Arc<Mutex<PortRecord>>;

struct FakePort {
    record: SharedRecord,
}

impl Read for FakePort {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut record = self.record.lock().unwrap();
        record.read_count += 1;
        assert!(
            record.max_reads == 0 || record.read_count <= record.max_reads,
            "the read loop did not end"
        );
        std::thread::sleep(record.read_delay);
        if record.is_always_interrupted {
            return Err(io::ErrorKind::Interrupted.into());
        }
        match record.read_script.pop_front() {
            None | Some(ReadStep::Fail(io::ErrorKind::TimedOut)) => {
                Err(io::ErrorKind::TimedOut.into())
            }
            Some(ReadStep::Fail(kind)) => Err(kind.into()),
            Some(ReadStep::EndOfStream) => Ok(0),
            Some(ReadStep::Bytes(mut bytes)) => {
                let count = bytes.len().min(buffer.len());
                buffer[..count].copy_from_slice(&bytes[..count]);
                if count < bytes.len() {
                    record
                        .read_script
                        .push_front(ReadStep::Bytes(bytes.split_off(count)));
                }
                Ok(count)
            }
        }
    }
}

impl Write for FakePort {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut record = self.record.lock().unwrap();
        record.writes.push(bytes.to_vec());
        record.write_script.pop_front().unwrap_or(Ok(bytes.len()))
    }

    fn flush(&mut self) -> io::Result<()> {
        self.record.lock().unwrap().flush_count += 1;
        Ok(())
    }
}

impl OpenSerialPort for FakePort {
    fn set_timeout(&mut self, timeout: Duration) -> serialport::Result<()> {
        let mut record = self.record.lock().unwrap();
        record.timeouts.push(timeout);
        if record.is_restore_failing && timeout == SCREEN_WRITE_TIMEOUT {
            return Err(serialport::Error::new(
                ErrorKind::NoDevice,
                "restore failed",
            ));
        }
        Ok(())
    }
}

struct FakePorts {
    ports: RefCell<Vec<SerialPortInfo>>,
    list_error: Option<String>,
    open_error: Option<(ErrorKind, String)>,
    list_count: RefCell<usize>,
    opened: RefCell<Vec<String>>,
    record: SharedRecord,
}

impl FakePorts {
    fn new(ports: Vec<SerialPortInfo>) -> Self {
        Self {
            ports: RefCell::new(ports),
            list_error: None,
            open_error: None,
            list_count: RefCell::new(0),
            opened: RefCell::new(Vec::new()),
            record: SharedRecord::default(),
        }
    }

    fn with_screen_on(port_name: &str) -> Self {
        Self::new(vec![screen_port(port_name)])
    }

    fn opened_names(&self) -> Vec<String> {
        self.opened.borrow().clone()
    }
}

impl SerialPorts for FakePorts {
    fn list_ports(&self) -> serialport::Result<Vec<SerialPortInfo>> {
        *self.list_count.borrow_mut() += 1;
        match &self.list_error {
            Some(description) => Err(serialport::Error::new(ErrorKind::Unknown, description)),
            None => Ok(self.ports.borrow().clone()),
        }
    }

    fn open_port(&self, port_name: &str) -> serialport::Result<Box<dyn OpenSerialPort>> {
        self.opened.borrow_mut().push(port_name.to_string());
        match &self.open_error {
            Some((kind, description)) => Err(serialport::Error::new(*kind, description)),
            None => Ok(Box::new(FakePort {
                record: Arc::clone(&self.record),
            })),
        }
    }
}

fn usb_port(port_name: &str, vendor_id: u16, product_id: u16) -> SerialPortInfo {
    SerialPortInfo {
        port_name: port_name.to_string(),
        port_type: SerialPortType::UsbPort(UsbPortInfo {
            vid: vendor_id,
            pid: product_id,
            serial_number: None,
            manufacturer: None,
            product: None,
        }),
    }
}

fn screen_port(port_name: &str) -> SerialPortInfo {
    usb_port(port_name, SCREEN_VENDOR_ID, SCREEN_PRODUCT_ID)
}

fn access_denied_error() -> (ErrorKind, String) {
    let text = io::Error::from_raw_os_error(ACCESS_DENIED_OS_CODE).to_string();
    let suffix = format!(" (os error {ACCESS_DENIED_OS_CODE})");
    let description = text.strip_suffix(&suffix).unwrap().to_string();
    (ErrorKind::NoDevice, description)
}

fn connect_ok(fake: &FakePorts) -> SerialTransport {
    SerialTransport::connect(fake).ok().unwrap()
}

fn connect_error(fake: &FakePorts) -> ScreenTransportError {
    SerialTransport::connect(fake).err().unwrap()
}

fn connected_transport() -> (SerialTransport, SharedRecord) {
    let fake = FakePorts::with_screen_on("COM7");
    let transport = connect_ok(&fake);
    (transport, Arc::clone(&fake.record))
}

fn script_reads(record: &SharedRecord, steps: Vec<ReadStep>) {
    record.lock().unwrap().read_script = steps.into();
}

fn script_writes(record: &SharedRecord, results: Vec<io::Result<usize>>) {
    record.lock().unwrap().write_script = results.into();
}

fn last_timeout(record: &SharedRecord) -> Option<Duration> {
    record.lock().unwrap().timeouts.last().copied()
}

fn assert_no_timeout_below_one_millisecond(record: &SharedRecord) {
    let timeouts = record.lock().unwrap().timeouts.clone();
    assert!(!timeouts.is_empty());
    assert!(timeouts.iter().all(|t| *t >= Duration::from_millis(1)));
}

// Finding the port

#[test]
fn connect_opens_only_the_screen_among_other_ports() {
    let fake = FakePorts::new(vec![
        usb_port("COM3", 0x0403, 0x6001),
        SerialPortInfo {
            port_name: "COM1".to_string(),
            port_type: SerialPortType::PciPort,
        },
        SerialPortInfo {
            port_name: "COM5".to_string(),
            port_type: SerialPortType::BluetoothPort,
        },
        SerialPortInfo {
            port_name: "COM6".to_string(),
            port_type: SerialPortType::Unknown,
        },
        screen_port("COM7"),
    ]);

    let transport = connect_ok(&fake);

    assert_eq!(fake.opened_names(), ["COM7"]);
    assert_eq!(transport.port_name(), "COM7");
}

#[test]
fn connect_does_not_match_a_port_with_only_one_id_equal() {
    let fake = FakePorts::new(vec![
        usb_port("COM3", SCREEN_VENDOR_ID, SCREEN_PRODUCT_ID + 1),
        usb_port("COM4", SCREEN_VENDOR_ID + 1, SCREEN_PRODUCT_ID),
    ]);

    let error = connect_error(&fake);

    assert!(matches!(error, ScreenTransportError::NotFound { .. }));
    assert!(fake.opened_names().is_empty());
}

#[test]
fn connect_returns_not_found_with_both_ids_when_no_port_matches() {
    let fake = FakePorts::new(vec![usb_port("COM3", 0x0403, 0x6001)]);

    let error = connect_error(&fake);

    assert!(matches!(
        error,
        ScreenTransportError::NotFound { vendor_id, product_id }
            if vendor_id == SCREEN_VENDOR_ID && product_id == SCREEN_PRODUCT_ID
    ));
    assert!(fake.opened_names().is_empty());
}

#[test]
fn connect_returns_not_found_for_an_empty_port_list() {
    let fake = FakePorts::new(Vec::new());

    let error = connect_error(&fake);

    assert!(matches!(
        error,
        ScreenTransportError::NotFound { vendor_id, product_id }
            if vendor_id == SCREEN_VENDOR_ID && product_id == SCREEN_PRODUCT_ID
    ));
    assert!(fake.opened_names().is_empty());
}

#[test]
fn connect_lists_the_ports_again_and_opens_the_new_name() {
    let fake = FakePorts::with_screen_on("COM7");
    let first = connect_ok(&fake);
    assert_eq!(first.port_name(), "COM7");

    *fake.ports.borrow_mut() = vec![screen_port("COM8")];
    let second = connect_ok(&fake);

    assert_eq!(second.port_name(), "COM8");
    assert_eq!(*fake.list_count.borrow(), 2);
    assert_eq!(fake.opened_names(), ["COM7", "COM8"]);
}

#[test]
fn connect_with_several_matches_opens_the_first_by_number_and_logs_the_rest() {
    let fake = FakePorts::new(vec![
        screen_port("COM10"),
        screen_port("COM9"),
        screen_port("COM12"),
    ]);

    let (result, lines) = capture_logs(|| SerialTransport::connect(&fake));

    assert_eq!(result.ok().unwrap().port_name(), "COM9");
    assert_eq!(fake.opened_names(), ["COM9"]);
    assert_eq!(lines.len(), 1);
    let line = &lines[0];
    assert!(line.starts_with("WARN"), "{line}");
    assert!(
        line.contains(" port_name=\"COM9\"") || line.contains(" port_name=COM9"),
        "{line}"
    );
    assert!(line.contains("COM10, COM12"), "{line}");
}

#[test]
fn connect_with_one_match_logs_nothing() {
    let fake = FakePorts::with_screen_on("COM7");

    let (result, lines) = capture_logs(|| SerialTransport::connect(&fake));

    assert!(result.is_ok());
    assert!(lines.is_empty(), "{lines:?}");
}

#[test]
fn connect_with_several_matches_and_a_busy_first_never_opens_the_second() {
    let mut fake = FakePorts::new(vec![screen_port("COM8"), screen_port("COM7")]);
    fake.open_error = Some(access_denied_error());

    // Captured, so the warning's callsite is never first reached with no subscriber set: that
    // would switch it off for the test that reads it.
    let (result, _lines) = capture_logs(|| SerialTransport::connect(&fake));

    assert!(matches!(
        result.err().unwrap(),
        ScreenTransportError::PortBusy { ref port_name } if port_name == "COM7"
    ));
    assert_eq!(fake.opened_names(), ["COM7"]);
}

#[test]
fn connect_skips_an_empty_name_and_lists_a_repeated_name_once() {
    let fake = FakePorts::new(vec![
        screen_port(""),
        screen_port("COM7"),
        screen_port("COM7"),
    ]);

    let (result, lines) = capture_logs(|| SerialTransport::connect(&fake));

    assert_eq!(result.ok().unwrap().port_name(), "COM7");
    assert_eq!(fake.opened_names(), ["COM7"]);
    assert!(lines.is_empty(), "{lines:?}");
}

#[test]
fn connect_returns_not_found_and_logs_when_listing_fails() {
    let mut fake = FakePorts::with_screen_on("COM7");
    fake.list_error = Some("listing exploded".to_string());

    let (result, lines) = capture_logs(|| SerialTransport::connect(&fake));

    assert!(matches!(
        result.err().unwrap(),
        ScreenTransportError::NotFound { .. }
    ));
    assert!(fake.opened_names().is_empty());
    assert_eq!(lines.len(), 1);
    assert!(lines[0].starts_with("WARN"), "{}", lines[0]);
    assert!(lines[0].contains("listing exploded"), "{}", lines[0]);
}

#[test]
fn find_screen_ports_sorts_by_length_then_name() {
    let ports = [
        screen_port("COM12"),
        screen_port("COM10"),
        screen_port("COM9"),
        screen_port("COM11"),
        screen_port("COM3"),
    ];

    assert_eq!(
        find_screen_ports(&ports),
        ["COM3", "COM9", "COM10", "COM11", "COM12"]
    );
}

#[test]
fn find_screen_ports_drops_empty_names_duplicates_and_other_ids() {
    let ports = [
        screen_port(""),
        screen_port("COM4"),
        screen_port("COM4"),
        usb_port("COM5", 0x0403, 0x6001),
    ];

    assert_eq!(find_screen_ports(&ports), ["COM4"]);
}

#[test]
fn find_screen_ports_of_nothing_is_empty() {
    assert!(find_screen_ports(&[]).is_empty());
}

#[test]
fn system_serial_ports_lists_the_real_ports_without_error() {
    assert!(SystemSerialPorts.list_ports().is_ok());
}

// Opening

#[test]
fn connect_returns_port_busy_with_the_port_name_for_the_text_of_os_error_5() {
    let mut fake = FakePorts::with_screen_on("COM7");
    fake.open_error = Some(access_denied_error());

    let (result, lines) = capture_logs(|| SerialTransport::connect(&fake));

    assert!(matches!(
        result.err().unwrap(),
        ScreenTransportError::PortBusy { ref port_name } if port_name == "COM7"
    ));
    assert!(lines.is_empty(), "{lines:?}");
}

#[test]
fn is_access_denied_is_true_for_the_text_of_os_error_5() {
    let (kind, description) = access_denied_error();

    assert!(is_access_denied(&serialport::Error::new(kind, description)));
}

#[test]
fn is_access_denied_is_false_for_another_text() {
    let error = serialport::Error::new(ErrorKind::NoDevice, "The device is on fire.");

    assert!(!is_access_denied(&error));
}

#[cfg(windows)]
#[test]
fn opening_an_existing_folder_is_refused_as_access_denied() {
    let folder = TempFolder::create("tinypane-access-denied");
    let path = folder
        .path
        .to_string_lossy()
        .trim_end_matches('\\')
        .to_string();

    let result = SystemSerialPorts.open_port(&path);

    assert!(is_access_denied(&result.err().unwrap()));
}

#[cfg(windows)]
#[test]
fn opening_a_name_that_does_not_exist_is_not_access_denied() {
    let result = SystemSerialPorts.open_port("tinypane-no-such-port");

    assert!(!is_access_denied(&result.err().unwrap()));
}

#[test]
fn connect_returns_disconnected_for_a_no_device_error_with_another_text() {
    let mut fake = FakePorts::with_screen_on("COM7");
    fake.open_error = Some((
        ErrorKind::NoDevice,
        "The system cannot find the file".into(),
    ));

    let error = connect_error(&fake);

    assert!(matches!(
        error,
        ScreenTransportError::Disconnected { ref port_name, .. } if port_name == "COM7"
    ));
}

#[test]
fn connect_returns_disconnected_for_an_io_error() {
    let mut fake = FakePorts::with_screen_on("COM7");
    fake.open_error = Some((
        ErrorKind::Io(io::ErrorKind::Other),
        "settings refused".into(),
    ));

    let error = connect_error(&fake);

    match error {
        ScreenTransportError::Disconnected { port_name, source } => {
            assert_eq!(port_name, "COM7");
            assert!(source.to_string().contains("settings refused"));
        }
        other => panic!("expected Disconnected, got {other:?}"),
    }
}

#[test]
fn build_port_settings_is_the_screens_line_setup() {
    let expected = serialport::new("COM7", SCREEN_BAUD_RATE)
        .data_bits(serialport::DataBits::Eight)
        .parity(serialport::Parity::None)
        .stop_bits(serialport::StopBits::One)
        .flow_control(serialport::FlowControl::None)
        .dtr_on_open(true)
        .timeout(SCREEN_WRITE_TIMEOUT);

    assert_eq!(build_port_settings("COM7"), expected);
    assert_ne!(
        build_port_settings("COM7"),
        expected.clone().dtr_on_open(false)
    );
}

// Writing

#[test]
fn write_packet_sends_a_short_packet_as_one_write() {
    let (mut transport, record) = connected_transport();
    let packet = [1u8, 2, 3, 4, 5, 6];

    transport.write_packet(&packet).unwrap();

    let record = record.lock().unwrap();
    assert_eq!(record.writes, [packet.to_vec()]);
    assert_eq!(record.flush_count, 0);
}

#[test]
fn write_packet_sends_a_4096_byte_packet_as_one_write() {
    let (mut transport, record) = connected_transport();
    let packet: Vec<u8> = (0..4096).map(|index| (index % 251) as u8).collect();

    transport.write_packet(&packet).unwrap();

    assert_eq!(record.lock().unwrap().writes, [packet]);
}

#[test]
fn write_packet_with_a_short_write_returns_disconnected_timed_out_and_writes_once() {
    for accepted in [0, 3] {
        let (mut transport, record) = connected_transport();
        script_writes(&record, vec![Ok(accepted)]);

        let error = transport.write_packet(&[1, 2, 3, 4, 5, 6]).unwrap_err();

        match error {
            ScreenTransportError::Disconnected { port_name, source } => {
                assert_eq!(port_name, "COM7");
                assert_eq!(source.kind(), io::ErrorKind::TimedOut);
            }
            other => panic!("expected Disconnected, got {other:?}"),
        }
        assert_eq!(record.lock().unwrap().writes.len(), 1);
    }
}

#[test]
fn write_packet_with_a_write_error_returns_disconnected_and_keeps_the_source() {
    for code in [GENERAL_FAILURE_OS_CODE, ACCESS_DENIED_OS_CODE] {
        let (mut transport, record) = connected_transport();
        script_writes(&record, vec![Err(io::Error::from_raw_os_error(code))]);

        let error = transport.write_packet(&[1, 2, 3, 4, 5, 6]).unwrap_err();

        match error {
            ScreenTransportError::Disconnected { port_name, source } => {
                assert_eq!(port_name, "COM7");
                assert_eq!(source.raw_os_error(), Some(code));
            }
            other => panic!("expected Disconnected, got {other:?}"),
        }
    }
}

#[test]
fn write_packet_logs_nothing_when_it_fails() {
    let (mut transport, record) = connected_transport();
    script_writes(&record, vec![Ok(2)]);

    let (result, lines) = capture_logs(|| transport.write_packet(&[1, 2, 3, 4, 5, 6]));

    assert!(result.is_err());
    assert!(lines.is_empty(), "{lines:?}");
}

// Reading

#[test]
fn read_reply_fills_the_buffer_from_one_read() {
    let (mut transport, record) = connected_transport();
    script_reads(&record, vec![ReadStep::Bytes(vec![1, 2, 3, 4, 5, 6])]);
    let mut buffer = [0u8; 6];

    transport
        .read_reply(&mut buffer, Duration::from_millis(500))
        .unwrap();

    assert_eq!(buffer, [1, 2, 3, 4, 5, 6]);
}

#[test]
fn read_reply_fills_the_buffer_in_order_from_a_split_reply() {
    let (mut transport, record) = connected_transport();
    script_reads(
        &record,
        vec![
            ReadStep::Bytes(vec![1, 2]),
            ReadStep::Bytes(vec![3, 4, 5, 6]),
        ],
    );
    let mut buffer = [0u8; 6];

    transport
        .read_reply(&mut buffer, Duration::from_millis(500))
        .unwrap();

    assert_eq!(buffer, [1, 2, 3, 4, 5, 6]);
}

#[test]
fn read_reply_without_a_reply_returns_timed_out_with_the_port_and_timeout() {
    let (mut transport, _record) = connected_transport();
    let mut buffer = [0u8; 6];

    let error = transport
        .read_reply(&mut buffer, Duration::from_millis(500))
        .unwrap_err();

    assert!(matches!(
        error,
        ScreenTransportError::TimedOut { ref port_name, timeout }
            if port_name == "COM7" && timeout == Duration::from_millis(500)
    ));
}

#[test]
fn read_reply_with_a_partial_reply_returns_timed_out() {
    let (mut transport, record) = connected_transport();
    script_reads(&record, vec![ReadStep::Bytes(vec![1, 2, 3])]);
    let mut buffer = [0u8; 6];

    let error = transport
        .read_reply(&mut buffer, Duration::from_millis(500))
        .unwrap_err();

    assert!(matches!(
        error,
        ScreenTransportError::TimedOut { ref port_name, timeout }
            if port_name == "COM7" && timeout == Duration::from_millis(500)
    ));
}

#[test]
fn read_reply_with_a_read_error_returns_disconnected() {
    let (mut transport, record) = connected_transport();
    script_reads(&record, vec![ReadStep::Fail(io::ErrorKind::BrokenPipe)]);
    let mut buffer = [0u8; 6];

    let error = transport
        .read_reply(&mut buffer, Duration::from_millis(500))
        .unwrap_err();

    match error {
        ScreenTransportError::Disconnected { port_name, source } => {
            assert_eq!(port_name, "COM7");
            assert_eq!(source.kind(), io::ErrorKind::BrokenPipe);
        }
        other => panic!("expected Disconnected, got {other:?}"),
    }
}

#[test]
fn read_reply_with_an_end_of_stream_returns_disconnected_unexpected_eof() {
    let (mut transport, record) = connected_transport();
    script_reads(&record, vec![ReadStep::EndOfStream]);
    let mut buffer = [0u8; 6];

    let error = transport
        .read_reply(&mut buffer, Duration::from_millis(500))
        .unwrap_err();

    match error {
        ScreenTransportError::Disconnected { source, .. } => {
            assert_eq!(source.kind(), io::ErrorKind::UnexpectedEof);
        }
        other => panic!("expected Disconnected, got {other:?}"),
    }
}

#[test]
fn read_reply_restores_the_write_timeout_after_success() {
    let (mut transport, record) = connected_transport();
    script_reads(&record, vec![ReadStep::Bytes(vec![1, 2, 3, 4, 5, 6])]);

    transport
        .read_reply(&mut [0u8; 6], Duration::from_millis(500))
        .unwrap();

    assert_eq!(last_timeout(&record), Some(SCREEN_WRITE_TIMEOUT));
    assert_no_timeout_below_one_millisecond(&record);
}

#[test]
fn read_reply_restores_the_write_timeout_after_timed_out() {
    let (mut transport, record) = connected_transport();
    script_reads(&record, vec![ReadStep::Bytes(vec![1, 2, 3])]);

    let result = transport.read_reply(&mut [0u8; 6], Duration::from_millis(50));

    assert!(matches!(result, Err(ScreenTransportError::TimedOut { .. })));
    assert_eq!(last_timeout(&record), Some(SCREEN_WRITE_TIMEOUT));
    assert_no_timeout_below_one_millisecond(&record);
}

#[test]
fn read_reply_restores_the_write_timeout_after_a_read_error() {
    let (mut transport, record) = connected_transport();
    script_reads(&record, vec![ReadStep::Fail(io::ErrorKind::BrokenPipe)]);

    let result = transport.read_reply(&mut [0u8; 6], Duration::from_millis(500));

    assert!(matches!(
        result,
        Err(ScreenTransportError::Disconnected { .. })
    ));
    assert_eq!(last_timeout(&record), Some(SCREEN_WRITE_TIMEOUT));
}

#[test]
fn read_reply_never_sets_a_timeout_below_one_millisecond_for_a_requested_zero() {
    let (mut transport, record) = connected_transport();

    let result = transport.read_reply(&mut [0u8; 6], Duration::ZERO);

    assert!(matches!(result, Err(ScreenTransportError::TimedOut { .. })));
    assert_eq!(last_timeout(&record), Some(SCREEN_WRITE_TIMEOUT));
    assert_no_timeout_below_one_millisecond(&record);
}

#[test]
fn read_reply_returns_disconnected_when_only_the_restore_fails() {
    let (mut transport, record) = connected_transport();
    script_reads(&record, vec![ReadStep::Bytes(vec![1, 2, 3, 4, 5, 6])]);
    record.lock().unwrap().is_restore_failing = true;

    let result = transport.read_reply(&mut [0u8; 6], Duration::from_millis(500));

    assert!(matches!(
        result,
        Err(ScreenTransportError::Disconnected { .. })
    ));
}

#[test]
fn read_reply_retries_an_interrupted_read() {
    let (mut transport, record) = connected_transport();
    script_reads(
        &record,
        vec![
            ReadStep::Fail(io::ErrorKind::Interrupted),
            ReadStep::Bytes(vec![1, 2, 3, 4, 5, 6]),
        ],
    );
    let mut buffer = [0u8; 6];

    transport
        .read_reply(&mut buffer, Duration::from_millis(500))
        .unwrap();

    assert_eq!(buffer, [1, 2, 3, 4, 5, 6]);
}

#[test]
fn read_reply_collects_a_reply_that_arrives_one_byte_at_a_time() {
    let (mut transport, record) = connected_transport();
    script_reads(
        &record,
        (1..=6).map(|byte| ReadStep::Bytes(vec![byte])).collect(),
    );
    let mut buffer = [0u8; 6];

    transport
        .read_reply(&mut buffer, Duration::from_millis(500))
        .unwrap();

    assert_eq!(buffer, [1, 2, 3, 4, 5, 6]);
    assert_eq!(last_timeout(&record), Some(SCREEN_WRITE_TIMEOUT));
}

#[test]
fn read_reply_into_an_empty_buffer_succeeds_and_restores_the_write_timeout() {
    let (mut transport, record) = connected_transport();

    transport
        .read_reply(&mut [], Duration::from_millis(500))
        .unwrap();

    assert_eq!(last_timeout(&record), Some(SCREEN_WRITE_TIMEOUT));
}

#[test]
fn write_packet_of_nothing_is_one_write_and_succeeds() {
    let (mut transport, record) = connected_transport();

    transport.write_packet(&[]).unwrap();

    assert_eq!(record.lock().unwrap().writes.len(), 1);
}

#[cfg(windows)]
struct TempFolder {
    path: std::path::PathBuf,
}

#[cfg(windows)]
impl TempFolder {
    fn create(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("{prefix}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

#[cfg(windows)]
impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[test]
fn read_reply_with_a_port_that_is_always_interrupted_ends_in_timed_out() {
    let (mut transport, record) = connected_transport();
    {
        let mut record = record.lock().unwrap();
        record.is_always_interrupted = true;
        record.read_delay = Duration::from_millis(1);
        record.max_reads = 2000;
    }

    let result = transport.read_reply(&mut [0u8; 6], Duration::from_millis(20));

    assert!(matches!(
        result,
        Err(ScreenTransportError::TimedOut { timeout, .. }) if timeout == Duration::from_millis(20)
    ));
    assert_eq!(last_timeout(&record), Some(SCREEN_WRITE_TIMEOUT));
}

#[test]
fn read_reply_with_a_huge_timeout_and_a_full_reply_succeeds() {
    let (mut transport, record) = connected_transport();
    script_reads(&record, vec![ReadStep::Bytes(vec![1, 2, 3, 4, 5, 6])]);
    let mut buffer = [0u8; 6];

    transport.read_reply(&mut buffer, Duration::MAX).unwrap();

    assert_eq!(buffer, [1, 2, 3, 4, 5, 6]);
}

#[test]
fn read_reply_reads_once_even_for_a_zero_timeout() {
    let (mut transport, record) = connected_transport();
    script_reads(&record, vec![ReadStep::Bytes(vec![1, 2, 3, 4, 5, 6])]);
    let mut buffer = [0u8; 6];

    transport.read_reply(&mut buffer, Duration::ZERO).unwrap();

    assert_eq!(buffer, [1, 2, 3, 4, 5, 6]);
    assert_no_timeout_below_one_millisecond(&record);
}

#[test]
fn read_reply_times_out_when_a_trickling_reply_outlasts_the_timeout() {
    let (mut transport, record) = connected_transport();
    {
        let mut record = record.lock().unwrap();
        record.read_delay = Duration::from_millis(5);
        record.max_reads = 2000;
        record.read_script = (0..100).map(|_| ReadStep::Bytes(vec![7])).collect();
    }
    let mut buffer = [0u8; 100];

    let result = transport.read_reply(&mut buffer, Duration::from_millis(30));

    assert!(matches!(result, Err(ScreenTransportError::TimedOut { .. })));
    assert!(record.lock().unwrap().read_count < 100);
    assert_eq!(last_timeout(&record), Some(SCREEN_WRITE_TIMEOUT));
}

#[test]
fn find_screen_ports_keeps_only_com_names() {
    let names = [
        "\\\\.\\PhysicalDrive0",
        "COM",
        "COM9\n",
        "COM9:x",
        "LPT1",
        "",
        "COM 9",
        "COM\u{663}",
        "COM9",
        "COM10",
        "com3",
    ];
    let ports: Vec<_> = names.iter().map(|name| screen_port(name)).collect();

    assert_eq!(find_screen_ports(&ports), ["COM9", "com3", "COM10"]);
}

#[test]
fn is_access_denied_ignores_whitespace_around_either_text() {
    let (kind, description) = access_denied_error();

    assert!(is_access_denied(&serialport::Error::new(
        kind,
        format!("  {description}\r\n")
    )));
}
