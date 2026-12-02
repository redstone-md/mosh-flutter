//! The account's contact address and the message requests it receives
//! (ADR 0056). This module owns the link codec, the key derivations and the
//! `contact_address` table; it never calls into the DM or device-link owners.
mod keys;
mod link;
