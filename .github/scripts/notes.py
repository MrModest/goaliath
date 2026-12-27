import re
import subprocess
from subject import classify

def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()

try:
    span = f"{git('describe', '--tags', '--match', 'v*', '--abbrev=0', 'HEAD^')}..HEAD"
except subprocess.CalledProcessError:
    span = "HEAD"  # The first release covers the whole history.
subjects = git("log", "--first-parent", "--format=%s", span).splitlines()
for kind, heading in [("minor", "New"), ("patch", "Fixes and refactoring")]:
    lines = [re.sub(r"^[^:]+: ", "", s, count=1) for s in subjects if classify(s) == kind]
    if lines:
        print(f"## {heading}")
        print("\n".join(f"- {line}" for line in lines))
        print()
