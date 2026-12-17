"""Create a UTF-8 working document, refusing to overwrite an existing path."""
import argparse
from pathlib import Path

templates = Path(__file__).resolve().parents[1] / 'assets'
csv_kinds = ['coverage', 'calls', 'impact', 'history', 'outcomes', 'remedies', 'prevention', 'family',
             'chain', 'contract', 'bidirectional', 'governance']
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('kind', choices=['intent', 'incident', 'proposal', 'change', 'handoff', 'experiment', 'cause',
                                     'mechanism', 'readiness', 'stage-card', 'drift', 'repair', *csv_kinds])
parser.add_argument('destination', type=Path)
parser.add_argument('--topic', default='')
args = parser.parse_args()
extension = '.csv' if args.kind in csv_kinds else '.md'
if args.destination.suffix.lower() != extension:
    parser.error('Expected ' + extension)
try:
    source = (templates / (args.kind + extension)).read_text(encoding='utf8')
    with args.destination.open('x', encoding='utf8', newline='') as stream:
        stream.write(source.replace('{{topic}}', args.topic or args.destination.stem))
except OSError as error:
    parser.error(str(error))
print(args.destination)
