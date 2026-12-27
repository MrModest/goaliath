from subject import bump, classify, next_version, TITLE

cases = {
    "refactor: x": "patch", "refactor(server): x": "patch",
    "fix: x": "patch", "fix(cli): x": "patch",
    "feat(web): x": "minor", "chore: x": "none",
    "chore(ci): x": "none", "chore(release): v0.2.110": "none",
    "docs: x": "none", "ci: x": "none", "test: x": "none",
    "Labels: Jira-style tags": "none", "fixup! x": "none", "fix x": "none",
}
for subject, expected in cases.items():
    assert classify(subject) == expected
    print(f"{subject} => {expected}")
assert classify("feat(web)!: x") == "minor"
assert not TITLE.fullmatch("feat(web)!: x")
assert bump("0.2.109", "patch") == "0.2.110"
assert bump("0.2.109", "minor") == "0.3.0"

# Every subject since the last tag counts; the highest wins.
assert next_version("0.2.0", ["chore: a", "refactor(server): b"], tagged=True) == "0.2.1"
assert next_version("0.2.0", ["chore: a", "fix: b", "chore(ci): c"], tagged=True) == "0.2.1"
assert next_version("0.2.0", ["fix: a", "feat(web): b", "fix: c"], tagged=True) == "0.3.0"
assert next_version("0.2.0", ["chore: a", "Merge x", "docs: y"], tagged=True) == ""
assert next_version("0.2.0", [], tagged=True) == ""
assert next_version("0.2.0", [], tagged=True, manual="patch") == "0.2.1"
assert next_version("0.2.0", ["fix: a"], tagged=True, manual="minor") == "0.3.0"
# Bootstrap: no v* tag yet, so the whole history releases version.txt unbumped, once.
history = ["feat: a", "fix: b", "feat(web): c", "Labels: d"]
assert next_version("0.1.0", history, tagged=False) == "0.1.0"
assert next_version("0.1.0", ["chore: a", "Labels: d"], tagged=False) == ""
assert next_version("0.1.0", [], tagged=False, manual="minor") == "0.1.0"
print("next_version ok")
