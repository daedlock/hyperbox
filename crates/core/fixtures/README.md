# Fixtures

`demo.json` is the demo data set of the approved design: `Hush.demo` in the Hyperbox UI artifact's `components/bundle.js`.
It is exported, not written by hand. After the bundle changes, export it again:

```bash
node -e "global.window={React:{createElement(){}}};require('./design/system/components/bundle.js');const d=window.Hush.demo;const t=d.threads.map(x=>({from:x.from,subject:x.subject,snippet:x.snippet||'',time:x.time,account:x.account||1,count:x.count||1,unread:!!x.unread,automated:!!x.automated,attachment:!!x.attachment}));process.stdout.write(JSON.stringify({accounts:d.accounts,threads:t},null,1)+'\n')" > crates/core/fixtures/demo.json
```
