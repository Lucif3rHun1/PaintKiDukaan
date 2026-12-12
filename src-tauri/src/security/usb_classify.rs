//! USB device classification and the owner-review admission policy.
//!
//! Platform-independent on purpose: the Windows watcher only reports the
//! facts it can read from the device tree, and every rule that decides
//! "does this device need owner review?" lives here so it can be tested on
//! any host.
//!
//! Security trade-off (documented in `docs/SECURITY_HARDENING.md`):
//! an auto-allowed HID keyboard or mouse can inject keystrokes (BadUSB).
//! The app never blocks device use, so the auto-allow list only removes the
//! review prompt — it is not an anti-keystroke-injection control.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// One USB interface's device class.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum UsbInterfaceClass {
    Keyboard,
    Mouse,
    Hid,
    Storage,
    Printer,
    Hub,
    Network,
    Video,
    Audio,
    Unknown,
}

/// The device class shown to the owner in the review list.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UsbDeviceClass {
    Keyboard,
    Mouse,
    KeyboardAndMouse,
    HidInput,
    Storage,
    Printer,
    Hub,
    Network,
    Video,
    Audio,
    Mixed,
    Unknown,
}

impl UsbDeviceClass {
    /// Human label for the review list.
    pub fn label(self) -> &'static str {
        match self {
            Self::Keyboard => "Keyboard",
            Self::Mouse => "Mouse",
            Self::KeyboardAndMouse => "Keyboard and mouse",
            Self::HidInput => "HID input device",
            Self::Storage => "Storage device",
            Self::Printer => "Printer",
            Self::Hub => "USB hub",
            Self::Network => "Network adapter",
            Self::Video => "Video device",
            Self::Audio => "Audio device",
            Self::Mixed => "Mixed device",
            Self::Unknown => "USB device",
        }
    }
}

/// The interface classes that are auto-allowed: HID keyboard and HID mouse
/// only. This is the single auto-allow list of the whole security suite.
pub const AUTO_ALLOWED_INTERFACE_CLASSES: &[UsbInterfaceClass] =
    &[UsbInterfaceClass::Keyboard, UsbInterfaceClass::Mouse];

/// Auto-allow policy: a device is benign only when EVERY one of its
/// interfaces is a keyboard or a mouse HID interface.
///
/// Conservative by construction: a composite that mixes a keyboard with a
/// disk, a network adapter, a printer, or any unknown interface is NOT
/// benign and still needs owner review. An empty interface list is never
/// benign.
pub fn is_auto_allowed(interfaces: &[UsbInterfaceClass]) -> bool {
    !interfaces.is_empty()
        && interfaces
            .iter()
            .all(|class| AUTO_ALLOWED_INTERFACE_CLASSES.contains(class))
}

/// Summarise a device's interface classes for the owner review list.
pub fn classify(interfaces: &[UsbInterfaceClass]) -> UsbDeviceClass {
    if interfaces.is_empty() {
        return UsbDeviceClass::Unknown;
    }
    let has_keyboard = interfaces.contains(&UsbInterfaceClass::Keyboard);
    let has_mouse = interfaces.contains(&UsbInterfaceClass::Mouse);
    let has_hid = has_keyboard || has_mouse || interfaces.contains(&UsbInterfaceClass::Hid);
    let others: BTreeSet<UsbInterfaceClass> = interfaces
        .iter()
        .copied()
        .filter(|class| {
            !matches!(
                class,
                UsbInterfaceClass::Keyboard | UsbInterfaceClass::Mouse | UsbInterfaceClass::Hid
            )
        })
        .collect();
    if others.is_empty() {
        return match (has_keyboard, has_mouse) {
            (true, true) => UsbDeviceClass::KeyboardAndMouse,
            (true, false) => UsbDeviceClass::Keyboard,
            (false, true) => UsbDeviceClass::Mouse,
            (false, false) => UsbDeviceClass::HidInput,
        };
    }
    // A single non-HID class on its own is that class; anything mixed is
    // reported as mixed so the owner sees that the device does more than
    // one thing.
    if others.len() == 1 && !has_hid {
        return match others.iter().next() {
            Some(UsbInterfaceClass::Storage) => UsbDeviceClass::Storage,
            Some(UsbInterfaceClass::Printer) => UsbDeviceClass::Printer,
            Some(UsbInterfaceClass::Hub) => UsbDeviceClass::Hub,
            Some(UsbInterfaceClass::Network) => UsbDeviceClass::Network,
            Some(UsbInterfaceClass::Video) => UsbDeviceClass::Video,
            Some(UsbInterfaceClass::Audio) => UsbDeviceClass::Audio,
            _ => UsbDeviceClass::Unknown,
        };
    }
    UsbDeviceClass::Mixed
}

/// One interface of a USB device, as the platform reports it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct UsbInterfaceFacts {
    /// `bInterfaceClass`, `bInterfaceSubClass` and `bInterfaceProtocol`.
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
    /// Hardware-id lists of the interface's HID top-level collections, when
    /// Windows has already enumerated them. Empty when none are present yet.
    pub hid_collections: Vec<Vec<String>>,
}

/// Map a device's interfaces to the classes the admission policy uses.
///
/// A HID interface is a keyboard or a mouse only when every enumerated HID
/// collection says so. Before Windows enumerates the collections, the boot
/// protocol triple (03/01/01 keyboard, 03/01/02 mouse) decides. Every other
/// HID interface is plain `Hid`, which still needs owner review.
pub fn interface_classes(interfaces: &[UsbInterfaceFacts]) -> Vec<UsbInterfaceClass> {
    let network = interfaces
        .iter()
        .any(|facts| usb_class(facts) == UsbInterfaceClass::Network);
    let mut classes = Vec::new();
    for facts in interfaces {
        match facts.class {
            0x03 => hid_interface(facts, &mut classes),
            // CDC data carries the traffic of a CDC network function.
            0x0A if network => classes.push(UsbInterfaceClass::Network),
            _ => classes.push(usb_class(facts)),
        }
    }
    classes
}

/// True while a HID interface has no enumerated collections. Windows
/// creates the collection nodes only after the USB device itself arrives,
/// so a scan right after arrival sees none: without them a non-boot
/// keyboard or mouse reads as plain `Hid` and locks the app.
pub fn hid_collections_pending(interfaces: &[UsbInterfaceFacts]) -> bool {
    interfaces
        .iter()
        .any(|facts| facts.class == 0x03 && facts.hid_collections.is_empty())
}

fn hid_interface(facts: &UsbInterfaceFacts, classes: &mut Vec<UsbInterfaceClass>) {
    if facts.hid_collections.is_empty() {
        classes.push(match (facts.subclass, facts.protocol) {
            (0x01, 0x01) => UsbInterfaceClass::Keyboard,
            (0x01, 0x02) => UsbInterfaceClass::Mouse,
            _ => UsbInterfaceClass::Hid,
        });
        return;
    }
    let collections: BTreeSet<UsbInterfaceClass> = facts
        .hid_collections
        .iter()
        .map(|ids| hid_collection(ids))
        .collect();
    if collections.contains(&UsbInterfaceClass::Hid) {
        classes.push(UsbInterfaceClass::Hid);
    } else {
        classes.extend(collections);
    }
}

/// Classify one HID top-level collection by its exact Windows hardware ids.
pub fn hid_collection(hardware_ids: &[String]) -> UsbInterfaceClass {
    let has = |wanted: &str| {
        hardware_ids
            .iter()
            .any(|id| id.eq_ignore_ascii_case(wanted))
    };
    let keyboard = has("HID_DEVICE_SYSTEM_KEYBOARD") || has("HID_DEVICE_UP:0001_U:0006");
    let mouse = has("HID_DEVICE_SYSTEM_MOUSE") || has("HID_DEVICE_UP:0001_U:0002");
    match (keyboard, mouse) {
        (true, false) => UsbInterfaceClass::Keyboard,
        (false, true) => UsbInterfaceClass::Mouse,
        _ => UsbInterfaceClass::Hid,
    }
}

fn usb_class(facts: &UsbInterfaceFacts) -> UsbInterfaceClass {
    match (facts.class, facts.subclass, facts.protocol) {
        (0x01, _, _) => UsbInterfaceClass::Audio,
        // CDC ECM, NCM, EEM and MBIM.
        (0x02, 0x06 | 0x07 | 0x0D | 0x0E, _) => UsbInterfaceClass::Network,
        (0x07, _, _) => UsbInterfaceClass::Printer,
        (0x08, _, _) => UsbInterfaceClass::Storage,
        (0x09, _, _) => UsbInterfaceClass::Hub,
        (0x0E, _, _) => UsbInterfaceClass::Video,
        // RNDIS: wireless-controller and miscellaneous-class forms.
        (0xE0, 0x01, 0x03) | (0xEF, 0x04, 0x01) => UsbInterfaceClass::Network,
        // Still imaging (0x06), CDC serial, vendor-specific and the rest have
        // no review label of their own.
        _ => UsbInterfaceClass::Unknown,
    }
}

/// Split a Windows `REG_MULTI_SZ` value (UTF-16, NUL separated, double-NUL
/// terminated) into its strings.
pub fn split_multi_sz(units: &[u16]) -> Vec<String> {
    units
        .split(|&unit| unit == 0)
        .take_while(|entry| !entry.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// The interface number of a composite-device child, from the `&MI_xx` part
/// of its instance id (`USB\VID_046D&PID_C52B&MI_02\7&...` is 2).
pub fn interface_number(instance_id: &str) -> Option<u8> {
    let hardware = instance_id.split('\\').nth(1)?;
    let upper = hardware.to_ascii_uppercase();
    let digits = upper.split("&MI_").nth(1)?.get(..2)?;
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u8::from_str_radix(digits, 16).ok()
}

/// What the owner sees for one attached device.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsbDeviceDescriptor {
    /// Readable device name. Never a serial number or a raw instance id.
    pub name: String,
    /// Device class summary.
    pub class: UsbDeviceClass,
    /// True when the device is auto-allowed (see [`is_auto_allowed`]).
    pub auto_allowed: bool,
}

/// Longest name shown to the owner.
const MAX_NAME: usize = 120;

/// Build the display name from the readable device properties.
///
/// Preference order: friendly name, then manufacturer + description, then
/// description. Anything that looks like a raw instance id or a serial is
/// rejected, so a hostile device description cannot smuggle one into the UI.
pub fn display_name(
    friendly: Option<&str>,
    description: Option<&str>,
    manufacturer: Option<&str>,
) -> String {
    let friendly = friendly.and_then(clean);
    let description = description.and_then(clean);
    let manufacturer = manufacturer.and_then(clean);
    if let Some(name) = friendly {
        return name;
    }
    match (manufacturer, description) {
        (Some(manufacturer), Some(description)) => cap(&format!("{manufacturer} {description}")),
        (None, Some(description)) => description,
        (Some(manufacturer), None) => manufacturer,
        (None, None) => "USB device".to_string(),
    }
}

/// Whole characters up to `MAX_NAME` UTF-16 units: the frontend counts
/// UTF-16 units and rejects the whole status over its own limit.
fn cap(value: &str) -> String {
    let mut units = 0;
    value
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= MAX_NAME
        })
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// Characters a device-supplied name may use to hide or reorder text:
/// controls, bidi controls, zero-width and other invisible format
/// characters, line/paragraph separators, and Unicode tag characters.
fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{034F}'
                | '\u{061C}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{17B4}'
                | '\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF0}'..='\u{FFFB}'
                | '\u{1BCA0}'..='\u{1BCA3}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}

/// Strip hidden characters, collapse whitespace, drop instance-id shaped
/// text, and cap the length. Returns `None` when nothing usable is left.
fn clean(value: &str) -> Option<String> {
    let visible: String = value
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|&c| !is_hidden(c))
        .collect();
    let collapsed = visible.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    let upper = collapsed.to_ascii_uppercase();
    // A raw instance id or hardware id must never reach the review list.
    let id_token = upper
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .any(|token| token.starts_with("VID_") || token.starts_with("PID_"));
    if id_token
        || ["USB\\", "&MI_", "HID_DEVICE", "ROOT_HUB"]
            .iter()
            .any(|marker| upper.contains(marker))
    {
        return None;
    }
    Some(cap(&collapsed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_and_mouse_are_auto_allowed() {
        assert!(is_auto_allowed(&[UsbInterfaceClass::Keyboard]));
        assert!(is_auto_allowed(&[UsbInterfaceClass::Mouse]));
        assert!(is_auto_allowed(&[
            UsbInterfaceClass::Keyboard,
            UsbInterfaceClass::Mouse,
        ]));
        assert_eq!(
            classify(&[UsbInterfaceClass::Keyboard]),
            UsbDeviceClass::Keyboard
        );
        assert_eq!(classify(&[UsbInterfaceClass::Mouse]), UsbDeviceClass::Mouse);
        assert_eq!(
            classify(&[UsbInterfaceClass::Keyboard, UsbInterfaceClass::Mouse]),
            UsbDeviceClass::KeyboardAndMouse
        );
    }

    #[test]
    fn composite_with_a_non_input_interface_is_reviewed() {
        assert!(!is_auto_allowed(&[
            UsbInterfaceClass::Keyboard,
            UsbInterfaceClass::Storage,
        ]));
        assert_eq!(
            classify(&[UsbInterfaceClass::Keyboard, UsbInterfaceClass::Storage]),
            UsbDeviceClass::Mixed
        );
        assert!(!is_auto_allowed(&[
            UsbInterfaceClass::Mouse,
            UsbInterfaceClass::Network,
        ]));
        assert_eq!(
            classify(&[UsbInterfaceClass::Mouse, UsbInterfaceClass::Network]),
            UsbDeviceClass::Mixed
        );
        assert!(!is_auto_allowed(&[UsbInterfaceClass::Hid]));
        assert_eq!(
            classify(&[UsbInterfaceClass::Hid]),
            UsbDeviceClass::HidInput
        );
    }

    #[test]
    fn unknown_and_empty_devices_are_reviewed() {
        assert!(!is_auto_allowed(&[]));
        assert!(!is_auto_allowed(&[UsbInterfaceClass::Unknown]));
        assert_eq!(classify(&[]), UsbDeviceClass::Unknown);
        assert_eq!(
            classify(&[UsbInterfaceClass::Unknown]),
            UsbDeviceClass::Unknown
        );
        assert_eq!(
            classify(&[UsbInterfaceClass::Storage]),
            UsbDeviceClass::Storage
        );
        assert!(!is_auto_allowed(&[UsbInterfaceClass::Storage]));
    }

    #[test]
    fn display_name_prefers_friendly_name_and_never_leaks_instance_ids() {
        assert_eq!(
            display_name(
                Some("Logitech USB Receiver"),
                Some("USB Composite Device"),
                Some("Logitech")
            ),
            "Logitech USB Receiver"
        );
        assert_eq!(
            display_name(None, Some("USB Mass Storage Device"), Some("SanDisk")),
            "SanDisk USB Mass Storage Device"
        );
        assert_eq!(
            display_name(None, Some("USB Mass Storage Device"), None),
            "USB Mass Storage Device"
        );
        assert_eq!(display_name(None, None, None), "USB device");
        // Instance-id shaped text is dropped, not shown.
        assert_eq!(
            display_name(None, Some("USB\\VID_046D&PID_C077\\5&1a2b&0&2"), None),
            "USB device"
        );
        assert_eq!(display_name(Some("   "), None, None), "USB device");
        assert_eq!(display_name(Some("Bad\u{0}Name"), None, None), "BadName");
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|id| id.to_string()).collect()
    }

    fn hid(subclass: u8, protocol: u8, collections: &[&[&str]]) -> UsbInterfaceFacts {
        UsbInterfaceFacts {
            class: 0x03,
            subclass,
            protocol,
            hid_collections: collections.iter().map(|list| ids(list)).collect(),
        }
    }

    fn iface(class: u8, subclass: u8, protocol: u8) -> UsbInterfaceFacts {
        UsbInterfaceFacts {
            class,
            subclass,
            protocol,
            ..Default::default()
        }
    }

    // Shape of CM_DRP_HARDWAREID on a Windows HID keyboard collection.
    const KEYBOARD_IDS: &[&str] = &[
        "HID\\VID_046D&PID_C31C&REV_6400&MI_00",
        "HID\\VID_046D&PID_C31C&MI_00",
        "HID\\VID_046D&UP:0001_U:0006",
        "HID_DEVICE_SYSTEM_KEYBOARD",
        "HID_DEVICE_UP:0001_U:0006",
        "HID_DEVICE",
    ];
    const MOUSE_IDS: &[&str] = &[
        "HID\\VID_046D&PID_C077&REV_7200",
        "HID\\VID_046D&PID_C077",
        "HID\\VID_046D&UP:0001_U:0002",
        "HID_DEVICE_SYSTEM_MOUSE",
        "HID_DEVICE_UP:0001_U:0002",
        "HID_DEVICE",
    ];
    const CONSUMER_IDS: &[&str] = &[
        "HID\\VID_046D&PID_C31C&REV_6400&MI_01&Col01",
        "HID\\VID_046D&PID_C31C&MI_01&Col01",
        "HID\\VID_046D&UP:000C_U:0001",
        "HID_DEVICE_UP:000C_U:0001",
        "HID_DEVICE",
    ];

    #[test]
    fn multi_sz_reads_every_entry_not_only_the_first() {
        let mut raw = Vec::new();
        for id in KEYBOARD_IDS {
            raw.extend(wide(id));
            raw.push(0);
        }
        raw.push(0);
        raw.extend(wide("ignored after the double NUL"));
        assert_eq!(split_multi_sz(&raw), ids(KEYBOARD_IDS));
        assert_eq!(
            hid_collection(&split_multi_sz(&raw)),
            UsbInterfaceClass::Keyboard
        );
        // The first entry alone, as a NUL-terminated reader saw it, says nothing.
        assert_eq!(
            hid_collection(&ids(&KEYBOARD_IDS[..1])),
            UsbInterfaceClass::Hid
        );
        assert!(split_multi_sz(&[]).is_empty());
        assert!(split_multi_sz(&[0, 0]).is_empty());
        assert_eq!(
            split_multi_sz(&wide("unterminated")),
            ids(&["unterminated"])
        );
    }

    #[test]
    fn hid_collections_match_whole_ids_only() {
        assert_eq!(hid_collection(&ids(MOUSE_IDS)), UsbInterfaceClass::Mouse);
        assert_eq!(hid_collection(&ids(CONSUMER_IDS)), UsbInterfaceClass::Hid);
        assert_eq!(
            hid_collection(&ids(&["hid_device_system_keyboard"])),
            UsbInterfaceClass::Keyboard
        );
        // Substring look-alikes never count.
        assert_eq!(
            hid_collection(&ids(&[
                "HID_DEVICE_SYSTEM_KEYBOARDX",
                "XHID_DEVICE_UP:0001_U:0002"
            ])),
            UsbInterfaceClass::Hid
        );
        // A collection claiming both usages is not trusted.
        assert_eq!(
            hid_collection(&ids(&[
                "HID_DEVICE_SYSTEM_KEYBOARD",
                "HID_DEVICE_SYSTEM_MOUSE"
            ])),
            UsbInterfaceClass::Hid
        );
    }

    #[test]
    fn boot_protocol_triple_decides_before_collections_exist() {
        let keyboard = [hid(0x01, 0x01, &[])];
        let mouse = [hid(0x01, 0x02, &[])];
        assert_eq!(interface_classes(&keyboard), [UsbInterfaceClass::Keyboard]);
        assert_eq!(interface_classes(&mouse), [UsbInterfaceClass::Mouse]);
        assert!(is_auto_allowed(&interface_classes(&keyboard)));
        assert!(is_auto_allowed(&interface_classes(&mouse)));
        // Non-boot HID interface without collections stays reviewable.
        assert_eq!(
            interface_classes(&[hid(0, 0, &[])]),
            [UsbInterfaceClass::Hid]
        );
        assert_eq!(
            interface_classes(&[hid(0x01, 0x00, &[])]),
            [UsbInterfaceClass::Hid]
        );
    }

    #[test]
    fn hid_interfaces_without_collections_are_still_settling() {
        // Non-boot keyboard before and after Windows adds its collection.
        assert!(hid_collections_pending(&[hid(0, 0, &[])]));
        assert!(hid_collections_pending(&[hid(0x01, 0x01, &[])]));
        assert!(!hid_collections_pending(&[hid(0, 0, &[KEYBOARD_IDS])]));
        // An unreadable child list is final, not pending.
        assert!(!hid_collections_pending(&[hid(0, 0, &[&[]])]));
        assert!(!hid_collections_pending(&[iface(0x08, 0x06, 0x50)]));
        assert!(!hid_collections_pending(&[]));
    }

    #[test]
    fn enumerated_collections_override_the_boot_triple() {
        // Non-boot interface whose only collection is a system keyboard.
        assert_eq!(
            interface_classes(&[hid(0, 0, &[KEYBOARD_IDS])]),
            [UsbInterfaceClass::Keyboard]
        );
        // Combo receiver interface: keyboard and mouse collections.
        let combo = interface_classes(&[hid(0, 0, &[KEYBOARD_IDS, MOUSE_IDS])]);
        assert_eq!(
            combo,
            [UsbInterfaceClass::Keyboard, UsbInterfaceClass::Mouse]
        );
        assert!(is_auto_allowed(&combo));
        // Boot keyboard that also exposes a consumer-control collection.
        assert_eq!(
            interface_classes(&[hid(0x01, 0x01, &[KEYBOARD_IDS, CONSUMER_IDS])]),
            [UsbInterfaceClass::Hid]
        );
        // Unreadable collection ids fail closed.
        assert_eq!(
            interface_classes(&[hid(0x01, 0x01, &[&[]])]),
            [UsbInterfaceClass::Hid]
        );
    }

    #[test]
    fn typical_devices_classify_as_expected() {
        // Keyboard with a media-key interface: still reviewed.
        let media_keyboard =
            interface_classes(&[hid(0x01, 0x01, &[KEYBOARD_IDS]), hid(0, 0, &[CONSUMER_IDS])]);
        assert!(!is_auto_allowed(&media_keyboard));
        assert_eq!(classify(&media_keyboard), UsbDeviceClass::Keyboard);
        // Keyboard plus mass storage.
        let rubber = interface_classes(&[hid(0x01, 0x01, &[]), iface(0x08, 0x06, 0x50)]);
        assert!(!is_auto_allowed(&rubber));
        assert_eq!(classify(&rubber), UsbDeviceClass::Mixed);
        // Hub, CDC-ECM with its data interface, RNDIS, still image, vendor.
        assert_eq!(
            classify(&interface_classes(&[iface(0x09, 0, 0)])),
            UsbDeviceClass::Hub
        );
        assert_eq!(
            classify(&interface_classes(&[
                iface(0x02, 0x06, 0),
                iface(0x0A, 0, 0)
            ])),
            UsbDeviceClass::Network
        );
        assert_eq!(
            classify(&interface_classes(&[
                iface(0xEF, 0x04, 0x01),
                iface(0x0A, 0, 0)
            ])),
            UsbDeviceClass::Network
        );
        assert_eq!(
            classify(&interface_classes(&[
                iface(0x02, 0x02, 0x01),
                iface(0x0A, 0, 0)
            ])),
            UsbDeviceClass::Unknown
        );
        assert_eq!(
            classify(&interface_classes(&[iface(0x06, 0x01, 0x01)])),
            UsbDeviceClass::Unknown
        );
        assert_eq!(
            classify(&interface_classes(&[iface(0x01, 0x01, 0)])),
            UsbDeviceClass::Audio
        );
        assert_eq!(
            classify(&interface_classes(&[iface(0xFF, 0, 0)])),
            UsbDeviceClass::Unknown
        );
        assert_eq!(classify(&interface_classes(&[])), UsbDeviceClass::Unknown);
        assert!(!is_auto_allowed(&interface_classes(&[])));
    }

    #[test]
    fn composite_children_fold_by_interface_number() {
        assert_eq!(
            interface_number("USB\\VID_046D&PID_C52B&MI_02\\7&1A2B&0&0002"),
            Some(2)
        );
        assert_eq!(
            interface_number("usb\\vid_046d&pid_c52b&mi_0a\\7&1a2b"),
            Some(10)
        );
        assert_eq!(interface_number("USB\\VID_046D&PID_C52B\\5&1A2B&0&2"), None);
        assert_eq!(interface_number("USB\\VID_046D&PID_C52B&MI_+1\\x"), None);
        assert_eq!(interface_number("USB\\VID_046D&PID_C52B&MI_0"), None);
        // The marker only counts in the hardware segment.
        assert_eq!(interface_number("USB\\VID_046D&PID_C52B\\&MI_01"), None);
    }

    #[test]
    fn sanitiser_strips_hidden_text_and_keeps_honest_names() {
        assert_eq!(
            display_name(Some("Evil\u{202E}draobyek\u{202C}"), None, None),
            "Evildraobyek"
        );
        assert_eq!(
            display_name(
                Some("\u{FEFF}Logi\u{200B}tech\u{2066} Mouse\u{2069}"),
                None,
                None
            ),
            "Logitech Mouse"
        );
        assert_eq!(
            display_name(Some("Two\u{2028}Lines\tHere"), None, None),
            "Two Lines Here"
        );
        assert_eq!(
            display_name(Some("Tag\u{E0041}\u{E007F}"), None, None),
            "Tag"
        );
        assert_eq!(
            display_name(Some("\u{200B}\u{2060}"), None, None),
            "USB device"
        );
        // Hidden characters cannot split an instance-id marker.
        assert_eq!(
            display_name(Some("USB\u{200B}\\VID_046D&PID_C077"), None, None),
            "USB device"
        );
        assert_eq!(
            display_name(Some("Device VID_046D"), None, None),
            "USB device"
        );
        // Ordinary words that merely contain the markers survive.
        assert_eq!(
            display_name(Some("RAPID_ Keyboard"), None, None),
            "RAPID_ Keyboard"
        );
        assert_eq!(
            display_name(Some("Rapid Trigger Pad"), None, None),
            "Rapid Trigger Pad"
        );
        assert_eq!(
            display_name(Some("Clavier sans fil"), None, None),
            "Clavier sans fil"
        );
        assert_eq!(
            display_name(Some(&"k".repeat(500)), None, None).len(),
            MAX_NAME
        );
    }

    #[test]
    fn composed_and_astral_names_stay_within_the_label_limit() {
        let utf16 = |name: &str| name.encode_utf16().count();
        let long = "m".repeat(500);
        let joined = display_name(None, Some(&long), Some(&long));
        assert_eq!(utf16(&joined), MAX_NAME);
        assert!(joined.starts_with("mmm"));
        // Astral characters count twice in UTF-16 and are never split.
        let astral = display_name(Some(&"\u{1F5A8}".repeat(200)), None, None);
        assert!(utf16(&astral) <= MAX_NAME);
        assert_eq!(astral.chars().count(), MAX_NAME / 2);
        // A join that lands on the separator does not end in a space.
        let edge = display_name(None, Some("disk"), Some(&"v".repeat(MAX_NAME)));
        assert_eq!(edge, "v".repeat(MAX_NAME));
    }
}
