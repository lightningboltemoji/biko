-- Owner-signed keyrings (spec/envelope.md §8.4): each sealed space key carries
-- the space owner's signature, so clients only use keys the owner gave them.
alter table keyring add column sig blob;
-- A fresh OPAQUE proof on the session, required to change the password.
alter table sessions add column reauth_at integer;
