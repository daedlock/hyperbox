import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Capture driver for "Your domain on Cloudflare" (AddAccount, CloudflareSteps): the out file's name
// picks the state; a size and a theme at its end are not part of it.
//   hyperbox-capture file://$PWD/crates/app/tests/capture/SetupCloudflare.qml /tmp/setup/token-dark.png 1280 800 dark
// welcome (the chooser), token, token-typed, token-busy, token-wrong, token-refused, token-missing,
// token-no-domain, token-offline, token-wait, address, address-typed, address-long, address-many
// (100 domains, the list open), address-inactive, address-busy, address-wrong, address-no-domain,
// address-duplicate, plan, plan-records, plan-resumes, plan-finish, plan-warnings,
// plan-warnings-more, plan-long, plan-offline, blocked, blocked-permission, blocked-more,
// blocked-names, blocked-policy, blocked-policy-lost, setup, setup-test, setup-finish,
// setup-stopped, setup-changed, setup-permission, setup-not-ready, setup-offline, setup-failed,
// setup-keyring, setup-save, connected, exists, exists-long, exists-wrong, exists-busy,
// new-password, new-password-busy, new-password-failed, new-password-stopped, new-password-save.
// The demo service: no network. A page's `start` is its button without the call, and the answers are
// sent as the signals of its CloudflareSetup.
Item {
    id: test
    property bool busy: true
    width: 1280
    height: 800

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string state: out.replace(/^.*\//, "").replace(/\.png$/, "").replace(/-(system-)?(dark|light)$/, "").replace(/-\d+x\d+$/, "")

    AddAccount {
        id: flow
        anchors.fill: parent
        firstRun: false
    }
    readonly property Item steps: flow.cloudflare

    readonly property var permission: ({
        sending: { permission: "sending", scope: "Account", group: "Email Sending", access: "Edit" },
        rules: { permission: "routing_rules", scope: "Zone", group: "Email Routing Rules", access: "Edit" },
        settings: { permission: "zone_settings", scope: "Zone", group: "Zone Settings", access: "Edit" }
    })
    // 64 characters, and a domain that fills the 90 of an address.
    readonly property string longName: "correspondence-of-the-north-harbour-trading-company-for-tomorrow"
    readonly property string longDomain: "correspondence.of-the-north-harbour-trading-company-and-its-friends.example"

    function send(signal, json) {
        steps.setup[signal](JSON.stringify(json))
    }
    // The answer of a call.
    function answered(call, json) {
        steps.start(call)
        send({ signIn: "signedIn", plan: "planned" }[call] ?? "opened", json)
    }
    function typeToken() {
        steps.page = "token"
        steps.token = "example-token-0123456789"
    }
    function signedIn(domains) {
        typeToken()
        answered("signIn", { ok: true, domains: domains })
    }
    function domain(name, active) { return { name: name, account: "Example Studio", active: active !== false } }
    function address(name, at) {
        signedIn([domain(at ?? "example.com"), domain("studio.example"), domain("old.example", false)])
        steps.name = name
    }
    function part(name, exists, more) { return Object.assign({ part: name, exists: exists }, more) }
    readonly property var records: [
        { kind: "MX", name: "example.com", content: "route1.mx.cloudflare.net", priority: 12 },
        { kind: "MX", name: "example.com", content: "route2.mx.cloudflare.net", priority: 45 },
        { kind: "MX", name: "example.com", content: "route3.mx.cloudflare.net", priority: 88 },
        { kind: "TXT", name: "example.com", content: "v=spf1 include:_spf.mx.cloudflare.net ~all", priority: null },
        { kind: "TXT", name: "cf2024-1._domainkey.example.com", content: "v=DKIM1; h=sha256; k=rsa; p=" + "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8A".repeat(8), priority: null },
        { kind: "TXT", name: "_dmarc.example.com", content: "v=DMARC1; p=reject;", priority: null },
        { kind: "SRV", name: "_jmap._tcp.example.com", content: "1 443 hyperbox-mail-0123456789ab.example-studio.workers.dev", priority: 0 }
    ]
    function plan(more, name, at) {
        address(name ?? "you", at)
        const account = steps.address
        answered("plan", Object.assign({
            ok: true, state: "set_up", address: account, domain: account.slice(account.indexOf("@") + 1), account: "Example Studio", resumes: false,
            parts: [part("workers_dev", true, { name: "example-studio" }), part("worker", false, { name: "hyperbox-mail-0123456789ab" }),
                part("bucket", false, { name: "hyperbox-mail-0123456789ab" }), part("sending", false), part("routing", false), part("rule", false), part("discovery", false)],
            records: records, blockers: [], warnings: [{ warning: "strict_policy" }]
        }, more))
    }
    function blocked(blockers) { plan({ blockers: blockers.map(b => Object.assign({ page: "https://dash.cloudflare.com/" }, b)), warnings: [] }) }
    function setUp(step) {
        plan({})
        steps.start("setUp")
        steps.page = "setUp"
        steps.setup.stepStarted(step)
    }
    function halted(step, json) {
        setUp(step)
        send("opened", Object.assign({ ok: false, step: step }, json))
    }
    function exists(name, at) {
        plan({ state: "complete" }, name, at)
    }

    readonly property var states: ({
        "welcome": () => flow.step = "welcome",
        "token": () => {},
        "token-typed": () => typeToken(),
        "token-busy": () => { typeToken(); steps.start("signIn") },
        "token-wrong": () => { typeToken(); answered("signIn", { ok: false, kind: "not_token" }) },
        "token-refused": () => { typeToken(); answered("signIn", { ok: false, kind: "refused" }) },
        "token-missing": () => { typeToken(); answered("signIn", { ok: false, kind: "permission", permissions: [permission.sending, permission.rules] }) },
        "token-no-domain": () => { typeToken(); answered("signIn", { ok: false, kind: "no_domains" }) },
        "token-offline": () => { typeToken(); answered("signIn", { ok: false, kind: "offline" }) },
        "token-wait": () => { typeToken(); answered("signIn", { ok: false, kind: "busy", retry_after: 240 }) },
        "address": () => address(""),
        "address-typed": () => address("you"),
        "address-long": () => address(longName, "north-harbour-trade.example"),
        "address-many": () => {
            signedIn(Array.from({ length: 100 }, (_, i) => domain("domain-" + String(i + 1).padStart(3, "0") + ".example", i < 97)))
            steps.name = "you"
        },
        "address-inactive": () => { address("you"); steps.domain = "old.example" },
        "address-busy": () => { address("you"); steps.start("plan") },
        "address-wrong": () => { address("you there"); answered("plan", { ok: false, kind: "address" }) },
        "address-no-domain": () => { address("you"); answered("plan", { ok: false, kind: "no_domain" }) },
        "address-duplicate": () => { address("you"); answered("plan", { ok: false, kind: "duplicate", address: "you@example.com" }) },
        "plan": () => plan({}),
        "plan-records": () => plan({}),
        "plan-resumes": () => plan({ resumes: true, warnings: [], records: records.slice(4),
            parts: [part("workers_dev", true, { name: "example-studio" }), part("worker", true, { name: "x" }), part("bucket", true, { name: "x" }),
                part("sending", false), part("routing", false), part("rule", false), part("discovery", false)] }),
        "plan-finish": () => plan({ resumes: true, warnings: [], records: [], parts: ["workers_dev", "worker", "bucket", "sending", "routing", "rule", "discovery"].map(name => part(name, true, { name: "x" })) }),
        "plan-warnings": () => plan({ warnings: [{ warning: "other_senders", signs: ["TXT example.com", "TXT s1._domainkey.example.com"] }, { warning: "parent_policy", domain: "example.com" },
            { warning: "catch_all" }] }),
        "plan-warnings-more": () => plan({ parts: [part("workers_dev", false, { name: "hyperbox-0123456789ab" }), part("worker", false, { name: "x" }), part("rule", false)], records: records.slice(5, 6),
            warnings: [{ warning: "in_use" }, { warning: "mail_at_address", hosts: ["192.0.2.10", "server.example.net"] },
                { warning: "old_rules", addresses: ["sales@example.com", "*@example.com"] }, { warning: "strict_policy" }] }),
        "plan-long": () => plan({ account: "The account of North Harbour Trading and its friends" }, "you", longDomain),
        "plan-offline": () => { plan({}); steps.planHeld = false; answered("plan", { ok: false, kind: "offline" }) },
        "blocked": () => blocked([{ blocker: "other_provider", hosts: ["aspmx.example.net", "alt1.aspmx.example.net"] }, { blocker: "root_spf", records: ["v=spf1 include:_spf.example.net ~all"] }]),
        "blocked-permission": () => blocked([{ blocker: "permission", permission: permission.settings }]),
        "blocked-more": () => blocked([{ blocker: "domain_not_active" }, { blocker: "r2_off" }, { blocker: "verified_only" }]),
        "blocked-names": () => blocked([{ blocker: "name_taken", what: "worker", name: "hyperbox-mail-0123456789ab" }, { blocker: "name_taken", what: "bucket", name: "hyperbox-mail-0123456789ab" }, { blocker: "address_in_use" }, { blocker: "sending_records", codes: ["2008", "2010"] }]),
        "blocked-policy": () => blocked([{ blocker: "mta_sts", readable: true }, { blocker: "name_taken", what: "rule", name: "hyperbox-mail-0123456789ab" }]),
        "blocked-policy-lost": () => blocked([{ blocker: "mta_sts", readable: false }]),
        "setup": () => setUp("sending"),
        "setup-test": () => setUp("test"),
        "setup-finish": () => setUp("finish"),
        "setup-stopped": () => { setUp("test"); steps.running = ""; steps.halted = true; steps.problem = { kind: "stopped" } },
        "setup-changed": () => halted("sending", { kind: "changed" }),
        "setup-permission": () => halted("sending", { kind: "permission", permissions: [permission.sending] }),
        "setup-not-ready": () => halted("test", { kind: "not_ready" }),
        "setup-offline": () => halted("receiving", { kind: "offline" }),
        "setup-failed": () => halted("rule", { kind: "failed" }),
        "setup-keyring": () => { setUp("check"); steps.at = ""; send("opened", { ok: false, kind: "keyring" }) },
        "setup-save": () => { setUp("finish"); send("opened", { ok: true }); send("saved", { ok: false, kind: "failed" }) },
        "connected": () => { setUp("finish"); steps.ready = true; steps.running = ""; flow.connected = true },
        "exists": () => exists("you"),
        "exists-long": () => exists(longName, "north-harbour-trade.example"),
        "exists-wrong": () => { exists("you"); steps.password = "not-the-password"; answered("open", { ok: false, kind: "password" }) },
        "exists-busy": () => { exists("you"); steps.password = "0123456789abcdef"; steps.start("open") },
        "new-password": () => { exists("you"); steps.page = "newPassword" },
        "new-password-busy": () => { exists("you"); steps.page = "newPassword"; steps.start("newPassword") },
        "new-password-failed": () => { exists("you"); steps.page = "newPassword"; answered("newPassword", { ok: false, kind: "not_ready" }) },
        "new-password-stopped": () => { exists("you"); steps.page = "newPassword"; steps.start("newPassword"); steps.running = ""; steps.during = "newPassword"; steps.problem = { kind: "stopped" } },
        "new-password-save": () => { exists("you"); steps.page = "newPassword"; answered("newPassword", { ok: true }); send("saved", { ok: false, kind: "failed" }) }
    })

    LayoutAudit { id: audit }

    Timer {
        running: true
        interval: 200
        onTriggered: {
            Theme.motionScale = 1 // the spinners show
            if (test.state !== "welcome") flow.pick("cloudflare")
            const run = test.states[test.state]
            if (!run) console.error("no state " + test.state)
            else run()
            opens.start()
        }
    }
    // What opens on the page that shows.
    Timer {
        id: opens
        interval: 1200
        onTriggered: {
            if (test.state === "plan-records") test.steps.recordsOpen = true
            if (test.state === "address-many") test.steps.domainField.openList()
            done.start()
        }
    }
    Timer {
        id: done
        interval: 600
        onTriggered: {
            audit.run(test.Window.window, null)
            test.busy = false
        }
    }
}
