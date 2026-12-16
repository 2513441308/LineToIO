"""Summarize one trace without printing arbitrary log payloads."""
import argparse
import json
import math
from collections import Counter
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('trace_id')
parser.add_argument('files', type=Path, nargs='+')
args = parser.parse_args()
spans = {}
invalid = 0
for path in args.files:
    try:
        with path.open(encoding='utf-8-sig') as stream:
            for line in stream:
                try:
                    item = json.loads(line)
                except ValueError:
                    invalid += 1
                    continue
                if not isinstance(item, dict) or not item.get('trace_id'):
                    invalid += 1
                    continue
                if item['trace_id'] != args.trace_id:
                    continue
                sid = item.get('span_id')
                phase = item.get('phase')
                if not isinstance(sid, str) or not sid or phase not in ('start', 'end'):
                    invalid += 1
                    continue
                if not all(isinstance(item.get(k), str) and item[k] for k in ('event', 'service')):
                    invalid += 1
                    continue
                parent = item.get('parent_id')
                if parent is not None and not isinstance(parent, str):
                    invalid += 1
                    continue
                span = spans.setdefault(sid, {'span_id': sid, 'parent_id': parent,
                                              'service': item['service'], 'event': item['event']})
                if phase in span or any(span[k] != item.get(k) for k in ('parent_id', 'event', 'service')):
                    invalid += 1
                    continue
                if phase == 'end':
                    duration = item.get('duration_ms')
                    status = item.get('status')
                    if (type(duration) not in (float, int) or not 0 <= duration < math.inf
                            or not isinstance(status, str) or not status):
                        invalid += 1
                        continue
                    span.update(status=status, duration_ms=duration)
                    if isinstance(item.get('code'), str):
                        span['code'] = item['code']
                span[phase] = True
    except (OSError, UnicodeError) as error:
        parser.error(str(error))

problems = []
roots = [key for key, span in spans.items() if not span['parent_id']]
if len(roots) != 1:
    problems.append(['root_count', len(roots)])
checked = set()
for sid, span in spans.items():
    if not (span.get('start') and span.get('end')):
        problems.append(['incomplete', sid])
    if span['parent_id'] and span['parent_id'] not in spans:
        problems.append(['missing_parent', sid])
    trail = set()
    current = sid
    while current in spans and current not in checked:
        if current in trail:
            problems.append(['cycle', current])
            break
        trail.add(current)
        current = spans[current]['parent_id']
    checked.update(trail)
print(json.dumps({'trace_id': args.trace_id, 'invalid': invalid, 'problems': problems,
                  'statuses': Counter(s.get('status', 'unknown') for s in spans.values()),
                  'slowest_first': sorted(spans.values(), key=lambda s: s.get('duration_ms', -1), reverse=True)}, indent=2))
raise SystemExit(int(bool(invalid or problems)))
