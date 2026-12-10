//! Process-local USB admission and owner review. Durable trust is supplied by auth.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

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

const DEVICE_LABEL: &str = "USB device";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg(any(target_os = "windows", test))]
pub(crate) enum Observation {
    Arrival(Fingerprint),
    Removal(Fingerprint),
}

#[derive(Eq, PartialEq)]
pub(crate) struct SeenDevice {
    pub durable: Option<Fingerprint>,
    #[cfg(any(target_os = "windows", test))]
    pub links: BTreeSet<Fingerprint>,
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
    notifying: bool,
}

pub struct UsbGate {
    supported: bool,
    nonce: String,
    // Upper bits: native event epoch. Lower bits: policy version and admission.
    // Closing or publishing admission must change/check the whole word.
    word: AtomicU64,
    state: Mutex<State>,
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
                notifying: false,
            }),
        }
    }

    pub fn snapshot(&self) -> UsbGateStatus {
        let state = self.state.lock();
        self.status(&state, self.word.load(SeqCst))
    }

    pub fn native_epoch(&self) -> u64 {
        self.word.load(SeqCst) / EPOCH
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
                lost_trust |= attachment.approved || trusted(previous, key);
                attachment.approved = false;
            }
        }
        state.incident |= lost_trust;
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
        } else if state
            .attachments
            .values()
            .any(|entry| !trusted(&state.trust, entry.device.durable))
        {
            state.incident = true;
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
                            label: DEVICE_LABEL.into(),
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
        state.incident |= present;
        self.publish(&state, word);
        Ok(())
    }

    #[cfg(any(target_os = "windows", test))]
    pub(crate) fn interrupt(&self) -> Option<u64> {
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
            ) {
                incident = true;
            }
        }
        for (link, observation) in last_by_link {
            let present = by_link.get(&link);
            match observation {
                Observation::Arrival(_) => {
                    if let Some(key) = present {
                        invalidated.insert(*key);
                    }
                    let durable = present.and_then(|key| inventory[key].durable);
                    if !trusted(&state.trust, durable) {
                        incident = true;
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
            let (handle, approved) = match keep {
                Some(entry) => (entry.handle.clone(), entry.approved),
                None => (random_handle()?, false),
            };
            if !handles.insert(handle.clone()) {
                return Err(UsbGateFault::Monitor);
            }
            if !approved && !trusted(&state.trust, device.durable) {
                incident = true;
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
        state.notifying = incident;
        self.publish(&state, word & !OPEN);
        Ok(Some(incident))
    }

    #[cfg(any(target_os = "windows", test))]
    pub(crate) fn finish_incident_notification(&self, epoch: u64) {
        let mut state = self.state.lock();
        if state.observed_epoch == Some(epoch) {
            state.notifying = false;
        }
    }

    fn advance_policy(&self) -> u64 {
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
            && state
                .attachments
                .values()
                .all(|entry| entry.approved || trusted(&state.trust, entry.device.durable))
        {
            self.word
                .compare_exchange(word, word | OPEN, SeqCst, SeqCst)
                .ok()?;
            return Some(word | OPEN);
        }
        None
    }

    fn status(&self, state: &State, word: u64) -> UsbGateStatus {
        let mut status = UsbGateStatus {
            state: UsbGateState::Checking,
            revision: self.revision(word),
            fault: None,
            pending: Vec::new(),
            incident_review_required: state.incident || word >= TERMINAL,
        };
        if !self.supported {
            status.state = UsbGateState::Unsupported;
        } else if word >= TERMINAL {
            status.state = UsbGateState::Unavailable;
            status.fault = Some(state.fault.unwrap_or(UsbGateFault::Monitor));
        } else if state.observed_epoch != Some(word / EPOCH) || state.notifying {
            // Inventory is stale, including any previous approval handles.
        } else if let Err(fault) = state.trust {
            status.state = UsbGateState::Unavailable;
            status.fault = Some(fault);
        } else if word & OPEN != 0 {
            status.state = UsbGateState::Ready;
        } else {
            status.state = UsbGateState::ApprovalRequired;
            status.pending = state
                .attachments
                .values()
                .filter(|entry| !entry.approved && !trusted(&state.trust, entry.device.durable))
                .map(|entry| PendingAttachment {
                    attachment_id: entry.handle.clone(),
                    label: DEVICE_LABEL.into(),
                    remember_scope: entry.device.durable.map(|_| RememberScope::Device),
                })
                .collect();
        }
        status
    }

    fn revision(&self, word: u64) -> String {
        format!("{}-{}", self.nonce, word >> 1)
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
        if revision != self.revision(word) || state.observed_epoch != Some(word / EPOCH) {
            return Err(GateError::Stale);
        }
        let pending = self.status(state, word);
        if pending.state != UsbGateState::ApprovalRequired
            || (pending.pending.is_empty() && !state.incident)
            || pending.pending.len() != ids.len()
            || pending
                .pending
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
    state.incident = true;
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

    fn device(node: u8, durable: Option<u8>, links: &[u8]) -> Inventory {
        BTreeMap::from([(
            key(node),
            SeenDevice {
                durable: durable.map(key),
                links: links.iter().copied().map(key).collect(),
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
