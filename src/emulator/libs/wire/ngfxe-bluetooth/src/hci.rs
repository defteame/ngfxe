// SPDX-License-Identifier: MPL-2.0

//! The host controller interface's numbers \[C:doc: the Bluetooth Core Specification 1.1, part H:1; the packet types
//! are part H:4's, the UART transport\].

/// The packet types, the first byte of each packet on the UART transport.
pub mod kind {
    /// A command, from the host.
    pub const COMMAND: u8 = 1;
    /// ACL data, both ways.
    pub const ACL: u8 = 2;
    /// SCO data, both ways.
    pub const SCO: u8 = 3;
    /// An event, from the controller.
    pub const EVENT: u8 = 4;
}

/// The commands: OCF, with OGF in the top six bits.
pub mod op {
    /// Inquiry.
    pub const INQUIRY: u16 = 0x0401;
    /// Inquiry Cancel.
    pub const INQUIRY_CANCEL: u16 = 0x0402;
    /// Periodic Inquiry Mode.
    pub const PERIODIC_INQUIRY: u16 = 0x0403;
    /// Exit Periodic Inquiry Mode.
    pub const EXIT_PERIODIC_INQUIRY: u16 = 0x0404;
    /// Create Connection.
    pub const CREATE_CONNECTION: u16 = 0x0405;
    /// Disconnect.
    pub const DISCONNECT: u16 = 0x0406;
    /// Add SCO Connection.
    pub const ADD_SCO: u16 = 0x0407;
    /// Accept Connection Request.
    pub const ACCEPT_CONNECTION: u16 = 0x0409;
    /// Reject Connection Request.
    pub const REJECT_CONNECTION: u16 = 0x040A;
    /// Link Key Request Reply.
    pub const LINK_KEY_REPLY: u16 = 0x040B;
    /// Link Key Request Negative Reply.
    pub const LINK_KEY_NEGATIVE: u16 = 0x040C;
    /// PIN Code Request Reply.
    pub const PIN_REPLY: u16 = 0x040D;
    /// PIN Code Request Negative Reply.
    pub const PIN_NEGATIVE: u16 = 0x040E;
    /// Change Connection Packet Type.
    pub const CHANGE_PACKET_TYPE: u16 = 0x040F;
    /// Authentication Requested.
    pub const AUTHENTICATE: u16 = 0x0411;
    /// Set Connection Encryption.
    pub const ENCRYPT: u16 = 0x0413;
    /// Change Connection Link Key.
    pub const CHANGE_LINK_KEY: u16 = 0x0415;
    /// Remote Name Request.
    pub const REMOTE_NAME: u16 = 0x0419;
    /// Read Remote Supported Features.
    pub const REMOTE_FEATURES: u16 = 0x041B;
    /// Read Remote Version Information.
    pub const REMOTE_VERSION: u16 = 0x041D;
    /// Read Clock Offset.
    pub const CLOCK_OFFSET: u16 = 0x041F;

    /// Hold Mode.
    pub const HOLD: u16 = 0x0801;
    /// Sniff Mode.
    pub const SNIFF: u16 = 0x0803;
    /// Exit Sniff Mode.
    pub const EXIT_SNIFF: u16 = 0x0804;
    /// Park Mode.
    pub const PARK: u16 = 0x0805;
    /// Exit Park Mode.
    pub const EXIT_PARK: u16 = 0x0806;
    /// QoS Setup.
    pub const QOS_SETUP: u16 = 0x0807;
    /// Role Discovery.
    pub const ROLE_DISCOVERY: u16 = 0x0809;
    /// Switch Role.
    pub const SWITCH_ROLE: u16 = 0x080B;
    /// Read Link Policy Settings.
    pub const READ_LINK_POLICY: u16 = 0x080C;
    /// Write Link Policy Settings.
    pub const WRITE_LINK_POLICY: u16 = 0x080D;

    /// Set Event Mask.
    pub const SET_EVENT_MASK: u16 = 0x0C01;
    /// Reset.
    pub const RESET: u16 = 0x0C03;
    /// Set Event Filter.
    pub const SET_EVENT_FILTER: u16 = 0x0C05;
    /// Flush.
    pub const FLUSH: u16 = 0x0C08;
    /// Read PIN Type.
    pub const READ_PIN_TYPE: u16 = 0x0C09;
    /// Read Stored Link Key.
    pub const READ_STORED_KEY: u16 = 0x0C0D;
    /// Write Stored Link Key.
    pub const WRITE_STORED_KEY: u16 = 0x0C11;
    /// Delete Stored Link Key.
    pub const DELETE_STORED_KEY: u16 = 0x0C12;
    /// Change Local Name.
    pub const WRITE_LOCAL_NAME: u16 = 0x0C13;
    /// Read Local Name.
    pub const READ_LOCAL_NAME: u16 = 0x0C14;
    /// Read Connection Accept Timeout.
    pub const READ_ACCEPT_TIMEOUT: u16 = 0x0C15;
    /// Write Connection Accept Timeout.
    pub const WRITE_ACCEPT_TIMEOUT: u16 = 0x0C16;
    /// Read Page Timeout.
    pub const READ_PAGE_TIMEOUT: u16 = 0x0C17;
    /// Write Page Timeout.
    pub const WRITE_PAGE_TIMEOUT: u16 = 0x0C18;
    /// Read Scan Enable.
    pub const READ_SCAN_ENABLE: u16 = 0x0C19;
    /// Write Scan Enable.
    pub const WRITE_SCAN_ENABLE: u16 = 0x0C1A;
    /// Read Page Scan Activity.
    pub const READ_PAGE_SCAN_ACTIVITY: u16 = 0x0C1B;
    /// Read Inquiry Scan Activity.
    pub const READ_INQUIRY_SCAN_ACTIVITY: u16 = 0x0C1D;
    /// Read Authentication Enable.
    pub const READ_AUTHENTICATION: u16 = 0x0C1F;
    /// Read Encryption Mode.
    pub const READ_ENCRYPTION_MODE: u16 = 0x0C21;
    /// Read Class of Device.
    pub const READ_CLASS_OF_DEVICE: u16 = 0x0C23;
    /// Write Class of Device.
    pub const WRITE_CLASS_OF_DEVICE: u16 = 0x0C24;
    /// Read Voice Setting.
    pub const READ_VOICE_SETTING: u16 = 0x0C25;
    /// Read Automatic Flush Timeout.
    pub const READ_FLUSH_TIMEOUT: u16 = 0x0C27;
    /// Write Automatic Flush Timeout.
    pub const WRITE_FLUSH_TIMEOUT: u16 = 0x0C28;
    /// Read Num Broadcast Retransmissions.
    pub const READ_BROADCASTS: u16 = 0x0C29;
    /// Read Hold Mode Activity.
    pub const READ_HOLD_ACTIVITY: u16 = 0x0C2B;
    /// Read Transmit Power Level.
    pub const READ_TRANSMIT_POWER: u16 = 0x0C2D;
    /// Read SCO Flow Control Enable.
    pub const READ_SCO_FLOW: u16 = 0x0C2E;
    /// Set Host Controller To Host Flow Control.
    pub const HOST_FLOW_CONTROL: u16 = 0x0C31;
    /// Host Buffer Size.
    pub const HOST_BUFFER_SIZE: u16 = 0x0C33;
    /// Host Number Of Completed Packets: the one command no event answers.
    pub const HOST_COMPLETED: u16 = 0x0C35;
    /// Read Link Supervision Timeout.
    pub const READ_SUPERVISION: u16 = 0x0C36;
    /// Write Link Supervision Timeout.
    pub const WRITE_SUPERVISION: u16 = 0x0C37;
    /// Read Number Of Supported IAC.
    pub const READ_IAC_COUNT: u16 = 0x0C38;
    /// Read Current IAC LAP.
    pub const READ_CURRENT_IAC_LAP: u16 = 0x0C39;
    /// Write Current IAC LAP.
    pub const WRITE_CURRENT_IAC_LAP: u16 = 0x0C3A;
    /// Read Page Scan Period Mode.
    pub const READ_PAGE_SCAN_PERIOD: u16 = 0x0C3B;
    /// Read Page Scan Mode.
    pub const READ_PAGE_SCAN_MODE: u16 = 0x0C3D;

    /// Read Local Version Information.
    pub const READ_LOCAL_VERSION: u16 = 0x1001;
    /// Read Local Supported Features.
    pub const READ_LOCAL_FEATURES: u16 = 0x1003;
    /// Read Buffer Size.
    pub const READ_BUFFER_SIZE: u16 = 0x1005;
    /// Read Country Code.
    pub const READ_COUNTRY_CODE: u16 = 0x1007;
    /// Read BD_ADDR.
    pub const READ_BD_ADDR: u16 = 0x1009;

    /// Read Failed Contact Counter.
    pub const READ_FAILED_CONTACTS: u16 = 0x1401;
    /// Reset Failed Contact Counter.
    pub const RESET_FAILED_CONTACTS: u16 = 0x1402;
    /// Get Link Quality.
    pub const LINK_QUALITY: u16 = 0x1403;
    /// Read RSSI.
    pub const READ_RSSI: u16 = 0x1405;

    /// The vendor's commands (OGF 63).
    pub const VENDOR: u16 = 0xFC00;
}

/// The events.
pub mod event {
    /// Inquiry Complete.
    pub const INQUIRY_COMPLETE: u8 = 0x01;
    /// Inquiry Result.
    pub const INQUIRY_RESULT: u8 = 0x02;
    /// Connection Complete.
    pub const CONNECTION_COMPLETE: u8 = 0x03;
    /// Connection Request.
    pub const CONNECTION_REQUEST: u8 = 0x04;
    /// Disconnection Complete.
    pub const DISCONNECTION_COMPLETE: u8 = 0x05;
    /// Authentication Complete.
    pub const AUTHENTICATION_COMPLETE: u8 = 0x06;
    /// Remote Name Request Complete.
    pub const REMOTE_NAME_COMPLETE: u8 = 0x07;
    /// Encryption Change.
    pub const ENCRYPTION_CHANGE: u8 = 0x08;
    /// Change Connection Link Key Complete.
    pub const LINK_KEY_CHANGED: u8 = 0x09;
    /// Read Remote Supported Features Complete.
    pub const REMOTE_FEATURES_COMPLETE: u8 = 0x0B;
    /// Read Remote Version Information Complete.
    pub const REMOTE_VERSION_COMPLETE: u8 = 0x0C;
    /// QoS Setup Complete.
    pub const QOS_COMPLETE: u8 = 0x0D;
    /// Command Complete.
    pub const COMMAND_COMPLETE: u8 = 0x0E;
    /// Command Status.
    pub const COMMAND_STATUS: u8 = 0x0F;
    /// Role Change.
    pub const ROLE_CHANGE: u8 = 0x12;
    /// Number Of Completed Packets.
    pub const COMPLETED_PACKETS: u8 = 0x13;
    /// Mode Change.
    pub const MODE_CHANGE: u8 = 0x14;
    /// PIN Code Request.
    pub const PIN_REQUEST: u8 = 0x16;
    /// Link Key Request.
    pub const LINK_KEY_REQUEST: u8 = 0x17;
    /// Link Key Notification.
    pub const LINK_KEY_NOTIFICATION: u8 = 0x18;
    /// Read Clock Offset Complete.
    pub const CLOCK_OFFSET_COMPLETE: u8 = 0x1C;
    /// Connection Packet Type Changed.
    pub const PACKET_TYPE_CHANGED: u8 = 0x1D;
}

/// The error codes, a status or a reason.
pub mod error {
    /// Success.
    pub const NONE: u8 = 0x00;
    /// Unknown HCI Command.
    pub const UNKNOWN_COMMAND: u8 = 0x01;
    /// No Connection.
    pub const NO_CONNECTION: u8 = 0x02;
    /// Page Timeout.
    pub const PAGE_TIMEOUT: u8 = 0x04;
    /// Authentication Failure.
    pub const AUTHENTICATION: u8 = 0x05;
    /// Key Missing.
    pub const KEY_MISSING: u8 = 0x06;
    /// Connection Timeout.
    pub const CONNECTION_TIMEOUT: u8 = 0x08;
    /// Max Number Of Connections.
    pub const MAX_CONNECTIONS: u8 = 0x09;
    /// Max Number Of SCO Connections To A Device.
    pub const MAX_VOICE: u8 = 0x0A;
    /// ACL Connection Already Exists.
    pub const CONNECTION_EXISTS: u8 = 0x0B;
    /// Command Disallowed.
    pub const DISALLOWED: u8 = 0x0C;
    /// Host Rejected due to limited resources.
    pub const LIMITED_RESOURCES: u8 = 0x0D;
    /// Host Timeout.
    pub const HOST_TIMEOUT: u8 = 0x10;
    /// Unsupported Feature or Parameter Value.
    pub const UNSUPPORTED: u8 = 0x11;
    /// Invalid HCI Command Parameters.
    pub const INVALID_PARAMETERS: u8 = 0x12;
    /// Other End Terminated Connection: User Ended Connection.
    pub const USER_ENDED: u8 = 0x13;
    /// Other End Terminated Connection: About to Power Off.
    pub const POWER_OFF: u8 = 0x15;
    /// Connection Terminated by Local Host.
    pub const LOCAL_ENDED: u8 = 0x16;
    /// Pairing Not Allowed.
    pub const PAIRING_NOT_ALLOWED: u8 = 0x18;
    /// LMP Response Timeout.
    pub const ANSWER_TIMEOUT: u8 = 0x22;
}

/// The bytes of a Local Name, NUL-padded.
pub const NAME_LEN: usize = 248;
/// An inquiry's length unit: 1.28 s.
pub const INQUIRY_UNIT_US: u64 = 1_280_000;
/// The unit of the timeouts: a slot, 0.625 ms.
pub const SLOT_US: u64 = 625;
/// Write Scan Enable's bit: found by a search.
pub const SCAN_INQUIRY: u8 = 1;
/// Write Scan Enable's bit: can be connected to.
pub const SCAN_PAGE: u8 = 2;
/// The Packet Boundary flag of ACL data: the first part of an L2CAP packet.
pub const FIRST: u8 = 2;
/// The Packet Boundary flag of ACL data: a later part.
pub const LATER: u8 = 1;
