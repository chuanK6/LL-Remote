"""Publish an explicitly requested, already-built release with verified assets."""
import argparse
import hashlib
import json
import mimetypes
import os
from pathlib import Path
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request


def digest_file(path):
    value = hashlib.sha256()
    with path.open('rb') as stream:
        while chunk := stream.read(4 * 1024 * 1024):
            value.update(chunk)
    return value.hexdigest()


class Upload:
    def __init__(self, path):
        self.path = path
        self.stream = path.open('rb')
        self.sent = 0
        self.reported = 0

    def read(self, size=-1):
        chunk = self.stream.read(size)
        self.sent += len(chunk)
        if self.sent - self.reported >= 16 * 1024 * 1024:
            print(json.dumps({'phase': 'upload', 'asset': self.path.name, 'sentBytes': self.sent}), flush=True)
            self.reported = self.sent
        return chunk


def github_client():
    settings = dict(os.environ, GIT_TERMINAL_PROMPT='0', GCM_INTERACTIVE='never')
    credential = subprocess.run(['git', 'credential', 'fill'], input='protocol=https\nhost=github.com\n\n', text=True, capture_output=True, env=settings)
    fields = dict(line.split('=', 1) for line in credential.stdout.splitlines() if '=' in line)
    token = fields.get('password')
    if not token:
        raise RuntimeError('GitHub credential unavailable; no secret output forwarded')
    headers = {'Authorization': 'Bearer ' + token, 'Accept': 'application/vnd.github+json', 'User-Agent': 'LLRemote-Release', 'X-GitHub-Api-Version': '2022-11-28'}

    def request(method, url, payload=None, upload=None):
        if not url.startswith('https://'):
            url = 'https://api.github.com' + url
        if urllib.parse.urlparse(url).hostname not in ['api.github.com', 'uploads.github.com']:
            raise RuntimeError('Unexpected API host')
        current = dict(headers)
        body = None
        if payload is not None:
            body = json.dumps(payload, ensure_ascii=False).encode('utf-8')
            current['Content-Type'] = 'application/json'
        if upload is not None:
            body = upload
            current['Content-Type'] = mimetypes.guess_type(upload.path.name)[0] or 'application/octet-stream'
            current['Content-Length'] = str(upload.path.stat().st_size)
        call = urllib.request.Request(url, data=body, headers=current, method=method)
        with urllib.request.urlopen(call, timeout=180) as response:
            result = response.read()
        return json.loads(result) if result else None

    return request


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--repo', required=True)
    parser.add_argument('--tag', required=True)
    parser.add_argument('--commit', required=True)
    parser.add_argument('--notes', required=True, type=Path)
    parser.add_argument('--assets', required=True, nargs='+', type=Path)
    parser.add_argument('--receipt', required=True, type=Path)
    args = parser.parse_args()
    if args.repo != 'chuanK6/LL-Remote' or not args.tag.startswith('v0.1.') or len(args.commit) != 40:
        raise RuntimeError('Unexpected release target')
    request = github_client()
    base = '/repos/' + args.repo
    existing = None
    try:
        existing = request('GET', base + '/releases/tags/' + args.tag)
    except urllib.error.HTTPError as failure:
        if failure.code != 404:
            raise
    if existing and not existing['draft']:
        raise RuntimeError('Public release already exists; refusing to overwrite it')
    if existing:
        release = existing
        if release.get('target_commitish') != args.commit:
            raise RuntimeError('Existing draft targets another commit')
    else:
        release = request('POST', base + '/releases', {'tag_name': args.tag, 'target_commitish': args.commit, 'name': 'LL远程 ' + args.tag[1:], 'body': args.notes.read_text(encoding='utf-8'), 'draft': True, 'prerelease': False})
    args.receipt.parent.mkdir(parents=True, exist_ok=True)
    args.receipt.write_text(json.dumps({'tag': args.tag, 'releaseId': release['id'], 'draft': True}, indent=2), encoding='utf-8')
    print(json.dumps({'phase': 'draft-created', 'releaseId': release['id']}), flush=True)
    uploaded = []
    for path in args.assets:
        expected = digest_file(path)
        asset = None
        for attempt in range(3):
            matches = [item for item in request('GET', base + '/releases/' + str(release['id']) + '/assets') if item['name'] == path.name]
            if matches:
                current = matches[0]
                if current.get('digest') == 'sha256:' + expected and current['size'] == path.stat().st_size:
                    asset = current
                    break
                # Only this draft's incomplete upload is removed; old/public releases stay intact.
                request('DELETE', base + '/releases/assets/' + str(current['id']))
            upload = Upload(path)
            try:
                url = release['upload_url'].split('{', 1)[0] + '?' + urllib.parse.urlencode({'name': path.name, 'label': ''})
                asset = request('POST', url, upload=upload)
                break
            except (urllib.error.URLError, TimeoutError, ConnectionError):
                if attempt == 2:
                    raise
                print(json.dumps({'phase': 'retry-upload', 'asset': path.name}), flush=True)
                time.sleep(2)
            finally:
                upload.stream.close()
        if not asset or asset['size'] != path.stat().st_size or asset.get('digest') != 'sha256:' + expected:
            raise RuntimeError('Remote asset size/digest differs: ' + path.name)
        if asset.get('label') != '':
            asset = request('PATCH', base + '/releases/assets/' + str(asset['id']), {'label': ''})
        uploaded.append({'id': asset['id'], 'name': asset['name'], 'label': asset.get('label'), 'bytes': asset['size'], 'sha256': expected, 'url': asset['browser_download_url'], 'githubDigestVerified': True})
        print(json.dumps({'phase': 'asset-verified', 'asset': path.name, 'bytes': asset['size']}), flush=True)
    published = request('PATCH', base + '/releases/' + str(release['id']), {'body': args.notes.read_text(encoding='utf-8'), 'draft': False, 'make_latest': 'true'})
    # Draft URLs use an untagged-* placeholder. Read the public URLs again
    # after publication instead of persisting the pre-publication links.
    public_assets = request('GET', base + '/releases/' + str(release['id']) + '/assets')
    for asset in uploaded:
        public = next(item for item in public_assets if item['id'] == asset['id'])
        if public.get('digest') != 'sha256:' + asset['sha256'] or public['size'] != asset['bytes']:
            raise RuntimeError('Published asset changed: ' + asset['name'])
        asset['url'] = public['browser_download_url']
    result = {'version': args.tag[1:], 'tag': args.tag, 'published': not published['draft'], 'releaseId': published['id'], 'releaseUrl': published['html_url'], 'sourceCommit': args.commit, 'assets': uploaded, 'publishedAt': published.get('published_at')}
    args.receipt.write_text(json.dumps(result, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    print(json.dumps({'phase': 'published', 'url': published['html_url']}), flush=True)


if __name__ == '__main__':
    try:
        main()
    except urllib.error.HTTPError as failure:
        print(json.dumps({'error': 'GitHub HTTP request failed', 'httpStatus': failure.code}), flush=True)
        raise SystemExit(1)
