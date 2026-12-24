import QtQuick
import Hyperbox.Ui

// The words for the kinds that `CloudflareSetup` answers with (its module doc lists them): the
// parts of a mailbox, the warnings, what stops a set-up, its steps and what can go wrong; and the
// same for the update and the removal of a mailbox.
//     CloudflareWords { id: words }  words.part({ part: "bucket" })
QtObject {
    // A long address or host that can go on in a second line: Qt breaks a line at a space or a
    // hyphen, and an address has up to 90 characters. A zero-width space before each @ and dot,
    // and in a long part, gives it the places.
    function breakable(text) {
        return text.length <= 40 ? text
            : text.replace(/[@.]/g, "\u200b$&").replace(/[^@.\u200b-]{30}/g, "$&\u200b")
    }
    function list(items) { return items.map(breakable).join(", ") }

    // A permission by Cloudflare's name. Its pages say "Edit" or "Write" for the same access.
    function group(p) { return p.group.replace(/ /g, "\u00a0") }
    function permission(p) {
        return (p.access === "Read" ? qsTr("%1 (read)") : qsTr("%1 (write)")).replace(" ", "\u00a0").arg(group(p))
    }

    // A part that the set-up makes, as a line of SetupSteps.
    function part(p) {
        const lines = {
            workers_dev: { label: qsTr("A name for your account"), meta: "workers.dev",
                detail: qsTr("%1.workers.dev, for each Worker in the account").arg(p.name) },
            bucket: { label: qsTr("Storage for your mail"), meta: "R2" },
            worker: { label: qsTr("The mailbox"), meta: "Worker", detail: qsTr("It has a calendar too.") },
            sending: { label: qsTr("Sending for the domain"), meta: "Email Sending" },
            routing: { label: qsTr("Receiving for the domain"), meta: "Email Routing" },
            rule: { label: qsTr("A rule for your address"), meta: "Email Routing" },
            discovery: { label: qsTr("A record for mail apps"), meta: "DNS",
                detail: qsTr("Public: everybody can see where the mailbox is.") }
        }
        return Object.assign({ state: "wait" }, lines[p.part])
    }

    // A warning as a line of SetupSteps.
    function warning(w) {
        const lines = {
            other_senders: () => [qsTr("Other services send mail for this domain"),
                qsTr("Hyperbox adds a DMARC record that refuses nothing (p=none), so their mail still arrives. Found: %1.").arg(list(w.signs))],
            in_use: () => [qsTr("People can have addresses at this domain"),
                qsTr("Hyperbox adds a DMARC record that refuses nothing (p=none), so mail that they send from other services still arrives.")],
            strict_policy: () => [qsTr("Only Cloudflare can send for this domain"),
                qsTr("Cloudflare adds a DMARC record (p=reject): mail of this domain from other services is refused.")],
            parent_policy: () => [qsTr("This domain gets its own DMARC policy"),
                qsTr("Until now the policy of %1 counts for it. The new record counts in its place.").arg(breakable(w.domain))],
            mail_at_address: () => [qsTr("A server can get mail for this domain today"),
                qsTr("Cloudflare gets that mail after the set-up. The server: %1.").arg(list(w.hosts))],
            old_rules: () => [qsTr("Old routing rules work again"),
                qsTr("Email Routing is off now. When it is on, the rules for these addresses count again: %1.").arg(list(w.addresses))],
            catch_all: () => [qsTr("The catch-all rule gets this mail today"),
                qsTr("After the set-up, the mail of this address goes to the mailbox.")]
        }
        const [label, detail] = lines[w.warning]()
        return { state: "warn", label: label, detail: detail }
    }

    // What the version `then` brings to a mailbox of the version `now`, as one line, or "".
    function news(now, then) {
        return now !== null && now < 3 && then >= 3 ? qsTr("A calendar for your events and invitations") : ""
    }

    // What goes with a mailbox, as a line of SetupSteps; `all` are the parts that go.
    function goes(p, index, all) {
        const lines = {
            bucket: () => ({ label: qsTr("All its mail"), meta: messages(p.mail),
                detail: qsTr("%1 in R2. Nobody can bring it back.").arg(p.mail.whole ? Format.size(p.mail.bytes) : qsTr("More than %1").arg(Format.size(p.mail.bytes))) }),
            calendar: () => ({ label: qsTr("Its calendar"), meta: events(p.events), detail: p.events > 0 ? qsTr("Nobody can bring it back.") : "" }),
            // Without the password of the mailbox nobody knows if it has a calendar.
            worker: () => ({ label: qsTr("The mailbox"), meta: "Worker", detail: all.some(q => q.part === "calendar") ? qsTr("With its folders, stars and read marks.")
                : qsTr("With its folders, stars and read marks, and with its calendar if it has one.") }),
            rule: () => ({ label: qsTr("The rule for your address"), meta: "Email Routing" }),
            discovery: () => ({ label: qsTr("The record for mail apps"), meta: "DNS",
                detail: p.then ? qsTr("It leads to the mailbox %1 after that.").arg(breakable(p.then)) : "" }),
            sending: () => ({ label: qsTr("Sending for the domain"), meta: "Email Sending",
                detail: qsTr("After that, no app can send mail of this domain with Cloudflare.") }),
            routing: () => ({ label: qsTr("Receiving for the domain"), meta: "Email Routing" }),
            dmarc: () => ({ label: qsTr("The DMARC record"), meta: "DNS" })
        }
        return Object.assign({ state: "wait" }, lines[p.part]())
    }
    function messages(mail) {
        const count = Format.locale.toString(mail.messages, "f", 0)
        return !mail.whole ? qsTr("more than %1 messages").arg(count)
            : mail.messages === 0 ? qsTr("no message") : mail.messages === 1 ? qsTr("1 message") : qsTr("%1 messages").arg(count)
    }
    function events(count) {
        return count === 0 ? qsTr("no event") : count === 1 ? qsTr("1 event") : qsTr("%1 events").arg(Format.locale.toString(count, "f", 0))
    }
    // What stays on the domain, and why, as a line of SetupSteps.
    function stays(p) {
        const labels = { sending: qsTr("Sending for the domain"), routing: qsTr("Receiving for the domain"),
            dmarc: qsTr("The DMARC record"), discovery: qsTr("The record for mail apps") }
        const reasons = {
            other_mailboxes: () => qsTr("Another mailbox needs it: %1.").arg(list(p.addresses)),
            other_rules: () => qsTr("Other routing rules are on: %1.").arg(list(p.addresses)),
            other_senders: () => qsTr("These Workers can send mail of the domain: %1.").arg(list(p.workers)),
            not_added: () => qsTr("Hyperbox did not add it."),
            changed: () => qsTr("Its DNS records changed since Hyperbox added it."),
            leads_elsewhere: () => qsTr("It is for another mail service.")
        }
        return { state: "info", label: labels[p.part], detail: reasons[p.why]() }
    }
    // What happens to mail to the address after a removal, as a banner { tone, icon, text }.
    function laterMail(kind) {
        const lines = {
            bounces: ["", "info", qsTr("Mail that comes later goes back to its sender.")],
            other_rule: ["", "info", qsTr("Mail that comes later goes where another routing rule sends it.")],
            dropped: ["warning", "alert", qsTr("Another routing rule drops mail that comes later, and the sender does not hear of it.")],
            other_provider: ["", "info", qsTr("Mail that comes later goes to the other provider of the domain.")]
        }
        const [tone, icon, text] = lines[kind]
        return { tone: tone, icon: icon, text: text }
    }

    // Why there is no update or no removal: { title, head, text, page }. `title` is over the page,
    // `head` on its card.
    function answer(a, purpose) {
        const address = breakable(a.address)
        const deletes = purpose === "remove"
        const lines = {
            up_to_date: () => [qsTr("Your mailbox is up to date"), qsTr("Version %1 is in use").arg(a.version), qsTr("There is nothing to update.")],
            no_mailbox: () => [qsTr("Cloudflare has no such mailbox"), qsTr("Nothing is left to delete"),
                qsTr("The Cloudflare account of this token has no mailbox for %1. If it was deleted before, remove the account from this computer too.").arg(address)],
            other_mailbox: () => [qsTr("This is another mailbox"), qsTr("Hyperbox did not change it"),
                qsTr("The mailbox of %1 on Cloudflare is not the one that this account uses. To use the new one, remove the account from this computer, then add it with Your domain on Cloudflare.").arg(address)],
            not_ours: () => [deletes ? qsTr("Hyperbox cannot delete this mailbox") : qsTr("Hyperbox cannot update this mailbox"), qsTr("The Worker has no mark of Hyperbox"),
                qsTr("Its tags on Cloudflare changed, so Hyperbox cannot know that it is the mailbox of %1 and does not touch it.").arg(address)],
            unfinished: () => [qsTr("Hyperbox cannot update this mailbox"), qsTr("Its set-up is not complete"),
                qsTr("Another set-up of %1 started and did not end. Finish it on the computer that started it, then check again.").arg(address)],
            removing: () => [qsTr("Hyperbox cannot update this mailbox"), qsTr("The mailbox is being deleted"),
                qsTr("A removal of %1 started and did not end. Finish it: you cannot keep the mailbox, and new mail can go back to its sender.").arg(address)],
            not_answering: () => [qsTr("Hyperbox cannot update this mailbox"), qsTr("The mailbox does not answer"),
                qsTr("Hyperbox must see that the new version works, so it changes nothing now. Check that the account syncs, then check again.")],
            two_versions: () => [qsTr("Hyperbox cannot update this mailbox"), qsTr("Two versions share the mailbox"),
                qsTr("On Cloudflare, a gradual deployment of the Worker is on. Give one version all the requests, then check again.")]
        }
        const [title, head, text] = lines[a.state]()
        return { title: title, head: head, text: text, page: a.page ?? "" }
    }

    // What the person changes on Cloudflare before a set-up or a removal can start, as cards:
    // [{ title, text, facts, page, permission, removing }]. The missing permissions are one card.
    function blockers(plan) {
        const permissions = plan.blockers.filter(b => b.blocker === "permission")
        const cards = plan.blockers.filter(b => b.blocker !== "permission").map(b => blocker(b, plan))
        if (permissions.length > 0) {
            const card = missing(permissions.map(b => b.permission))
            cards.unshift(Object.assign(card, { page: permissions[0].page, permission: true }))
        }
        return cards
    }
    // { title, text, facts, names }
    function missing(permissions) {
        return {
            title: permissions.length === 1 ? qsTr("The token needs one more permission")
                : qsTr("The token needs %1 more permissions").arg(permissions.length),
            text: permissions.length === 1 ? qsTr("Add it to the token on Cloudflare, or make a new token.")
                : qsTr("Add them to the token on Cloudflare, or make a new token."),
            facts: permissions.map(p => ({ label: p.scope, value: permission(p) })),
            names: permissions.map(permission).join(", ")
        }
    }
    function blocker(b, plan) {
        const domain = breakable(plan.domain)
        const cards = {
            domain_not_active: () => [qsTr("The domain is not active on Cloudflare"),
                qsTr("Cloudflare does not answer for the DNS of %1 yet. Change the name servers where you bought the domain, or wait until Cloudflare shows it as active.").arg(domain)],
            // Most likely a part of an earlier mailbox of this address: it can hold the only copy.
            name_taken: () => ({
                worker: [qsTr("A Worker has the name of this mailbox"),
                    qsTr("It can be an earlier mailbox of this address. If you remove it, its folders and read marks are gone. Hyperbox does not change it. Choose another address, or remove %1 if you are sure.").arg(breakable(b.name))],
                bucket: [qsTr("An R2 bucket has the name of this mailbox"),
                    qsTr("It can hold all the mail of an earlier mailbox of this address. If you remove it, that mail is gone. Hyperbox does not change it. Choose another address, or remove %1 if you are sure.").arg(breakable(b.name))],
                rule: [qsTr("A routing rule has the name of this mailbox"),
                    qsTr("The rule %1 is for another address, and Hyperbox does not change it. Rename or remove it, or choose another address.").arg(breakable(b.name))]
            })[b.what],
            r2_off: () => [qsTr("R2 is off"),
                qsTr("The mailbox keeps your mail in R2, the storage of Cloudflare. Turn R2 on in your account.")],
            verified_only: () => [qsTr("The account cannot send to everybody"),
                qsTr("It sends only to your own verified addresses. To send to everybody, it needs the Workers Paid plan.")],
            other_provider: () => [qsTr("Another provider gets the mail"),
                qsTr("The mail of %1 goes to %2. If you do not need that provider any more, remove its MX records. If you do, use another domain.").arg(domain).arg(list(b.hosts))],
            // Senders keep a policy, and no look shows Hyperbox which one they have: only the person
            // can wait long enough.
            mta_sts: () => b.readable
                ? [qsTr("The MTA-STS policy stops Cloudflare"),
                    qsTr("The policy file does not allow the mail servers of Cloudflare. First add the line %1 to %2. Then change the id in the DNS record %3. Then wait for the time in the old max_age: until then, senders can refuse your mail.")
                        .arg("mx:\u00a0*.mx.cloudflare.net").arg(breakable("https://mta-sts." + plan.domain + "/.well-known/mta-sts.txt")).arg("_mta-sts")]
                : [qsTr("Hyperbox cannot read the MTA-STS policy"),
                    qsTr("The domain has the DNS record %1, but Hyperbox finds no policy at %2. Put the file back, or remove the record if you do not use MTA-STS. Senders can keep an old policy for some weeks and refuse your mail until then.")
                        .arg("_mta-sts").arg(breakable("https://mta-sts." + plan.domain + "/.well-known/mta-sts.txt"))],
            root_spf: () => [qsTr("The SPF record does not allow Cloudflare"),
                qsTr("The domain must have one SPF record, with %1 in it. It has now:").arg("include:_spf.mx.cloudflare.net")
                    + "\n" + b.records.join("\n")],
            address_in_use: () => [qsTr("Another rule has this address"),
                qsTr("An Email Routing rule gets the mail of this address. Remove the rule, or choose another address.")],
            removing: () => [qsTr("The mailbox is being deleted"),
                qsTr("A removal of %1 started and did not end. Finish it, then the address is free for a new mailbox.").arg(breakable(plan.address))],
            // In the way of a removal.
            worker_in_use: () => [qsTr("Something else uses the mailbox"),
                qsTr("These lead to the Worker of the mailbox: %1. Change them first, or they stop.").arg(list(b.by))],
            bucket_in_use: () => [qsTr("Another Worker uses the storage"),
                qsTr("These Workers are bound to the bucket with the mail: %1. Take the bucket away from them first.").arg(list(b.by))],
            other_files: () => [qsTr("The storage has other files"),
                qsTr("The bucket %1 has files that are not mail, and they would be gone too. Move them to another bucket first.").arg(breakable(b.bucket))],
            sending_records: () => [qsTr("DNS records are in the way"),
                qsTr("Email Sending cannot start with the DNS records of the domain. Cloudflare shows which ones to change (%1).").arg(b.codes.join(", "))]
        }
        const [title, text] = cards[b.blocker]()
        return { title: title, text: text, facts: [], page: b.page, permission: false, removing: b.blocker === "removing" }
    }

    // The steps of a set-up, in the order they run.
    readonly property var steps: [
        { step: "check", label: qsTr("Check your account") },
        { step: "storage", label: qsTr("Make the storage") },
        { step: "worker", label: qsTr("Make the mailbox") },
        { step: "answer", label: qsTr("Wait for the mailbox to answer") },
        { step: "sending", label: qsTr("Turn on sending") },
        { step: "receiving", label: qsTr("Turn on receiving") },
        { step: "rule", label: qsTr("Bring your mail to the mailbox") },
        { step: "discovery", label: qsTr("Tell mail apps where it is") },
        { step: "test", label: qsTr("Send a test message"), meta: qsTr("about 1 minute") },
        { step: "finish", label: qsTr("Finish") }
    ]

    // The steps of an update. `back` runs only when the new version did not work.
    readonly property var updateSteps: [
        { step: "check", label: qsTr("Check the mailbox") },
        { step: "upload", label: qsTr("Send the new version to Cloudflare") },
        { step: "answer", label: qsTr("See that it works") },
        { step: "back", label: qsTr("Go back to the version before") }
    ]
    // The steps of a removal.
    readonly property var removalSteps: [
        { step: "check", label: qsTr("Check your account") },
        { step: "mark", label: qsTr("Mark the mailbox") },
        { step: "rule", label: qsTr("Stop new mail") },
        { step: "deliveries", label: qsTr("Wait for mail on its way"), meta: qsTr("half a minute") },
        { step: "discovery", label: qsTr("Change the record for mail apps") },
        { step: "domain", label: qsTr("Clean up the domain") },
        { step: "mail", label: qsTr("Delete the mail") },
        { step: "bucket", label: qsTr("Delete the storage") },
        { step: "worker", label: qsTr("Delete the mailbox") }
    ]
    function left(count) {
        return count === 1 ? qsTr("1 message left") : qsTr("%1 left").arg(Format.locale.toString(count, "f", 0))
    }

    function waitText(seconds) {
        return seconds === null || seconds === undefined ? qsTr("Cloudflare is busy. Try again in some minutes.")
            : seconds <= 60 ? qsTr("Cloudflare asked Hyperbox to wait. Try again in a minute.")
            : qsTr("Cloudflare asked Hyperbox to wait. Try again in %1 minutes.").arg(Math.ceil(seconds / 60))
    }
    // The call that failed: signIn | plan | setUp | open | newPassword | save, saveSignedIn (the
    // person has the password), planUpdate | update | planRemoval | remove.
    readonly property var failures: ({
        signIn: qsTr("Hyperbox could not sign in to Cloudflare. Try again."),
        plan: qsTr("Hyperbox could not check the domain. Try again."),
        setUp: qsTr("Cloudflare did not do this step. Try again."),
        open: qsTr("Hyperbox could not open the mailbox. Try again."),
        newPassword: qsTr("Hyperbox could not make a new password. Try again."),
        save: qsTr("Hyperbox could not save the account. Try again: if you leave now, the mailbox can need a new password."),
        saveSignedIn: qsTr("Hyperbox could not save the account. Try again."),
        planUpdate: qsTr("Hyperbox could not check the mailbox. Try again."),
        update: qsTr("Cloudflare did not do this step. Try again."),
        planRemoval: qsTr("Hyperbox could not check the mailbox. Try again."),
        remove: qsTr("Cloudflare did not do this step. Try again.")
    })
    // A failure as a banner { tone, icon, text }; null when a field or a card says it.
    function problem(p, during, address, keyring) {
        const danger = text => ({ tone: "danger", icon: "alert", text: text })
        const warning = (icon, text) => ({ tone: "warning", icon: icon, text: text })
        switch (p.kind) {
        case "offline": return warning("wifi-off", qsTr("Hyperbox cannot reach Cloudflare. Check your internet connection."))
        case "busy": return warning("clock", waitText(p.retry_after))
        case "refused": return danger(qsTr("Cloudflare does not accept the token any more. Use another token."))
        case "permission": return danger(qsTr("The token does not have the permission %1.").arg(missing(p.permissions).names))
        case "changed": return warning("alert", ["setUp", "update", "remove"].includes(during)
            ? qsTr("Something changed on Cloudflare since you saw the plan, so Hyperbox stopped. Look at the new plan first.")
            : qsTr("The mailbox changed on Cloudflare. Check it again."))
        case "not_ready": return warning("clock", during === "setUp"
            ? qsTr("The mailbox does not work yet. Cloudflare can need more time: try again in some minutes.")
            // It comes only after Cloudflare took the new password.
            : during === "newPassword" ? qsTr("The old password is gone, but the mailbox does not take the new one yet. Try again in a minute.")
            : during === "remove" ? qsTr("The mailbox did not delete all its mail yet. Try again in some minutes.")
            : qsTr("The mailbox does not answer yet. Try again in a minute."))
        case "account": return danger(qsTr("Hyperbox could not remove the account from this computer. Remove it by hand."))
        case "keyring": return { tone: "danger", icon: "lock", text: keyring }
        case "duplicate": return { tone: "", icon: "check", text: qsTr("%1 is already in Hyperbox.").arg(breakable(p.address ?? address)) }
        case "failed": return danger(failures[during])
        // Their own page says what a stop leaves.
        case "stopped": return during !== "newPassword" ? null
            : warning("alert", qsTr("Hyperbox stopped, but the old password can be gone already. If it does not work, make a new one."))
        default: return null // password, address, no_domain, not_token, no_domains: at their field
        }
    }
}
