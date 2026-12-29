# Security

## Report a hole

Report it [privately on GitHub](https://github.com/apexsur/pShell/security/advisories/new), not in an issue, a pull
request or the chat. Say which version it is, how to make it happen, and what somebody could do with it. You needn't have
a fix.

An admin answers there, works out a fix with you, and names you in the release notes if you like.

## Which versions get fixes

Only the newest release. pShell is young: there are no fixes for older ones.

## What counts

A shell sees everything you type, and stands between a stranger and your data. So these are holes, however hard they are
to use:

- getting past the lock screen, or seeing what is behind it
- finding out a PIN, a password or a Wi-Fi key
- a program that reads what is typed into another one, its window or the clipboard, except through what is made for that
- a program that crashes the shell, or damages its memory
- getting more rights than you have, above all through `pshell-usb`, the helper that runs as root
- reading what one user of the device keeps from another

Not a hole: what a program of yours can do with your own files. On Linux, a program that isn't in a sandbox has all your
rights. Mistakes in the kernel, Mesa or your distribution belong there, but tell us if pShell makes them worse.

## What is done today

- **PIN and password:** only a hash is kept (scrypt). After five wrong tries, each wait is longer. If the file with the
  hash can't be read, the shell stays locked. The password of your account is checked by PAM, as at any login.
- **Files:** the shell's folder can only be opened by you, and so can screenshots, contacts and learned words.
- **Apps:** memory that an app shares with the shell is read so that the shell survives if the app takes it away.
- **Root:** one small helper does one thing, showing the music player over USB. It takes no parameters, is told about no
  file, and only somebody logged in at the device may start it.
- **The program:** it is written in Rust. Each `unsafe` block says why it is sound, and the tests of the parts close to
  the system run with a tool that finds memory errors before every merge.
- **Dependencies:** known holes and unknown sources stop a merge, and every night the newest reports are checked.
- **Releases:** GitHub builds them from `main`, and an admin approves each one. Since 26.12.9, every file built
  there carries a signed proof of where it comes from: `gh attestation verify FILE --repo apexsur/pShell`.

## What isn't there yet

You should know this before you trust it with something important:

- Your account has to be in the groups `video` and `input`. So every program you start can read the keyboard and the
  touchscreen directly.
- Apps in a sandbox such as Flatpak see the same Wayland protocols as all others. None of those lets a program watch or
  control another one, though.
- If the shell crashes, you land on the login screen and all apps are gone.
- Nobody outside the project has looked for holes.

[TODO.md](TODO.md) has what is planned for each of these.
