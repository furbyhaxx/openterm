# Add servers and sign in

A host is a server you connect to. You can type it, import it, or let OpenTerm find it.

## Type an address

Type `sam@10.0.0.50` or `sam@example.com:2222` into the search field and press Enter. OpenTerm connects and keeps the host in your list.

The same field searches your hosts by name, address, user, tag and group.

## Import what you already have

1. Open the menu next to **+** and choose **Import from a server**.
2. Enter the address of a machine that has your `~/.ssh` folder, and sign in.
3. Tick the hosts, keys and known hosts you want. Keys are never taken without a tick.
4. Check the summary and import.

On Linux, **Import from this computer** reads your local `~/.ssh` the same way.

## Find servers on the network

**Find hosts on the network** looks at the private networks your device is on and lists every machine that answers on port 22. Tap one to add it.

## Sign in with a key

1. Open **Keychain** and choose **Generate key**, or **Import key file** for one you have.
2. Open the key and choose **Install on a server**. OpenTerm adds the public key to `~/.ssh/authorized_keys` there.

A host set to **Automatic** tries your keys first and then asks for a password. To use one certain key, choose it under **Sign in with** in the host.

A **login** is a user name with a password or key that several hosts share. Change it once and it changes for all of them.

## The first connection

OpenTerm shows the fingerprint of a server it has never seen.

- **Trust and save** remembers it.
- **Trust once** asks again next time.

If a known server suddenly shows a different key, OpenTerm stops and warns you. Only continue if you know the server was reinstalled.

## Keep the list tidy

- **Groups** can sit inside other groups. Hosts follow their group's login, terminal theme and Zellij setting.
- **Pin to top** keeps a host at the start of the list.
- A deleted host can be brought back with **Undo** for a few seconds.

## Servers behind other servers

In the host, open **Connection**:

| Setting | Use it for |
|---|---|
| Jump host | A server you can only reach through another one |
| SOCKS5 proxy | A network that needs a proxy, such as `127.0.0.1:1080` |
| Keepalive | How often OpenTerm checks that the connection is still there |
