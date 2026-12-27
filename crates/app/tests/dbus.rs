//! Offline protocol compatibility. No connection to the desktop bus is opened.
#![cfg(target_os = "linux")]

use zbus::{
    message::{Flags, Header, PrimaryHeader, Type},
    zvariant::{LE, Value, serialized::Context, to_bytes},
};

#[test]
fn future_header_fields_preserve_known_members() {
    let extensions = vec![
        (32u8, Value::from("annotation")),
        (3u8, Value::from("List")),
    ];
    let header = (PrimaryHeader::new(Type::MethodCall, 0), extensions);
    let bytes = to_bytes(Context::new_dbus(LE, 0), &header).unwrap();
    let (decoded, consumed): (Header<'_>, _) = bytes.deserialize().unwrap();
    assert_eq!(consumed, bytes.len());
    assert_eq!(decoded.member().unwrap().as_str(), "List");
}

#[test]
fn future_flag_keeps_the_existing_no_reply_flag() {
    let flags = 0x80u8 | Flags::NoReplyExpected as u8;
    let fields = (b'l', Type::MethodCall as u8, flags, 1u8, 0u32, 1u32);
    let bytes = to_bytes(Context::new_dbus(LE, 0), &fields).unwrap();
    let (decoded, _): (PrimaryHeader, _) = bytes.deserialize().unwrap();
    assert!(decoded.flags().contains(Flags::NoReplyExpected));
    assert_eq!(decoded.flags().bits(), Flags::NoReplyExpected as u8);
}
