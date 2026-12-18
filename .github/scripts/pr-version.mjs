import { execFileSync } from 'node:child_process';
import { pathToFileURL } from 'node:url';

function syncCargoToml(cargoToml, version) {
  return cargoToml.replace(
    /^(version\s*=\s*")\d+\.\d+\.\d+(")/m,
    `$1${version}$2`,
  );
}

function syncCargoLock(cargoLock, version) {
  return cargoLock.replace(
    /(name\s*=\s*"gogoisland"\r?\nversion\s*=\s*")\d+\.\d+\.\d+(")/m,
    `$1${version}$2`,
  );
}

export function plan(
  labels,
  base,
  head,
  log,
  number,
  title,
  cargoToml = null,
  cargoLock = null,
) {
  const choices = labels.filter(l => ['release:patch', 'release:minor', 'release:skip'].includes(l));
  const marker = '<!-- release-pr:' + number + ' -->';
  const lines = log.split('\n');
  const at = lines.indexOf(marker);
  const changes = {};
  let version = head.trim();
  if (at !== -1) {
    if (
      lines[at + 1] !== '## [v' + version + '] (Pre-release · Prototipe)' ||
      lines[at + 4] !== '<!-- /release-pr -->' ||
      lines[at + 5] !== ''
    ) {
      throw Error('Generated section changed. Review VERSION and CHANGELOG.md manually.');
    }
    lines.splice(at, 6);
    version = base.trim();
  }
  const bump = choices.length === 1 && choices[0] !== 'release:skip';
  if (bump) {
    if (version !== base.trim()) throw Error('Sync main or remove manual VERSION change first.');
    const match = /^0\.(\d+)\.(\d+)$/.exec(version);
    if (!match) throw Error('Only 0.x pre-releases can be automated.');
    const [, minor, patch] = match.map(Number);
    version = choices[0] === 'release:minor' ? '0.' + (minor + 1) + '.0' : '0.' + minor + '.' + (patch + 1);
    const pos = lines.findIndex(line => line.startsWith('## ') || line.startsWith('<!-- release-pr:'));
    if (pos < 0) throw Error('Missing changelog heading');
    const note = title.replace(/[\r\n<>]/g, ' ');
    lines.splice(
      pos,
      0,
      marker,
      '## [v' + version + '] (Pre-release · Prototipe)',
      '',
      '- ' + note + ' (#' + number + ')',
      '<!-- /release-pr -->',
      '',
    );
  }
  if (version !== head.trim()) {
    changes.VERSION = version + '\n';
    if (typeof cargoToml === 'string') {
      const nextToml = syncCargoToml(cargoToml, version);
      if (nextToml !== cargoToml) changes['Cargo.toml'] = nextToml;
    }
    if (typeof cargoLock === 'string') {
      const nextLock = syncCargoLock(cargoLock, version);
      if (nextLock !== cargoLock) changes['Cargo.lock'] = nextLock;
    }
  }
  if (log !== lines.join('\n')) changes['CHANGELOG.md'] = lines.join('\n');
  return { changes, conflict: choices.length > 1 };
}

function api(route, data) {
  const args = ['api', route];
  if (data) args.push('--input', '-');
  const out = execFileSync('gh', args, { encoding: 'utf8', input: JSON.stringify(data) });
  return out && JSON.parse(out);
}

function run() {
  const repo = process.env.GITHUB_REPOSITORY;
  const root = 'repos/' + repo;
  const number = Number(process.env.PR_NUMBER);
  if (!Number.isSafeInteger(number) || number <= 0) throw Error('Invalid PR number');
  const pr = api(root + '/pulls/' + number);
  if (
    pr.state !== 'open' ||
    pr.base.ref !== 'main' ||
    pr.head.repo?.full_name !== repo ||
    pr.head.ref === 'main'
  ) {
    return;
  }
  const read = (path, ref) =>
    Buffer.from(api(root + '/contents/' + path + '?ref=' + ref).content, 'base64').toString();
  const readOptional = (path, ref) => {
    try {
      return read(path, ref);
    } catch {
      return null;
    }
  };
  const { changes, conflict } = plan(
    pr.labels.map(l => l.name),
    read('VERSION', pr.base.sha),
    read('VERSION', pr.head.sha),
    read('CHANGELOG.md', pr.head.sha),
    number,
    pr.title,
    readOptional('Cargo.toml', pr.head.sha),
    readOptional('Cargo.lock', pr.head.sha),
  );
  if (Object.keys(changes).length) {
    const additions = Object.entries(changes).map(([path, text]) => ({
      path,
      contents: Buffer.from(text).toString('base64'),
    }));
    api('graphql', {
      query:
        'mutation($input:CreateCommitOnBranchInput!){createCommitOnBranch(input:$input){commit{oid}}}',
      variables: {
        input: {
          branch: { repositoryNameWithOwner: repo, branchName: pr.head.ref },
          expectedHeadOid: pr.head.sha,
          message: { headline: 'chore: sync release label for #' + number },
          fileChanges: { additions },
        },
      },
    });
    // GITHUB_TOKEN commits do not trigger push or synchronize workflows.
    api(root + '/actions/workflows/ci.yml/dispatches', { ref: pr.head.ref });
  }
  if (conflict) throw Error('Choose exactly one release label.');
}
if (import.meta.url === pathToFileURL(process.argv[1]).href) run();
