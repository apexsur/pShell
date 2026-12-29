# SPDX-License-Identifier: AGPL-3.0-or-later
"""GitHub's settings as files in .github/settings: says what differs, and changes it when asked to."""

import json
import subprocess
import time

from running import Failed, need, say

REPO = "repos/{owner}/{repo}"  # gh fills these in


def api(path, method="GET", body=None):
	"""What GitHub answers, or None if there is no such thing."""
	need("gh")
	command = ["gh", "api", "--method", method, f"{REPO}{path}"]
	if body is not None:
		command += ["--input", "-"]
	done = subprocess.run(
		command, check=False, input=json.dumps(body) if body is not None else None, capture_output=True, text=True
	)
	if done.returncode:
		if method == "GET" and "HTTP 404" in done.stderr:
			return None
		raise Failed(f"{method} {path}: {done.stderr.strip()} {done.stdout.strip()}")
	return json.loads(done.stdout) if done.stdout.strip() else {}


def rules(all_rules):
	"""A list of rules by their type, to compare them in any order."""
	return {r["type"]: r.get("parameters", {}) for r in all_rules}


def differences(wanted, there, where=""):
	"""What isn't there as wanted, as lines. What the files don't mention isn't compared."""
	if isinstance(wanted, dict) and isinstance(there, dict):
		found = []
		for key, value in wanted.items():
			if key == "rules":
				value, have = rules(value), rules(there.get(key, []))
				found += [f"{where}rule {k} is there, but not in the file" for k in have if k not in value]
			else:
				have = there.get(key)
			found += differences(value, have, f"{where}{key}: ")
		return found
	if isinstance(wanted, list) and isinstance(there, list):

		def ordered(items):
			return sorted(json.dumps(i, sort_keys=True) for i in items)

		same = ordered(wanted) == ordered(there)
	else:
		same = wanted == there
	return [] if same else [f"{where}{json.dumps(there)}, not {json.dumps(wanted)}"]


def simple(name, path, wanted, method="PUT"):
	"""A setting that is read and written at the same address."""
	return name, wanted, lambda: api(path), lambda _: api(path, method, wanted)


def ruleset(wanted):
	def read():
		found = [r for r in api("/rulesets") if r["name"] == wanted["name"] and r["target"] == wanted["target"]]
		return api(f"/rulesets/{found[0]['id']}") if found else None

	def write(there):
		if there:
			api(f"/rulesets/{there['id']}", "PUT", wanted)
		else:
			api("/rulesets", "POST", wanted)

	return f"rules for {wanted['name']}", wanted, read, write


def release(wanted):
	"""The environment that a release waits in until an admin approves it."""
	path = "/environments/release"

	def read():
		there = api(path)
		if there is None:
			return None
		by_type = {r["type"]: r for r in there.get("protection_rules", [])}
		reviewers = by_type.get("required_reviewers", {})
		branches = api(f"{path}/deployment-branch-policies") or {}
		return {
			"reviewers": [r["reviewer"].get("login") for r in reviewers.get("reviewers", [])],
			"prevent_self_review": reviewers.get("prevent_self_review", False),
			"branches": [b["name"] for b in branches.get("branch_policies", [])],
		}

	def write(there):
		people = []
		for login in wanted["reviewers"]:
			done = subprocess.run(["gh", "api", f"users/{login}"], check=True, capture_output=True, text=True)
			people.append({"type": "User", "id": json.loads(done.stdout)["id"]})
		body = {
			"reviewers": people,
			"prevent_self_review": wanted["prevent_self_review"],
			"deployment_branch_policy": {"protected_branches": False, "custom_branch_policies": True},
		}
		api(path, "PUT", body)
		for name in wanted["branches"]:
			if name not in (there or {}).get("branches", []):
				api(f"{path}/deployment-branch-policies", "POST", {"name": name, "type": "branch"})

	return "approval of releases", wanted, read, write


def settings(folder):
	"""Every setting as (name, wanted, read, write), in the order they are changed."""

	def load(name):
		return json.loads((folder / name).read_text())

	actions = load("actions.json")
	private = "/private-vulnerability-reporting"
	return [
		simple("repository", "", load("repository.json"), "PATCH"),
		simple("Actions", "/actions/permissions", actions["permissions"]),
		simple("allowed actions", "/actions/permissions/selected-actions", actions["selected-actions"]),
		simple("workflows", "/actions/permissions/workflow", actions["workflow"]),
		("private reports of holes", {"enabled": True}, lambda: api(private), lambda _: api(private, "PUT")),
		release(load("release.json")),
		*(ruleset(json.loads(f.read_text())) for f in sorted((folder / "rulesets").glob("*.json"))),
	]


def after_writing(wanted, read):
	"""What still differs. For some seconds, GitHub may answer with what was there before."""
	found = differences(wanted, read())
	for seconds in (1, 2, 4, 8):
		if not found:
			break
		time.sleep(seconds)
		found = differences(wanted, read())
	return found


def main(root, apply):
	left = 0
	for name, wanted, read, write in settings(root / ".github" / "settings"):
		try:
			there = read()
		except Failed as why:
			# The list of allowed actions only exists once not all of them are allowed.
			if not apply or name != "allowed actions":
				say(f"?    {name}: {why}")
				left += 1
				continue
			there = None
		found = differences(wanted, there) if there is not None else ["isn't set up"]
		if found and apply:
			write(there)
			found = after_writing(wanted, read)
			say(f"{'FAIL' if found else 'set '} {name}")
		else:
			say(f"{'diff' if found else 'ok  '} {name}")
		for line in found:
			say(f"       {line}")
		left += bool(found)
	if left:
		raise Failed(
			"GitHub isn't set up as in .github/settings." + ("" if apply else " An admin can: tools/dev github --apply")
		)
