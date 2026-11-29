import { test } from "node:test";
import assert from "node:assert/strict";
import { all, first, parseXml, textOf } from "../src/calendars/xml.ts";

test("multistatus with prefixes, entities, CDATA and attributes", () => {
  const doc = parseXml(`<?xml version="1.0"?><D:multistatus xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
    <D:response><D:href>/cal/a%20b/</D:href><D:propstat><D:prop>
      <D:displayname>Tom &amp; Jerry &#x263A;</D:displayname>
      <C:calendar-data><![CDATA[BEGIN:VCALENDAR
END:VCALENDAR]]></C:calendar-data>
      <C:supported-calendar-component-set><C:comp name='VEVENT'/></C:supported-calendar-component-set>
    </D:prop></D:propstat></D:response></D:multistatus>`);
  const [r] = all(doc, "response");
  assert.equal(textOf(first(r, "href")), "/cal/a%20b/");
  assert.equal(textOf(first(r, "displayname")), "Tom & Jerry ☺");
  assert.equal(textOf(first(r, "calendar-data")), "BEGIN:VCALENDAR\nEND:VCALENDAR");
  assert.equal(first(r, "comp")?.attrs.name, "VEVENT");
});

test("broken XML never throws", () => {
  assert.doesNotThrow(() => parseXml("<a><b></a></c><<>>&bogus;"));
});
