# Accounts

Signing up, signing in, unlocking, and the keys an account carries. The formats are in `spec/envelope.md` (key hierarchy, Secret Key, login cost) and the endpoints in `spec/protocol.md`.

- **Login is OPAQUE**, so the server never receives the password or anything that can unwrap a key. Signup needs an invite code unless the server runs with `--open-signup`.
- **The password is the only way in.** The account key is wrapped by the password alone, so there's no reset and no recovery. Changing the password rewraps that one key and ends every other session.
- **Argon2 runs off the UI thread:** on the web in a Worker made for each login and thrown away afterwards, which hands back its 128 MiB; on the Mac in a background task.
- **Sessions** are one per device, each labelled with a name sealed under the account key, so only the account can read its device list. They end after 30 days unused, except on This Mac.
- **Staying unlocked** is per device. On the web, "Stay unlocked" (off by default) keeps the session and the account key in IndexedDB under a non-extractable WebCrypto key. The Mac keeps them in the Keychain behind Touch ID after the first password sign-in. Locking and signing out wipe them.
- **The Secret Key** is optional: 128 random bits mixed into the password input, so a stolen server database is no help in guessing the password. Each device keeps it once typed (the web under a WebCrypto key, the Mac in the login keychain) until the account signs out there.
