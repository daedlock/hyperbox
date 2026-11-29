use crate::ContactPhotos;
use std::io;

/// Contact photos shared by the desktop user in Evolution's local address books.
/// Builds without libebook development files return no contact photo.
#[derive(Clone, Copy, Debug, Default)]
pub struct DesktopContacts;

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
    use std::ffi::{CString, c_char, c_void};
    use std::io;
    use std::ptr;

    unsafe extern "C" {
        fn hyperbox_contact_photo(email: *const c_char, out: *mut *mut u8) -> isize;
        fn g_free(ptr: *mut c_void);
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
