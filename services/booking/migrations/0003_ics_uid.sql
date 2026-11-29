-- The UID of a booking's .ics file for the invitee. Every later file keeps it, so the invitee's
-- calendar updates its event and makes no second one.
ALTER TABLE bookings ADD COLUMN ics_uid TEXT;
