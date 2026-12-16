"""Cross-check private storage fixtures against durable operation receipts."""
import json
import re


def check_history(path, required):
    rows = [json.loads(line) for line in path.read_bytes().splitlines()]
    actions = {'download', 'upload', 'folder', 'copy', 'rename', 'renameReplace',
               'replace', 'delete', 'importJpeg', 'sendCamera'}
    reasons = {'storage.unconfirmed', 'storage.cancelled_unconfirmed', 'storage.timeout_unconfirmed'}
    groups = {}
    confirmed = set()
    for row in rows:
        key = row['op']
        if not re.fullmatch('[0-7][0-9A-HJKMNP-TV-Z]{25}', key):
            raise AssertionError('invalid storage ULID')
        groups.setdefault(key, []).append(row)
    for key, events in groups.items():
        begin = events[0]
        if begin.get('kind') != 'storage':
            continue
        if begin.get('target') not in actions or begin.get('source') is not None:
            raise AssertionError(f'{key}: storage address must be redacted')
        kinds = [row['k'] for row in events]
        if kinds == ['op.begin', 'op.abort']:
            if events[-1].get('reason') not in reasons:
                raise AssertionError(f'{key}: expected a bounded unconfirmed outcome')
        elif kinds == ['op.begin', 'step.done', 'op.commit']:
            step = events[1]
            if step['step'] != 0 or any(step.get(k) is not None for k in ('created','tmp','observed')):
                raise AssertionError(f'{key}: remote receipt granted local inverse authority')
            confirmed.add(begin['target'])
        else:
            raise AssertionError(f'{key}: missing or duplicate terminal event: {kinds}')
    if required - confirmed:
        raise AssertionError(f'missing confirmed storage actions: {sorted(required - confirmed)}')
    return len(groups)
