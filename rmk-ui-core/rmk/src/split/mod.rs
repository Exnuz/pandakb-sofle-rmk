use postcard::experimental::max_size::MaxSize;
use rmk_types::connection::ConnectionStatus;
use serde::{Deserialize, Serialize};
#[cfg(feature = "dfu_split")]
use serde::{Deserializer, Serializer};

#[cfg(feature = "_ble")]
use crate::event::BatteryStatusEvent;
use crate::event::{KeyboardEvent, PointingEvent};

#[cfg(feature = "_ble")]
pub mod ble;
pub mod central;
/// Common abstraction layer of split driver
pub(crate) mod driver;
#[cfg(feature = "_ble")]
pub mod hybrid;
#[cfg(feature = "_ble")]
mod hybrid_model;
pub(crate) mod panda_sync;
pub mod peripheral;
#[cfg(feature = "rp2040")]
pub mod rp;
#[cfg(not(feature = "_ble"))]
pub mod serial;

/// Maximum size of a split message
pub const SPLIT_MESSAGE_MAX_SIZE: usize = SplitMessage::POSTCARD_MAX_SIZE + 4;
// The production BLE extension must fit the established 32-byte GATT value.
#[cfg(not(feature = "dfu_split"))]
const _: () = core::assert!(SplitMessage::POSTCARD_MAX_SIZE <= 32);

/// The rectangular region of the central's keymap covered by one split
/// peripheral: its matrix size, and where it sits.
#[derive(Debug, Clone, Copy)]
pub struct PeripheralMatrixConfig {
    pub rows: u8,
    pub cols: u8,
    pub row_offset: u8,
    pub col_offset: u8,
}

/// Message used from central & peripheral communication
#[repr(u8)]
#[derive(Serialize, Deserialize, Debug, Clone, Copy, MaxSize)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub(crate) enum SplitMessage {
    /// Keyboard event, from peripheral to central
    Key(KeyboardEvent),
    /// Pointing device event, from peripheral to central
    Pointing(PointingEvent),
    /// Led state, on/off, from central to peripheral
    LedState(bool),
    /// `ConnectionStatus` snapshot of the central.
    /// Synced central → peripheral on every change.
    ConnectionStatus(ConnectionStatus),
    /// BLE Address, used in syncing address between central and peripheral
    Address([u8; 6]),
    /// Clear the saved peer info
    ClearPeer,
    /// Lock state led indicator from central to peripheral
    KeyboardIndicator(u8),
    /// Layer number from central to peripheral
    Layer(u8),
    /// WPM from central to peripheral
    #[cfg(feature = "display")]
    Wpm(u16),
    /// Modifier state from central to peripheral
    #[cfg(feature = "display")]
    Modifier(u8),
    /// Sleep state from central to peripheral.
    SleepState(bool),
    /// Battery status, from peripheral to central
    #[cfg(feature = "_ble")]
    BatteryStatus(BatteryStatusEvent),

    /// Shared lighting settings, central to peripheral. UI halves must be updated together.
    PandaUiSettings {
        mode: u8,
        brightness: u8,
        layer: u8,
        mods: u8,
        leds: u8,
        wpm: u16,
        hue: u8,
        sat: u8,
        speed: u8,
    },
    PandaKeyColors(u8, [u8; 27]),

    // -----------------------------------------------------------------------
    // dfu_split — firmware update over split link
    // -----------------------------------------------------------------------
    /// Central → Peripheral: query the hash of the ACTIVE slot firmware.
    #[cfg(feature = "dfu_split")]
    FirmwareHashQuery,
    /// Peripheral → Central: respond with the CRC32 of the ACTIVE slot firmware.
    #[cfg(feature = "dfu_split")]
    FirmwareHashResponse(u32),
    /// Central → Peripheral: a chunk of the new firmware at a given offset.
    #[cfg(feature = "dfu_split")]
    FirmwareChunk {
        offset: u32,
        len: u16,
        data: FirmwareChunkData,
    },
    /// Peripheral → Central: acknowledge that `offset` bytes have been written,
    /// together with the CRC-32 of **this single chunk**.
    #[cfg(feature = "dfu_split")]
    FirmwareChunkAck {
        offset: u32,
        crc: u32,
    },
    /// Central → Peripheral: all chunks sent, peripheral should compute DFU CRC.
    #[cfg(feature = "dfu_split")]
    FirmwareUpdateComplete,
    /// Peripheral → Central: CRC-32 of the full DFU partition.
    #[cfg(feature = "dfu_split")]
    FirmwareCrcReport(u32),
    /// Central → Peripheral: end-to-end CRC matches, safe to reset.
    #[cfg(feature = "dfu_split")]
    FirmwareCrcOk,
    /// Central → Peripheral: end-to-end CRC mismatch, do NOT reset.
    #[cfg(feature = "dfu_split")]
    FirmwareCrcFail,
    /// Peripheral → Central: confirm mark_updated succeeded, about to reset.
    #[cfg(feature = "dfu_split")]
    FirmwareUpdateConfirm,

    // Panda RC8.8 extension. Append only: existing enum tags remain unchanged.
    PandaHello {
        version: u16,
        capabilities: u8,
    },
    PandaSystemSettings {
        clock: u32,
        activity: u32,
        power: u8,
        timeout: u8,
        menu_timeout: u8,
        contrast: u8,
        flags: u8,
        animation: u8,
    },
    PandaPalettePart {
        generation: u16,
        part: u8,
        data: [u8; 27],
    },
    PandaPaletteAck {
        generation: u16,
        checksum: u32,
    },
    PandaTestState {
        count: u8,
        row: u8,
        col: u8,
        encoder: u8,
    },
    PandaLightingSettings {
        zone: u8,
        flags: u8,
    },
    PandaStatsCore {
        epoch: u16,
        total: u32,
        session: u32,
        active_secs: u32,
        lifetime_secs: u32,
        best: u16,
        achievements: u16,
        page: u8,
    },
    PandaStatsLive {
        epoch: u16,
        physical: u32,
        session_physical: u32,
        award: u8,
        award_value: u32,
        award_ms: u16,
    },
    /// A bounded reconnect-only tap; negotiated and gated by the central.
    PandaWakeTap {
        id: u8,
    },
    PandaStatsExtra {
        epoch: u16,
        left_keys: u32,
        right_keys: u32,
        combo: u32,
        combo_best: u32,
        session_best: u16,
    },
    PandaResyncHold {
        id: u8,
    },
    PandaStatsFingers {
        epoch: u16,
        part: u8,
        counts: [u32; 5],
    },
    PandaRightPreferences {
        flags: u16,
    },
    // Appended for wire compatibility with preceding builds. Each notification
    // represents an entire 30-bit matrix plus its wrapping edge sequence.
    PandaHybridStart {
        cookie: u16,
        frame: [u8; 6],
    },
    PandaHybridFrame([u8; 6]),
    LinkConfig {
        data: [u8; 12],
        route: u8,
    },
    LinkReport([u8; 8]),
    LinkHistory {
        part: u8,
        epoch: u16,
        samples: [u8; 15],
        average: u16,
        period: u8,
    },
    // Unlike RC9.14 the two upper mask bits encode encoder transitions.
    LinkStart {
        cookie: u16,
        frame: [u8; 6],
    },
    LinkFrame {
        frame: [u8; 6],
        history: [u8; 3],
    },
    // RC9.26 is negotiated by version, preserving all preceding enum tags.
    LinkFrame8 {
        frame: [u8; 6],
        history: [u8; 8],
    },
    // RC9.31 wire-only control barrier. Never sent to a legacy RIGHT.
    WireOpen(u32),
    WireReady(u32),
    Live49([u8; 26]),
    LivePrefs(u16, u32),
    LivePing(u32),
    LiveAck(u32),
    Ui53([u8; 10], u32, u32),
    UiAck53(u32, u8, u16),
    Ripple53([u8; 24]),
    LinkTimed53 { frame: [u8; 6], history: [u8; 8] },
    WireDrops57(u32, u32),
}

// -----------------------------------------------------------------------
// FirmwareChunkData — buffer for dfu_split firmware transfer
// -----------------------------------------------------------------------

/// Fixed-size buffer for firmware chunk transfer over the split link.
///
/// Postcard's COBS encoding stores this as `&[u8]` (varint length prefix
/// + bytes) rather than a fixed `[u8; 256]` — necessary because serde
/// does not implement `Deserialize` for arrays larger than 32 elements.
#[cfg(feature = "dfu_split")]
#[derive(Debug, Clone, Copy)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct FirmwareChunkData(pub [u8; 256]);

#[cfg(feature = "dfu_split")]
impl Serialize for FirmwareChunkData {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.as_slice().serialize(serializer)
    }
}

#[cfg(feature = "dfu_split")]
impl<'de> Deserialize<'de> for FirmwareChunkData {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let buf: &[u8] = Deserialize::deserialize(deserializer)?;
        if buf.len() > 256 {
            return Err(D::Error::custom("firmware chunk exceeds 256 bytes"));
        }
        let mut data = [0u8; 256];
        data[..buf.len()].copy_from_slice(buf);
        Ok(FirmwareChunkData(data))
    }
}

#[cfg(feature = "dfu_split")]
impl MaxSize for FirmwareChunkData {
    const POSTCARD_MAX_SIZE: usize = 258;
}
