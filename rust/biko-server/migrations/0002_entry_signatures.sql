-- Signed edits (spec/envelope.md §8.6): each entry carries its author's
-- Ed25519 signature. Entries from before have none and read as unverified.
alter table entries add column sig blob;
