use crate::ContactPhotos;
use std::io;

/// Contact photos and addresses shared by the desktop user in Evolution's local address books.
/// Builds without libebook development files return no contact photo and no address.
#[derive(Clone, Copy, Debug, Default)]
pub struct DesktopContacts;

/// One address of a person in the desktop address book.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookAddress {
    /// The full name; empty when the contact has none.
    pub name: String,
    pub email: String,
}

impl DesktopContacts {
    /// Every address of every person (not lists) in the local address books. Blocking: it
    /// talks to Evolution Data Server over D-Bus. An error when no address book could be read
    /// (no Evolution Data Server on the desktop, or a build without libebook).
    pub fn addresses(&self) -> io::Result<Vec<BookAddress>> {
        #[cfg(has_evolution_contacts)]
        {
            evolution::addresses()
        }
        #[cfg(not(has_evolution_contacts))]
        {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "built without the desktop address book",
            ))
        }
    }
}

impl ContactPhotos for DesktopContacts {
    fn photo(&self, _account: &str, email: &str) -> io::Result<Option<Vec<u8>>> {
        #[cfg(has_evolution_contacts)]
        {
            evolution::lookup(email)
        }
        #[cfg(not(has_evolution_contacts))]
        {
            let _ = email;
            Ok(None)
        }
    }
}

#[cfg(has_evolution_contacts)]
mod evolution {
    use std::ffi::{CStr, CString, c_char, c_void};
    use std::io;
    use std::ptr;

    use super::BookAddress;

    type PersonFn =
        unsafe extern "C" fn(context: *mut c_void, name: *const c_char, email: *const c_char);

    unsafe extern "C" {
        fn hyperbox_contact_photo(email: *const c_char, out: *mut *mut u8) -> isize;
        fn hyperbox_contact_people(found: PersonFn, context: *mut c_void) -> isize;
        fn g_free(ptr: *mut c_void);
    }

    pub(super) fn addresses() -> io::Result<Vec<BookAddress>> {
        let mut found: Vec<BookAddress> = Vec::new();
        // The C helper calls `push` only during this call, with `found` as its context.
        let read = unsafe { hyperbox_contact_people(push, (&raw mut found).cast()) };
        if read < 0 {
            return Err(io::Error::other("desktop address book unavailable"));
        }
        Ok(found)
    }

    unsafe extern "C" fn push(context: *mut c_void, name: *const c_char, email: *const c_char) {
        // Both strings are NUL-terminated and live for this call.
        let (name, email) = unsafe { (CStr::from_ptr(name), CStr::from_ptr(email)) };
        let found = unsafe { &mut *context.cast::<Vec<BookAddress>>() };
        found.push(BookAddress {
            name: name.to_string_lossy().trim().to_string(),
            email: email.to_string_lossy().trim().to_string(),
        });
    }

    pub(super) fn lookup(email: &str) -> io::Result<Option<Vec<u8>>> {
        let email = CString::new(email)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid contact address"))?;
        let mut photo = ptr::null_mut();
        // The C helper transfers a GLib allocation only on a positive byte count.
        let len = unsafe { hyperbox_contact_photo(email.as_ptr(), &mut photo) };
        match len {
            ..0 => Err(io::Error::other("desktop address book unavailable")),
            0 => Ok(None),
            _ => unsafe {
                let bytes = std::slice::from_raw_parts(photo, len as usize).to_vec();
                g_free(photo.cast());
                Ok(Some(bytes))
            },
        }
    }
}
