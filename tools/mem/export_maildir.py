#!/usr/bin/env python3
"""Writes a store copy's mail as Maildir++ for a local IMAP server (Dovecot), one user per Account.

    export_maildir.py <mail.sqlite> <out> [--accounts 1,2]

<out>/acct<id>/ is the Maildir++ of Account <id>: one RFC 822 message per stored message, with its text
and HTML parts (the store keeps attachment names only, so there are none), in its folders (the Inbox
at the root, the others as .<name>; Gmail's All Mail, Important and Starred only when the message is
in no other folder), seen or not. `tools/soak.py --maildir <out>` serves it, so the app's first sync
fetches it as it would from the real server.

The output is real mail: keep it outside the repo (under $TMPDIR or ~/.cache), never commit or print it,
and delete it after the run.
"""
import argparse
import email.policy
import email.utils
import json
import os
import sqlite3
import time
from email.message import EmailMessage

VIEWS = {'all', 'important', 'starred'}  # Gmail labels that only repeat other folders' mail


def folder_dir(name, role):
    return '' if role == 'inbox' else '.' + name.replace('/', '_').replace('.', '_').strip()


def one_line(value):
    return (value or '').replace('\r', ' ').replace('\n', ' ')


def angle(msgid):
    return msgid if msgid.startswith('<') else f'<{msgid}>'


def make_dirs(path):
    for d in ('cur', 'new', 'tmp'):
        os.makedirs(os.path.join(path, d), exist_ok=True)


def message(db, row):
    mid, account, subject, sender, to_list, cc_list, date, message_id, in_reply_to, refs = row
    m = EmailMessage(policy=email.policy.SMTP)
    s = json.loads(sender or '{}')
    m['From'] = email.utils.formataddr((one_line(s.get('name')), s.get('email') or 'unknown@example.com'))
    for header, value in (('To', to_list), ('Cc', cc_list)):
        people = [email.utils.formataddr((one_line(a.get('name')), a['email']))
                  for a in json.loads(value or '[]') if a.get('email')]
        if people:
            m[header] = ', '.join(people)
    m['Subject'] = one_line(subject)
    m['Date'] = email.utils.formatdate(date, localtime=False)
    m['Message-ID'] = angle(message_id) if message_id else f'<{mid}.{account}@store.invalid>'
    if in_reply_to:
        m['In-Reply-To'] = angle(in_reply_to)
    references = json.loads(refs or '[]')
    if references:
        m['References'] = ' '.join(angle(r) for r in references)
    text, html = db.execute('select text, html from bodies where message=?', (mid,)).fetchone() or (None, None)
    if text and html:
        m.set_content(text)
        m.add_alternative(html, subtype='html')
    elif html:
        m.set_content(html, subtype='html')
    else:
        m.set_content(text or '')
    return m.as_bytes()


def export(db_path, out, accounts=None):
    db = sqlite3.connect(f'file:{db_path}?mode=ro', uri=True)
    ids = [a for (a,) in db.execute('select id from accounts order by id') if not accounts or a in accounts]
    for account in ids:
        root = os.path.join(out, f'acct{account}')
        make_dirs(root)
        folders = {f: (name, role) for f, name, role in
                   db.execute('select id, name, role from folders where account=?', (account,))}
        subscribed, count = set(), 0
        for row in db.execute('select id, account, subject, sender, to_list, cc_list, date, message_id, '
                              'in_reply_to, refs, seen from messages where account=?', (account,)):
            mid, seen = row[0], row[-1]
            in_folders = [f for (f,) in db.execute('select folder from message_folders where message=?', (mid,))]
            targets = [f for f in in_folders if folders[f][1] not in VIEWS] or in_folders[:1]
            if not targets:
                continue
            raw = message(db, row[:-1])
            for f in targets:
                sub = folder_dir(*folders[f])
                path = os.path.join(root, sub) if sub else root
                if sub and sub not in subscribed:
                    subscribed.add(sub)
                    make_dirs(path)
                name = f"{int(time.time())}.{mid}.store:2,{'S' if seen else ''}"
                with open(os.path.join(path, 'cur', name), 'wb') as fh:
                    fh.write(raw)
                count += 1
        with open(os.path.join(root, 'subscriptions'), 'w') as fh:
            fh.write(''.join(s[1:] + '\n' for s in sorted(subscribed)))
        print(f'acct{account}: {count} messages in {len(subscribed) + 1} folders')


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('store', help='mail.sqlite of a store copy')
    ap.add_argument('out')
    ap.add_argument('--accounts', help='Account ids, comma-separated (default: all)')
    args = ap.parse_args()
    export(args.store, args.out, {int(a) for a in args.accounts.split(',')} if args.accounts else None)


if __name__ == '__main__':
    main()
