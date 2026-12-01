#include <libebook/libebook.h>
#include <errno.h>
#include <fcntl.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define MAX_PHOTO_SIZE (1024 * 1024)

/* Evolution's file backend moves inline photos into this book's photos folder.
 * Accept only a regular file directly inside it, even for imported vCards. */
static gssize read_managed_photo(const char *uri, const char *directory, guchar **out)
{
    g_autofree char *host = NULL;
    g_autofree char *path = g_filename_from_uri(uri, &host, NULL);
    if (!path || (host && *host))
        return 0;
    g_autofree char *parent = g_path_get_dirname(path);
    if (!g_str_equal(parent, directory))
        return 0;

    int dir = open(directory, O_DIRECTORY | O_NOFOLLOW | O_RDONLY | O_CLOEXEC);
    if (dir < 0)
        return 0;
    g_autofree char *name = g_path_get_basename(path);
    int fd = openat(dir, name, O_NOFOLLOW | O_NONBLOCK | O_RDONLY | O_CLOEXEC);
    close(dir);
    if (fd < 0)
        return 0;

    struct stat st;
    gssize length = 0;
    if (fstat(fd, &st) == 0 && S_ISREG(st.st_mode) &&
        st.st_size > 0 && st.st_size <= MAX_PHOTO_SIZE) {
        g_autofree guchar *bytes = g_malloc(st.st_size);
        while (length < st.st_size) {
            ssize_t count = read(fd, bytes + length, st.st_size - length);
            if (count < 0 && errno == EINTR)
                continue;
            if (count <= 0)
                break;
            length += count;
        }
        if (length == st.st_size)
            *out = g_steal_pointer(&bytes);
        else
            length = 0;
    }
    close(fd);
    return length;
}

static gssize matched_photo(EContact *contact, const char *email,
                            const char *directory, guchar **out)
{
    if (e_contact_get(contact, E_CONTACT_IS_LIST))
        return 0;
    GList *addresses = e_contact_get(contact, E_CONTACT_EMAIL);
    gboolean matches = FALSE;
    for (GList *item = addresses; item; item = item->next) {
        if (item->data && g_ascii_strcasecmp(item->data, email) == 0) {
            matches = TRUE;
            break;
        }
    }
    g_list_free_full(addresses, g_free);
    if (!matches)
        return 0;
    g_autoptr(EContactPhoto) photo = e_contact_get(contact, E_CONTACT_PHOTO);
    if (!photo)
        return 0;
    if (photo->type == E_CONTACT_PHOTO_TYPE_URI && photo->data.uri)
        return read_managed_photo(photo->data.uri, directory, out);
    if (photo->type == E_CONTACT_PHOTO_TYPE_INLINED) {
        gsize length = 0;
        const guchar *data = e_contact_photo_get_inlined(photo, &length);
        if (data && length && length <= MAX_PHOTO_SIZE) {
            *out = g_memdup2(data, length);
            return length;
        }
    }
    return 0;
}

gssize hyperbox_contact_photo(const char *email, guchar **out)
{
    g_autoptr(ESourceRegistry) registry = e_source_registry_new_sync(NULL, NULL);
    if (!registry)
        return -1;
    g_autoptr(EBookQuery) query = e_book_query_field_test(E_CONTACT_EMAIL, E_BOOK_QUERY_IS, email);
    g_autofree char *sexp = e_book_query_to_string(query);
    /* By UID: e_source_registry_ref_builtin_address_book() asserts (a CRITICAL on stderr)
     * when the desktop has no built-in address book; this returns NULL quietly. */
    g_autoptr(ESource) builtin = e_source_registry_ref_source(registry, "system-address-book");
    GList *sources = e_source_registry_list_enabled(registry, E_SOURCE_EXTENSION_ADDRESS_BOOK);
    gssize length = 0;
    gboolean unavailable = FALSE;
    for (GList *item = sources; item && !length; item = item->next) {
        ESource *source = item->data;
        ESourceBackend *book = e_source_get_extension(source, E_SOURCE_EXTENSION_ADDRESS_BOOK);
        if (g_strcmp0(e_source_backend_get_backend_name(book), "local") != 0)
            continue;
        g_autoptr(ESource) collection =
            e_source_registry_find_extension(registry, source, E_SOURCE_EXTENSION_COLLECTION);
        if (collection)
            continue;
        /* A local file backend has no remote connection to wait for. EDS
         * uses G_MAXUINT32 to skip its connected-state timeout. */
        g_autoptr(EClient) client = e_book_client_connect_sync(source, G_MAXUINT32, NULL, NULL);
        GSList *contacts = NULL;
        if (!client || !e_book_client_get_contacts_sync(E_BOOK_CLIENT(client), sexp, &contacts, NULL, NULL)) {
            unavailable = TRUE;
            continue;
        }
        const char *uid = builtin && e_source_equal(builtin, source) ? "system" : e_source_get_uid(source);
        if (uid && !strchr(uid, '/') && strcmp(uid, "..") && strcmp(uid, ".")) {
            g_autofree char *directory = g_build_filename(e_get_user_data_dir(), "addressbook", uid, "photos", NULL);
            for (GSList *entry = contacts; entry && !length; entry = entry->next)
                length = matched_photo(entry->data, email, directory, out);
        }
        g_slist_free_full(contacts, g_object_unref);
    }
    g_list_free_full(sources, g_object_unref);
    return !length && unavailable ? -1 : length;
}

typedef void (*hyperbox_person_fn)(void *context, const char *name, const char *email);

/* Calls `found` with the name ("" when none) and each email address of every person (not
 * list) in the same local address books that hyperbox_contact_photo reads. Returns the
 * number of addresses, or -1 when no address book could be read. */
gssize hyperbox_contact_people(hyperbox_person_fn found, void *context)
{
    g_autoptr(ESourceRegistry) registry = e_source_registry_new_sync(NULL, NULL);
    if (!registry)
        return -1;
    g_autoptr(EBookQuery) query = e_book_query_field_exists(E_CONTACT_EMAIL);
    g_autofree char *sexp = e_book_query_to_string(query);
    GList *sources = e_source_registry_list_enabled(registry, E_SOURCE_EXTENSION_ADDRESS_BOOK);
    gssize count = 0;
    gboolean read = FALSE;
    for (GList *item = sources; item; item = item->next) {
        ESource *source = item->data;
        ESourceBackend *book = e_source_get_extension(source, E_SOURCE_EXTENSION_ADDRESS_BOOK);
        if (g_strcmp0(e_source_backend_get_backend_name(book), "local") != 0)
            continue;
        g_autoptr(ESource) collection =
            e_source_registry_find_extension(registry, source, E_SOURCE_EXTENSION_COLLECTION);
        if (collection)
            continue;
        g_autoptr(EClient) client = e_book_client_connect_sync(source, G_MAXUINT32, NULL, NULL);
        GSList *contacts = NULL;
        if (!client || !e_book_client_get_contacts_sync(E_BOOK_CLIENT(client), sexp, &contacts, NULL, NULL))
            continue;
        read = TRUE;
        for (GSList *entry = contacts; entry; entry = entry->next) {
            EContact *contact = entry->data;
            if (e_contact_get(contact, E_CONTACT_IS_LIST))
                continue;
            const char *name = e_contact_get_const(contact, E_CONTACT_FULL_NAME);
            GList *addresses = e_contact_get(contact, E_CONTACT_EMAIL);
            for (GList *address = addresses; address; address = address->next) {
                if (address->data && *(const char *)address->data) {
                    found(context, name ? name : "", address->data);
                    count++;
                }
            }
            g_list_free_full(addresses, g_free);
        }
        g_slist_free_full(contacts, g_object_unref);
    }
    g_list_free_full(sources, g_object_unref);
    return read ? count : -1;
}
