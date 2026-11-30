-- bikō server schema (PLAN §10.3). Everything meaningful is sealed by clients;
-- the server stores random IDs, sizes, timestamps and ciphertext.

create table accounts (
  id            blob primary key,            -- 16 random bytes, chosen by the client
  username      text not null unique collate nocase,
  opaque_record blob not null,
  key_bundle    blob not null,               -- postcard KeyBundle (spec/envelope.md §8.1)
  quota_bytes   integer,                     -- null = server default
  used_bytes    integer not null default 0,  -- sealed (padded) bytes in spaces this account owns
  created_at    integer not null
);

create table sessions (
  id           blob primary key,
  account_id   blob not null references accounts(id) on delete cascade,
  token_hash   blob not null unique,         -- sha256(token)
  label_sealed blob,
  created_at   integer not null,
  last_seen_at integer not null
);
create index sessions_account on sessions(account_id);

create table invites (
  code_hash  blob primary key,               -- sha256(normalized code)
  uses_left  integer not null,
  expires_at integer,
  created_at integer not null
);

create table spaces (
  id            blob primary key,
  owner_id      blob not null references accounts(id) on delete cascade,
  current_epoch integer not null default 0,
  cursor        integer not null default 0,  -- bumps on every append in the space
  created_at    integer not null
);

create table members (
  space_id   blob not null references spaces(id) on delete cascade,
  account_id blob not null references accounts(id) on delete cascade,
  role       text not null check (role in ('owner', 'editor', 'viewer')),
  added_at   integer not null,
  primary key (space_id, account_id)
);
create index members_account on members(account_id);

create table keyring (
  space_id   blob not null,
  account_id blob not null,
  epoch      integer not null,
  sealed     blob not null,                  -- HPKE-sealed space key
  primary key (space_id, account_id, epoch),
  foreign key (space_id, account_id) references members(space_id, account_id) on delete cascade
);

create table logs (
  space_id        blob not null references spaces(id) on delete cascade,
  id              blob not null,
  head_seq        integer not null default 0,
  changed_cursor  integer not null,          -- spaces.cursor at the last change
  checkpoint_seq  integer,
  checkpoint_blob blob,
  bytes           integer not null default 0, -- sealed bytes of its entries
  primary key (space_id, id)
);
create index logs_changed on logs(space_id, changed_cursor);

create table entries (
  space_id   blob not null,
  log_id     blob not null,
  seq        integer not null,
  client_id  blob not null,                  -- idempotency key from the client
  account_id blob not null,
  sealed     blob not null,
  created_at integer not null,
  primary key (space_id, log_id, seq),
  unique (space_id, log_id, client_id),
  foreign key (space_id, log_id) references logs(space_id, id) on delete cascade
);

create table blobs (
  space_id   blob not null references spaces(id) on delete cascade,
  id         blob not null,                  -- blake3(ciphertext)
  size       integer not null,
  created_at integer not null,
  primary key (space_id, id)
);
