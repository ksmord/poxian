# 用法: python3 commit_helper.py <文件相对路径>... -- <commit message>
# Android FUSE 下 git add/commit 写对象竞态的替代：手工 loose object + 手工建树建提交。
# 树重建只针对被 staged 的文件所在子树增量修复；其余沿用 HEAD 树。
import subprocess, zlib, hashlib, os, time, sys
GIT = '/sdcard/M/poxian/.git'
ROOT = '/sdcard/M/poxian'

def wobj(data, t):
    full = t.encode() + b' ' + str(len(data)).encode() + b'\x00' + data
    s = hashlib.sha1(full).hexdigest()
    d = GIT + '/objects/' + s[:2]
    os.makedirs(d, exist_ok=True)
    if not os.path.exists(d + '/' + s[2:]):
        open(d + '/' + s[2:], 'wb').write(zlib.compress(full))
    return s

def read_tree(sha):
    raw = zlib.decompress(open(GIT + '/objects/' + sha[:2] + '/' + sha[2:], 'rb').read())
    body = raw.split(b'\x00', 1)[1]
    out, i = [], 0
    while i < len(body):
        sp = body.index(b' ', i); nul = body.index(b'\x00', sp)
        out.append((body[i:sp], body[sp+1:nul], body[nul+1:nul+21]))
        i = nul + 21
    return out

def write_tree(entries):
    def key(e):
        n = e[1] + (b'/' if e[0] == b'40000' else b'')
        return n
    return wobj(b''.join(m + b' ' + n + b'\x00' + s for m, n, s in sorted(entries, key=key)), 'tree')

def fix_tree(sha, dirty):
    """dirty: 需要修复的子树名集合（相对当前层）。返回新树 sha。"""
    entries = read_tree(sha)
    out = []
    for mode, name, sha_bin in entries:
        if mode == b'40000' and name in dirty:
            sub = fix_tree(sha_bin.hex(), dirty[name]) if isinstance(dirty[name], dict) and dirty[name] else (
                build_from_index(name.decode()) if dirty[name] == 'REBUILD' else sha_bin)
            out.append((mode, name, bytes.fromhex(sub)))
        else:
            out.append((mode, name, sha_bin))
    return write_tree(out)

def build_from_index(prefix):
    r = subprocess.run(['git', '-c', 'safe.directory=/sdcard/M/poxian', 'ls-files', '-s', '-z'],
                       cwd=ROOT, capture_output=True)
    entries = []
    for rec in r.stdout.split(b'\0'):
        if not rec: continue
        meta, name = rec.split(b'\t', 1)
        mode, sha, _n = meta.split()
        if not name.startswith(prefix.encode() + b'/'): continue
        entries.append((name, mode, sha.decode()))
    def build(prefix):
        items, subtrees = {}, set()
        pfx = prefix.encode()
        for name, mode, sha in entries:
            if not name.startswith(pfx): continue
            rest = name[len(pfx):]
            if b'/' in rest: subtrees.add(rest.split(b'/', 1)[0])
            else: items[rest] = (mode, sha)
        alln = [(s + b'/', '40000', s) for s in subtrees] + [(n, m, n) for n, (m, s) in items.items()]
        alln.sort(key=lambda x: x[0])
        rows = []
        for disp, mode, orig in alln:
            if mode == '40000':
                rows.append(b'40000 ' + orig + b'\x00' + bytes.fromhex(build(prefix + orig.decode() + '/')))
            else:
                rows.append(mode.encode() + b' ' + orig + b'\x00' + bytes.fromhex(items[orig][1]))
        return wobj(b''.join(rows), 'tree')
    return build(prefix)

args = sys.argv[1:]
sep = args.index('--') if '--' in args else len(args)
files, msg = args[:sep], (args[sep+1] if sep+1 < len(args) else 'update')

for f in files:
    sha = wobj(open(ROOT + '/' + f, 'rb').read(), 'blob')
    subprocess.run(['git', '-c', 'safe.directory=/sdcard/M/poxian', 'update-index', '--add', '--cacheinfo',
                    '100644,' + sha + ',' + f], cwd=ROOT, capture_output=True)
    print('staged', f)

# 增量修树：从 HEAD 树出发，只重建受影响路径链
head_tree = subprocess.run(['git', '-c', 'safe.directory=/sdcard/M/poxian', 'rev-parse', 'HEAD^{tree}'],
                           cwd=ROOT, capture_output=True, text=True).stdout.strip()

def rebuild_path_file(tree_sha, parts, filepath):
    entries = list(read_tree(tree_sha))
    name = parts[0].encode()
    if len(parts) == 1:
        blob = wobj(open(ROOT + '/' + filepath, 'rb').read(), 'blob')
        entries = [(m, n, s) for (m, n, s) in entries if n != name]
        entries.append((b'100644', name, bytes.fromhex(blob)))
        return write_tree(entries)
    sub = None
    for m, n, s in entries:
        if n == name: sub = s.hex(); break
    new_sub = rebuild_path_file(sub, parts[1:], filepath) if sub else build_from_index('/'.join(parts[:-1]))
    entries = [(m, n, s) for (m, n, s) in entries if n != name]
    entries.append((b'40000', name, bytes.fromhex(new_sub)))
    return write_tree(entries)

tree = head_tree
for f in files:
    tree = rebuild_path_file(tree, f.split('/'), f)

parent = open(GIT + '/refs/heads/main').read().strip()
ts = int(time.time())
body = (f'tree {tree}\nparent {parent}\nauthor poxian <poxian@local> {ts} +0800\n'
        f'committer poxian <poxian@local> {ts} +0800\n\n{msg}\n')
sha = wobj(body.encode(), 'commit')
open(GIT + '/refs/heads/main', 'w').write(sha + '\n')
print('COMMIT', sha)
