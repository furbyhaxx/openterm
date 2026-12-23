# Snippets, port forwards and logs

## Snippets

A snippet is a command you save and run with one tap. Put a name in double braces where a value changes:

```sh
sudo systemctl restart {{service}}
```

OpenTerm asks for `service` each time you run it.

Run a snippet from the tools panel of a terminal, or from **Snippets**, where you pick the terminal. **Insert without running** types it and leaves Enter to you.

To run one after every login, choose it in the host under **Connection**.

## Port forwards

A forward makes a service on one side reachable from the other. Example: Grafana listens on port 3000 of your server and is closed to the outside. With this forward you open it as `http://127.0.0.1:3000` on your device:

| Field | Value |
|---|---|
| Opens on this device | `127.0.0.1`, port `3000` |
| Server | your server |
| Leads to, as seen from the server | `127.0.0.1`, port `3000` |

| Kind | What it does | Same as |
|---|---|---|
| Local | A port on your device leads to a service behind the server | `ssh -L` |
| Remote | A port on the server leads to a service on your side | `ssh -R` |
| SOCKS | A SOCKS5 proxy on your device that goes out through the server | `ssh -D` |

**Start automatically** opens it each time OpenTerm starts.

## Session logs

When you close a terminal, its text is kept under **Logs**. You can search it, bookmark it and add a note. Logs are encrypted like the vault and stay on the device.

Switch them off in **Settings > Security**.
