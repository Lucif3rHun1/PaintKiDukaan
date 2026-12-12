//! Windows USB interface observation. Native callbacks only close admission and
//! queue bounded, private observations; the supervisor notifies app integration.
//! Observation requires the app to run; it does not prevent USB use in Windows.
//! Periodic inventory catches persistent drift, not silent transient devices.

use std::sync::Arc;

use super::usb_gate::UsbGate;
use crate::hardening::session_lock::SessionLockEvent;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LockReason {
    UsbArrival,
    SessionLock,
    SessionDisconnect,
    SessionLogoff,
    Suspend,
    Monitor,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UsbWatchEvent {
    Lock(LockReason),
    StatusChanged,
}

pub struct UsbMonitor {
    #[cfg(target_os = "windows")]
    input: Arc<native::Input>,
}

impl UsbMonitor {
    pub fn session_event(&self, event: SessionLockEvent) {
        #[cfg(target_os = "windows")]
        self.input.session_event(event);
        #[cfg(not(target_os = "windows"))]
        let _ = event;
    }

    /// The Windows session receiver must not extend the USB monitor lifetime.
    pub fn session_events(&self) -> impl Fn(SessionLockEvent) + Send + Sync + 'static {
        #[cfg(target_os = "windows")]
        let input = Arc::downgrade(&self.input);
        move |event| {
            #[cfg(target_os = "windows")]
            if let Some(input) = input.upgrade() {
                input.session_event(event);
            }
            #[cfg(not(target_os = "windows"))]
            let _ = event;
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for UsbMonitor {
    fn drop(&mut self) {
        self.input.stop();
    }
}

pub fn spawn(
    gate: Arc<UsbGate>,
    observer: impl Fn(UsbWatchEvent) + Send + Sync + 'static,
) -> Option<UsbMonitor> {
    #[cfg(target_os = "windows")]
    {
        native::spawn(gate, observer)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (gate, observer);
        None
    }
}

#[cfg(target_os = "windows")]
mod native {
    use std::collections::{BTreeMap, BTreeSet};
    use std::ffi::c_void;
    use std::mem::{offset_of, size_of, size_of_val};
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
    use std::time::{Duration, Instant};

    use sha2::{Digest, Sha256};
    use windows::core::{HRESULT, PCWSTR};
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows::Win32::Devices::Properties::{
        DEVPKEY_Device_BusReportedDeviceDesc, DEVPKEY_NAME, DEVPROPKEY, DEVPROPTYPE,
        DEVPROP_TYPE_STRING,
    };
    use windows::Win32::Devices::Usb::GUID_DEVINTERFACE_USB_DEVICE;
    use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS};
    use windows::Win32::System::Registry::{REG_DWORD, REG_MULTI_SZ};

    use super::*;
    use crate::security::usb_classify::{
        classify, display_name, hid_collections_pending, interface_classes, interface_number,
        is_auto_allowed, split_multi_sz, UsbDeviceDescriptor, UsbInterfaceFacts,
    };
    use crate::security::usb_gate::{
        Fingerprint, Inventory, Observation, SeenDevice, UsbGateFault, MAX_DEVICES, MAX_INTERFACES,
    };

    const POLL: Duration = Duration::from_millis(25);
    const DEADLINE: Duration = Duration::from_secs(5);
    const SWEEP: Duration = Duration::from_secs(5);
    const RETRY_DELAY: Duration = Duration::from_millis(75);
    const MAX_EVENTS: usize = 128;
    const MAX_LINK: usize = 1024;
    const MAX_USB_PARENT_DEPTH: usize = 8;
    const MAX_CHILDREN: usize = 32;
    // ponytail: one shared wait per scan for HID collection nodes; a HID
    // device whose collections never appear costs this on every sweep.
    const HID_SETTLE: Duration = Duration::from_millis(500);

    #[derive(Clone, Copy)]
    enum Event {
        Usb(Observation),
        Session(SessionLockEvent),
        InventoryDrift,
    }

    pub(super) struct Input {
        gate: Arc<UsbGate>,
        events: SyncSender<(u64, Event)>,
        stopped: AtomicBool,
    }

    impl Input {
        fn begin(&self) -> Option<u64> {
            if self.stopped.load(SeqCst) {
                return None;
            }
            self.gate.interrupt()
        }

        fn complete(&self, epoch: u64, event: Event) {
            if self.events.try_send((epoch, event)).is_err() {
                self.gate.close_terminal();
            }
        }

        pub(super) fn session_event(&self, event: SessionLockEvent) {
            if let Some(epoch) = self.begin() {
                self.complete(epoch, Event::Session(event));
            }
        }

        pub(super) fn stop(&self) {
            self.stopped.store(true, SeqCst);
            self.gate.close_terminal();
        }
    }

    pub(super) fn spawn(
        gate: Arc<UsbGate>,
        observer: impl Fn(UsbWatchEvent) + Send + Sync + 'static,
    ) -> Option<UsbMonitor> {
        let (events, rx) = mpsc::sync_channel(MAX_EVENTS);
        let input = Arc::new(Input {
            gate,
            events,
            stopped: AtomicBool::new(false),
        });
        let running = input.clone();
        let observer = Arc::new(observer);
        let report = observer.clone();
        if std::thread::Builder::new()
            .name("usb-gate".into())
            .spawn(move || {
                let result = supervise(&running, rx, report.as_ref());
                if let Err(fault) = result {
                    if !running.stopped.load(SeqCst) {
                        running.gate.fail_monitor(fault);
                        report(UsbWatchEvent::Lock(LockReason::Monitor));
                        report(UsbWatchEvent::StatusChanged);
                    }
                }
            })
            .is_err()
        {
            input.gate.fail_monitor(UsbGateFault::Monitor);
            observer(UsbWatchEvent::Lock(LockReason::Monitor));
            observer(UsbWatchEvent::StatusChanged);
            return None;
        }
        Some(UsbMonitor { input })
    }

    struct Work {
        seen: u64,
        published: u64,
        buffered: BTreeMap<u64, Event>,
        observations: Vec<Observation>,
        session_ready: bool,
        suspended: bool,
        continuity_lost: bool,
    }

    impl Work {
        fn record(
            &mut self,
            epoch: u64,
            event: Event,
            observer: &impl Fn(UsbWatchEvent),
        ) -> Result<(), UsbGateFault> {
            if self.buffered.len() >= MAX_EVENTS
                || epoch <= self.seen
                || self.buffered.insert(epoch, event).is_some()
            {
                return Err(UsbGateFault::Monitor);
            }
            while let Some(event) = self.buffered.remove(&(self.seen + 1)) {
                self.seen += 1;
                let reason = match event {
                    Event::Usb(observation) => {
                        if self.observations.len() >= MAX_EVENTS {
                            return Err(UsbGateFault::Monitor);
                        }
                        self.observations.push(observation);
                        None
                    }
                    Event::Session(SessionLockEvent::Ready) => {
                        self.session_ready = true;
                        None
                    }
                    Event::Session(SessionLockEvent::Unavailable) => {
                        return Err(UsbGateFault::Monitor);
                    }
                    Event::Session(SessionLockEvent::Lock) => Some(LockReason::SessionLock),
                    Event::Session(SessionLockEvent::Disconnect) => {
                        Some(LockReason::SessionDisconnect)
                    }
                    Event::Session(SessionLockEvent::Logoff) => Some(LockReason::SessionLogoff),
                    Event::Session(SessionLockEvent::Suspend) => {
                        self.suspended = true;
                        self.continuity_lost = true;
                        Some(LockReason::Suspend)
                    }
                    Event::Session(SessionLockEvent::Resume) => {
                        self.suspended = false;
                        self.continuity_lost = true;
                        None
                    }
                    Event::InventoryDrift => {
                        self.continuity_lost = true;
                        None
                    }
                };
                if let Some(reason) = reason {
                    observer(UsbWatchEvent::Lock(reason));
                }
            }
            Ok(())
        }
    }

    fn supervise(
        input: &Arc<Input>,
        events: Receiver<(u64, Event)>,
        observer: &impl Fn(UsbWatchEvent),
    ) -> Result<(), UsbGateFault> {
        let (scan, requests) = mpsc::sync_channel(1);
        let (done, results) = mpsc::sync_channel(1);
        let (registered, ack) = mpsc::sync_channel(1);
        let callback = input.clone();
        std::thread::Builder::new()
            .name("usb-inventory".into())
            .spawn(move || {
                // The bounded worker owns the registration, all scans, and cleanup.
                let registration = Registration::new(callback);
                if registered
                    .send(registration.as_ref().map(|_| ()).map_err(|e| *e))
                    .is_err()
                {
                    return;
                }
                if let Ok(_registration) = registration {
                    while requests.recv().is_ok() {
                        if done.send(inventory()).is_err() {
                            break;
                        }
                    }
                }
            })
            .map_err(|_| UsbGateFault::Monitor)?;

        let mut work = Work {
            seen: 1,
            published: 0,
            buffered: BTreeMap::new(),
            observations: Vec::new(),
            session_ready: false,
            suspended: false,
            continuity_lost: false,
        };
        let mut registered = false;
        let mut running = None;
        let mut deadline = Some(Instant::now() + DEADLINE);
        let mut retry_after = None;
        let mut last_epoch = 1;
        let mut next_sweep = Instant::now() + SWEEP;
        loop {
            if input.stopped.load(SeqCst) {
                return Ok(());
            }
            if input.gate.is_terminal() {
                return Err(UsbGateFault::Monitor);
            }
            let now = Instant::now();
            if !registered {
                match ack.try_recv() {
                    Ok(result) => {
                        result?;
                        registered = true;
                    }
                    Err(TryRecvError::Empty) => {}
                    Err(TryRecvError::Disconnected) => return Err(UsbGateFault::Monitor),
                }
            }
            let latest = input.gate.native_epoch();
            if latest != last_epoch {
                last_epoch = latest;
                observer(UsbWatchEvent::StatusChanged);
            }
            let can_scan = registered && work.session_ready && input.gate.trust_loaded();
            let waiting = !registered
                || !work.session_ready
                || work.seen != latest
                || running.is_some()
                || (can_scan && work.published != latest && !work.suspended);
            if waiting {
                if now >= *deadline.get_or_insert(now + DEADLINE) {
                    input.gate.close_terminal();
                    return Err(UsbGateFault::Monitor);
                }
            } else {
                deadline = None;
            }

            if let Some((epoch, sweep)) = running {
                match results.try_recv() {
                    Ok(result) => {
                        running = None;
                        if sweep {
                            deadline = None;
                        }
                        if epoch == latest && epoch == work.seen && sweep {
                            match result
                                .and_then(|inventory| input.gate.sweep_changed(epoch, &inventory))
                            {
                                Ok(Some(true)) => {
                                    if let Some(changed) = input.begin() {
                                        input.complete(changed, Event::InventoryDrift);
                                    }
                                }
                                Ok(_) => {}
                                Err(_) if input.gate.native_epoch() != epoch => {}
                                Err(fault) => {
                                    input.gate.close_terminal();
                                    return Err(fault);
                                }
                            }
                            next_sweep = now + SWEEP;
                        } else if epoch == latest && epoch == work.seen {
                            let outcome = result.and_then(|inventory| {
                                input.gate.reconcile(
                                    epoch,
                                    inventory,
                                    &work.observations,
                                    work.continuity_lost,
                                )
                            });
                            match outcome {
                                Ok(Some(incident)) => {
                                    work.published = epoch;
                                    work.observations.clear();
                                    work.continuity_lost = false;
                                    retry_after = None;
                                    next_sweep = now + SWEEP;
                                    if incident {
                                        // Publish the review list before the
                                        // teardown: the owner must see the
                                        // devices, and the teardown runs on
                                        // its own thread.
                                        input.gate.finish_incident_notification(epoch);
                                        observer(UsbWatchEvent::Lock(LockReason::UsbArrival));
                                    }
                                    observer(UsbWatchEvent::StatusChanged);
                                }
                                Ok(None) => {}
                                Err(_) if input.gate.native_epoch() != epoch => {}
                                Err(UsbGateFault::Monitor) if retry_after.is_none() => {
                                    // Let a concurrent PnP notification reach the callback.
                                    retry_after = Some(now + RETRY_DELAY);
                                }
                                Err(fault) => return Err(fault),
                            }
                        }
                    }
                    Err(TryRecvError::Empty) => {}
                    Err(TryRecvError::Disconnected) => return Err(UsbGateFault::Monitor),
                }
            }
            if can_scan
                && !work.suspended
                && running.is_none()
                && work.seen == latest
                && retry_after.is_none_or(|retry| now >= retry)
                && (work.published != latest || now >= next_sweep)
            {
                scan.try_send(()).map_err(|_| UsbGateFault::Monitor)?;
                running = Some((latest, work.published == latest));
                deadline.get_or_insert(now + DEADLINE);
            }
            match events.recv_timeout(POLL) {
                Ok((epoch, event)) => work.record(epoch, event, observer)?,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(UsbGateFault::Monitor),
            }
        }
    }

    struct Registration {
        handle: HCMNOTIFICATION,
        // Windows borrows the Arc wrapper itself, so its address must survive Registration moves.
        #[allow(clippy::redundant_allocation)]
        context: Option<Box<Arc<Input>>>,
    }

    impl Registration {
        fn new(input: Arc<Input>) -> Result<Self, UsbGateFault> {
            // Box allocation stays at a fixed address, including during registration.
            let context = Box::new(input);
            let mut filter = CM_NOTIFY_FILTER {
                cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
                FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
                ..Default::default()
            };
            filter.u.DeviceInterface.ClassGuid = GUID_DEVINTERFACE_USB_DEVICE;
            let mut handle = HCMNOTIFICATION::default();
            let rc = unsafe {
                CM_Register_Notification(
                    &filter,
                    Some((&*context as *const Arc<Input>).cast()),
                    Some(notify),
                    &mut handle,
                )
            };
            if rc != CR_SUCCESS {
                return Err(UsbGateFault::Monitor);
            }
            Ok(Self {
                handle,
                context: Some(context),
            })
        }
    }

    impl Drop for Registration {
        fn drop(&mut self) {
            // The Windows call waits for in-flight callbacks. Never call it from one.
            if unsafe { CM_Unregister_Notification(self.handle) } != CR_SUCCESS {
                // Windows may still call us: leaking these few references avoids UAF.
                if let Some(context) = self.context.take() {
                    std::mem::forget(context);
                }
            }
        }
    }

    unsafe extern "system" fn notify(
        _: HCMNOTIFICATION,
        context: *const c_void,
        action: CM_NOTIFY_ACTION,
        data: *const CM_NOTIFY_EVENT_DATA,
        bytes: u32,
    ) -> u32 {
        let observation: fn(Fingerprint) -> Observation = match action {
            CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL => Observation::Arrival,
            CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL => Observation::Removal,
            _ => return 0,
        };
        let Some(input) = context.cast::<Arc<Input>>().as_ref() else {
            return 0;
        };
        let Some(epoch) = input.begin() else {
            return 0;
        };
        // Read only the bounded, borrowed interface prefix and link; enqueue a digest.
        if let Some(link) = event_link(data, bytes as usize) {
            input.complete(epoch, Event::Usb(observation(link)));
        } else {
            input.gate.close_terminal();
        }
        0
    }

    unsafe fn event_link(data: *const CM_NOTIFY_EVENT_DATA, bytes: usize) -> Option<Fingerprint> {
        const UNION: usize = offset_of!(CM_NOTIFY_EVENT_DATA, u);
        const LINK: usize = UNION + offset_of!(CM_NOTIFY_EVENT_DATA_0_2, SymbolicLink);
        if data.is_null()
            || !(LINK + 2..=LINK + MAX_LINK * 2).contains(&bytes)
            || (bytes - LINK) % 2 != 0
        {
            return None;
        }
        let raw = data.cast::<u8>();
        if raw.cast::<CM_NOTIFY_FILTER_TYPE>().read_unaligned()
            != CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE
            || raw
                .add(UNION)
                .cast::<windows::core::GUID>()
                .read_unaligned()
                != GUID_DEVINTERFACE_USB_DEVICE
        {
            return None;
        }
        let link = raw.add(LINK).cast::<u16>();
        if !link.is_aligned() {
            return None;
        }
        digest(
            b"interface",
            std::slice::from_raw_parts(link, (bytes - LINK) / 2),
        )
    }

    struct DeviceSet(HDEVINFO);

    impl Drop for DeviceSet {
        fn drop(&mut self) {
            let _ = unsafe { SetupDiDestroyDeviceInfoList(self.0) };
        }
    }

    /// What the scan learned about one physical device.
    #[derive(Default)]
    struct DeviceFacts {
        durable: Option<Fingerprint>,
        physical: u32,
        id: String,
        links: BTreeSet<Fingerprint>,
    }

    fn inventory() -> Result<Inventory, UsbGateFault> {
        let set = DeviceSet(unsafe {
            SetupDiGetClassDevsW(
                Some(&GUID_DEVINTERFACE_USB_DEVICE),
                PCWSTR::null(),
                None,
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            )
            .map_err(|_| UsbGateFault::Monitor)?
        });
        let descriptors = usb_interfaces();
        let mut nodes = BTreeMap::new();
        let mut facts: BTreeMap<Fingerprint, DeviceFacts> = BTreeMap::new();
        for index in 0..=MAX_INTERFACES {
            let mut interface = SP_DEVICE_INTERFACE_DATA {
                cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            match unsafe {
                SetupDiEnumDeviceInterfaces(
                    set.0,
                    None,
                    &GUID_DEVINTERFACE_USB_DEVICE,
                    index as u32,
                    &mut interface,
                )
            } {
                Err(error) if error.code() == HRESULT::from_win32(ERROR_NO_MORE_ITEMS.0) => {
                    break;
                }
                Err(_) => return Err(UsbGateFault::Monitor),
                Ok(()) if index == MAX_INTERFACES => return Err(UsbGateFault::InventoryLimit),
                Ok(()) => {}
            }
            let (devinst, link) = interface_detail(&set, &interface)?;
            let (physical, instance, durable, id) = physical_identity(devinst)?;
            if nodes
                .insert(instance, physical)
                .is_some_and(|prior| prior != physical)
            {
                return Err(UsbGateFault::Monitor);
            }
            let entry = facts.entry(instance).or_insert_with(|| DeviceFacts {
                durable,
                physical,
                id,
                ..Default::default()
            });
            if entry.durable != durable || !entry.links.insert(link) {
                return Err(UsbGateFault::Monitor);
            }
            if facts.len() > MAX_DEVICES {
                return Err(UsbGateFault::InventoryLimit);
            }
        }
        let mut inventory = Inventory::new();
        let settle = Instant::now() + HID_SETTLE;
        for (instance, facts) in facts {
            let triples = descriptors.get(&facts.id);
            let mut found = interface_facts(facts.physical, triples);
            // Windows adds HID collection nodes after the device's own arrival.
            // A device with no cached interfaces yet stays Unknown (owner review).
            while hid_collections_pending(&found) && Instant::now() < settle {
                std::thread::sleep(POLL);
                found = interface_facts(facts.physical, triples);
            }
            let interfaces = interface_classes(&found);
            let class = classify(&interfaces);
            let auto_allowed = is_auto_allowed(&interfaces);
            let name = device_name(facts.physical);
            inventory.insert(
                instance,
                SeenDevice {
                    durable: facts.durable,
                    links: facts.links,
                    descriptor: UsbDeviceDescriptor {
                        name,
                        class,
                        auto_allowed,
                    },
                },
            );
        }
        Ok(inventory)
    }

    /// (interface number, class, subclass, protocol) for one device.
    type InterfaceTriple = (u8, u8, u8, u8);

    /// Interface triples read from the hub-cached configuration descriptor,
    /// keyed by upper-case device instance id. A device nusb cannot probe is
    /// absent, classifies as Unknown, and needs owner review.
    fn usb_interfaces() -> BTreeMap<String, Vec<InterfaceTriple>> {
        use nusb::MaybeFuture;
        let Ok(devices) = nusb::list_devices().wait() else {
            return BTreeMap::new();
        };
        devices
            .map(|device| {
                let interfaces = device
                    .interfaces()
                    .map(|i| (i.interface_number(), i.class(), i.subclass(), i.protocol()))
                    .collect();
                (
                    device.instance_id().to_string_lossy().to_ascii_uppercase(),
                    interfaces,
                )
            })
            .collect()
    }

    /// Join the descriptor triples with the HID collections Windows has
    /// enumerated below the device (composite: below the `&MI_xx` child).
    fn interface_facts(
        physical: u32,
        interfaces: Option<&Vec<InterfaceTriple>>,
    ) -> Vec<UsbInterfaceFacts> {
        let Some(interfaces) = interfaces else {
            return Vec::new();
        };
        let below = children(physical);
        let composite = below
            .as_ref()
            .is_some_and(|nodes| nodes.iter().any(|(id, _)| interface_number(id).is_some()));
        interfaces
            .iter()
            .map(|&(number, class, subclass, protocol)| {
                let hid_collections = if class != 0x03 {
                    Vec::new()
                } else if composite {
                    let nodes = below.as_deref().unwrap_or_default();
                    let mut collections = Vec::new();
                    for (_, node) in nodes
                        .iter()
                        .filter(|(id, _)| interface_number(id) == Some(number))
                    {
                        collections.extend(collection_ids(children(*node)));
                    }
                    collections
                } else if interfaces.len() == 1 {
                    collection_ids(below.clone())
                } else {
                    Vec::new()
                };
                UsbInterfaceFacts {
                    class,
                    subclass,
                    protocol,
                    hid_collections,
                }
            })
            .collect()
    }

    /// Hardware ids of each HID collection node. An unreadable child list
    /// yields one empty collection, which classifies as plain HID.
    fn collection_ids(nodes: Option<Vec<(String, u32)>>) -> Vec<Vec<String>> {
        match nodes {
            Some(nodes) => nodes.iter().map(|&(_, node)| hardware_ids(node)).collect(),
            None => vec![Vec::new()],
        }
    }

    /// Instance ids and devnodes of a node's children; `None` when the list
    /// cannot be read completely.
    fn children(devinst: u32) -> Option<Vec<(String, u32)>> {
        let mut found = Vec::new();
        let mut child = 0;
        let mut status = unsafe { CM_Get_Child(&mut child, devinst, 0) };
        while status == CR_SUCCESS {
            if found.len() == MAX_CHILDREN {
                return None;
            }
            found.push((device_id(child)?, child));
            let current = child;
            status = unsafe { CM_Get_Sibling(&mut child, current, 0) };
        }
        (status == CR_NO_SUCH_DEVNODE).then_some(found)
    }

    fn device_id(devinst: u32) -> Option<String> {
        let mut id = [0u16; MAX_DEVICE_ID_LEN as usize];
        if unsafe { CM_Get_Device_IDW(devinst, &mut id, 0) } != CR_SUCCESS {
            return None;
        }
        let end = id.iter().position(|&unit| unit == 0)?;
        Some(String::from_utf16_lossy(&id[..end]))
    }

    /// Every entry of the node's REG_MULTI_SZ hardware-id list.
    fn hardware_ids(devinst: u32) -> Vec<String> {
        match devnode_property(devinst, CM_DRP_HARDWAREID, 4096) {
            Some((kind, bytes)) if kind == REG_MULTI_SZ.0 => {
                let units: Vec<u16> = bytes
                    .chunks_exact(2)
                    .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                    .collect();
                split_multi_sz(&units)
            }
            _ => Vec::new(),
        }
    }

    /// The name shown to the owner: the device's own product string, then
    /// the localized name Windows shows in Device Manager.
    fn device_name(physical: u32) -> String {
        let product = devnode_text(physical, &DEVPKEY_Device_BusReportedDeviceDesc);
        let name = devnode_text(physical, &DEVPKEY_NAME);
        display_name(product.as_deref(), name.as_deref(), None)
    }

    fn devnode_text(devinst: u32, key: &DEVPROPKEY) -> Option<String> {
        let mut kind = DEVPROPTYPE::default();
        let mut text = [0u16; 512];
        let mut bytes = size_of_val(&text) as u32;
        let status = unsafe {
            CM_Get_DevNode_PropertyW(
                devinst,
                key,
                &mut kind,
                Some(text.as_mut_ptr().cast()),
                &mut bytes,
                0,
            )
        };
        if status != CR_SUCCESS || kind != DEVPROP_TYPE_STRING {
            return None;
        }
        let units = &text[..(bytes as usize / 2).min(text.len())];
        let end = units
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(units.len());
        Some(String::from_utf16_lossy(&units[..end]))
    }

    /// Read a devnode registry property into a bounded buffer.
    fn devnode_property(devinst: u32, property: u32, cap: usize) -> Option<(u32, Vec<u8>)> {
        let mut kind = 0u32;
        let mut bytes = cap as u32;
        let mut buffer = vec![0u8; cap];
        let status = unsafe {
            CM_Get_DevNode_Registry_PropertyW(
                devinst,
                property,
                Some(&mut kind),
                Some(buffer.as_mut_ptr().cast()),
                &mut bytes,
                0,
            )
        };
        if status != CR_SUCCESS {
            return None;
        }
        buffer.truncate(bytes as usize);
        Some((kind, buffer))
    }

    fn interface_detail(
        set: &DeviceSet,
        interface: &SP_DEVICE_INTERFACE_DATA,
    ) -> Result<(u32, Fingerprint), UsbGateFault> {
        const HEADER: usize = offset_of!(SP_DEVICE_INTERFACE_DETAIL_DATA_W, DevicePath);
        // DWORD-aligned stack storage with space for the SDK header and bounded path.
        let mut data = [0u32; 1 + MAX_LINK / 2];
        data[0] = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
        let mut node = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        let mut required = 0;
        unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                set.0,
                interface,
                Some(data.as_mut_ptr().cast()),
                size_of_val(&data) as u32,
                Some(&mut required),
                Some(&mut node),
            )
        }
        .map_err(|error| {
            if error.code() == HRESULT::from_win32(ERROR_INSUFFICIENT_BUFFER.0) {
                UsbGateFault::InventoryLimit
            } else {
                UsbGateFault::Monitor
            }
        })?;
        let bytes = required as usize;
        if !(HEADER + 2..=size_of_val(&data)).contains(&bytes) || (bytes - HEADER) % 2 != 0 {
            return Err(UsbGateFault::Monitor);
        }
        let link = unsafe {
            std::slice::from_raw_parts(
                data.as_ptr().cast::<u8>().add(HEADER).cast::<u16>(),
                (bytes - HEADER) / 2,
            )
        };
        Ok((
            node.DevInst,
            digest(b"interface", link).ok_or(UsbGateFault::Monitor)?,
        ))
    }

    fn physical_identity(
        mut devinst: u32,
    ) -> Result<(u32, Fingerprint, Option<Fingerprint>, String), UsbGateFault> {
        for _ in 0..MAX_USB_PARENT_DEPTH {
            let mut id = [0u16; MAX_DEVICE_ID_LEN as usize];
            let status = unsafe { CM_Get_Device_IDW(devinst, &mut id, 0) };
            if status == CR_BUFFER_SMALL {
                return Err(UsbGateFault::InventoryLimit);
            }
            if status != CR_SUCCESS {
                return Err(UsbGateFault::Monitor);
            }
            let end = id
                .iter()
                .position(|&unit| unit == 0)
                .ok_or(UsbGateFault::Monitor)?;
            for unit in &mut id[..end] {
                *unit = ascii_upper(*unit).ok_or(UsbGateFault::Monitor)?;
            }
            let mut segments = id[..end].split(|&unit| unit == u16::from(b'\\'));
            let (Some(bus), Some(hardware), Some(instance), None) = (
                segments.next(),
                segments.next(),
                segments.next(),
                segments.next(),
            ) else {
                return Err(UsbGateFault::Monitor);
            };
            if !equals_ascii(bus, b"USB") || hardware.is_empty() || instance.is_empty() {
                return Err(UsbGateFault::Monitor);
            }
            if hardware
                .windows(4)
                .any(|piece| equals_ascii(piece, b"&MI_"))
            {
                let mut parent = 0;
                if unsafe { CM_Get_Parent(&mut parent, devinst, 0) } != CR_SUCCESS
                    || parent == devinst
                {
                    return Err(UsbGateFault::Monitor);
                }
                devinst = parent;
                continue;
            }
            let key = digest(b"instance", &id).ok_or(UsbGateFault::Monitor)?;
            let durable = if unique_instance(devinst)? {
                Some(digest(b"device", &id).ok_or(UsbGateFault::Monitor)?)
            } else {
                // No proof of stable topology: permit connection approval only.
                None
            };
            return Ok((devinst, key, durable, String::from_utf16_lossy(&id[..end])));
        }
        Err(UsbGateFault::Monitor)
    }

    fn unique_instance(devinst: u32) -> Result<bool, UsbGateFault> {
        let mut capabilities = 0u32;
        let mut kind = 0;
        let mut bytes = size_of::<u32>() as u32;
        let status = unsafe {
            CM_Get_DevNode_Registry_PropertyW(
                devinst,
                CM_DRP_CAPABILITIES,
                Some(&mut kind),
                Some((&mut capabilities as *mut u32).cast()),
                &mut bytes,
                0,
            )
        };
        match status {
            CR_SUCCESS if kind == REG_DWORD.0 && bytes == size_of::<u32>() as u32 => {
                Ok(capabilities & CM_DEVCAP_UNIQUEID.0 != 0)
            }
            CR_NO_SUCH_VALUE => Ok(false),
            _ => Err(UsbGateFault::Monitor),
        }
    }

    fn equals_ascii(wide: &[u16], ascii: &[u8]) -> bool {
        wide.len() == ascii.len()
            && wide
                .iter()
                .copied()
                .eq(ascii.iter().copied().map(u16::from))
    }

    fn ascii_upper(unit: u16) -> Option<u16> {
        let byte = u8::try_from(unit).ok()?;
        byte.is_ascii_graphic()
            .then(|| u16::from(byte.to_ascii_uppercase()))
    }

    fn digest(domain: &[u8], value: &[u16]) -> Option<Fingerprint> {
        let end = value.iter().position(|&unit| unit == 0)?;
        if end == 0 {
            return None;
        }
        let mut hash = Sha256::new();
        hash.update(b"PaintKiDukaan USB v1\0");
        hash.update(domain);
        hash.update([0]);
        for &unit in &value[..end] {
            hash.update(ascii_upper(unit)?.to_le_bytes());
        }
        Some(hash.finalize().into())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        #[ignore = "read-only Windows Configuration Manager/SetupAPI smoke"]
        fn windows_registration_inventory_smoke() {
            let (events, _rx) = mpsc::sync_channel(MAX_EVENTS);
            let input = Arc::new(Input {
                gate: Arc::new(UsbGate::new()),
                events,
                stopped: AtomicBool::new(false),
            });
            let registration =
                Registration::new(input.clone()).expect("USB notification registration");
            inventory().expect("present USB interface inventory");
            input.stop();
            assert!(input.begin().is_none());
            drop(registration);
            assert_eq!(Arc::strong_count(&input), 1, "callback context leaked");
        }
    }
}
