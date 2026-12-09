use std::sync::{Arc, Weak};

use crate::db::{keywrap::PinRole, FileIdentity};

use super::types::User;

#[derive(Debug)]
pub(super) struct Candidate {
    generation: u64,
    epoch: u64,
    file: FileIdentity,
    pub(super) user_id: i64,
    pub(super) role: String,
    pin_role: PinRole,
}

impl Candidate {
    pub(super) fn matches_database(
        &self,
        epoch: u64,
        file: Option<FileIdentity>,
        pin_role: PinRole,
    ) -> bool {
        self.epoch == epoch && file == Some(self.file) && self.pin_role == pin_role
    }

    pub(super) fn resume(&self, user: &User) -> Option<String> {
        (user.is_active && self.user_id == user.id && self.role == user.role)
            .then(|| self.generation.to_string())
    }
}

/// Protected by the auth transition lock, before the DB and session locks.
/// Contains only process-local metadata, never credentials or a file handle.
#[doc(hidden)]
#[derive(Debug, Default)]
pub struct Continuity {
    epoch: u64,
    authenticated_epoch: Option<u64>,
    pin_role: Option<PinRole>,
    candidate: Option<Candidate>,
    last_locked_generation: Option<u64>,
    replacement: Weak<()>,
}

impl Continuity {
    pub(crate) fn replace_database(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.invalidate_lineage();
    }

    pub(crate) fn reserve_replacement(&mut self) -> Arc<()> {
        self.replace_database();
        let reservation = Arc::new(());
        self.replacement = Arc::downgrade(&reservation);
        reservation
    }

    pub(crate) fn replacing_database(&self) -> bool {
        self.replacement.strong_count() != 0
    }

    pub(crate) fn pin_role(&self) -> Option<PinRole> {
        self.pin_role
    }

    pub(crate) fn authenticated(&mut self, pin_role: PinRole) {
        self.authenticated_epoch = Some(self.epoch);
        self.pin_role = Some(pin_role);
        self.invalidate_lineage();
    }

    pub(super) fn invalidate_lineage(&mut self) {
        self.candidate = None;
        self.last_locked_generation = None;
    }

    pub(super) fn acknowledge_lock(&mut self, generation: u64) {
        self.last_locked_generation = Some(generation);
    }

    pub(super) fn acknowledged_lock(&self, generation: u64) -> bool {
        self.last_locked_generation == Some(generation)
    }

    pub(super) fn close_database(&mut self) {
        self.authenticated_epoch = None;
        self.pin_role = None;
    }

    pub(super) fn record_lock(&mut self, generation: u64, user: &User, file: Option<FileIdentity>) {
        self.candidate = file.zip(self.pin_role).and_then(|(file, pin_role)| {
            (self.authenticated_epoch == Some(self.epoch) && user.is_active).then(|| Candidate {
                generation,
                epoch: self.epoch,
                file,
                user_id: user.id,
                role: user.role.clone(),
                pin_role,
            })
        });
    }

    pub(super) fn matching_candidate(
        &self,
        file: Option<FileIdentity>,
        pin_role: PinRole,
    ) -> Option<&Candidate> {
        self.candidate
            .as_ref()
            .filter(|candidate| candidate.matches_database(self.epoch, file, pin_role))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    #[test]
    fn continuity_binds_database_epoch_pin_mode_and_active_principal() {
        let root = tempfile::tempdir().unwrap();
        let db = Db::create_new(&root.path().join("shop.db"), &[7; 32]).unwrap();
        let file = db.file_identity().expect("SQLite file identity");
        let mut c = Continuity::default();
        let user = User {
            id: 1,
            name: "Owner".into(),
            role: "owner".into(),
            is_active: true,
        };
        c.authenticated(PinRole::Decoy);
        c.record_lock(19, &user, Some(file));
        c.acknowledge_lock(19);
        assert!(c.acknowledged_lock(19));
        assert!(c.matching_candidate(None, PinRole::Decoy).is_none());
        assert!(c.matching_candidate(Some(file), PinRole::Real).is_none());
        assert!(c.matching_candidate(Some(file), PinRole::Duress).is_none());
        let candidate = c.matching_candidate(Some(file), PinRole::Decoy).unwrap();
        assert_eq!(candidate.resume(&user).as_deref(), Some("19"));
        assert!(candidate
            .resume(&User {
                id: 2,
                ..user.clone()
            })
            .is_none());
        assert!(candidate
            .resume(&User {
                is_active: false,
                ..user.clone()
            })
            .is_none());

        let reservation = c.reserve_replacement();
        assert!(c.replacing_database());
        assert!(!c.acknowledged_lock(19));
        assert!(c.matching_candidate(Some(file), PinRole::Decoy).is_none());
        // The old still-live principal cannot re-create a proof on the new DB epoch.
        c.record_lock(19, &user, Some(file));
        assert!(c.matching_candidate(Some(file), PinRole::Decoy).is_none());
        drop(reservation);
        assert!(!c.replacing_database());
    }
}
