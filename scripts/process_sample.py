"""Sample descendants from a Linux process table, including worker-spawned children."""
import subprocess


def descendants(pid):
    # Some kernels omit /proc/PID/task/TID/children. Missing data must never
    # be interpreted as an empty process tree.
    output = subprocess.check_output(["ps", "-e", "-o", "pid=,ppid="],
                                     text=True, timeout=10)
    parents = dict(map(int, row.split()) for row in output.splitlines())
    if pid not in parents:
        raise RuntimeError(f"PID {pid} was not visible in the process sample")
    children = {}
    for child, parent in parents.items():
        children.setdefault(parent, []).append(child)
    pending, seen = [pid], {pid}
    while pending:
        for child in children.get(pending.pop(), ()):
            if child not in seen:
                seen.add(child)
                pending.append(child)
    return seen - {pid}
