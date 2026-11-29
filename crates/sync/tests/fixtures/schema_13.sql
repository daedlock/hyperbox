-- The schema of a Hyperbox store at version 13 (before the calendar items of schema 14), made by
-- the store's own migrations: tests open it to check an upgrade.
CREATE TABLE accounts (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        provider TEXT NOT NULL,
        address TEXT NOT NULL,
        name TEXT NOT NULL,
        tone INTEGER NOT NULL,
        settings TEXT NOT NULL,
        cursor TEXT
    , calendar_requested INTEGER NOT NULL DEFAULT 0, calendar_applied INTEGER NOT NULL DEFAULT 0);
CREATE TABLE folders (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        remote_id TEXT NOT NULL,
        name TEXT NOT NULL,
        role TEXT,
        UNIQUE (account, remote_id)
    );
CREATE INDEX folders_role ON folders(role);
CREATE TABLE threads (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        date INTEGER NOT NULL DEFAULT 0,
        subject TEXT NOT NULL DEFAULT '',
        senders TEXT NOT NULL DEFAULT '[]',
        snippet TEXT NOT NULL DEFAULT '',
        count INTEGER NOT NULL DEFAULT 0,
        unread INTEGER NOT NULL DEFAULT 0,
        starred INTEGER NOT NULL DEFAULT 0,
        automated INTEGER NOT NULL DEFAULT 0,
        has_attachments INTEGER NOT NULL DEFAULT 0
    );
CREATE INDEX threads_date ON threads(date, id);
CREATE INDEX threads_account ON threads(account);
CREATE TABLE messages (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        thread INTEGER NOT NULL REFERENCES threads(id),
        remote_id TEXT NOT NULL,
        message_id TEXT,
        in_reply_to TEXT,
        refs TEXT NOT NULL,
        provider_thread TEXT,
        subject TEXT NOT NULL,
        sender TEXT NOT NULL,
        reply_to TEXT NOT NULL,
        to_list TEXT NOT NULL,
        cc_list TEXT NOT NULL,
        date INTEGER NOT NULL,
        snippet TEXT NOT NULL,
        seen INTEGER NOT NULL,
        starred INTEGER NOT NULL,
        answered INTEGER NOT NULL,
        draft INTEGER NOT NULL,
        attachments TEXT NOT NULL,
        has_attachments INTEGER NOT NULL,
        automated INTEGER NOT NULL,
        size INTEGER NOT NULL, body_missing INTEGER NOT NULL DEFAULT 0,
        UNIQUE (account, remote_id)
    );
CREATE INDEX messages_thread ON messages(thread, date);
CREATE INDEX messages_message_id ON messages(account, message_id);
CREATE INDEX messages_provider_thread ON messages(account, provider_thread);
CREATE TABLE bodies (
        message INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
        text TEXT,
        html TEXT
    );
CREATE TABLE message_refs (
        message INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
        ref TEXT NOT NULL,
        PRIMARY KEY (message, ref)
    ) WITHOUT ROWID;
CREATE INDEX message_refs_ref ON message_refs(ref);
CREATE TABLE message_folders (
        message INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
        folder INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
        PRIMARY KEY (message, folder)
    ) WITHOUT ROWID;
CREATE INDEX message_folders_folder ON message_folders(folder, message);
CREATE VIRTUAL TABLE message_fts USING fts5(
        subject, sender, recipients, body,
        content = '', contentless_delete = 1,
        tokenize = 'unicode61 remove_diacritics 2'
    );
CREATE INDEX messages_body_missing ON messages(account, date) WHERE body_missing;
CREATE TABLE server_searches (
        account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        query TEXT NOT NULL,
        remote_ids TEXT NOT NULL,
        result_limit INTEGER NOT NULL,
        more INTEGER NOT NULL,
        fetched_at INTEGER NOT NULL,
        UNIQUE (account, query)
    );
CREATE TABLE cached_files (
        message INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
        part TEXT NOT NULL,
        kind INTEGER NOT NULL,
        path TEXT NOT NULL UNIQUE,
        size INTEGER NOT NULL,
        used INTEGER NOT NULL,
        PRIMARY KEY (message, part, kind)
    ) WITHOUT ROWID;
CREATE INDEX cached_files_used ON cached_files(used);
CREATE TABLE calendars (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        remote_id TEXT NOT NULL,
        name TEXT NOT NULL,
        shade INTEGER NOT NULL DEFAULT 1, writable INTEGER NOT NULL DEFAULT 0, is_primary INTEGER NOT NULL DEFAULT 0, color TEXT,
        UNIQUE(account, remote_id)
    );
CREATE TABLE calendar_events (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        calendar INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
        uid TEXT NOT NULL,
        title TEXT NOT NULL,
        starts_ms INTEGER,
        ends_ms INTEGER,
        starts_date TEXT,
        ends_date TEXT,
        timezone TEXT,
        details TEXT NOT NULL DEFAULT '{}',
        UNIQUE(calendar, uid),
        CHECK ((starts_ms IS NOT NULL AND ends_ms IS NOT NULL AND starts_ms < ends_ms
                 AND starts_date IS NULL AND ends_date IS NULL)
            OR (starts_date IS NOT NULL AND ends_date IS NOT NULL AND starts_date < ends_date
                 AND starts_ms IS NULL AND ends_ms IS NULL))
    );
CREATE INDEX calendar_event_end ON calendar_events(ends_ms, starts_ms)
        WHERE ends_ms IS NOT NULL;
CREATE INDEX calendar_day_end ON calendar_events(ends_date, starts_date)
        WHERE ends_date IS NOT NULL;
CREATE TABLE calendar_sync_tokens (
        calendar INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
        start_ms INTEGER NOT NULL,
        end_ms INTEGER NOT NULL,
        start_date TEXT NOT NULL,
        end_date TEXT NOT NULL,
        token TEXT NOT NULL,
        PRIMARY KEY(calendar, start_ms, end_ms, start_date, end_date)
    ) WITHOUT ROWID;
CREATE TABLE calendar_workspace_draft (
        slot INTEGER PRIMARY KEY CHECK (slot = 1),
        calendar INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
        draft TEXT NOT NULL
    );
CREATE TABLE calendar_actions (
        id INTEGER PRIMARY KEY,
        request TEXT NOT NULL UNIQUE,
        calendar INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
        uid TEXT NOT NULL,
        etag TEXT NOT NULL,
        action TEXT NOT NULL,
        attempts INTEGER NOT NULL DEFAULT 0,
        not_before_ms INTEGER NOT NULL DEFAULT 0
    );
CREATE INDEX calendar_action_event ON calendar_actions(calendar, uid, id);
CREATE TABLE calendar_action_rows (
        action INTEGER NOT NULL REFERENCES calendar_actions(id) ON DELETE CASCADE,
        calendar INTEGER NOT NULL,
        uid TEXT NOT NULL,
        before TEXT,
        PRIMARY KEY(action, calendar, uid)
    );
CREATE INDEX calendar_action_row_event ON calendar_action_rows(calendar, uid);
CREATE TABLE calendar_checkpoints(account INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE, generation INTEGER NOT NULL, revision INTEGER NOT NULL, state TEXT NOT NULL);
CREATE TABLE calendar_objects (
        calendar INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
        uid TEXT NOT NULL,
        revision TEXT,
        handle TEXT NOT NULL,
        raw TEXT,
        PRIMARY KEY (calendar, uid)
    ) WITHOUT ROWID;
CREATE TABLE calendar_items (
        calendar INTEGER NOT NULL,
        uid TEXT NOT NULL,
        recurrence_id TEXT NOT NULL DEFAULT '',
        kind TEXT NOT NULL CHECK (kind IN ('single', 'master', 'exception', 'server_instance')),
        instance TEXT,
        event TEXT NOT NULL,
        starts_ms INTEGER,
        ends_ms INTEGER,
        starts_date TEXT,
        ends_date TEXT,
        seen_generation INTEGER NOT NULL DEFAULT 0,
        state TEXT NOT NULL DEFAULT 'synced'
            CHECK (state IN ('synced', 'created', 'modified', 'deleted', 'conflict')),
        PRIMARY KEY (calendar, uid, recurrence_id),
        FOREIGN KEY (calendar, uid) REFERENCES calendar_objects(calendar, uid) ON DELETE CASCADE,
        CHECK ((starts_ms IS NOT NULL AND ends_ms IS NOT NULL AND starts_ms < ends_ms
                 AND starts_date IS NULL AND ends_date IS NULL)
            OR (starts_date IS NOT NULL AND ends_date IS NOT NULL AND starts_date < ends_date
                 AND starts_ms IS NULL AND ends_ms IS NULL))
    );
CREATE UNIQUE INDEX calendar_item_instance ON calendar_items(calendar, instance)
        WHERE instance IS NOT NULL;
CREATE INDEX calendar_item_end ON calendar_items(ends_ms, starts_ms)
        WHERE ends_ms IS NOT NULL;
CREATE INDEX calendar_item_day_end ON calendar_items(ends_date, starts_date)
        WHERE ends_date IS NOT NULL;
CREATE TABLE calendar_occurrences (
        calendar INTEGER NOT NULL,
        uid TEXT NOT NULL,
        recurrence_id TEXT NOT NULL,
        starts_ms INTEGER,
        ends_ms INTEGER,
        starts_date TEXT,
        ends_date TEXT,
        PRIMARY KEY (calendar, uid, recurrence_id),
        FOREIGN KEY (calendar, uid) REFERENCES calendar_objects(calendar, uid) ON DELETE CASCADE,
        CHECK ((starts_ms IS NOT NULL AND ends_ms IS NOT NULL AND starts_ms < ends_ms
                 AND starts_date IS NULL AND ends_date IS NULL)
            OR (starts_date IS NOT NULL AND ends_date IS NOT NULL AND starts_date < ends_date
                 AND starts_ms IS NULL AND ends_ms IS NULL))
    ) WITHOUT ROWID;
CREATE INDEX calendar_occurrence_end ON calendar_occurrences(ends_ms, starts_ms)
        WHERE ends_ms IS NOT NULL;
CREATE INDEX calendar_occurrence_day_end ON calendar_occurrences(ends_date, starts_date)
        WHERE ends_date IS NOT NULL;
CREATE TABLE calendar_conflicts (
        calendar INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
        uid TEXT NOT NULL,
        local TEXT,
        remote TEXT,
        PRIMARY KEY (calendar, uid),
        CHECK (local IS NOT NULL OR remote IS NOT NULL)
    ) WITHOUT ROWID;
PRAGMA user_version = 13;
