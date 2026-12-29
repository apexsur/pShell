# SPDX-License-Identifier: AGPL-3.0-or-later
"""Draws the main screens before and after a branch, and compares looks, size and work.

A screen that looks different needs a footer in one of the commits that says it was meant: "New-look: what and why".
Growth is only a warning."""

import base64
import html
import json
import os
import re
import shutil
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import tdd
from running import CI, Failed, Skipped, need, run, say

PHONE, SMALL, TABLET, WIDE = "1080x2400", "720x1280", "1280x800", "1800x1125"
SETTINGS = {
	"setupDone": True,
	"knowsRecents": True,
	"blur": True,
	"wallpaper": "harpia",
	"home": ["calculator", "calendar", "clock", "files", "gallery", "music", "notes", "settings"],
	"dock": ["phone", "messages"],
}
# Without the Monitor, which shows what the computer is doing right now.
APPS = [
	"settings",
	"setup",
	"calculator",
	"clock",
	"files",
	"notes",
	"calendar",
	"phone",
	"messages",
	"gallery",
	"music",
	"flick",
	"camera",
	"recorder",
	"weather",
	"contacts",
	"tasks",
	"editor",
	"converter",
	"mines",
]
HOME = "home 0.05;wait 1.2"


def screens():
	"""What to draw: name, size, options, other settings. The steps are those of --hand."""

	def on(size, steps, app="settings"):
		return [size, ["--hand", f"status 88,0,4,4;clock;{steps}", "--app-picture", app], {}]

	def desk(steps, **more):
		return [WIDE, ["--scale", "1.25", "--desktop", "--hand", steps, "--picture"], more]

	found = {
		"home": on(PHONE, HOME),
		"home-small": on(SMALL, HOME),
		"home-tablet": on(TABLET, HOME),
		"home-light": [*on(PHONE, HOME)[:2], {"dark": False, "wallpaper": "picture:andes-day"}],
		"home-no-blur": [*on(PHONE, HOME)[:2], {"blur": False, "lockGlass": False}],
		"icons-panel": on(PHONE, f"{HOME};icons"),
		"lock": on(PHONE, "music;note;lock;wait 1"),
		"lock-tablet": on(TABLET, "music;note;lock;wait 1"),
		"shade": on(PHONE, f"music;note;{HOME};drag 540,5,540,1800;wait 1"),
		"app-list": on(PHONE, f"{HOME};flick 540,1900,540,700,1.5"),
		"recents": on(PHONE, "show files;show clock;recents;wait 1"),
		"desk-windows": desk("open calendar;drag 700,162,640,150;open calculator;wait 1"),
		"desk-start": desk("open clock;key 125;wait 1"),
		"desk-panel": desk("open files;panel control;wait 1", dark=False, deskLayout="bottom"),
	}
	found |= {f"app-{a}": on(PHONE, "wait 1", a) for a in APPS}
	found |= {f"app-{a}-tablet": on(TABLET, "wait 1", a) for a in ("settings", "files", "calendar", "phone")}
	return found


def draw(shell, out, only):
	"""Draws the screens with this program. Returns what each picture is, or why there is none.

	Some screens show where the home folder is, so call it with the same folder for both programs."""
	shutil.rmtree(out, ignore_errors=True)
	home = out / "home"
	for d in ("Documents", "Downloads", "Music", "Pictures"):
		(home / d).mkdir(parents=True)
	env = {k: v for k, v in os.environ.items() if not k.startswith(("XDG_", "PSHELL_"))}
	env |= {"HOME": str(home), "USER": "Maya", "PSHELL_STILL": "1", "LC_ALL": "C.UTF-8", "TZ": "UTC"}
	env["PSHELL_WALLPAPERS"] = str(Path("data/wallpapers").absolute())

	def one(item):
		name, (size, options, more) = item
		state, picture = out / "state" / name, out / f"{name}.png"
		state.mkdir(parents=True)
		(state / "settings.json").write_text(json.dumps(SETTINGS | more))
		command = [shell, "--state", state, "--size", size, *options, picture]
		try:
			done = subprocess.run(command, check=False, env=env, capture_output=True, text=True, timeout=120)
		except subprocess.TimeoutExpired:
			return name, "took more than two minutes"
		return name, picture.read_bytes() if done.returncode == 0 and picture.exists() else done.stderr[-800:]

	chosen = {n: s for n, s in screens().items() if not only or only in n}
	with ThreadPoolExecutor(max(1, (os.cpu_count() or 2) // 2)) as pool:
		return dict(pool.map(one, chosen.items()))


def work(shell, out):
	"""How many instructions a few screens take. Unlike seconds, that is nearly the same on every machine."""
	need("valgrind")
	env = os.environ | {"PSHELL_STILL": "1", "PSHELL_WALLPAPERS": str(Path("data/wallpapers").absolute())}

	def one(name):
		_, options, more = screens()[name]
		state = out / "work" / name
		state.mkdir(parents=True, exist_ok=True)
		(state / "settings.json").write_text(json.dumps(SETTINGS | more))
		command = ["valgrind", "--tool=cachegrind", "--cache-sim=no", f"--cachegrind-out-file={state}/out"]
		command += [shell, "--state", state, "--size", SMALL, *options, state / "picture.png"]
		done = subprocess.run(command, check=False, env=env, capture_output=True, text=True)
		if m := re.search(r"I\s+refs:\s+([\d,]+)", done.stderr):
			return name, int(m[1].replace(",", ""))
		return name, 0

	with ThreadPoolExecutor(3) as pool:
		return {name: n for name, n in pool.map(one, ("home", "app-list", "app-settings")) if n}


def page(changed, before, after):
	"""One file with everything in it, so that a browser can show it from anywhere."""

	def picture(data):
		if isinstance(data, bytes):
			return f'<img src="data:image/png;base64,{base64.b64encode(data).decode()}">'
		return f"<pre>{html.escape(data or 'not drawn')}</pre>"

	rows = "".join(
		f"<h2>{n}</h2><div class=row><figure>{picture(before.get(n))}<figcaption>before</figure>"
		f"<figure>{picture(after.get(n))}<figcaption>after</figure>"
		f"<figure class=over>{picture(before.get(n))}{picture(after.get(n))}<figcaption>what differs</figure></div>"
		for n in changed
	)
	return (
		"<!doctype html><meta charset=utf-8><title>What looks different</title><style>"
		"body{background:#1b1e22;color:#eee;font:16px sans-serif;margin:2em}.row{display:flex;gap:1em;align-items:start}"
		"figure{margin:0;flex:1}img{width:100%;display:block}.over{position:relative;isolation:isolate}"
		".over img+img{position:absolute;top:0;mix-blend-mode:difference}</style>"
		f"<h1>{len(changed)} of {len(after)} screens look different</h1>{rows or '<p>None.'}"
	)


def build(top, target, to):
	env = {"CARGO_TARGET_DIR": str(target)}
	command = ["cargo", "build", "--quiet", "--locked", "--profile", "quick", "--bin", "pshell"]
	done = subprocess.run(command, check=False, cwd=top, env=os.environ | env, capture_output=True, text=True)
	if done.returncode:
		raise Failed(done.stderr)
	to.parent.mkdir(parents=True, exist_ok=True)
	shutil.copy2(target / "quick" / "pshell", to)
	return to


def main(root, args):
	out = Path(args.out).absolute()
	target = Path(os.environ.get("CARGO_TARGET_DIR") or root / "target").absolute()
	base = tdd.git(root, "merge-base", args.base, "HEAD").strip()
	after_shell = build(root, target, out / "after" / "pshell")
	tree = target / "before"
	run("git", "worktree", "prune")
	run("git", "worktree", "add", "--force", "--detach", str(tree), base)
	try:
		if "[profile.quick]" not in (tree / "Cargo.toml").read_text():
			with (tree / "Cargo.toml").open("a") as f:
				f.write(re.search(r"\n\[profile\.quick\][^\[]*", (root / "Cargo.toml").read_text())[0])
		before_shell = build(tree, target, out / "before" / "pshell")
	finally:
		run("git", "worktree", "remove", "--force", str(tree))

	before = draw(before_shell, out / "drawing", args.only)
	after = draw(after_shell, out / "drawing", args.only)
	for when, pictures in (("before", before), ("after", after)):
		for name, picture in pictures.items():
			if isinstance(picture, bytes):
				(out / when / f"{name}.png").write_bytes(picture)
	shutil.rmtree(out / "drawing")
	broken = [n for n, p in after.items() if not isinstance(p, bytes)]
	changed = [n for n in after if after[n] != before.get(n)]
	(out / "look.html").write_text(page(changed, before, after))

	lines = [f"{len(changed)} of {len(after)} screens look different{': ' + ', '.join(changed) if changed else '.'}"]
	sizes = [p.stat().st_size for p in (before_shell, after_shell)]
	costs = [("size of the quick build", *sizes, 0.02)]
	if not args.no_cost:
		try:
			with ThreadPoolExecutor(2) as pool:
				w0, w1 = pool.map(work, (before_shell, after_shell), (out / "before", out / "after"))
			costs += [(f"instructions for {n}", w0[n], w1[n], 0.05) for n in w1 if n in w0]
		except Skipped as why:
			lines.append(f"Instructions weren't counted: {why}")
	for name, a, b, limit in costs:
		grew = b / a - 1
		lines.append(f"{name}: {a:,} before, {b:,} after ({grew:+.1%})")
		if grew > limit:
			lines.append(f"{'::warning::' if CI else 'warning: '}{name} grew by {grew:.1%}")
	say("\n".join(lines))
	if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
		Path(summary).write_text("\n\n".join(line for line in lines if not line.startswith("::")) + "\n")
	if broken:
		raise Failed("\n".join(f"{n} can't be drawn: {after[n]}" for n in broken))
	meant = [f for _, m in tdd.history(root, args.base) if (c := tdd.commits.parse(m)) for f in c.footers("New-look")]
	if changed and not meant:
		raise Failed(
			f"See {out / 'look.html'}. If this was meant, say so in a footer of the commit that did it:\n"
			"  New-look: the dock is taller, so that thumbs reach it"
		)
