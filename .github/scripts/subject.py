import re
import sys

TITLE = re.compile(r"^(fix|feat|chore|refactor)(\([a-z0-9-]+\))?: .+")
KINDS = ["none", "patch", "minor"]

def classify(subject):
    match = TITLE.fullmatch(subject.replace("!:", ":", 1))
    return {"fix": "patch", "refactor": "patch", "feat": "minor"}.get(match[1], "none") if match else "none"

def bump(version, kind):
    major, minor, patch = map(int, version.split("."))
    if kind == "minor":
        minor, patch = minor + 1, 0
    else:
        patch += 1
    return f"{major}.{minor}.{patch}"

def next_version(version, subjects, tagged, manual=""):
    """The version to release, or "" for none. The first release (no v* tag yet) is version.txt as is."""
    kind = manual or max(map(classify, subjects), key=KINDS.index, default="none")
    if kind == "none":
        return ""
    return bump(version, kind) if tagged else version

if __name__ == "__main__":
    if sys.argv[1] == "check":
        sys.exit(0 if TITLE.fullmatch(sys.argv[2]) else 1)
    if sys.argv[1] == "bump":
        print(bump(sys.argv[2], sys.argv[3]))
    elif sys.argv[1] == "next":
        # next VERSION LAST_TAG MANUAL_BUMP, with first-parent subjects since LAST_TAG on stdin.
        print(next_version(sys.argv[2], sys.stdin.read().splitlines(), sys.argv[3] != "", sys.argv[4]))
    else:
        print(classify(sys.argv[2]))
