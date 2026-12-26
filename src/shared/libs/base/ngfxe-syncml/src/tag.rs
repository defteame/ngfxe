// SPDX-License-Identifier: MPL-2.0

//! SyncML's tags in WBXML: the code page and the token of each (Representation Protocol 1.1 and Meta Information 1.1,
//! page 0 and 1 of a SyncML message; Device Information 1.1, page 0 of its own document) \[D\].

/// A tag: its code page and its token.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Tag(pub u8, pub u8);

/// SyncML 1.1's public identifier, as a number.
pub const SYNCML_11: u32 = 0x0FD3;
/// Device Information 1.1's.
pub const DEVINF_11: u32 = 0x0FD4;
/// SyncML 1.1's public identifier in words, which a phone may write into the string table instead.
pub const SYNCML_11_WORDS: &str = "-//SYNCML//DTD SyncML 1.1//EN";

macro_rules! tags {
    ($($(#[$doc:meta])* $name:ident = $page:literal $token:literal;)*) => {
        $($(#[$doc])* pub const $name: Tag = Tag($page, $token);)*
    };
}

tags! {
    /// `Add`.
    ADD = 0 0x05;
    /// `Alert`.
    ALERT = 0 0x06;
    /// `Atomic`.
    ATOMIC = 0 0x08;
    /// `Cmd`.
    CMD = 0 0x0A;
    /// `CmdID`.
    CMD_ID = 0 0x0B;
    /// `CmdRef`.
    CMD_REF = 0 0x0C;
    /// `Copy`.
    COPY = 0 0x0D;
    /// `Cred`.
    CRED = 0 0x0E;
    /// `Data`.
    DATA = 0 0x0F;
    /// `Delete`.
    DELETE = 0 0x10;
    /// `Final`.
    FINAL = 0 0x12;
    /// `Get`.
    GET = 0 0x13;
    /// `Item`.
    ITEM = 0 0x14;
    /// `LocName`.
    LOC_NAME = 0 0x16;
    /// `LocURI`.
    LOC_URI = 0 0x17;
    /// `Map`.
    MAP = 0 0x18;
    /// `MapItem`.
    MAP_ITEM = 0 0x19;
    /// `Meta`.
    META = 0 0x1A;
    /// `MsgID`.
    MSG_ID = 0 0x1B;
    /// `MsgRef`.
    MSG_REF = 0 0x1C;
    /// `NoResp`.
    NO_RESP = 0 0x1D;
    /// `Put`.
    PUT = 0 0x1F;
    /// `Replace`.
    REPLACE = 0 0x20;
    /// `Results`.
    RESULTS = 0 0x22;
    /// `Sequence`.
    SEQUENCE = 0 0x24;
    /// `SessionID`.
    SESSION_ID = 0 0x25;
    /// `Source`.
    SOURCE = 0 0x27;
    /// `SourceRef`.
    SOURCE_REF = 0 0x28;
    /// `Status`.
    STATUS = 0 0x29;
    /// `Sync`.
    SYNC = 0 0x2A;
    /// `SyncBody`.
    SYNC_BODY = 0 0x2B;
    /// `SyncHdr`.
    SYNC_HDR = 0 0x2C;
    /// `SyncML`.
    SYNC_ML = 0 0x2D;
    /// `Target`.
    TARGET = 0 0x2E;
    /// `TargetRef`.
    TARGET_REF = 0 0x2F;
    /// `VerDTD`.
    VER_DTD = 0 0x31;
    /// `VerProto`.
    VER_PROTO = 0 0x32;
    /// `NumberOfChanges`.
    NUMBER_OF_CHANGES = 0 0x33;
    /// `MoreData`.
    MORE_DATA = 0 0x34;

    /// `Anchor`.
    ANCHOR = 1 0x05;
    /// `Format`.
    FORMAT = 1 0x07;
    /// `FreeID`.
    FREE_ID = 1 0x08;
    /// `Last`.
    LAST = 1 0x0A;
    /// `MaxMsgSize`.
    MAX_MSG_SIZE = 1 0x0C;
    /// `Mem`.
    MEM = 1 0x0D;
    /// `Next`.
    NEXT = 1 0x0F;
    /// `Size`.
    SIZE = 1 0x12;
    /// `Type`.
    TYPE = 1 0x13;
}

/// Device Information's tags, page 0 of its own document.
pub mod devinf {
    use super::Tag;

    tags! {
        /// `CTType`.
        CT_TYPE = 0 0x06;
        /// `DataStore`.
        DATA_STORE = 0 0x07;
        /// `DevID`.
        DEV_ID = 0 0x09;
        /// `DevInf`.
        DEV_INF = 0 0x0A;
        /// `DevTyp`.
        DEV_TYP = 0 0x0B;
        /// `DisplayName`.
        DISPLAY_NAME = 0 0x0C;
        /// `Man`.
        MAN = 0 0x11;
        /// `Mod`.
        MOD = 0 0x15;
        /// `Rx-Pref`.
        RX_PREF = 0 0x1A;
        /// `SourceRef`.
        SOURCE_REF = 0 0x1D;
        /// `SyncCap`.
        SYNC_CAP = 0 0x1F;
        /// `SyncType`.
        SYNC_TYPE = 0 0x20;
        /// `Tx-Pref`.
        TX_PREF = 0 0x22;
        /// `VerCT`.
        VER_CT = 0 0x24;
        /// `VerDTD`.
        VER_DTD = 0 0x25;
        /// `SupportNumberOfChanges`.
        SUPPORT_NUMBER_OF_CHANGES = 0 0x29;
    }
}
