//! Process-local USB admission and owner review. Durable trust is supplied by auth.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::security::usb_classify::{UsbDeviceClass, UsbDeviceDescriptor};

pub type Fingerprint = [u8; 32];
pub type DurableTrust = Result<BTreeSet<Fingerprint>, UsbGateFault>;

pub(crate) const MAX_DEVICES: usize = 128;
#[cfg(any(target_os = "windows", test))]
pub(crate) const MAX_INTERFACES: usize = 256;
const OPEN: u64 = 1;
const EPOCH: u64 = 1 << 32;
const TERMINAL: u64 = (u32::MAX as u64) << 32;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UsbGateFault {
    Monitor,
    Keystore,
    InventoryLimit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UsbGateState {
    Unsupported,
    Checking,
    Ready,
    ApprovalRequired,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RememberScope {
    Device,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PendingAttachment {
    pub attachment_id: String,
    pub label: String,
    pub device_class: UsbDeviceClass,
    pub remember_scope: Option<RememberScope>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct UsbGateStatus {
    pub state: UsbGateState,
    pub revision: String,
    pub fault: Option<UsbGateFault>,
    pub pending: Vec<PendingAttachment>,
    pub incident_review_required: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GateError {
    Stale,
    InvalidSelection,
    Unavailable,
}

pub struct ApprovalStage {
    revision: String,
    attachment_ids: BTreeSet<String>,
    rememberable: BTreeMap<String, RememberCandidate>,
}

impl ApprovalStage {
    pub fn remembered_candidate(&self, attachment_id: &str) -> Option<&RememberCandidate> {
        self.rememberable.get(attachment_id)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RememberCandidate {
    pub fingerprint: Fingerprint,
    pub scope: RememberScope,
    pub label: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg(any(target_os = "windows", test))]
pub(crate) enum Observation {
    Arrival(Fingerprint),
    Removal(Fingerprint),
}

#[derive(Clone, Debug, Eq)]
pub(crate) struct SeenDevice {
    pub durable: Option<Fingerprint>,
    /// Interface link digests. Always present so the identity comparison
    /// below is the same on every platform.
    pub links: BTreeSet<Fingerprint>,
    /// Readable identity shown to the owner during review.
    pub descriptor: UsbDeviceDescriptor,
}

impl PartialEq for SeenDevice {
    /// Identity comparison only: the durable fingerprint and the interface
    /// links. The readable name and class are descriptive metadata — a
    /// renamed device is the same device and must not invalidate an approval.
    fn eq(&self, other: &Self) -> bool {
        self.durable == other.durable && self.links == other.links
    }
}

/// Test helper: a device that always needs owner review.
#[cfg(test)]
pub(crate) fn reviewed_device(
    durable: Option<Fingerprint>,
    links: BTreeSet<Fingerprint>,
) -> SeenDevice {
    SeenDevice {
        durable,
        links,
        descriptor: UsbDeviceDescriptor {
            name: "USB Mass Storage Device".into(),
            class: UsbDeviceClass::Storage,
            auto_allowed: false,
        },
    }
}

#[cfg(any(target_os = "windows", test))]
pub(crate) type Inventory = BTreeMap<Fingerprint, SeenDevice>;

struct Attachment {
    device: SeenDevice,
    handle: String,
    approved: bool,
}

struct State {
    trust: DurableTrust,
    trust_loaded: bool,
    attachments: BTreeMap<Fingerprint, Attachment>,
    observed_epoch: Option<u64>,
    fault: Option<UsbGateFault>,
    incident: bool,
    /// Counts incident causes not already shown as a pending attachment.
    /// Bound into the revision, so a staged approval cannot clear an
    /// incident raised after the owner's decision.
    incidents: u64,
    notifying: bool,
}

impl State {
    fn raise_incident(&mut self) {
        self.incident = true;
        self.incidents = self.incidents.wrapping_add(1);
    }
}

pub struct UsbGate {
    supported: bool,
    nonce: String,
    // Upper bits: native event epoch. Lower bits: policy version and admission.
    // Closing or publishing admission must change/check the whole word.
    word: AtomicU64,
    state: Mutex<State>,
    // Signalled when a scan settles, so `wait_for_scan` need not poll.
    scanned: Condvar,
}

impl Default for UsbGate {
    fn default() -> Self {
        Self::new()
    }
}

impl UsbGate {
    pub fn new() -> Self {
        Self::for_platform(cfg!(target_os = "windows"))
    }

    #[cfg(test)]
    pub(crate) fn for_test() -> Self {
        Self::for_platform(true)
    }

    fn for_platform(supported: bool) -> Self {
        let nonce = random_handle();
        let rng_failed = supported && nonce.is_err();
        Self {
            supported,
            nonce: nonce.unwrap_or_default(),
            word: AtomicU64::new(if rng_failed {
                TERMINAL
            } else if supported {
                EPOCH
            } else {
                OPEN
            }),
            state: Mutex::new(State {
                trust: Err(UsbGateFault::Keystore),
                trust_loaded: false,
                attachments: BTreeMap::new(),
                observed_epoch: None,
                fault: rng_failed.then_some(UsbGateFault::Monitor),
                incident: false,
                incidents: 0,
                notifying: false,
            }),
            scanned: Condvar::new(),
        }
    }

    pub fn snapshot(&self) -> UsbGateStatus {
        let state = self.state.lock();
        self.status(&state, self.word.load(SeqCst))
    }

    pub fn native_epoch(&self) -> u64 {
        self.word.load(SeqCst) / EPOCH
    }

    /// Waits up to `limit` while a native event is still being scanned. An
    /// unscanned event cannot be classified, so approval checks still fail
    /// closed if the scan does not finish in time.
    pub fn wait_for_scan(&self, limit: std::time::Duration) {
        // Short slices also catch a lock-free close to terminal, which is not signalled.
        const RECHECK: std::time::Duration = std::time::Duration::from_millis(100);
        let deadline = std::time::Instant::now() + limit;
        let mut state = self.state.lock();
        while self.scanning(&state, self.word.load(SeqCst)) {
            let now = std::time::Instant::now();
            if now >= deadline {
                break;
            }
            self.scanned
                .wait_for(&mut state, (deadline - now).min(RECHECK));
        }
    }

    /// A native event has not been scanned yet, or its incident is still being
    /// announced. This is the `Checking` state.
    fn scanning(&self, state: &State, word: u64) -> bool {
        self.supported
            && word < TERMINAL
            && (state.observed_epoch != Some(word / EPOCH) || state.notifying)
    }

    pub fn admission(&self) -> Option<u64> {
        let word = self.word.load(SeqCst);
        (word & OPEN != 0).then_some(word)
    }

    pub fn admission_is_current(&self, ticket: u64) -> bool {
        self.admission() == Some(ticket)
    }

    pub fn set_durable_trust(&self, trust: DurableTrust) {
        if !self.supported {
            return;
        }
        let mut state = self.state.lock();
        if state.trust_loaded && state.trust == trust {
            return;
        }
        let word = self.advance_policy();
        let mut lost_trust = false;
        let State {
            trust: previous,
            attachments,
            ..
        } = &mut *state;
        for attachment in attachments.values_mut() {
            let key = attachment.device.durable;
            if trust.is_err() || (trusted(previous, key) && !trusted(&trust, key)) {
                // An auto-allowed keyboard or mouse never needed trust, so
                // losing it is not an incident.
                if !attachment.device.descriptor.auto_allowed {
                    lost_trust |= attachment.approved || trusted(previous, key);
                }
                attachment.approved = false;
            }
        }
        if lost_trust {
            state.raise_incident();
        }
        state.trust = trust;
        state.trust_loaded = true;
        self.publish(&state, word);
    }

    #[cfg(any(target_os = "windows", test))]
    pub(crate) fn trust_loaded(&self) -> bool {
        self.state.lock().trust_loaded
    }

    pub fn invalidate_ephemeral(&self) {
        if !self.supported {
            return;
        }
        let mut state = self.state.lock();
        let word = self.advance_policy();
        if renew_handles(&mut state).is_err() {
            fail_state(&mut state, UsbGateFault::Monitor);
            self.close_terminal();
        } else if state.attachments.values().any(|entry| {
            !entry.device.descriptor.auto_allowed && !trusted(&state.trust, entry.device.durable)
        }) {
            state.raise_incident();
        }
        self.publish(&state, word);
    }

    pub fn stage_approval(
        &self,
        revision: &str,
        attachment_ids: &[String],
    ) -> Result<ApprovalStage, GateError> {
        let state = self.state.lock();
        let ids = checked_ids(attachment_ids)?;
        self.check_pending(&state, self.word.load(SeqCst), revision, &ids)?;
        let rememberable = state
            .attachments
            .values()
            .filter(|entry| ids.contains(&entry.handle))
            .filter_map(|entry| {
                entry.device.durable.map(|fingerprint| {
                    (
                        entry.handle.clone(),
                        RememberCandidate {
                            fingerprint,
                            scope: RememberScope::Device,
                            label: entry.device.descriptor.name.clone(),
                        },
                    )
                })
            })
            .collect();
        Ok(ApprovalStage {
            revision: revision.into(),
            attachment_ids: ids,
            rememberable,
        })
    }

    pub fn validate_stage(&self, stage: &ApprovalStage) -> bool {
        let state = self.state.lock();
        self.check_pending(
            &state,
            self.word.load(SeqCst),
            &stage.revision,
            &stage.attachment_ids,
        )
        .is_ok()
    }

    /// Integrator authenticates the real owner and commits any durable change first.
    pub fn approve(
        &self,
        stage: ApprovalStage,
        durable: Option<DurableTrust>,
    ) -> Result<u64, GateError> {
        let mut state = self.state.lock();
        let word = self.word.load(SeqCst);
        self.check_pending(&state, word, &stage.revision, &stage.attachment_ids)?;
        if let Some(ref trust) = durable {
            let old = state.trust.as_ref().map_err(|_| GateError::Unavailable)?;
            let new = trust.as_ref().map_err(|_| GateError::Unavailable)?;
            if !old.is_subset(new)
                || new.difference(old).any(|key| {
                    !stage
                        .rememberable
                        .values()
                        .any(|entry| &entry.fingerprint == key)
                })
            {
                return Err(GateError::InvalidSelection);
            }
        }
        let next = next_policy(word);
        if next == TERMINAL {
            self.close_terminal();
            return Err(GateError::Unavailable);
        }
        // Claim this revision before changing approvals. An interrupt after this
        // point closes the next revision and prevents this operation publishing it.
        self.word
            .compare_exchange(word, next, SeqCst, SeqCst)
            .map_err(|_| GateError::Stale)?;
        if let Some(trust) = durable {
            state.trust = trust;
        }
        for entry in state.attachments.values_mut() {
            if stage.attachment_ids.contains(&entry.handle) {
                entry.approved = true;
            }
        }
        state.incident = false;
        self.publish(&state, next).ok_or(GateError::Stale)
    }

    pub fn revoke(&self, fingerprint: &Fingerprint) -> Result<(), GateError> {
        let mut state = self.state.lock();
        let trust = state.trust.as_mut().map_err(|_| GateError::Unavailable)?;
        if !trust.contains(fingerprint) {
            return Err(GateError::InvalidSelection);
        }
        let word = self.advance_policy();
        trust.remove(fingerprint);
        let mut present = false;
        for entry in state.attachments.values_mut() {
            if entry.device.durable.as_ref() == Some(fingerprint) {
                entry.approved = false;
                present = true;
            }
        }
        if present {
            state.raise_incident();
        }
        self.publish(&state, word);
        Ok(())
    }

    #[cfg(any(target_os = "windows", test))]
    pub(crate) fn interrupt(&self) -> Option<u64> {
        #[allow(deprecated, reason = "try_update requires Rust 1.95; MSRV is 1.85")]
        let before = self
            .word
            .fetch_update(SeqCst, SeqCst, |word| {
                (EPOCH..TERMINAL)
                    .contains(&word)
                    .then(|| ((word / EPOCH) + 1) * EPOCH)
            })
            .ok()?;
        let epoch = before / EPOCH + 1;
        (epoch < TERMINAL / EPOCH).then_some(epoch)
    }

    pub(crate) fn close_terminal(&self) {
        if self.supported {
            self.word.fetch_max(TERMINAL, SeqCst);
        }
    }

    #[cfg(any(target_os = "windows", test))]
    pub(crate) fn is_terminal(&self) -> bool {
        self.word.load(SeqCst) >= TERMINAL
    }

    #[cfg(any(target_os = "windows", test))]
    pub(crate) fn fail_monitor(&self, fault: UsbGateFault) {
        self.close_terminal();
        let mut state = self.state.lock();
        fail_state(&mut state, fault);
        self.scanned.notify_all();
    }

    #[cfg(any(target_os = "windows", test))]
    pub(crate) fn sweep_changed(
        &self,
        epoch: u64,
        inventory: &Inventory,
    ) -> Result<Option<bool>, UsbGateFault> {
        let state = self.state.lock();
        let word = self.word.load(SeqCst);
        if word >= TERMINAL || word / EPOCH != epoch || state.observed_epoch != Some(epoch) {
            return Ok(None);
        }
        check_inventory(inventory)?;
        Ok(Some(
            state.attachments.len() != inventory.len()
                || state
                    .attachments
                    .iter()
                    .any(|(key, entry)| inventory.get(key) != Some(&entry.device)),
        ))
    }

    /// A successful scan covers every event through `epoch`. A stale scan does
    /// not consume those events. The worker must retry with the same history.
    #[cfg(any(target_os = "windows", test))]
    pub(crate) fn reconcile(
        &self,
        epoch: u64,
        inventory: Inventory,
        observations: &[Observation],
        continuity_lost: bool,
    ) -> Result<Option<bool>, UsbGateFault> {
        let mut state = self.state.lock();
        let word = self.word.load(SeqCst);
        if word >= TERMINAL || word / EPOCH != epoch {
            return Ok(None);
        }
        check_inventory(&inventory)?;

        let mut by_link = BTreeMap::new();
        for (key, device) in &inventory {
            for link in &device.links {
                by_link.insert(*link, *key);
            }
        }
        let mut invalidated = BTreeSet::new();
        let mut last_by_link = BTreeMap::new();
        let mut incident = continuity_lost;
        // An incident cause other than an attachment still pending under its
        // existing handle. Only this one invalidates a staged approval.
        let mut fresh = continuity_lost;
        // Links owned only by an auto-allowed keyboard or mouse, before or
        // after this batch. A benign device that flaps, including on its first
        // arrival, must not raise an incident. A link that any reviewed device
        // owned or owns is never benign.
        let mut benign_links: BTreeSet<Fingerprint> = BTreeSet::new();
        let mut reviewed_links: BTreeSet<Fingerprint> = BTreeSet::new();
        for device in state
            .attachments
            .values()
            .map(|entry| &entry.device)
            .chain(inventory.values())
        {
            if device.descriptor.auto_allowed {
                benign_links.extend(device.links.iter().copied());
            } else {
                reviewed_links.extend(device.links.iter().copied());
            }
        }
        benign_links.retain(|link| !reviewed_links.contains(link));
        for &observation in observations {
            let link = match observation {
                Observation::Arrival(link) | Observation::Removal(link) => link,
            };
            if let Some((key, _)) = state
                .attachments
                .iter()
                .find(|(_, previous)| previous.device.links.contains(&link))
            {
                invalidated.insert(*key);
            }
            // A removed or replaced arrival cannot be proved trusted by the final scan.
            if matches!(
                last_by_link.insert(link, observation),
                Some(Observation::Arrival(_))
            ) && !benign_links.contains(&link)
            {
                incident = true;
                fresh = true;
            }
        }
        for (link, observation) in last_by_link {
            let present = by_link.get(&link);
            match observation {
                Observation::Arrival(_) => {
                    if let Some(key) = present {
                        invalidated.insert(*key);
                    }
                    let device = present.map(|key| &inventory[key]);
                    let durable = device.and_then(|device| device.durable);
                    let benign = device.is_some_and(|device| device.descriptor.auto_allowed);
                    if !benign && !trusted(&state.trust, durable) {
                        incident = true;
                        fresh = true;
                    }
                }
                Observation::Removal(_) => {
                    // A final removal must not still be present. This also
                    // catches an unobserved replacement using the same link.
                    if present.is_some() {
                        return Err(UsbGateFault::Monitor);
                    }
                }
            }
        }

        if state.observed_epoch.is_some() && !continuity_lost {
            // Unexplained new links or vanished links are loss of observation.
            let touched: BTreeSet<_> = observations
                .iter()
                .map(|event| match event {
                    Observation::Arrival(link) | Observation::Removal(link) => *link,
                })
                .collect();
            let previous: BTreeSet<_> = state
                .attachments
                .values()
                .flat_map(|entry| entry.device.links.iter().copied())
                .collect();
            let current: BTreeSet<_> = by_link.keys().copied().collect();
            if previous
                .symmetric_difference(&current)
                .any(|link| !touched.contains(link))
            {
                return Err(UsbGateFault::Monitor);
            }
            for (key, entry) in &state.attachments {
                if let Some(current) = inventory.get(key) {
                    if entry.device.durable != current.durable {
                        return Err(UsbGateFault::Monitor);
                    }
                }
            }
        }

        let mut attachments = BTreeMap::new();
        let mut handles = BTreeSet::new();
        for (key, device) in inventory {
            let keep = state.attachments.get(&key).filter(|entry| {
                !continuity_lost && !invalidated.contains(&key) && entry.device == device
            });
            let kept = keep.is_some();
            let (handle, approved) = match keep {
                Some(entry) => (entry.handle.clone(), entry.approved),
                None => (random_handle()?, false),
            };
            if !handles.insert(handle.clone()) {
                return Err(UsbGateFault::Monitor);
            }
            if !approved
                && !device.descriptor.auto_allowed
                && !trusted(&state.trust, device.durable)
            {
                incident = true;
                fresh |= !kept;
            }
            attachments.insert(
                key,
                Attachment {
                    device,
                    handle,
                    approved,
                },
            );
        }
        // The CAS is also needed while remaining closed: don't consume history
        // or replace attachment handles if a new native event superseded this scan.
        if self
            .word
            .compare_exchange(word, word & !OPEN, SeqCst, SeqCst)
            .is_err()
        {
            return Ok(None);
        }
        state.observed_epoch = Some(epoch);
        state.attachments = attachments;
        state.incident |= incident;
        if fresh {
            state.raise_incident();
        }
        state.notifying = incident;
        self.publish(&state, word & !OPEN);
        self.scanned.notify_all();
        Ok(Some(incident))
    }

    #[cfg(any(target_os = "windows", test))]
    pub(crate) fn finish_incident_notification(&self, epoch: u64) {
        let mut state = self.state.lock();
        if state.observed_epoch == Some(epoch) {
            state.notifying = false;
            self.scanned.notify_all();
        }
    }

    fn advance_policy(&self) -> u64 {
        #[allow(deprecated, reason = "try_update requires Rust 1.95; MSRV is 1.85")]
        match self
            .word
            .fetch_update(SeqCst, SeqCst, |word| Some(next_policy(word)))
        {
            Ok(before) | Err(before) => next_policy(before),
        }
    }

    fn publish(&self, state: &State, word: u64) -> Option<u64> {
        if word < TERMINAL
            && state.observed_epoch == Some(word / EPOCH)
            && state.fault.is_none()
            && state.trust.is_ok()
            && !state.notifying
            && !state.incident
            && state.attachments.values().all(|entry| {
                entry.approved
                    || entry.device.descriptor.auto_allowed
                    || trusted(&state.trust, entry.device.durable)
            })
        {
            self.word
                .compare_exchange(word, word | OPEN, SeqCst, SeqCst)
                .ok()?;
            return Some(word | OPEN);
        }
        None
    }

    fn status(&self, state: &State, word: u64) -> UsbGateStatus {
        let pending = self.pending(state);
        let mut status = UsbGateStatus {
            state: UsbGateState::Checking,
            revision: self.revision(state, &pending),
            fault: None,
            pending: Vec::new(),
            incident_review_required: state.incident || word >= TERMINAL,
        };
        if !self.supported {
            status.state = UsbGateState::Unsupported;
        } else if word >= TERMINAL {
            status.state = UsbGateState::Unavailable;
            status.fault = Some(state.fault.unwrap_or(UsbGateFault::Monitor));
        } else if self.scanning(state, word) {
            // Inventory is stale, including any previous approval handles.
        } else if let Err(fault) = state.trust {
            status.state = UsbGateState::Unavailable;
            status.fault = Some(fault);
        } else if word & OPEN != 0 {
            status.state = UsbGateState::Ready;
        } else {
            status.state = UsbGateState::ApprovalRequired;
            status.pending = pending;
        }
        status
    }

    /// The attachments that still need an owner decision.
    ///
    /// Auto-allowed devices (keyboards and mice) are never listed: they do
    /// not require review and do not hold the gate closed.
    fn pending(&self, state: &State) -> Vec<PendingAttachment> {
        state
            .attachments
            .values()
            .filter(|entry| !entry.approved && !trusted(&state.trust, entry.device.durable))
            .filter(|entry| !entry.device.descriptor.auto_allowed)
            .map(|entry| PendingAttachment {
                attachment_id: entry.handle.clone(),
                label: entry.device.descriptor.name.clone(),
                device_class: entry.device.descriptor.class,
                remember_scope: entry.device.durable.map(|_| RememberScope::Device),
            })
            .collect()
    }

    /// The revision binds an approval to the exact pending set and incident
    /// count, NOT to the monitor epoch. A benign native event (a keyboard
    /// re-plug, an identical rescan) must not invalidate an owner's staged
    /// approval; a changed pending set or any new incident does.
    fn revision(&self, state: &State, pending: &[PendingAttachment]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(b"PaintKiDukaan USB revision v2\0");
        hasher.update(state.incidents.to_le_bytes());
        for item in pending {
            hasher.update(item.attachment_id.as_bytes());
            hasher.update([0]);
        }
        format!("{}-{}", self.nonce, hex::encode(&hasher.finalize()[..8]))
    }

    fn check_pending(
        &self,
        state: &State,
        word: u64,
        revision: &str,
        ids: &BTreeSet<String>,
    ) -> Result<(), GateError> {
        if word >= TERMINAL || state.trust.is_err() {
            return Err(GateError::Unavailable);
        }
        if state.observed_epoch != Some(word / EPOCH) {
            return Err(GateError::Stale);
        }
        let pending = self.pending(state);
        if revision != self.revision(state, &pending) {
            return Err(GateError::Stale);
        }
        if self.status(state, word).state != UsbGateState::ApprovalRequired
            || (pending.is_empty() && !state.incident)
            || pending.len() != ids.len()
            || pending
                .iter()
                .any(|item| !ids.contains(&item.attachment_id))
        {
            return Err(GateError::InvalidSelection);
        }
        Ok(())
    }
}

fn next_policy(word: u64) -> u64 {
    if word >= TERMINAL || (word as u32) & !1 == u32::MAX - 1 {
        TERMINAL
    } else {
        (word & !OPEN) + 2
    }
}

fn trusted(trust: &DurableTrust, fingerprint: Option<Fingerprint>) -> bool {
    fingerprint.is_some_and(|key| trust.as_ref().is_ok_and(|store| store.contains(&key)))
}

fn random_handle() -> Result<String, UsbGateFault> {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes).map_err(|_| UsbGateFault::Monitor)?;
    Ok(hex::encode(bytes))
}

fn checked_ids(ids: &[String]) -> Result<BTreeSet<String>, GateError> {
    if ids.len() > MAX_DEVICES || ids.iter().any(|id| id.len() != 32) {
        return Err(GateError::InvalidSelection);
    }
    let unique: BTreeSet<_> = ids.iter().cloned().collect();
    if unique.len() != ids.len() {
        return Err(GateError::InvalidSelection);
    }
    Ok(unique)
}

#[cfg(any(target_os = "windows", test))]
fn check_inventory(inventory: &Inventory) -> Result<(), UsbGateFault> {
    if inventory.len() > MAX_DEVICES {
        return Err(UsbGateFault::InventoryLimit);
    }
    let mut durable = BTreeSet::new();
    let mut links = BTreeSet::new();
    for entry in inventory.values() {
        if entry.links.is_empty()
            || entry.durable.is_some_and(|key| !durable.insert(key))
            || entry.links.iter().any(|link| !links.insert(*link))
        {
            return Err(UsbGateFault::Monitor);
        }
        if links.len() > MAX_INTERFACES {
            return Err(UsbGateFault::InventoryLimit);
        }
    }
    Ok(())
}

fn renew_handles(state: &mut State) -> Result<(), UsbGateFault> {
    let mut handles = BTreeSet::new();
    for entry in state.attachments.values_mut() {
        entry.handle = random_handle()?;
        if !handles.insert(entry.handle.clone()) {
            return Err(UsbGateFault::Monitor);
        }
        entry.approved = false;
    }
    Ok(())
}

fn fail_state(state: &mut State, fault: UsbGateFault) {
    state.raise_incident();
    state.fault = Some(fault);
    state.attachments.clear();
    state.observed_epoch = None;
    state.notifying = false;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u8) -> Fingerprint {
        [n; 32]
    }

    fn gate(trust: &[u8]) -> UsbGate {
        let gate = UsbGate::for_test();
        assert_eq!(gate.snapshot().state, UsbGateState::Checking);
        assert_eq!(gate.admission(), None);
        assert!(!gate.trust_loaded());
        gate.set_durable_trust(Ok(trust.iter().copied().map(key).collect()));
        assert!(gate.trust_loaded());
        gate
    }

    fn descriptor(name: &str, class: UsbDeviceClass, auto_allowed: bool) -> UsbDeviceDescriptor {
        UsbDeviceDescriptor {
            name: name.to_string(),
            class,
            auto_allowed,
        }
    }

    /// A device that needs owner review.
    fn device(node: u8, durable: Option<u8>, links: &[u8]) -> Inventory {
        BTreeMap::from([(
            key(node),
            SeenDevice {
                durable: durable.map(key),
                links: links.iter().copied().map(key).collect(),
                descriptor: descriptor("USB Mass Storage Device", UsbDeviceClass::Storage, false),
            },
        )])
    }

    /// A keyboard: auto-allowed, never listed for review.
    fn keyboard(node: u8, durable: Option<u8>, links: &[u8]) -> Inventory {
        BTreeMap::from([(
            key(node),
            SeenDevice {
                durable: durable.map(key),
                links: links.iter().copied().map(key).collect(),
                descriptor: descriptor("USB Keyboard", UsbDeviceClass::Keyboard, true),
            },
        )])
    }

    /// A keyboard that also exposes a disk: needs review.
    fn mixed_keyboard(node: u8, durable: Option<u8>, links: &[u8]) -> Inventory {
        BTreeMap::from([(
            key(node),
            SeenDevice {
                durable: durable.map(key),
                links: links.iter().copied().map(key).collect(),
                descriptor: descriptor("USB Composite Device", UsbDeviceClass::Mixed, false),
            },
        )])
    }

    fn scan(gate: &UsbGate, inventory: Inventory, events: &[Observation], lost: bool) -> bool {
        let epoch = gate.native_epoch();
        let incident = gate
            .reconcile(epoch, inventory, events, lost)
            .unwrap()
            .unwrap();
        gate.finish_incident_notification(epoch);
        incident
    }

    fn stage(gate: &UsbGate) -> ApprovalStage {
        let status = gate.snapshot();
        let ids: Vec<_> = status
            .pending
            .into_iter()
            .map(|item| item.attachment_id)
            .collect();
        gate.stage_approval(&status.revision, &ids).unwrap()
    }

    #[test]
    fn wait_for_scan_wakes_when_the_scan_lands_and_gives_up_at_the_limit() {
        use std::time::{Duration, Instant};
        let gate = std::sync::Arc::new(gate(&[]));
        let started = Instant::now();
        gate.wait_for_scan(Duration::from_millis(250));
        assert!(started.elapsed() >= Duration::from_millis(250));
        assert_eq!(gate.snapshot().state, UsbGateState::Checking);

        let scanner = {
            let gate = gate.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(50));
                scan(&gate, Inventory::new(), &[], false);
            })
        };
        let started = Instant::now();
        gate.wait_for_scan(Duration::from_secs(30));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(gate.snapshot().state, UsbGateState::Ready);
        scanner.join().unwrap();
    }

    #[test]
    fn interrupt_rejects_old_inventory_publication_and_old_admission_ticket() {
        let gate = gate(&[3]);
        assert!(!scan(&gate, Inventory::new(), &[], false));
        let old = gate.admission().unwrap();
        let scanning = gate.interrupt().unwrap();
        let new = gate.interrupt().unwrap();
        assert!(new > scanning);
        assert_eq!(gate.publish(&gate.state.lock(), old & !OPEN), None);
        assert_eq!(
            gate.reconcile(scanning, Inventory::new(), &[], false),
            Ok(None)
        );
        assert!(!gate.admission_is_current(old));
        assert!(scan(
            &gate,
            device(2, None, &[4]),
            &[Observation::Arrival(key(4))],
            false
        ));
        assert_eq!(gate.admission(), None);
    }

    /// A keyboard or mouse never needs owner review: it is not listed, it
    /// raises no incident, and it does not close the gate.
    #[test]
    fn auto_allowed_input_devices_never_need_review() {
        let gate = gate(&[]);
        assert!(!scan(&gate, Inventory::new(), &[], false));
        let ticket = gate.admission().expect("empty inventory admits");
        assert!(!scan(
            &gate,
            keyboard(2, None, &[4]),
            &[Observation::Arrival(key(4))],
            false
        ));
        let status = gate.snapshot();
        assert_eq!(status.state, UsbGateState::Ready);
        assert!(status.pending.is_empty());
        assert!(!status.incident_review_required);
        assert!(gate.admission_is_current(ticket));
    }

    /// A composite that mixes a keyboard with another class still needs
    /// review, and it is listed with its real name and class.
    #[test]
    fn composite_with_a_non_input_interface_is_listed_for_review() {
        let gate = gate(&[]);
        assert!(!scan(&gate, Inventory::new(), &[], false));
        assert!(scan(
            &gate,
            mixed_keyboard(2, None, &[4]),
            &[Observation::Arrival(key(4))],
            false
        ));
        let status = gate.snapshot();
        assert_eq!(status.state, UsbGateState::ApprovalRequired);
        assert_eq!(status.pending.len(), 1);
        assert_eq!(status.pending[0].label, "USB Composite Device");
        assert_eq!(status.pending[0].device_class, UsbDeviceClass::Mixed);
        assert_eq!(gate.admission(), None);
    }

    /// The approval revision is bound to the pending set, not to the monitor
    /// epoch: a keyboard that flaps mid-entry must not invalidate an owner's
    /// staged approval.
    #[test]
    fn benign_events_keep_the_staged_approval_valid() {
        let gate = gate(&[]);
        assert!(!scan(&gate, Inventory::new(), &[], false));
        assert!(scan(
            &gate,
            device(2, None, &[4]),
            &[Observation::Arrival(key(4))],
            false
        ));
        let staged = stage(&gate);
        let revision = gate.snapshot().revision;
        // A keyboard is plugged in while the owner types the PIN.
        gate.interrupt().unwrap();
        scan(
            &gate,
            device(2, None, &[4])
                .into_iter()
                .chain(keyboard(6, None, &[7]))
                .collect(),
            &[Observation::Arrival(key(7))],
            false,
        );
        assert_eq!(gate.snapshot().revision, revision);
        assert!(gate.validate_stage(&staged));
        assert!(gate.approve(staged, None).is_ok());
    }

    /// Events that leave the pending set unchanged (an identical rescan or a
    /// rename) keep the staged approval valid. An event whose scan has not
    /// finished cannot be classified, so approval fails closed until it does.
    #[test]
    fn unrelated_event_between_stage_and_approve_still_approves() {
        let gate = gate(&[]);
        assert!(!scan(&gate, Inventory::new(), &[], false));
        assert!(scan(
            &gate,
            device(2, None, &[4]),
            &[Observation::Arrival(key(4))],
            false
        ));
        let staged = stage(&gate);
        gate.interrupt().unwrap();
        assert!(!gate.validate_stage(&staged));
        scan(&gate, device(2, None, &[4]), &[], false);
        assert!(gate.validate_stage(&staged));
        gate.interrupt().unwrap();
        let mut renamed = device(2, None, &[4]);
        renamed.get_mut(&key(2)).unwrap().descriptor.name = "Renamed Disk".into();
        scan(&gate, renamed, &[], false);
        let ticket = gate.approve(staged, None).unwrap();
        assert!(gate.admission_is_current(ticket));
    }

    /// A keyboard whose first arrival is reported twice in one batch is not an
    /// incident; the same double arrival from a reviewed device still is, even
    /// when that device is trusted.
    #[test]
    fn double_first_arrival_is_an_incident_only_for_reviewed_devices() {
        let gate = gate(&[3]);
        assert!(!scan(&gate, Inventory::new(), &[], false));
        let twice = [Observation::Arrival(key(4)), Observation::Arrival(key(4))];
        gate.interrupt().unwrap();
        assert!(!scan(&gate, keyboard(2, None, &[4]), &twice, false));
        assert_eq!(gate.snapshot().state, UsbGateState::Ready);

        let gate = self::gate(&[3]);
        assert!(!scan(&gate, Inventory::new(), &[], false));
        gate.interrupt().unwrap();
        assert!(scan(&gate, device(2, Some(3), &[4]), &twice, false));
        assert_eq!(gate.admission(), None);
    }

    /// A device that arrives between the owner's decision and the commit
    /// invalidates the staged approval.
    #[test]
    fn arrival_between_decision_and_commit_is_stale() {
        let gate = gate(&[]);
        assert!(!scan(&gate, Inventory::new(), &[], false));
        assert!(scan(
            &gate,
            device(2, None, &[4]),
            &[Observation::Arrival(key(4))],
            false
        ));
        let staged = stage(&gate);
        gate.interrupt().unwrap();
        assert!(scan(
            &gate,
            device(2, None, &[4])
                .into_iter()
                .chain(device(6, None, &[7]))
                .collect(),
            &[Observation::Arrival(key(7))],
            false
        ));
        assert!(!gate.validate_stage(&staged));
        assert_eq!(gate.approve(staged, None), Err(GateError::Stale));
    }

    /// A reviewed device that arrives and leaves between the owner's decision
    /// and the commit leaves the pending set unchanged, but it is a new
    /// incident the owner never saw, so the staged approval is stale.
    #[test]
    fn transient_reviewed_device_between_decision_and_commit_is_stale() {
        let gate = gate(&[]);
        assert!(!scan(&gate, Inventory::new(), &[], false));
        assert!(scan(
            &gate,
            device(2, None, &[4]),
            &[Observation::Arrival(key(4))],
            false
        ));
        let staged = stage(&gate);
        let revision = gate.snapshot().revision;
        gate.interrupt().unwrap();
        assert!(scan(
            &gate,
            device(2, None, &[4]),
            &[Observation::Arrival(key(7)), Observation::Removal(key(7))],
            false
        ));
        assert_eq!(gate.snapshot().pending.len(), 1);
        assert_ne!(gate.snapshot().revision, revision);
        assert!(!gate.validate_stage(&staged));
        assert_eq!(gate.approve(staged, None), Err(GateError::Stale));
        assert_eq!(gate.admission(), None);
        let ticket = gate.approve(stage(&gate), None).unwrap();
        assert!(gate.admission_is_current(ticket));

        // The same transient while only an empty incident review is staged.
        let gate = self::gate(&[]);
        assert!(!scan(&gate, Inventory::new(), &[], false));
        gate.interrupt().unwrap();
        let twice = [Observation::Arrival(key(4)), Observation::Removal(key(4))];
        assert!(scan(&gate, Inventory::new(), &twice, false));
        let staged = stage(&gate);
        gate.interrupt().unwrap();
        assert!(scan(&gate, Inventory::new(), &twice, false));
        assert_eq!(gate.approve(staged, None), Err(GateError::Stale));
    }

    #[test]
    fn removed_before_scan_stays_latched_and_requires_current_empty_review() {
        let gate = gate(&[]);
        assert!(!scan(&gate, Inventory::new(), &[], false));
        gate.interrupt().unwrap();
        let epoch = gate.interrupt().unwrap();
        assert_eq!(
            gate.reconcile(
                epoch,
                Inventory::new(),
                &[Observation::Arrival(key(4)), Observation::Removal(key(4))],
                false,
            ),
            Ok(Some(true))
        );
        assert_eq!(gate.snapshot().state, UsbGateState::Checking);
        assert!(gate.stage_approval(&gate.snapshot().revision, &[]).is_err());
        gate.finish_incident_notification(epoch);
        let status = gate.snapshot();
        assert_eq!(status.state, UsbGateState::ApprovalRequired);
        assert!(status.incident_review_required);
        assert!(status.pending.is_empty());
        let ticket = gate.approve(stage(&gate), None).unwrap();
        assert!(gate.admission_is_current(ticket));
    }

    #[test]
    fn known_arrival_resumes_admission_with_new_ticket_but_revocation_closes_it() {
        let gate = gate(&[3]);
        scan(&gate, Inventory::new(), &[], false);
        let old = gate.admission().unwrap();
        gate.interrupt().unwrap();
        assert!(!scan(
            &gate,
            device(2, Some(3), &[4]),
            &[Observation::Arrival(key(4))],
            false
        ));
        assert_ne!(gate.admission(), Some(old));
        assert_eq!(gate.snapshot().state, UsbGateState::Ready);
        gate.revoke(&key(3)).unwrap();
        assert_eq!(gate.admission(), None);
        let pending = gate.snapshot();
        assert!(pending.incident_review_required);
        gate.interrupt().unwrap();
        assert!(!scan(
            &gate,
            Inventory::new(),
            &[Observation::Removal(key(4))],
            false
        ));
        assert_eq!(gate.snapshot().state, UsbGateState::ApprovalRequired);
        assert!(gate.stage_approval(&pending.revision, &[]).is_err());
    }

    #[test]
    fn composite_links_share_one_attachment_and_reattach_gets_new_handle() {
        let gate = gate(&[]);
        assert!(scan(&gate, device(2, None, &[4, 5]), &[], false));
        let first = gate.snapshot();
        assert_eq!(first.pending.len(), 1);
        assert_eq!(first.pending[0].remember_scope, None);
        let old = stage(&gate);
        assert!(gate.validate_stage(&old));
        gate.approve(stage(&gate), None).unwrap();
        for _ in 0..2 {
            gate.interrupt().unwrap();
        }
        assert!(!scan(
            &gate,
            Inventory::new(),
            &[Observation::Removal(key(4)), Observation::Removal(key(5))],
            false
        ));
        for _ in 0..2 {
            gate.interrupt().unwrap();
        }
        assert!(scan(
            &gate,
            device(2, None, &[4, 5]),
            &[Observation::Arrival(key(4)), Observation::Arrival(key(5))],
            false
        ));
        let second = gate.snapshot();
        assert_eq!(second.pending.len(), 1);
        assert_ne!(
            first.pending[0].attachment_id,
            second.pending[0].attachment_id
        );
        assert!(!gate.validate_stage(&old));
        assert_eq!(gate.approve(old, None), Err(GateError::Stale));
    }

    #[test]
    fn approvals_require_exact_handles_and_only_stage_can_add_durable_identity() {
        let gate = gate(&[]);
        scan(&gate, device(2, Some(3), &[4]), &[], false);
        let status = gate.snapshot();
        let handle = status.pending[0].attachment_id.clone();
        assert!(matches!(
            gate.stage_approval(&status.revision, &[handle.clone(), handle.clone()]),
            Err(GateError::InvalidSelection)
        ));
        let staged = stage(&gate);
        assert_eq!(
            staged.remembered_candidate(&handle).unwrap().fingerprint,
            key(3)
        );
        assert_eq!(
            gate.approve(staged, Some(Ok(BTreeSet::from([key(9)])))),
            Err(GateError::InvalidSelection)
        );
        let ticket = gate
            .approve(stage(&gate), Some(Ok(BTreeSet::from([key(3)]))))
            .unwrap();
        assert!(gate.admission_is_current(ticket));
        assert!(!gate.snapshot().incident_review_required);

        let next_gate = UsbGate::for_test();
        next_gate.set_durable_trust(Ok(BTreeSet::new()));
        scan(&next_gate, device(2, Some(3), &[4]), &[], false);
        let staged = stage(&next_gate);
        let sealed_batch = Ok(BTreeSet::from([key(3)]));
        next_gate.interrupt().unwrap();
        assert_eq!(
            next_gate.approve(staged, Some(sealed_batch.clone())),
            Err(GateError::Stale)
        );
        // Auth may reload the exact old batch if the callback raced the seal.
        next_gate.set_durable_trust(sealed_batch);
        let mut inventory = device(2, Some(3), &[4]);
        inventory.extend(device(6, Some(7), &[8]));
        assert!(scan(
            &next_gate,
            inventory,
            &[Observation::Arrival(key(8))],
            false
        ));
        assert_eq!(next_gate.admission(), None);
        let pending = next_gate.snapshot().pending;
        assert_eq!(pending.len(), 1);
        assert_eq!(
            stage(&next_gate)
                .remembered_candidate(&pending[0].attachment_id)
                .unwrap()
                .fingerprint,
            key(7)
        );
    }

    #[test]
    fn missed_or_ambiguous_observation_and_inventory_overflow_cannot_open_gate() {
        let gate = gate(&[3]);
        scan(&gate, Inventory::new(), &[], false);
        let initial = gate.native_epoch();
        let ticket = gate.admission().unwrap();
        assert_eq!(
            gate.sweep_changed(initial, &Inventory::new()),
            Ok(Some(false))
        );
        assert!(gate.admission_is_current(ticket));
        assert_eq!(
            gate.sweep_changed(initial, &device(2, Some(3), &[4])),
            Ok(Some(true))
        );
        let epoch = gate.interrupt().unwrap();
        assert!(!gate.admission_is_current(ticket));
        assert_eq!(
            gate.sweep_changed(initial, &device(2, Some(3), &[4])),
            Ok(None)
        );
        assert_eq!(
            gate.reconcile(epoch, device(2, Some(3), &[4]), &[], false),
            Err(UsbGateFault::Monitor)
        );
        let mut collision = device(2, Some(3), &[4]);
        collision.extend(device(6, Some(3), &[5]));
        assert_eq!(
            gate.reconcile(epoch, collision, &[], false),
            Err(UsbGateFault::Monitor)
        );
        let overflow: Inventory = (0..=MAX_DEVICES)
            .flat_map(|n| device(n as u8, None, &[n as u8]))
            .collect();
        assert_eq!(
            gate.reconcile(epoch, overflow, &[], true),
            Err(UsbGateFault::InventoryLimit)
        );
        gate.fail_monitor(UsbGateFault::InventoryLimit);
        assert_eq!(gate.snapshot().fault, Some(UsbGateFault::InventoryLimit));
        assert!(gate.is_terminal());
        assert!(gate.interrupt().is_none());
        assert_eq!(gate.admission(), None);
    }

    #[test]
    fn resume_and_database_replacement_invalidate_temporary_approval() {
        let gate = gate(&[]);
        scan(&gate, device(2, None, &[4]), &[], false);
        let first = gate.snapshot().pending[0].attachment_id.clone();
        gate.approve(stage(&gate), None).unwrap();
        gate.invalidate_ephemeral();
        let second = gate.snapshot();
        assert_ne!(second.pending[0].attachment_id, first);
        assert!(second.incident_review_required);
        gate.approve(stage(&gate), None).unwrap();
        let mut unseen = device(2, None, &[4]);
        unseen.extend(device(6, None, &[5]));
        assert_eq!(
            gate.sweep_changed(gate.native_epoch(), &unseen),
            Ok(Some(true))
        );
        gate.interrupt().unwrap();
        // The silent device disappeared again before the follow-up scan.
        assert!(scan(&gate, device(2, None, &[4]), &[], true));
        assert_eq!(gate.admission(), None);
        assert_ne!(
            gate.snapshot().pending[0].attachment_id,
            second.pending[0].attachment_id
        );
    }
}
