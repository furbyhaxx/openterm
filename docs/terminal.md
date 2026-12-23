# Use the terminal

## On a touch screen

| Do this | To |
|---|---|
| Tap | Open the keyboard |
| Tap twice | Press Tab, to complete a command |
| Drag | Scroll back |
| Press and hold | Select a word, then drag the handles |
| Tap a link | Open or copy it |
| Pinch | Change the text size |

While you read further up, the view stays where it is. A button shows how many new lines arrived and takes you back to the end.

**Key bar.** The row above the keyboard has the keys a phone lacks. Tap **ctrl** once for the next key, twice to hold it. Choose and order the keys in **Settings > Keyboard > Key bar**.

**Joystick.** Drag it to send arrow keys. Further out repeats faster. Hold its handle to move it, or switch it off in **Settings > Keyboard**.

**Tools.** The panel button at the top opens function keys, snippets, command history, themes and Zellij.

## With a mouse and keyboard

| Do this | To |
|---|---|
| Ctrl+click a link | Open it |
| Double click, triple click | Select a word, a line |
| Ctrl+Shift+C, Ctrl+Shift+V | Copy, paste |
| Ctrl+wheel | Change the text size |

With a keyboard on an Android device, **Esc** goes to the program, as in `vim`. Back leaves the terminal.

All shortcuts are in [Keyboard shortcuts](shortcuts.md).

## When the connection drops

OpenTerm tries again up to 8 times, with longer pauses each time. **Try again** connects at once. Keys you type while it is down are dropped, so nothing you typed blind lands in the new shell.

On Android a notification shows open sessions and has **Disconnect all**. It keeps them alive while the app is in the background.

What a program was doing on the server ends with the connection. Run it inside Zellij, tmux or screen to find it again.

## Paste safely

Pasting several lines shows them first, because each line may run as a command.

## Zellij

[Zellij](https://zellij.dev) keeps programs running on the server and splits the screen into tabs and panes. OpenTerm works with version 0.46 or newer and needs nothing extra on the server.

- **Attach** under the terminal lists the sessions on the server. Pick one, or make a new one.
- Once attached, the bar shows its tabs. Tap one to switch.
- The arrow at the end of the bar opens buttons to split, float and close panes.

A host can open a certain session every time: set **Zellij** under **Terminal** in the host.

## Pictures

Programs that draw pictures in the terminal work as they are:

```sh
kitty +kitten icat photo.png
```

Kitty graphics, Sixel and iTerm2 pictures are supported. Switch them off or change how much memory they may use in **Settings > Terminal**.
