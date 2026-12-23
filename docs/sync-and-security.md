# Sync, backup and security

## Sync your devices

OpenTerm keeps one encrypted file on a server you own. Every device merges with it.

1. Open **Settings > Sync** and choose one of your hosts.
2. Choose a passphrase with at least 8 characters.
3. Tap **Turn on sync**.
4. Do the same on the next device, with the same host, file and passphrase.

If an item changed on two devices, the later change wins. Settings and session logs stay on their device. Switch off **Include saved keys and passwords** to keep those on their device too.

The file is `.config/openterm/vault.openterm.enc` in the home folder of that server's account.

## Make a backup

**Settings > Backup > Export backup** writes one encrypted file. **Import backup** shows what it would change before it changes anything.

> Nobody can reset the passphrase of a backup or of the synced file. Without it, the file cannot be opened.

## How your data is stored

| What | How |
|---|---|
| Hosts, keys, passwords, snippets | Encrypted on the device with ChaCha20-Poly1305 |
| The key to that | Android's key store, or the keyring of your Linux desktop |
| Synced file and backup | Encrypted with your passphrase (scrypt, ChaCha20-Poly1305) |

Without a keyring, Linux keeps the key in a file only you can read, next to the vault in `~/.local/share/openterm`. **Settings > Security** tells you which one it is.

## Lock the app

On Android, switch on **Settings > Security > Lock OpenTerm**. It asks for your fingerprint, face or screen lock when you come back. Open terminals keep running meanwhile.

## The clipboard

- Passwords and private keys you copy stay out of the clipboard history and are cleared after 30 seconds.
- Programs on a server may put text on your clipboard but cannot read it. Change that under **Terminal clipboard access**.
