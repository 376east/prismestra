"""Check normalized process and visible-window evidence from a disposable Windows guest."""

import argparse
import json
import re
import sys
from bisect import bisect_right
from pathlib import Path, PureWindowsPath


SCENARIOS = {
    'setup', 'portable', 'logon', 'rgb-recovery', 'upgrade', 'uninstall', 'legacy-migration',
}
SHELLS = {
    'powershell.exe', 'powershell_ise.exe', 'pwsh.exe', 'cmd.exe',
    'sh.exe', 'bash.exe', 'dash.exe', 'ash.exe', 'zsh.exe', 'ksh.exe', 'wsl.exe',
}
CONSOLE_CLASSES = {'consolewindowclass', 'cascadia_hosting_window_class'}
SHA = re.compile(r'[0-9a-f]{40}')
SHA256 = re.compile(r'[0-9a-f]{64}')
PROCESS_ID = re.compile(r'[1-9][0-9]*:[1-9][0-9]*')


def index_processes(processes):
    index = {}
    starts_by_pid = {}
    for process in processes:
        identity = process['id']
        parent = process['parent']
        if (not PROCESS_ID.fullmatch(identity) or identity in index
                or parent is not None and not PROCESS_ID.fullmatch(parent)
                or not PureWindowsPath(process['image']).name):
            raise ValueError(f'Invalid process instance {identity!r}')
        index[identity] = process
        pid, start = map(int, identity.split(':'))
        starts_by_pid.setdefault(pid, []).append(start)
    for starts in starts_by_pid.values():
        starts.sort()
    verified = set()
    for identity, process in index.items():
        parent = process['parent']
        if parent is None:
            continue
        if parent not in index:
            raise ValueError(f'Unresolved parent {parent} for {identity}')
        pid, start = map(int, identity.split(':'))
        parent_pid, parent_start = map(int, parent.split(':'))
        if pid == parent_pid or parent_start > start:
            raise ValueError(f'Impossible parent {parent} for {identity}')
        starts = starts_by_pid[parent_pid]
        if starts[bisect_right(starts, start) - 1] != parent_start:
            raise ValueError(f'Superseded parent {parent} for {identity}')
    for identity in index:
        chain = set()
        while identity is not None and identity not in verified:
            if identity in chain:
                raise ValueError(f'Process ancestry cycle at {identity}')
            chain.add(identity)
            identity = index[identity]['parent']
        verified.update(chain)
    return index


def family(identity, processes, product_roots, harness_roots):
    harness = False
    while identity in processes:
        if identity in product_roots:
            return 'product'
        if identity in harness_roots:
            harness = True
        identity = processes[identity]['parent']
    return 'harness' if harness else 'unattributed'


def check_trace(trace, revision, artifact, expected_scenario=None):
    if not SHA.fullmatch(revision) or not SHA256.fullmatch(artifact):
        raise ValueError('Expected a full revision and a lowercase SHA-256')
    scenario = trace['scenario']
    if scenario not in SCENARIOS:
        raise ValueError(f'Unknown scenario {scenario!r}')
    processes = index_processes(trace['processes'])
    product_roots = set(trace['product_roots'])
    harness_roots = set(trace['harness_roots'])
    gaps = []
    violations = []
    exact_artifact = trace['revision'] == revision and trace['artifact_sha256'] == artifact
    exact_scenario = expected_scenario is None or expected_scenario == scenario
    if not exact_artifact:
        gaps.append('Trace revision or artifact differs from the requested build')
    if not exact_scenario:
        gaps.append('Trace scenario differs from the requested scenario')
    if not product_roots or not product_roots <= processes.keys():
        gaps.append('One or more product process roots were not captured')
    if not harness_roots <= processes.keys():
        gaps.append('One or more harness process roots were not captured')
    if product_roots & harness_roots:
        raise ValueError('Product and harness root sets overlap')
    controls = trace['controls']
    if not isinstance(controls, dict):
        raise ValueError('Trace controls must be an object')
    for control in ('process_start_stop', 'visible_console', 'full_scenario'):
        if controls.get(control) is not True:
            gaps.append(f'Missing capture control: {control}')

    def attribute(identity):
        return family(identity, processes, product_roots, harness_roots)

    for identity, process in processes.items():
        image = PureWindowsPath(process['image']).name.casefold()
        if image in SHELLS:
            owner = attribute(identity)
            if owner == 'product':
                violations.append(f'Product started {image} ({identity})')
            elif owner != 'harness':
                gaps.append(f'Unattributed shell {image} ({identity})')
    for window in trace['windows']:
        if not isinstance(window, dict):
            raise ValueError('Each window observation must be an object')
        if window.get('visible') is not True:
            continue
        window_class = window['class']
        if not isinstance(window_class, str):
            raise ValueError('Window class must be a string')
        if window_class.casefold() not in CONSOLE_CLASSES:
            continue
        identity = window['process']
        owner = attribute(identity)
        if owner == 'product':
            violations.append(f'Visible product console ({identity})')
        elif owner != 'harness':
            gaps.append(f'Unattributed visible console ({identity})')

    return {
        'scenario': scenario,
        'revision': revision,
        'artifact_sha256': artifact,
        'status': 'fail' if violations and exact_artifact and exact_scenario else 'inconclusive' if gaps else 'pass',
        'violations': violations,
        'gaps': gaps,
    }


class TraceArgumentParser(argparse.ArgumentParser):
    def error(self, message):
        if any(arg.startswith('--su') and '--summary'.startswith(arg) for arg in sys.argv[1:]):
            self.exit(2, 'Invalid summary arguments.\n')
        super().error(message)


def main():
    parser = TraceArgumentParser(description=__doc__)
    parser.add_argument('trace', type=Path)
    parser.add_argument('--revision', required=True)
    parser.add_argument('--artifact-sha256', required=True)
    parser.add_argument('--scenario', choices=sorted(SCENARIOS))
    parser.add_argument('--summary', action='store_true',
                        help='Report the build, verdict and counts without trace details')
    args = parser.parse_args()
    try:
        trace = json.loads(args.trace.read_text(encoding='utf-8-sig'))
        result = check_trace(trace, args.revision, args.artifact_sha256, args.scenario)
    except (OSError, KeyError, TypeError, ValueError) as error:
        if args.summary:
            parser.exit(2, 'Could not read the trace.\n' if isinstance(error, OSError) else 'Invalid trace.\n')
        parser.exit(2, f'Invalid trace: {error}\n')
    status = result['status']
    if args.summary:
        result = {
            'scenario': result['scenario'],
            'revision': result['revision'],
            'artifact_sha256': result['artifact_sha256'],
            'status': status,
            'violation_count': len(result['violations']),
            'gap_count': len(result['gaps']),
        }
    print(json.dumps(result, indent=2))
    return {'pass': 0, 'fail': 1, 'inconclusive': 2}[status]


if __name__ == '__main__':
    raise SystemExit(main())
