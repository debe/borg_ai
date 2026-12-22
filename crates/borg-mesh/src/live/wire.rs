//! Signed bytes of mesh presence and optional machine records.

use borg::presence::{Presence, Remote};

use crate::identity::{self, Identity};

fn body(p: &Presence) -> Vec<u8> {
    let mut b = b"borg-presence-v1\n".to_vec();
    b.extend(serde_json::to_vec(p).unwrap_or_default());
    b
}

/// The machine signature binds the presence to the machine JSON as sent, including any fields
/// this version does not know.
fn machine_body(presence: &[u8], machine: &str) -> Vec<u8> {
    [b"borg-machine-v1\n".as_slice(), presence, b"\n", machine.as_bytes()].concat()
}

pub(super) fn signed(p: Presence, machine: &str, me: &Identity) -> Remote {
    let presence = body(&p);
    let sig = me.sign(&presence);
    let msig = me.sign(&machine_body(&presence, machine));
    Remote { p, key: me.public(), sig, machine: Some(machine.to_owned()), msig }
}

/// Reject invalid presence, but strip just the machine record if its own signature fails.
pub(super) fn verify(r: &mut Remote) -> bool {
    let presence = body(&r.p);
    if identity::verify(&r.key, &presence, &r.sig).is_err() {
        return false;
    }
    if r.machine.as_deref().is_some_and(|x| identity::verify(&r.key, &machine_body(&presence, x), &r.msig).is_err()) {
        (r.machine, r.msig) = (None, String::new());
    }
    true
}

#[cfg(test)]
pub(super) fn sign_machine(me: &Identity, p: &Presence, machine: &str) -> String {
    me.sign(&machine_body(&body(p), machine))
}
