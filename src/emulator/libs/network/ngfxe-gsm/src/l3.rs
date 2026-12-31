// SPDX-License-Identifier: MPL-2.0

//! Layer-3 protocol discriminators and message types (3GPP TS 24.007, 24.008, 44.018). In MM and CC messages from the
//! mobile, bits 7..8 of the message type carry the send sequence number N(SD) (24.007 s11.2.3.2.3); the procedures
//! mask it off.

/// Call control (24.007 s11.2.3.1.1).
pub const PD_CC: u8 = 0x03;
/// Mobility management.
pub const PD_MM: u8 = 0x05;
/// Radio resource management.
pub const PD_RR: u8 = 0x06;
/// GPRS mobility management.
pub const PD_GMM: u8 = 0x08;
/// Short messages (24.011).
pub const PD_SMS: u8 = 0x09;
/// GPRS session management (24.007 table 11.2; messages in [`crate::sm`]).
pub const PD_SM: u8 = 0x0A;
/// Supplementary services that need no call (24.080; components in [`crate::ss`]).
pub const PD_SS: u8 = 0x0B;

/// MM message types (24.008 table 10.2).
pub mod mm {
    /// IMSI DETACH INDICATION.
    pub const IMSI_DETACH_IND: u8 = 0x01;
    /// LOCATION UPDATING ACCEPT.
    pub const LU_ACCEPT: u8 = 0x02;
    /// LOCATION UPDATING REQUEST.
    pub const LU_REQUEST: u8 = 0x08;
    /// Its type, in the low two bits of its third octet: periodic updating (24.008 10.5.3.5).
    pub const LU_PERIODIC: u8 = 0x1;
    /// AUTHENTICATION REJECT.
    pub const AUTH_REJECT: u8 = 0x11;
    /// AUTHENTICATION REQUEST.
    pub const AUTH_REQ: u8 = 0x12;
    /// AUTHENTICATION RESPONSE.
    pub const AUTH_RESP: u8 = 0x14;
    /// TMSI REALLOCATION COMPLETE.
    pub const TMSI_REALLOC_CMPL: u8 = 0x1B;
    /// CM SERVICE ACCEPT.
    pub const CM_SERV_ACCEPT: u8 = 0x21;
    /// CM SERVICE REJECT.
    pub const CM_SERV_REJECT: u8 = 0x22;
    /// CM SERVICE ABORT.
    pub const CM_SERV_ABORT: u8 = 0x23;
    /// CM SERVICE REQUEST.
    pub const CM_SERV_REQ: u8 = 0x24;
    /// MM INFORMATION.
    pub const INFORMATION: u8 = 0x32;

    /// CM service type: mobile originating call (24.008 10.5.3.3).
    pub const CM_SERV_CALL: u8 = 0x1;
    /// CM service type: emergency call.
    pub const CM_SERV_EMERGENCY: u8 = 0x2;
    /// CM service type: short message service.
    pub const CM_SERV_SMS: u8 = 0x4;
    /// CM service type: supplementary service activation.
    pub const CM_SERV_SS: u8 = 0x8;
}

/// RR message types (44.018 table 10.1).
pub mod rr {
    /// CHANNEL RELEASE.
    pub const CHANNEL_RELEASE: u8 = 0x0D;
    /// CLASSMARK CHANGE.
    pub const CLASSMARK_CHANGE: u8 = 0x16;
    /// PAGING RESPONSE.
    pub const PAGING_RESPONSE: u8 = 0x27;
    /// ASSIGNMENT COMMAND.
    pub const ASSIGNMENT_COMMAND: u8 = 0x2E;
    /// ASSIGNMENT COMPLETE.
    pub const ASSIGNMENT_COMPLETE: u8 = 0x29;
    /// ASSIGNMENT FAILURE.
    pub const ASSIGNMENT_FAILURE: u8 = 0x2F;
    /// IMMEDIATE ASSIGNMENT.
    pub const IMMEDIATE_ASSIGNMENT: u8 = 0x3F;
    /// PAGING REQUEST TYPE 1.
    pub const PAGING_REQUEST_1: u8 = 0x21;
}

/// CC message types (24.008 table 10.3).
pub mod cc {
    /// ALERTING.
    pub const ALERTING: u8 = 0x01;
    /// CALL PROCEEDING.
    pub const CALL_PROCEEDING: u8 = 0x02;
    /// SETUP.
    pub const SETUP: u8 = 0x05;
    /// CONNECT.
    pub const CONNECT: u8 = 0x07;
    /// CALL CONFIRMED.
    pub const CALL_CONFIRMED: u8 = 0x08;
    /// EMERGENCY SETUP.
    pub const EMERGENCY_SETUP: u8 = 0x0E;
    /// CONNECT ACKNOWLEDGE.
    pub const CONNECT_ACK: u8 = 0x0F;
    /// HOLD.
    pub const HOLD: u8 = 0x18;
    /// HOLD ACKNOWLEDGE.
    pub const HOLD_ACK: u8 = 0x19;
    /// HOLD REJECT.
    pub const HOLD_REJECT: u8 = 0x1A;
    /// RETRIEVE.
    pub const RETRIEVE: u8 = 0x1C;
    /// RETRIEVE ACKNOWLEDGE.
    pub const RETRIEVE_ACK: u8 = 0x1D;
    /// RETRIEVE REJECT.
    pub const RETRIEVE_REJECT: u8 = 0x1E;
    /// DISCONNECT.
    pub const DISCONNECT: u8 = 0x25;
    /// RELEASE COMPLETE.
    pub const RELEASE_COMPLETE: u8 = 0x2A;
    /// RELEASE.
    pub const RELEASE: u8 = 0x2D;
    /// STOP DTMF.
    pub const STOP_DTMF: u8 = 0x31;
    /// STOP DTMF ACKNOWLEDGE.
    pub const STOP_DTMF_ACK: u8 = 0x32;
    /// STATUS ENQUIRY.
    pub const STATUS_ENQUIRY: u8 = 0x34;
    /// START DTMF.
    pub const START_DTMF: u8 = 0x35;
    /// START DTMF ACKNOWLEDGE.
    pub const START_DTMF_ACK: u8 = 0x36;
    /// FACILITY.
    pub const FACILITY: u8 = 0x3A;
    /// STATUS.
    pub const STATUS: u8 = 0x3D;

    /// Cause value: normal clearing (24.008 10.5.4.11 table 10.5.123).
    pub const CAUSE_NORMAL_CLEARING: u8 = 16;
    /// Cause value: user busy.
    pub const CAUSE_USER_BUSY: u8 = 17;
    /// Cause value: call rejected.
    pub const CAUSE_REJECTED: u8 = 21;
    /// Cause value: bearer service not implemented.
    pub const CAUSE_NO_BEARER: u8 = 65;
    /// Cause value: user not member of CUG.
    pub const CAUSE_NOT_IN_GROUP: u8 = 87;
}

/// Supplementary service message types (24.080 table 3.1).
pub mod ss {
    /// RELEASE COMPLETE.
    pub const RELEASE_COMPLETE: u8 = 0x2A;
    /// FACILITY.
    pub const FACILITY: u8 = 0x3A;
    /// REGISTER.
    pub const REGISTER: u8 = 0x3B;
}

/// GMM message types (24.008 table 10.4).
pub mod gmm {
    /// ATTACH REQUEST.
    pub const ATTACH_REQUEST: u8 = 0x01;
    /// ATTACH ACCEPT.
    pub const ATTACH_ACCEPT: u8 = 0x02;
    /// ATTACH COMPLETE.
    pub const ATTACH_COMPLETE: u8 = 0x03;
    /// DETACH REQUEST.
    pub const DETACH_REQUEST: u8 = 0x05;
    /// DETACH ACCEPT.
    pub const DETACH_ACCEPT: u8 = 0x06;
    /// ROUTING AREA UPDATE REQUEST.
    pub const RAU_REQUEST: u8 = 0x08;
    /// ROUTING AREA UPDATE ACCEPT.
    pub const RAU_ACCEPT: u8 = 0x09;
    /// GMM STATUS.
    pub const STATUS: u8 = 0x20;
    /// GMM INFORMATION.
    pub const INFORMATION: u8 = 0x21;

    /// IEI of the READY timer, a GPRS timer TV (24.008 s9.4.1).
    pub const IEI_READY_TIMER: u8 = 0x17;
    /// IEI of the P-TMSI signature, TV with three octets of value.
    pub const IEI_PTMSI_SIGNATURE: u8 = 0x19;
    /// IEI of the allocated P-TMSI, a mobile identity TLV (s9.4.2).
    pub const IEI_ALLOCATED_PTMSI: u8 = 0x18;
}
