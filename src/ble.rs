//! Read the standard Battery Service on an already connected BLE peripheral.
//! Never scan, pair, subscribe, or assume that the first of multiple batteries
//! represents the entire device.
use crate::battery::Level;
use std::time::{Duration, Instant};
use windows::{
    core::{RuntimeType, GUID},
    Devices::Bluetooth::{
        BluetoothCacheMode, BluetoothConnectionStatus, BluetoothLEDevice,
        GenericAttributeProfile::GattCommunicationStatus,
    },
    Storage::Streams::DataReader,
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};
use windows_future::{AsyncStatus, IAsyncOperation};

pub fn address(id: &str) -> Option<u64> {
    let addr = id.strip_prefix("bthle\\dev_")?.split('\\').next()?;
    if addr.len() != 12 || !addr.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(addr, 16).ok().filter(|n| *n != 0)
}

fn wait<T: RuntimeType + 'static>(op: IAsyncOperation<T>, end: Instant) -> Option<T> {
    while op.Status().ok()? == AsyncStatus::Started {
        if Instant::now() >= end {
            let _ = op.Cancel();
            return None;
        }
        std::thread::sleep(Duration::from_millis(12));
    }
    op.GetResults().ok()
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

fn level(len: u32, byte: u8) -> Option<Level> {
    (len == 1 && byte <= 100).then_some(Level::Percent(byte))
}
pub fn read(addr: u64) -> Option<Level> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED).ok()? };
    let _apartment = Apartment;
    let end = Instant::now() + Duration::from_millis(1600);
    let device = wait(
        BluetoothLEDevice::FromBluetoothAddressAsync(addr).ok()?,
        end,
    )?;
    if device.ConnectionStatus().ok()? != BluetoothConnectionStatus::Connected {
        return None;
    }
    let bas = GUID::from_u128(0x0000180f_0000_1000_8000_00805f9b34fb);
    let battery = GUID::from_u128(0x00002a19_0000_1000_8000_00805f9b34fb);
    let result = wait(device.GetGattServicesForUuidAsync(bas).ok()?, end)?;
    if result.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let services = result.Services().ok()?;
    if services.Size().ok()? != 1 {
        return None;
    }
    let service = services.GetAt(0).ok()?;
    let result = wait(service.GetCharacteristicsForUuidAsync(battery).ok()?, end)?;
    if result.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let chars = result.Characteristics().ok()?;
    if chars.Size().ok()? != 1 {
        return None;
    }
    let characteristic = chars.GetAt(0).ok()?;
    let data = wait(
        characteristic
            .ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached)
            .ok()?,
        end,
    )?;
    if data.Status().ok()? != GattCommunicationStatus::Success
        || device.ConnectionStatus().ok()? != BluetoothConnectionStatus::Connected
    {
        return None;
    }
    let buf = data.Value().ok()?;
    level(
        buf.Length().ok()?,
        DataReader::FromBuffer(&buf).ok()?.ReadByte().ok()?,
    )
}

#[test]
fn only_exact_ble_ids_and_single_percentage_bytes() {
    assert_eq!(
        address(r"bthle\dev_123456abcdef\7&test"),
        Some(0x123456abcdef)
    );
    assert_eq!(address(r"bthenum\dev_123456abcdef\7&test"), None);
    assert_eq!(address(r"bthle\dev_123456abcdef00"), None);
    assert_eq!(level(1, 0), Some(Level::Percent(0)));
    assert_eq!(level(1, 100), Some(Level::Percent(100)));
    assert_eq!(level(1, 255), None);
    assert_eq!(level(2, 70), None);
}
