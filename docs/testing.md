# Testing

    tools/dev test                    # all of them, in about a minute once it is built
    tools/dev test lock pin           # those with "lock" or "pin" in their names
    tools/dev look                    # the main screens, before and after your change
    tools/dev miri words              # undefined behaviour, in tests with these words in their names
    tools/dev sanitize address words  # memory errors; also leak, memory, thread

## Test first

A change in behaviour starts with a test that fails, so that the test is known to notice when it breaks again. Say a
long press on the clock should open the alarms.

**Red.** Write the test, and just enough for it to compile. It has to fail because of what it asks for, not because of
a crash:

```rust
#[test]
fn holding_the_clock_opens_the_alarms() {
	let mut a = launcher(412, 869, 0, &[]);
	a.hold(206, 90);
	a.wait(0.5);
	assert_eq!(a.l.front().map(|f| &f[1..]), Some("alarms"));
}
```

Run it, read why it fails, and commit it. The footer names it, with its module:

```
test(launcher): holding the clock opens the alarms

Failing-test: launcher::tests::holding_the_clock_opens_the_alarms
```

**Green.** Write the least that makes it pass, and commit that as `feat(launcher): ...` with the reason. Don't touch the
test any more. If it turns out to be wrong, say so in a commit of its own.

`tools/dev tdd` goes back to the red commit, in a folder of its own, and runs the tests it names. Each one has to
compile, to be there and to fail, and at the end of the branch each one has to pass. CI does the same. It can't judge
whether a test is worth anything: ask yourself which mistake would make it fail.

| It says | Do |
| --- | --- |
| `already passes there` | The test can't tell the old behaviour from the new one. Ask for something the old one gets wrong |
| `doesn't compile` | Add what the test calls, empty, to the red commit |
| `there is no test of that name` | Give the whole name, as `tools/dev test words` prints it when it fails |

When two threads get in each other's way, a test may fail only sometimes. So the replay tries one that passes ten times,
and failing once is enough. Repeat the work in the test until it fails nearly always, also on two processors:
`taskset -c 0,1`.

Some things no test can show. Then a commit says why: `No-test: needs a real modem`. Moving code, documents and
packaging need neither.

## Where a test goes

| What it is about | Where | With |
| --- | --- | --- |
| One function | `mod tests` at the end of its file | |
| Home, lock screen, keyboard, how apps are drawn | `src/tests/launcher.rs` | `launcher(width, height, extra apps, settings)` gives a `Hand` that touches, types and waits |
| What a built-in app does | `src/tests/apps.rs`, a file for each kind below it | `Held::new("notes")` is the app without a screen |
| Desktop mode | `src/tests/desktop.rs` | the same, with a mouse |
| How things move | `src/tests/moving.rs` | draws frame after frame |
| The Wayland server and its protocols | `src/tests/wayland.rs` | `open(shell, name, colour)` gives an app with a window, connected to a shell without a screen |
| A system service: Wi-Fi, Bluetooth, fingerprints | a file below the service, such as `src/services/wifi/joins.rs` | `bus::pretend::plug(...)` puts services on a bus that only this test has |
| What needs a real bus: the modem, notifications | beside the service, its name beginning with `with_`, and `#[ignore]` | a pretend service from `tests/fakes.py`. `tools/dev test` starts it on a bus of its own |
| Real hardware | beside the code, its name beginning with `on_a_`, and `#[ignore = "needs a camera"]` | run by hand: `cargo test on_a_camera -- --ignored` |
| `tools/` | `tools/tests/` | Python's `unittest` |

A `Hand` checks every frame it draws: at most three layers, and nothing outside the screen. Time only passes when a test
says so, so tests are fast and never depend on how busy the computer is.

## The built-in apps

`src/tests/held.rs` has an app in somebody's hand. They tap on what is written there, and read the page, line by line:

```rust
let mut a = Held::new("tasks");
a.write("Add a task", "Call Ana");
a.enter("Add a task");
a.tap("check of Call Ana");
assert_eq!(a.page()[3..], ["Nothing to do"]);
a.again();
a.tap("Done");
assert!(a.says("Call Ana"));
```

| Use | For |
| --- | --- |
| `Held::with(id, \|dir\| ...)` | An app that finds files there: old ones, broken ones |
| `a.again()` | Closing it and starting it again: what was kept? |
| `a.add(hint, text)` | Typing letter by letter behind what is there, as the keyboard does |
| `a.asked()` | What it wanted from the shell: another app, a setting, a call |
| `a.german()` | The same page in German. What people wrote has to be in it as it was |

Try it with names that are also words of the interface, such as "Settings" and "Today", and with nothing at all.

## System services

Wi-Fi, Bluetooth, fingerprints, power and accounts reach the system through `src/services/bus.rs`; the others still
connect by themselves. A test has nothing there, so it can't reach the real Wi-Fi by mistake. It can bring services of
its own: a `struct` that answers as NetworkManager, BlueZ or fprintd does. What they share with the test shows what
arrived, and lets it say what happens next:

```rust
let s = air(&[("Home", PSK, 90)], &[("Home", "old")]);
assert_eq!(join(&net("Home"), "correct horse"), Ok(()));
assert_eq!(kept(&s, "Home"), ["old", "correct horse"]);
```

Try what goes wrong there too: no service, no radio, two radios, no permission, and a service that stops halfway. The
answers have to be those of the real one, so look them up in its documents or its source. A thread that belongs to the
test takes the bus along: `let bus = bus::here();` before it starts.

## The Wayland server

`src/tests/client.rs` has a `Shell` that nobody sees, a phone's or a desktop's, and each `App` connects to it as real ones
do. An app says something, `talk` carries it over and brings back what the shell answers, and the app keeps all of it:

```rust
let mut sh = Shell::phone();
let mut app = sh.start("mail");
let win = app.window();
sh.talk(&mut app);
assert_eq!(app.told(&win), Some((360, 648, vec![Maximized, Activated])));
```

| Ask | For |
| --- | --- |
| `app.told(&win)` | The size and the states a window was last told |
| `app.heard(...)`, `app.last(...)` | Anything else it was told |
| `app.error()` | What it did wrong, so that the shell hung up |
| `sh.picture()` | What a phone shows now |
| `sh.server.s` | The server itself: fingers, keys, its list of windows |

If a test fails, it prints everything that its apps have heard. For another protocol, `app.get::<ExtSomethingV1>()` asks
for it, once its objects are in the list below `hears!`. `drop(app)` is an app that crashes: nothing of it may be left.

`src/tests/nonsense.rs` has apps that say anything at all, in any order, with numbers beyond any screen. It is the same
nonsense each time, so that a failure can be repeated: it names its number. After a change of the server, let them say
something else for a while:

    for n in $(seq 1000 20 3000); do SEED=$n tools/dev test nonsense || break; done

The client only does what the test says, so it doesn't show whether GTK, Qt or a browser get along with a change. Try
that by hand, and say with which app:

    cargo run -- --desktop --size 1440x900 --hand "run gtk4-widget-factory; wait 3; list" --picture window.png

## Pictures

`tools/dev look` draws 38 screens with the program before and after your change, and writes `target/look/look.html`, which
shows those that differ side by side. If that was meant, a commit says so: `New-look: the dock is taller, so that thumbs
reach it`. It also counts the instructions that a few screens take, and the size of the program. Growth is a warning.

`PSHELL_STILL=1` keeps the clock, the weather and the free space the same in every picture. If you draw something new that
changes by itself, hold it still there too.

## Miri and the sanitizers

A test can pass although the code did something forbidden. Miri and the sanitizers run the same tests and notice.
[docs/ci.md](ci.md#sanitizers) says which finds what. They need another Rust once:
`(cd tools/nightly && rustup toolchain install)`.

Miri is an interpreter: a hundred times slower, and it knows only part of what the kernel can do. A test that it can't
run says why, and still runs everywhere else:

```rust
#[test]
#[cfg_attr(miri, ignore = "Miri can't start programs")]
```

Never mark one because Miri found something in it. If the mistake is in a dependency, tell the user.

## What nothing tests

No test sees a real display, a graphics chip, a phone call or a finger. Say in the pull request what you tried on a
device, and which one. `vm/start` runs an Arch Linux ARM test machine on a Mac, and `vm/sync` puts your build into it.
