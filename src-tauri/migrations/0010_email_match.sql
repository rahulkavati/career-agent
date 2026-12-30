-- Which applications a held email could be about, when the user has applied to more than one role at the company.
ALTER TABLE emails ADD COLUMN candidates TEXT;
-- Why an email is held, in words the user can act on.
ALTER TABLE emails ADD COLUMN hold_reason TEXT;
CREATE INDEX IF NOT EXISTS emails_thread ON emails(thread_id);
CREATE INDEX IF NOT EXISTS emails_state ON emails(state);
