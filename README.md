# mako-rs

A Rust notification daemon for Wayland compositors that support layer shell.
It uses GTK4 and serves the standard desktop notifications interface at
`org.freedesktop.Notifications`. It was developed for MangoWC alongside
[MangoBar](https://github.com/rpaloha/mangobar-rs).

The daemon shows up to four notifications in the top-right corner. Cards
support text, icons, and replacement. Click a card to dismiss it. Cards
expire after four seconds. This initial version has no notification history,
action buttons, or `makoctl` compatibility.

## Build and run

Install Rust, Cargo, pkg-config, and the development files for GTK4 and
gtk4-layer-shell. Then build and run the daemon from a Wayland session:

```sh
cargo build --locked --release
./target/release/mako-rs
```

Only one daemon can own the notification service on a session bus. Stop any
existing notification daemon before starting mako-rs on the same bus. In a
second terminal, send a test notification:

```sh
notify-send 'Timer' 'Time is up.'
```

## Start automatically with systemd

`mako-rs` is the notification daemon. You do not need to install Mako.
Disable any other notification daemon first, including any older unit that
already launches `mako-rs` under the name `mako.service`. Stop any copy
you started manually.

After building, install the executable and user unit:

```sh
install -Dm755 target/release/mako-rs ~/.local/bin/mako-rs
install -Dm644 contrib/mako-rs.service ~/.config/systemd/user/mako-rs.service
systemctl --user daemon-reload
systemctl --user enable --now mako-rs.service
```

This assumes that your compositor session sets `WAYLAND_DISPLAY` in the
systemd user environment and starts `graphical-session.target`.

After a reinstall or disk recovery, clone this repository, build it again,
and repeat the installation commands. The service restarts the daemon after
a crash. To diagnose a failed start:

```sh
systemctl --user status mako-rs.service
journalctl --user -u mako-rs.service -b
```

To test delivery, run `notify-send 'Timer' 'Time is up.'`.

## Theme

The daemon reads three CSS-style colors from
`~/.config/theme-switcher/current/mako.conf`. It uses the Arch Stone palette
by default. The file accepts six-digit RGB and eight-digit RGBA hex colors.

```ini
background-color=#1C1E21F2
text-color=#E3E4E1
border-color=#A6B1BF
```

Send SIGHUP to the running daemon after writing the palette to reload colors.
A systemd user unit can use `ExecReload=/usr/bin/kill -HUP $MAINPID` so a
desktop theme switcher can reload the service.

## License

MIT. See [LICENSE](LICENSE).
