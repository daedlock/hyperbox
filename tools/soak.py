#!/usr/bin/env python3
"""Soak: hours of mixed use on Accounts that sync over the network, with the memory of every minute.

Usage: soak.py [--minutes 120] [--label NAME] [--messages 1500] [--accounts 2] [--deliver 3]
               [--every 60] [--anon-every 300] [--desktop] [--trim] [--maildir DIR] [--wrap CMD]
       soak.py --report RUN.json          check a saved run against the limits again
Writes target/bench/<label>.soak.json and target/bench/<label>.soak.md, prints the summary and one
FAIL line per limit the run is over, and exits with code 1 when there is one.

What runs (Linux):
- A Dovecot in Docker on 127.0.0.1 with TLS (a certificate made for the run), one user per Account,
  each seeded over IMAP with `--messages` made-up messages (example.com addresses, a third of them
  HTML with inline images, some replies, some in Archive and Sent). Its mail is in a tmpfs: nothing
  stays on disk.
- The release hyperbox-bench (tools/bench.py builds it) in a headless Weston on the GPU, on a private
  D-Bus with a GNOME keyring of its own, with an empty data folder: it adds the Accounts as the setup
  screen does (the certificate's fingerprint is trusted, as for a server on this computer) and syncs
  them from the server. The owner's profile, keyring and session bus are never used.
- The bench's `soak` scenario: a cycle of read (the next thread every 3 s), search, a change of
  mailbox and account, and rest, again until the end (crates/app/src/bin/bench.qml).
- While it runs, `--deliver` new messages per minute go into the Inboxes over IMAP, and some older
  messages are marked read on the server, so the app syncs new mail and flag changes all the time.

Memory: the PSS of the bench's process tree every `--every` s and at each phase's start (memtree.py),
and the main process's anonymous memory by class (glibc main heap, thread arenas, the rest) every
`--anon-every` s (anonclass.py). With `--trim`, 20 s before the end of each rest phase: the memory,
malloc_trim(0) in the bench (mem/trimhook.c), the memory again (mem/trimsplit.py): what goes back is
holes in the heap, what stays is live data. A trimmed run's later levels are not comparable with an
untrimmed run. macOS is not supported yet: the bench would store the test
password in the login Keychain, beside the installed app's items.

`--maildir DIR` serves a Maildir++ tree in place of the made-up mail: one folder per user (DIR/<user>),
as mem/export_maildir.py writes it from a store copy. Each user is an Account, and its first sync
fetches all of it. The folder is mounted read-write (Dovecot writes its index files into it, so a second
run of the same folder measures a warm server: export again for each run you compare); keep it
outside the repo and delete it after the run. The summary counts the app's own trims at idle (their
debug log lines). New mail during the run is still made up.

`--wrap CMD` starts the bench under CMD, for example `--wrap "heaptrack --record-only -o <file>"`
(tools/mem/heapclass.py groups the result).

Limits (LIMITS; docs/bench/README.md): start, peak and rest in MB (a --maildir run has its own, for
the real mail it was measured with), and the flat line: the rest level at
the end of the second half of the run is at most 5% per hour above the rest level at the end of the
first half. For a 2-hour run that is "less than 5% growth from hour 1 to hour 2". A shorter run
scales the growth to an hour (linear): a 30-minute run compares levels about 18 minutes apart, so
its check is about three times as sensitive to noise. Use short runs to try the soak, the 2-hour run to judge.
"""
import argparse
import datetime
import hashlib
import imaplib
import json
import os
import pathlib
import random
import re
import shlex
import shutil
import socket
import ssl
import statistics
import subprocess
import sys
import tempfile
import threading
import time
import zlib
from email.message import EmailMessage
from email.utils import format_datetime, make_msgid

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent / 'mem'))
import anonclass  # noqa: E402
import bench  # noqa: E402
import memtree  # noqa: E402
import trimsplit  # noqa: E402

ROOT = bench.ROOT
OUT = bench.OUT
IMAGE = 'dovecot/dovecot:latest'
PASSWORD = 'soak'  # the local test server's only password; it protects nothing
# The bench's soak cycle, seconds per phase (bench.qml has the same default).
CYCLE = {'read': 120, 'search': 30, 'switch': 30, 'rest': 180}
WORDS = ['invoice', 'meeting', 'report', 'travel', 'release', 'budget']

# Fail limits, MB of the process tree (Linux: PSS; macOS: footprint), and the flat line in % per hour.
# Linux: the 30-minute soak of 2026-12-09 (start 355, peak 402, rest 390; docs/bench/README.md) plus
# about 10%. Linux with --maildir (real mail, the first sync from a new Dovecot): the 25-minute run
# of the dev machine's store copy with the app's own trims (start 465, peak 500, rest 481) plus
# about 8%; without the trims its rest is above 540. A lower memory goal lowers them. macOS: not
# measured yet (None: not checked).
LIMITS = {
    'linux': {'start': 400, 'peak': 450, 'rest': 440, 'growth_per_hour': 5.0},
    'linux-maildir': {'start': 500, 'peak': 540, 'rest': 520, 'growth_per_hour': 5.0},
    'darwin': {'start': None, 'peak': None, 'rest': None, 'growth_per_hour': 5.0},
}

DOVECOT_CONF = """\
protocols = imap
mail_fsync = never
mail_driver = maildir
mail_home = /srv/mail/%{user}
mail_path = /srv/mail/%{user}
mailbox_list_layout = maildir++
ssl = required
userdb static {
}
mail_plugins {
  fts = no
  fts_flatcurve = no
}
namespace inbox {
  mailbox Archive {
    special_use = \\Archive
    auto = subscribe
  }
}
service doveadm {
  inet_listener http {
    port = 0
  }
}
service stats {
  inet_listener http {
    port = 0
  }
}
service lmtp {
  inet_listener lmtps {
    port = 0
  }
}
"""


# --- Made-up mail -------------------------------------------------------------------------------

FIRST = ['Ada', 'Ben', 'Chloe', 'Dan', 'Eva', 'Femi', 'Gus', 'Hana', 'Ivo', 'Jun', 'Kai', 'Lea']
LAST = ['Moss', 'North', 'Okafor', 'Park', 'Quinn', 'Reyes', 'Sato', 'Tran', 'Ueda', 'Vance']
LOREM = ('the team will look at the numbers before the next review and send a short note with what '
         'changed since last week while the plan stays the same for the rest of the month').split()


def png(width, height, seed):
    """A PNG picture (an RGB gradient), made with no library."""
    rows = bytearray()
    for y in range(height):
        rows.append(0)  # no filter
        for x in range(width):
            rows += bytes(((x * 255 // width + seed * 40) % 256, y * 255 // height, seed * 70 % 256))

    def chunk(kind, data):
        return len(data).to_bytes(4, 'big') + kind + data + zlib.crc32(kind + data).to_bytes(4, 'big')
    header = width.to_bytes(4, 'big') + height.to_bytes(4, 'big') + bytes([8, 2, 0, 0, 0])
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', header) + chunk(b'IDAT', zlib.compress(bytes(rows), 6)) + chunk(b'IEND', b'')


class Mail:
    """Made-up messages for one run: example.com people, plain and HTML, threads, inline images."""

    def __init__(self, seed):
        self.rng = random.Random(seed)
        self.images = [png(600, 200, 1), png(320, 320, 2), png(1200, 400, 3)]
        self.sent = {}  # account address: [(message id, subject)] for replies

    def sentence(self, n):
        return ' '.join(self.rng.choice(LOREM) for _ in range(n)).capitalize() + '.'

    def message(self, to, when):
        rng = self.rng
        first, last = rng.choice(FIRST), rng.choice(LAST)
        m = EmailMessage()
        m['From'] = f'{first} {last} <{first.lower()}.{last.lower()}@example.com>'
        m['To'] = to
        m['Date'] = format_datetime(when)
        msgid = make_msgid(domain='example.com')
        m['Message-ID'] = msgid
        earlier = self.sent.setdefault(to, [])
        if earlier and rng.random() < 0.3:
            parent, subject = rng.choice(earlier[-200:])
            m['Subject'] = subject if subject.startswith('Re: ') else 'Re: ' + subject
            m['In-Reply-To'] = parent
            m['References'] = parent
        else:
            subject = f'{rng.choice(WORDS).capitalize()} {self.sentence(4).rstrip(".").lower()}'
            m['Subject'] = subject
        earlier.append((msgid, str(m['Subject'])))
        text = '\n\n'.join(self.sentence(rng.randint(12, 40)) for _ in range(rng.randint(2, 8)))
        m.set_content(text)
        if rng.random() < 0.35:
            cids = [make_msgid(domain='example.com')[1:-1] for _ in range(rng.randint(1, 3))]
            cells = ''.join(f'<tr><td style="padding:12px"><img src="cid:{c}" width="100%" alt=""></td></tr>'
                            f'<tr><td style="padding:12px;font:15px/1.5 sans-serif;color:#333">{self.sentence(30)}</td></tr>'
                            for c in cids)
            html = ('<html><head><style>.wrap{max-width:640px;margin:0 auto;background:#fff}'
                    '.head{font:bold 22px sans-serif;padding:16px;background:#f3f3f7}</style></head>'
                    f'<body style="background:#eee"><table class="wrap" cellpadding="0" cellspacing="0">'
                    f'<tr><td class="head">{m["Subject"]}</td></tr>{cells}'
                    f'<tr><td style="padding:12px;font:12px sans-serif;color:#777">Example Newsletter, '
                    f'1 Example Street. <a href="https://example.com/unsubscribe">Unsubscribe</a></td></tr>'
                    '</table></body></html>')
            m.add_alternative(html, subtype='html')
            part = m.get_payload()[1]
            for c in cids:
                part.add_related(rng.choice(self.images), 'image', 'png', cid=f'<{c}>')
        elif rng.random() < 0.1:
            m.add_attachment(self.sentence(200).encode(), 'text', 'plain', filename='notes.txt')
        return m.as_bytes(policy=m.policy.clone(linesep='\r\n'))


# --- The local IMAP server ----------------------------------------------------------------------

def free_port():
    with socket.socket() as s:
        s.bind(('127.0.0.1', 0))
        return s.getsockname()[1]


class Server:
    """Dovecot in Docker on 127.0.0.1 with TLS; users soak1…soakN with the mail in a tmpfs, or the
    users of a Maildir++ tree (`maildir`: one folder per user)."""

    def __init__(self, work, accounts, maildir=None):
        if not shutil.which('docker'):
            sys.exit('soak: needs docker (the local IMAP server)')
        self.work, self.port = work, free_port()
        self.name = f'hyperbox-soak-{os.getpid()}'
        if maildir:
            self.users = sorted(d.name for d in pathlib.Path(maildir).iterdir() if d.is_dir())
            if not self.users:
                sys.exit(f'soak: no user folders in {maildir}')
            store = ['-v', f'{pathlib.Path(maildir).resolve()}:/srv/mail']
        else:
            self.users = [f'soak{i + 1}' for i in range(accounts)]
            store = ['--tmpfs', '/srv/mail:rw,mode=1777']
        certs = work / 'certs'
        certs.mkdir()
        subprocess.run(['openssl', 'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '7',
                        '-keyout', certs / 'tls.key', '-out', certs / 'tls.crt', '-subj', '/CN=127.0.0.1',
                        '-addext', 'subjectAltName=IP:127.0.0.1'], check=True, capture_output=True)
        (certs / 'tls.key').chmod(0o644)  # the container's user reads it
        # Last of conf.d (read in name order), over the image's fts.conf and mail.conf.
        (work / 'zz-soak.conf').write_text(DOVECOT_CONF)
        der = ssl.PEM_cert_to_DER_cert((certs / 'tls.crt').read_text())
        self.fingerprint = hashlib.sha256(der).hexdigest()
        subprocess.run(['docker', 'run', '-d', '--rm', '--name', self.name, '-e', f'USER_PASSWORD={PASSWORD}',
                        '-p', f'127.0.0.1:{self.port}:31993', *store,
                        '-v', f'{work / "zz-soak.conf"}:/etc/dovecot/conf.d/zz-soak.conf:ro',
                        # The image's ssl.conf reads its certificate from here.
                        '-v', f'{certs}:/etc/dovecot/ssl:ro', IMAGE], check=True, capture_output=True)
        for _ in range(100):
            try:
                self.connect(self.users[0]).logout()
                return
            except (OSError, imaplib.IMAP4.error):
                time.sleep(0.2)
        self.stop()
        sys.exit('soak: the IMAP server did not start')

    def connect(self, user):
        # The run's own certificate on 127.0.0.1: the app pins it; this tool trusts it too.
        context = ssl.create_default_context(cafile=str(self.work / 'certs' / 'tls.crt'))
        conn = imaplib.IMAP4_SSL('127.0.0.1', self.port, ssl_context=context, timeout=30)
        conn.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)  # an APPEND waits for "+"
        conn.login(user, PASSWORD)
        return conn

    def account(self, user):
        """What the bench gives AccountSetup.save for this user."""
        server = {'host': '127.0.0.1', 'port': self.port, 'security': 'tls'}
        return {'address': f'{user}@example.com', 'name': user.capitalize(), 'password': PASSWORD,
                'fingerprint': self.fingerprint,
                'settings': {'imap': server, 'smtp': server, 'user': user, 'sent_copy': True}}

    def seed(self, mail, messages):
        """`messages` per user over the last 60 days: Inbox 75%, Archive 15%, Sent 10%; 70% read."""
        now = time.time()
        for user in self.users:
            conn = self.connect(user)
            address = f'{user}@example.com'
            for i in range(messages):
                when = time.localtime(now - (messages - i) * 60 * 86400 / messages)
                box = random.choices(['INBOX', 'Archive', 'Sent'], [75, 15, 10])[0]
                flags = '(\\Seen)' if random.random() < 0.7 else None
                raw = mail.message(address, _aware(when))
                conn.append(box, flags, imaplib.Time2Internaldate(when), raw)
            conn.logout()

    def stop(self):
        subprocess.run(['docker', 'rm', '-f', self.name], capture_output=True)


def _aware(struct):
    return datetime.datetime.fromtimestamp(time.mktime(struct)).astimezone()


class Delivery(threading.Thread):
    """New mail while the app runs: `per_minute` messages into random Inboxes, and every third
    message also marks an older Inbox message read on the server (a flag change to sync)."""

    def __init__(self, server, mail, per_minute):
        super().__init__(daemon=True)
        self.server, self.mail, self.per_minute = server, mail, per_minute
        self.stopped = threading.Event()
        self.count = 0
        self.errors = 0

    def run(self):
        if self.per_minute <= 0:
            return
        while not self.stopped.wait(60 / self.per_minute):
            user = random.choice(self.server.users)
            try:
                conn = self.server.connect(user)
                conn.append('INBOX', None, imaplib.Time2Internaldate(time.time()),
                            self.mail.message(f'{user}@example.com', _aware(time.localtime())))
                self.count += 1
                if self.count % 3 == 0:
                    typ, data = conn.select('INBOX')
                    total = int(data[0]) if typ == 'OK' else 0
                    if total > 1:
                        conn.store(str(random.randint(1, total - 1)), '+FLAGS', '(\\Seen)')
                conn.logout()
            except (OSError, imaplib.IMAP4.error):
                self.errors += 1

    def stop(self):
        self.stopped.set()
        self.join(timeout=30)


# --- The run ------------------------------------------------------------------------------------

PHASE = re.compile(r'SOAK-PHASE (\w+) (\d+) (\d+) (.*)$')
ACCOUNT = re.compile(r'SOAK-ACCOUNT (\{.*\})')


class SoakRecorder(bench.Recorder):
    """bench.Recorder with the soak's phases, a memory sample each `every` s and at each phase's
    start, and the anonymous memory by class each `anon_every` s. With `trim_log`, a trim split
    (trimsplit.py) 20 s before the end of each rest phase."""

    def __init__(self, cmd, env, every, anon_every, timeout, trim_log=None):
        self.phases, self.accounts, self.anon, self.trims = [], [], [], []
        self.anon_every, self.last_anon = anon_every, -1e9
        self.trim_log = trim_log
        super().__init__(cmd, env, every, timeout)

    def trim_due(self):
        """Seconds until the trim of the current rest phase, or None (no trim, or done)."""
        if not self.trim_log or not self.phases or self.phases[-1][1] != 'rest':
            return None
        start, _, cycle, *_ = self.phases[-1]
        if self.trims and self.trims[-1][1] == cycle:
            return None
        return max(0.0, start + CYCLE['rest'] - 20 - self.now())

    def read(self, stream, keep):
        for line in stream:
            keep.append(line)
            text = line.rstrip('\n')
            if m := bench.MARKER.search(text):
                self.events.append((self.now(), m.group(1) or 'SYNCED', m.group(2), m.group(4)))
                self.wake.set()
            elif m := PHASE.search(text):
                self.phases.append((self.now(), m.group(1), int(m.group(2)), int(m.group(3)), m.group(4)))
                self.wake.set()
            elif m := ACCOUNT.search(text):
                self.accounts.append(json.loads(m.group(1)))

    def wait(self):
        pid = None
        while self.proc.poll() is None:
            if self.now() > self.timeout:
                bench.os.killpg(self.proc.pid, bench.signal.SIGKILL)
                self.proc.wait()
                sys.exit(f'soak: no result after {self.timeout} s\n{"".join(self.err)[-3000:]}')
            pid = pid or self.bench_pid()
            if pid and self.trim_due() == 0:
                try:
                    r = trimsplit.split(pid, self.trim_log)
                    self.trims.append((self.now(), self.phases[-1][2], r))
                    print(f'soak: {self.now() / 60:5.1f} min  {trimsplit.text(r)}', flush=True)
                except (OSError, TimeoutError) as e:
                    print(f'soak: trim failed: {e}', flush=True)
                    self.trim_log = None
            if pid:
                s = memtree.sample(pid)
                if s:
                    self.samples.append((self.now(), s))
                    if s['main'].get('pss_anon') is not None:
                        print(f"soak: {self.now() / 60:5.1f} min  {s['total']:6.0f} MB  "
                              f"(anonymous {s['main']['pss_anon']:.0f})", flush=True)
                if not bench.MACOS and self.now() - self.last_anon >= self.anon_every:
                    try:
                        self.anon.append((self.now(), dict(anonclass.classify(pid))))
                        self.last_anon = self.now()
                    except OSError:
                        pass
            due = self.trim_due()
            self.wake.wait(self.every if due is None else min(self.every, due))
            self.wake.clear()
        for r in self.readers:
            r.join()
        return self.proc.returncode, ''.join(self.out) + ''.join(self.err)


def run_soak(args):
    if bench.MACOS:
        sys.exit('soak: macOS is not supported yet (the bench would store the test password in the login Keychain)')
    for tool in ('gnome-keyring-daemon', 'openssl', 'weston' if not args.desktop else 'true'):
        if not shutil.which(tool):
            sys.exit(f'soak: needs {tool}')
    bench.build()
    work = pathlib.Path(tempfile.mkdtemp(prefix='hyperbox-soak-'))
    server = delivery = headless = None
    try:
        server = Server(work, args.accounts, args.maildir)
        mail = Mail(seed=7)
        random.seed(7)
        if args.maildir:
            print(f'soak: serving {args.maildir} ({", ".join(server.users)})', flush=True)
        else:
            print(f'soak: seeding {args.accounts} × {args.messages} messages', flush=True)
            server.seed(mail, args.messages)
        options = {'minutes': args.minutes, 'cycle': CYCLE, 'readEvery': 3, 'words': WORDS,
                   'accounts': [server.account(u) for u in server.users]}
        for d in ('data', 'xdg-data', 'keyring'):
            (work / d).mkdir()
        # The bench keeps its settings and home under TMPDIR; the keyring under XDG_DATA_HOME.
        env = dict(os.environ, TMPDIR=str(work), XDG_DATA_HOME=str(work / 'xdg-data'),
                   HYPERBOX_DATA_DIR=str(work / 'data'), HYPERBOX_BENCH_SYNC='1')
        # The app's own trims (crates/app/src/memory.rs) log their time at debug.
        env.setdefault('RUST_LOG', 'info,velopack=warn,hyperbox::memory=debug')
        env.update(kv.split('=', 1) for kv in args.env)
        if not args.desktop:
            headless = bench.Headless().__enter__()
            env.update(WAYLAND_DISPLAY=headless.socket, QT_QPA_PLATFORM='wayland')
        # The trim hook goes into the bench only, not the bus or the keyring.
        trim_log = work / 'trim.log' if args.trim else None
        preload = f'LD_PRELOAD="{trimsplit.build(work)}" TRIMHOOK_LOG="{trim_log}" ' if trim_log else ''
        # A GNOME keyring of the run's own on the private bus, unlocked with a throwaway password.
        keyring = work / 'keyring'
        script = (f'printf soak | gnome-keyring-daemon --foreground --unlock --components=secrets '
                  f'--control-directory="{keyring}" >/dev/null 2>&1 & {preload}"$@"; s=$?; '
                  f'pkill -f "^gnome-keyring-daemon .*--control-directory={keyring}"; exit $s')
        cmd = [*bench.PRIVATE_BUS, 'sh', '-c', script, 'sh', *shlex.split(args.wrap or ''), str(bench.BIN), '0', 'soak',
               json.dumps(options)]
        delivery = Delivery(server, mail, args.deliver)
        delivery.start()
        rec = SoakRecorder(cmd, env, args.every, args.anon_every, args.minutes * 60 + 900, trim_log)
        code, log = rec.wait()
        delivery.stop()
    finally:
        if delivery:
            delivery.stop()
        if headless:
            headless.__exit__()
        if server:
            server.stop()
        shutil.rmtree(work, ignore_errors=True)
    if code != 0 or 'BENCH {' not in log:
        sys.exit(f'soak: hyperbox-bench failed ({code}):\n{log[-3000:]}')
    if not rec.accounts or not all(a.get('ok') for a in rec.accounts):
        sys.exit(f'soak: the accounts were not added: {rec.accounts}\n{log[-3000:]}')
    syncs = [line for line in log.splitlines() if 'sync failed' in line.lower() or 'error' in line.lower()]
    return report(args, rec, delivery, syncs, log)


def app_trims(log):
    """The app's own trims at idle (memory.rs logs each): count, median and max ms."""
    ms = sorted(float(m) for m in re.findall(r'heap trimmed in ([0-9.]+) ms', log))
    if not ms:
        return {'count': 0}
    return {'count': len(ms), 'median_ms': round(statistics.median(ms), 1), 'max_ms': round(ms[-1], 1)}


def report(args, rec, delivery, problems, log=''):
    """The run as JSON: every sample, phase and anonymous split; start, peak, rest and the flat line."""
    synced = next((e[0] for e in rec.events if e[1] == 'SYNCED'), rec.samples[0][0])
    rows = next((int(e[3]) for e in rec.events if e[1] == 'SYNCED'), None)
    end = next((e[0] for e in rec.events if e[1] == 'END' and e[2] == 'soak'), rec.samples[-1][0])
    rel = lambda t: round(t - synced, 1)
    samples = [[rel(t), s['total'], s['main'].get('pss_anon')] for t, s in rec.samples if t >= synced]
    # [t, phase, cycle, rows in the list, sync status] at each phase's start.
    phases = [[rel(t), *rest] for t, *rest in rec.phases]

    def classes(c):
        heap = c.get('glibc main heap', 0)
        arenas = c.get('glibc thread arena (64 MiB aligned)', 0)
        return [round(heap, 1), round(arenas, 1), round(sum(c.values()) - heap - arenas, 1)]
    anon = [[rel(t), *classes(c)] for t, c in rec.anon if t >= synced]
    return {'label': args.label, 'date': time.strftime('%Y-%m-%d'), 'platform': sys.platform,
            'display': 'desktop' if args.desktop else 'headless weston', 'minutes': args.minutes,
            'cycle': CYCLE, 'accounts': len(rec.accounts),
            'messages_per_account': 'maildir' if args.maildir else args.messages,
            'rows_at_start': rows, 'delivered': delivery.count, 'delivery_errors': delivery.errors,
            'run_s': rel(end), 'log_problems': problems[-20:],
            'memory': {'kind': 'pss', 'unit': 'MB', 'every_s': args.every, 'samples': samples,
                       'anon_split': {'columns': ['t', 'main heap', 'thread arenas', 'other anonymous'],
                                      'rows': anon},
                       'phases': phases,
                       'trims': [{'t': rel(t), 'cycle': cycle, **r} for t, cycle, r in rec.trims],
                       'app_trims': app_trims(log),
                       **summary(samples, phases, rel(end))}}


def rest_level(samples, phases, until, end):
    """(t, MB): the median of the samples in the last rest phase that ends by `until` (the last
    phase ends at `end`), at that phase's end; else the median of the last 5 samples before `until`."""
    rests = []
    for i, (t, name, *_) in enumerate(phases):
        if name != 'rest':
            continue
        stop = phases[i + 1][0] if i + 1 < len(phases) else end
        if stop <= until:
            rests.append((t, stop))
    if rests:
        start, stop = rests[-1]
        inside = [s[1] for s in samples if start < s[0] <= stop]
        if inside:
            return stop, statistics.median(inside)
    last = [s for s in samples if s[0] <= until][-5:]
    return (last[-1][0], statistics.median(s[1] for s in last)) if last else (until, None)


def summary(samples, phases, end):
    if not samples:
        return {}
    at = lambda t: next((s for s in samples if s[0] >= t), samples[-1])
    pick = lambda s: {'t': s[0], 'total': s[1], 'anon': s[2]}
    first = rest_level(samples, phases, end / 2, end)
    second = rest_level(samples, phases, end, end)
    hours = (second[0] - first[0]) / 3600
    growth = (second[1] - first[1]) / first[1] * 100 if first[1] and second[1] else None
    return {'start': pick(samples[0]), 'at_1min': pick(at(60)), 'at_2min': pick(at(120)),
            'peak': pick(max(samples, key=lambda s: s[1])), 'end': pick(samples[-1]),
            'rest': {'t': second[0], 'total': second[1]},
            'flat': {'first': {'t': first[0], 'total': first[1]}, 'second': {'t': second[0], 'total': second[1]},
                     'growth_pct': round(growth, 2) if growth is not None else None,
                     'growth_pct_per_hour': round(growth / hours, 2) if growth is not None and hours > 0 else None}}


def check(run):
    """One FAIL line per limit the run is over."""
    kind = run['platform'] + ('-maildir' if run['messages_per_account'] == 'maildir' else '')
    limits = LIMITS.get(kind) or LIMITS.get(run['platform'], LIMITS['linux'])
    mem, fails = run['memory'], []
    for point in ('start', 'peak', 'rest'):
        got, limit = mem[point]['total'], limits[point]
        if limit is None:
            fails.append(f'note: no {point} limit on {run["platform"]} yet')
        elif got is not None and got > limit:
            fails.append(f'FAIL memory {point}: {got:.0f} MB > {limit} MB')
    flat = mem['flat']
    per_hour = flat['growth_pct_per_hour']
    if per_hour is None:
        fails.append('FAIL flat line: the run is too short for two rest levels')
    elif per_hour > limits['growth_per_hour']:
        fails.append(f"FAIL flat line: {per_hour:+.1f}% per hour > {limits['growth_per_hour']}% "
                     f"(rest level {flat['first']['total']:.0f} MB at {flat['first']['t'] / 60:.0f} min, "
                     f"{flat['second']['total']:.0f} MB at {flat['second']['t'] / 60:.0f} min)")
    return fails


def markdown(run):
    mem = run['memory']
    lo = min(s[1] for s in mem['samples'])
    hi = max(s[1] for s in mem['samples'])
    bar = lambda v: '#' * max(1, round(40 * (v - lo) / (hi - lo))) if hi > lo else '#'
    phase_at = lambda t: next((p[1] for p in reversed(mem['phases']) if p[0] <= t), '')
    flat = mem['flat']
    per = run['messages_per_account']
    mail = 'from a Maildir tree' if per == 'maildir' else f'× {per} messages'
    lines = [f"# Soak: {run['label']}", '',
             f"{run['date']}, {run['platform']}, {run['display']}, {run['minutes']} min, cycle "
             f"{', '.join(f'{k} {v} s' for k, v in run['cycle'].items())}. {run['accounts']} accounts {mail} "
             f"on a local IMAP server, {run['rows_at_start']} rows at start, "
             f"{run['delivered']} new messages delivered during the run ({run['delivery_errors']} delivery errors).", '',
             f"Memory ({mem['kind']} of the process tree, MB; anonymous = the main process's anonymous PSS): "
             f"start {mem['start']['total']:.0f}, 1 min {mem['at_1min']['total']:.0f}, 2 min {mem['at_2min']['total']:.0f}, "
             f"peak {mem['peak']['total']:.0f} at {mem['peak']['t'] / 60:.0f} min, end {mem['end']['total']:.0f}, "
             f"rest {mem['rest']['total']:.0f}.", '',
             f"Flat line: rest level {flat['first']['total']:.0f} MB at {flat['first']['t'] / 60:.0f} min, "
             f"{flat['second']['total']:.0f} MB at {flat['second']['t'] / 60:.0f} min: "
             f"{flat['growth_pct']:+.1f}%, {flat['growth_pct_per_hour']:+.1f}% per hour."
             if flat['growth_pct'] is not None else 'Flat line: not measured (run too short).', '',
             *([f"The app's trims at idle: {t['count']}, median {t['median_ms']} ms, max {t['max_ms']} ms.", '']
               if (t := mem.get('app_trims', {})).get('count') else []),
             '## Every sample', '', '| Min | Total | Anonymous | Phase | |', '| ---: | ---: | ---: | --- | --- |']
    for t, total, anon in mem['samples']:
        lines.append(f"| {t / 60:.1f} | {total:.0f} | {anon:.0f} | {phase_at(t)} | `{bar(total)}` |")
    lines += ['', '## Phases', '', '| Min | Phase | Cycle | Rows in the list | Sync status |',
              '| ---: | --- | ---: | ---: | --- |']
    lines += [f"| {t / 60:.1f} | {name} | {cycle} | {rows} | {status} |" for t, name, cycle, rows, status in mem['phases']]
    split = mem['anon_split']['rows']
    if split:
        lines += ['', '## The main process\'s anonymous memory', '',
                  '| Min | Main heap | Thread arenas | Other |', '| ---: | ---: | ---: | ---: |']
        lines += [f"| {t / 60:.1f} | {h:.0f} | {a:.0f} | {o:.0f} |" for t, h, a, o in split]
    if mem.get('trims'):
        lines += ['', '## Trims (malloc_trim(0) near the end of each rest)', '',
                  '| Min | Trim ms | Total MB before / after | Main heap | Arenas | malloc used | malloc free | mmapped |',
                  '| ---: | ---: | --- | --- | --- | ---: | ---: | ---: |']
        for r in mem['trims']:
            b, a, m = r['before'], r['after'], r['malloc']['before']
            lines.append(f"| {r['t'] / 60:.1f} | {r['ms']:.0f} | {b['total']:.0f} / {a['total']:.0f} | "
                         f"{b['heap']:.0f} / {a['heap']:.0f} | {b['arenas']:.0f} / {a['arenas']:.0f} | "
                         f"{m['used']:.0f} | {m['free']:.0f} | {m['mmapped']:.0f} |")
    return '\n'.join(lines) + '\n'


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--minutes', type=float, default=120, help='length of the soak scenario (default 120)')
    ap.add_argument('--label', default='soak')
    ap.add_argument('--accounts', type=int, default=2)
    ap.add_argument('--messages', type=int, default=1500, help='messages per account on the server at start')
    ap.add_argument('--deliver', type=float, default=3, help='new messages per minute during the run')
    ap.add_argument('--every', type=float, default=60, help='seconds between memory samples (default 60)')
    ap.add_argument('--anon-every', type=float, default=300, help='seconds between anonymous splits (default 300)')
    ap.add_argument('--env', action='append', default=[])
    ap.add_argument('--desktop', action='store_true', help='show the window on the desktop, not in a headless Weston')
    ap.add_argument('--trim', action='store_true', help='malloc_trim(0) near the end of each rest, with the memory before and after')
    ap.add_argument('--wrap', metavar='CMD', help='start the bench under this command (heaptrack --record-only -o FILE)')
    ap.add_argument('--maildir', metavar='DIR', help='serve this Maildir++ tree (a folder per user) in place of made-up mail')
    ap.add_argument('--report', metavar='RUN', help='check this saved run against the limits; run nothing')
    args = ap.parse_args()
    if args.report:
        run = json.loads(pathlib.Path(args.report).read_text())
    else:
        run = run_soak(args)
        OUT.mkdir(parents=True, exist_ok=True)
        (OUT / f'{args.label}.soak.json').write_text(json.dumps(run, indent=1))
        (OUT / f'{args.label}.soak.md').write_text(markdown(run))
    print(markdown(run).split('## Every sample')[0])
    fails = check(run)
    for line in fails:
        print(line)
    if any(f.startswith('FAIL') for f in fails):
        sys.exit(f"soak: {sum(f.startswith('FAIL') for f in fails)} limit(s) failed")
    print('soak: within the limits')


if __name__ == '__main__':
    main()
