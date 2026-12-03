//! One address book per store, behind its own lock (ADR 0056, "Storage and
//! bridge"). The DM runtime and the device-link runtime of an installation
//! share it; each takes the book's lock while holding its own, and the book
//! never calls back into either.
use super::book::AddressBook;
use crate::persistence::{Persistence, PersistenceError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

pub(crate) type SharedBook = Arc<Mutex<AddressBook>>;

/// A book in use and the store it belongs to. A book lives as long as one of
/// its runtimes holds it.
type Entry = (Weak<Persistence>, Weak<Mutex<AddressBook>>);

static BOOKS: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

/// The book of `store`, opened on first use.
pub(crate) fn shared_book(store: &Arc<Persistence>) -> Result<SharedBook, PersistenceError> {
    let mut books = BOOKS.lock().unwrap_or_else(PoisonError::into_inner);
    books.retain(|(_, book)| book.strong_count() > 0);
    let known = books
        .iter()
        .find(|(owner, _)| std::ptr::eq(owner.as_ptr(), Arc::as_ptr(store)))
        .and_then(|(_, book)| book.upgrade());
    if let Some(book) = known {
        return Ok(book);
    }
    let book = Arc::new(Mutex::new(AddressBook::open(store.clone())?));
    books.push((Arc::downgrade(store), Arc::downgrade(&book)));
    Ok(book)
}

/// The book, even after a panic elsewhere left its lock poisoned: every
/// change is written through to the table before the book's memory.
pub(crate) fn lock(book: &SharedBook) -> MutexGuard<'_, AddressBook> {
    book.lock().unwrap_or_else(PoisonError::into_inner)
}
