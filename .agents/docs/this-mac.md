# This Mac

The Mac app can keep notes with no server to run: it hosts `biko-server` in its own process and reaches it without a socket. Requests go straight to the server's router, and the socket is a pair of in-memory channels into the same hub. The engine performs the same effects either way; only the Mac's `Transport` changes.

Why this shape: a server on a localhost port would be reachable by every local process and user, and a backend inside the engine would reimplement sequence numbers, keyrings and OPAQUE a second time.

- **The folder is an ordinary server data folder**, at `~/Library/Application Support/Biko/server`. Any `biko-server` can serve it, and logins, sessions and the device's cache all stay valid. Copying the folder is the only way to move the notes that keeps logins working, since OPAQUE records verify only against their own `server-setup.key`.
- **One process per folder**, by a lock on `server.lock`, so a second copy of the app fails cleanly.
- **It runs with a personal server's settings:** open signup, no quota, relaxed limits, and sessions that never expire, so a Mac left closed for a month still unlocks with Touch ID.
- **It keeps the password.** The notes stay encrypted on disk, and Touch ID unlocks after the first sign-in.
- **Quitting drains it:** queued frames are handled, the WAL is checkpointed and the folder unlocked. An edit lost anyway is still in the outbox for the next launch.
- **Rollback detection stays on:** restoring the folder from a backup older than the device's cache is exactly what it catches.
- **The interface says so:** the status bar says "saved", not "synced"; Devices is hidden; Share explains that sharing needs a server; Storage can show the folder in Finder or back it up. Signing out keeps the notes, and deleting them for good moves the folder to the Trash.
